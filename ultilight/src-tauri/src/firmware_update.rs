//! On-startup ESP32-C3 firmware update via the `espflash` library.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use espflash::connection::{Connection, ResetAfterOperation, ResetBeforeOperation};
use espflash::flasher::{FlashData, FlashSettings, FlashSize, Flasher};
use espflash::image_format::idf::IdfBootloaderFormat;
use espflash::target::{Chip, ProgressCallbacks, XtalFrequency};
use serde::Serialize;
use serialport::{FlowControl, SerialPortType};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager};
use ulti_light::serial_link::find_espressif_port;

pub const FIRMWARE_DB_KEY: &str = "firmware_sha256";
pub const FIRMWARE_RESOURCE_NAME: &str = "esp32c3-neopixel";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FirmwarePhase {
    Idle,
    Checking,
    WaitingUsb,
    Flashing,
    Done,
    Skipped,
    Error,
}

#[derive(Clone, Debug, Serialize)]
pub struct FirmwareProgressEvent {
    pub stage: String,
    pub percent: u8,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct FirmwareStatus {
    pub needed: bool,
    pub sha: Option<String>,
    pub last_sha: Option<String>,
    pub phase: FirmwarePhase,
    pub message: String,
    pub usb_present: bool,
}

pub struct FirmwareUpdateState {
    inner: Mutex<FirmwareStatus>,
}

impl FirmwareUpdateState {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(FirmwareStatus {
                needed: false,
                sha: None,
                last_sha: None,
                phase: FirmwarePhase::Idle,
                message: String::new(),
                usb_present: false,
            }),
        }
    }

    pub fn snapshot(&self) -> FirmwareStatus {
        self.inner
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| FirmwareStatus {
                needed: false,
                sha: None,
                last_sha: None,
                phase: FirmwarePhase::Error,
                message: "firmware state lock poisoned".into(),
                usb_present: false,
            })
    }

    pub fn set_phase_message(&self, phase: FirmwarePhase, message: &str) {
        self.set(|s| {
            s.phase = phase;
            s.message = message.into();
            s.usb_present = find_espressif_port().is_some();
        });
    }

    pub(crate) fn set(&self, update: impl FnOnce(&mut FirmwareStatus)) {
        if let Ok(mut g) = self.inner.lock() {
            update(&mut g);
        }
    }
}

pub fn resolve_firmware_path(app: &AppHandle) -> Option<PathBuf> {
    // Packaged: resource_dir/resources/firmware/esp32c3-neopixel (or flattened).
    if let Ok(resource_dir) = app.path().resource_dir() {
        let candidates = [
            resource_dir
                .join("resources")
                .join("firmware")
                .join(FIRMWARE_RESOURCE_NAME),
            resource_dir.join("firmware").join(FIRMWARE_RESOURCE_NAME),
            resource_dir.join(FIRMWARE_RESOURCE_NAME),
        ];
        for path in candidates {
            if path.is_file() && file_nonempty(&path) {
                return Some(path);
            }
        }
    }

    // Dev: src-tauri/resources/firmware next to the crate.
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("firmware")
        .join(FIRMWARE_RESOURCE_NAME);
    if dev.is_file() && file_nonempty(&dev) {
        return Some(dev);
    }
    None
}

fn file_nonempty(path: &Path) -> bool {
    fs::metadata(path)
        .ok()
        .is_some_and(|m| m.len() > 64)
}

pub fn sha256_hex_file(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("Could not read firmware file: {e}"))?;
    Ok(sha256_hex(&bytes))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex::encode(digest)
}

struct ProgressSink {
    app: AppHandle,
    total: usize,
}

impl ProgressCallbacks for ProgressSink {
    fn init(&mut self, addr: u32, len: usize) {
        self.total = len.max(1);
        emit_progress(
            &self.app,
            "writing",
            0,
            &format!("Writing firmware at {addr:#010x}…"),
        );
        set_phase(
            &self.app,
            FirmwarePhase::Flashing,
            &format!("Writing at {addr:#010x}"),
        );
    }

    fn update(&mut self, current: usize) {
        let pct = ((current as f64 / self.total as f64) * 100.0).clamp(0.0, 100.0) as u8;
        emit_progress(
            &self.app,
            "writing",
            pct,
            &format!("Writing firmware… {pct}%"),
        );
    }

    fn verifying(&mut self) {
        emit_progress(&self.app, "verifying", 95, "Verifying firmware…");
    }

    fn finish(&mut self, skipped: bool) {
        let msg = if skipped {
            "Segment unchanged (skipped)"
        } else {
            "Segment written"
        };
        emit_progress(&self.app, "writing", 100, msg);
    }
}

fn emit_progress(app: &AppHandle, stage: &str, percent: u8, message: &str) {
    let _ = app.emit(
        "firmware-progress",
        FirmwareProgressEvent {
            stage: stage.into(),
            percent,
            message: message.into(),
        },
    );
}

fn set_phase(app: &AppHandle, phase: FirmwarePhase, message: &str) {
    if let Some(state) = app.try_state::<FirmwareUpdateState>() {
        state.set(|s| {
            s.phase = phase;
            s.message = message.into();
            s.usb_present = find_espressif_port().is_some();
        });
    }
}

/// Compare bundled ELF hash to DB; flash when different and USB is present.
/// Returns `Ok(Some(sha))` when flash succeeded, `Ok(None)` when skipped, `Err` on hard failure.
pub fn run_startup_firmware_gate(
    app: &AppHandle,
    last_sha: Option<String>,
) -> Result<Option<String>, String> {
    set_phase(app, FirmwarePhase::Checking, "Checking firmware…");
    emit_progress(app, "checking", 0, "Checking firmware…");

    let Some(fw_path) = resolve_firmware_path(app) else {
        let msg = "No bundled firmware ELF — skipping update (dev build?).";
        eprintln!("[firmware] {msg}");
        if let Some(state) = app.try_state::<FirmwareUpdateState>() {
            state.set(|s| {
                s.needed = false;
                s.phase = FirmwarePhase::Skipped;
                s.message = msg.into();
            });
        }
        let _ = app.emit("firmware-done", FirmwareDoneEvent { updated: false, sha: None });
        return Ok(None);
    };

    let sha = sha256_hex_file(&fw_path)?;
    let needed = last_sha.as_deref() != Some(sha.as_str());
    if let Some(state) = app.try_state::<FirmwareUpdateState>() {
        state.set(|s| {
            s.needed = needed;
            s.sha = Some(sha.clone());
            s.last_sha = last_sha.clone();
            s.usb_present = find_espressif_port().is_some();
        });
    }

    if !needed {
        let msg = "Firmware already up to date.";
        set_phase(app, FirmwarePhase::Done, msg);
        emit_progress(app, "done", 100, msg);
        let _ = app.emit(
            "firmware-done",
            FirmwareDoneEvent {
                updated: false,
                sha: Some(sha.clone()),
            },
        );
        return Ok(None);
    }

    let Some(port_name) = find_espressif_port() else {
        let msg = "Plug in the Ulti Light USB cable to update firmware.";
        set_phase(app, FirmwarePhase::WaitingUsb, msg);
        emit_progress(app, "waiting_usb", 0, msg);
        let _ = app.emit(
            "firmware-waiting-usb",
            FirmwareProgressEvent {
                stage: "waiting_usb".into(),
                percent: 0,
                message: msg.into(),
            },
        );
        // Not a hard error — app continues; retry later.
        return Ok(None);
    };

    set_phase(app, FirmwarePhase::Flashing, &format!("Flashing on {port_name}…"));
    emit_progress(app, "flashing", 5, &format!("Connecting to {port_name}…"));

    match flash_elf_to_device(&fw_path, &port_name, app) {
        Ok(()) => {
            let msg = "Firmware update complete.";
            set_phase(app, FirmwarePhase::Done, msg);
            if let Some(state) = app.try_state::<FirmwareUpdateState>() {
                state.set(|s| {
                    s.needed = false;
                    s.last_sha = Some(sha.clone());
                });
            }
            emit_progress(app, "done", 100, msg);
            let _ = app.emit(
                "firmware-done",
                FirmwareDoneEvent {
                    updated: true,
                    sha: Some(sha.clone()),
                },
            );
            Ok(Some(sha))
        }
        Err(e) => {
            set_phase(app, FirmwarePhase::Error, &e);
            let _ = app.emit(
                "firmware-error",
                FirmwareProgressEvent {
                    stage: "error".into(),
                    percent: 0,
                    message: e.clone(),
                },
            );
            Err(e)
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct FirmwareDoneEvent {
    pub updated: bool,
    pub sha: Option<String>,
}

/// Retry flash when USB appears later (LinkHub must hold/release the port around this).
pub fn flash_bundled_firmware(app: &AppHandle) -> Result<String, String> {
    let fw_path = resolve_firmware_path(app)
        .ok_or_else(|| "Bundled firmware ELF not found.".to_string())?;
    let sha = sha256_hex_file(&fw_path)?;
    let port_name = find_espressif_port()
        .ok_or_else(|| "Ulti Light USB device not found. Plug in the USB cable.".to_string())?;

    set_phase(app, FirmwarePhase::Flashing, &format!("Flashing on {port_name}…"));
    emit_progress(app, "flashing", 5, &format!("Connecting to {port_name}…"));
    flash_elf_to_device(&fw_path, &port_name, app)?;

    set_phase(app, FirmwarePhase::Done, "Firmware update complete.");
    if let Some(state) = app.try_state::<FirmwareUpdateState>() {
        state.set(|s| {
            s.needed = false;
            s.sha = Some(sha.clone());
            s.last_sha = Some(sha.clone());
        });
    }
    emit_progress(app, "done", 100, "Firmware update complete.");
    let _ = app.emit(
        "firmware-done",
        FirmwareDoneEvent {
            updated: true,
            sha: Some(sha.clone()),
        },
    );
    Ok(sha)
}

fn flash_elf_to_device(fw_path: &Path, port_name: &str, app: &AppHandle) -> Result<(), String> {
    let elf = fs::read(fw_path).map_err(|e| format!("Could not read firmware: {e}"))?;

    let port_info = serialport::available_ports()
        .map_err(|e| format!("Could not list serial ports: {e}"))?
        .into_iter()
        .find(|p| p.port_name == port_name)
        .ok_or_else(|| format!("Serial port {port_name} disappeared."))?;

    let usb_info = match port_info.port_type {
        SerialPortType::UsbPort(info) => info,
        _ => serialport::UsbPortInfo {
            vid: 0,
            pid: 0,
            serial_number: None,
            manufacturer: None,
            product: None,
        },
    };

    let serial = serialport::new(port_name, 115_200)
        .flow_control(FlowControl::None)
        .timeout(Duration::from_secs(3))
        .open_native()
        .map_err(|e| {
            format!(
                "Could not open {port_name}: {e}. Close other serial tools and try again."
            )
        })?;

    let connection = Connection::new(
        serial,
        usb_info,
        ResetAfterOperation::HardReset,
        ResetBeforeOperation::DefaultReset,
        115_200,
    );

    let mut flasher = Flasher::connect(
        connection,
        true,  // use stub
        true,  // verify
        true,  // skip identical
        Some(Chip::Esp32c3),
        Some(460_800),
    )
    .map_err(|e| format!("Could not connect to bootloader: {e}"))?;

    let chip = flasher.chip();
    if chip != Chip::Esp32c3 {
        return Err(format!(
            "Unexpected chip {chip:?}. Ulti Light expects ESP32-C3."
        ));
    }

    let xtal = chip
        .xtal_frequency(flasher.connection())
        .unwrap_or(XtalFrequency::_40Mhz);

    if let Ok(Some(size)) = flasher.flash_detect() {
        flasher.set_flash_size(size);
    } else {
        flasher.set_flash_size(FlashSize::_4Mb);
    }

    let flash_size = flasher
        .flash_detect()
        .ok()
        .flatten()
        .unwrap_or(FlashSize::_4Mb);
    let flash_settings = FlashSettings::new(None, Some(flash_size), None);
    let flash_data = FlashData::new(flash_settings, 0, None, chip, xtal);

    let image = IdfBootloaderFormat::new(&elf, &flash_data, None, None, None, None)
        .map_err(|e| format!("Could not prepare firmware image: {e}"))?;

    let mut progress = ProgressSink {
        app: app.clone(),
        total: 1,
    };

    flasher
        .load_image_to_flash(&mut progress, image.into())
        .map_err(|e| format!("Flash failed: {e}"))?;

    // Hard reset into the new app image.
    let _ = flasher
        .connection()
        .reset_after(true, chip);

    // USB-JTAG often re-enumerates briefly after reset.
    std::thread::sleep(Duration::from_millis(800));
    Ok(())
}
