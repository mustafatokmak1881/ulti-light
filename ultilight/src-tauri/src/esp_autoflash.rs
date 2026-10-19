//! Auto-program ESP firmware on every app launch when a USB serial port is present.
//!
//! Different units may be plugged in each time, so we do **not** skip after one success.
//! Looks for a release ELF under `src-tauri/firmware/`, `esp32c2/`, or `esp32c3-neopixel/`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// Espressif USB-JTAG/serial and common USB-UART bridges used with SuperMini boards.
const ESP_VIDS: &[u16] = &[
    0x303A, // Espressif
    0x10C4, // Silicon Labs CP210x
    0x1A86, // WCH CH340
    0x0403, // FTDI
    0x067B, // Prolific
];

/// Call from Tauri `setup` on a background thread.
/// Flashes every detected ESP USB port (or skips quietly if none / no firmware).
pub fn maybe_autoflash_on_launch() {
    let Some(firmware) = resolve_firmware() else {
        eprintln!(
            "[espflash] no firmware binary found (looked for firmware/ esp32c2 / esp32c3-neopixel)"
        );
        return;
    };
    eprintln!("[espflash] firmware: {}", firmware.display());

    let ports = match list_esp_ports() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("[espflash] port scan failed: {e}");
            return;
        }
    };
    if ports.is_empty() {
        eprintln!("[espflash] no ESP USB serial port — skip this launch");
        return;
    }

    // Prefer Espressif VID first, then others.
    let mut ordered = ports;
    ordered.sort_by_key(|p| if p.vid == Some(0x303A) { 0 } else { 1 });

    for p in &ordered {
        eprintln!(
            "[espflash] programming {} → port {} …",
            firmware.display(),
            p.name
        );
        match run_espflash(&p.name, &firmware) {
            Ok(()) => {
                eprintln!("[espflash] OK on {}", p.name);
                ulti_light::log_app(&format!("ESP firmware flashed on {}", p.name));
            }
            Err(e) => {
                eprintln!("[espflash] failed on {}: {e}", p.name);
                ulti_light::log_app(&format!("ESP autoflash failed on {}: {e}", p.name));
            }
        }
    }
}

struct PortInfo {
    name: String,
    vid: Option<u16>,
}

fn list_esp_ports() -> Result<Vec<PortInfo>, String> {
    let ports = serialport::available_ports().map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for p in ports {
        match p.port_type {
            serialport::SerialPortType::UsbPort(usb) => {
                if ESP_VIDS.contains(&usb.vid) {
                    out.push(PortInfo {
                        name: p.port_name,
                        vid: Some(usb.vid),
                    });
                }
            }
            _ => {
                #[cfg(windows)]
                {
                    let n = p.port_name.to_ascii_uppercase();
                    if n.starts_with("COM") {
                        out.push(PortInfo {
                            name: p.port_name,
                            vid: None,
                        });
                    }
                }
            }
        }
    }
    // Prefer ports with known USB VID; drop anonymous COM if we have any VID match.
    if out.iter().any(|p| p.vid.is_some()) {
        out.retain(|p| p.vid.is_some());
    }
    Ok(out)
}

fn resolve_firmware() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(custom) = std::env::var("ULTILIGHT_FIRMWARE") {
        candidates.push(PathBuf::from(custom));
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in firmware_file_names() {
                candidates.push(dir.join("firmware").join(name));
                candidates.push(dir.join("esp32c2").join(name));
                candidates.push(dir.join("esp32c3-neopixel").join(name));
                candidates.push(dir.join(name));
            }
            candidates.push(
                dir.join("../../../esp32c2/target/riscv32imc-unknown-none-elf/release/esp32c3-serial"),
            );
            candidates.push(
                dir.join(
                    "../../../esp32c3-neopixel/target/riscv32imc-unknown-none-elf/release/esp32c3-serial",
                ),
            );
            candidates.push(
                dir.join("../../../../esp32c2/target/riscv32imc-unknown-none-elf/release/esp32c3-serial"),
            );
            candidates.push(dir.join(
                "../../../../esp32c3-neopixel/target/riscv32imc-unknown-none-elf/release/esp32c3-serial",
            ));
        }
    }

    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for name in firmware_file_names() {
        candidates.push(manifest.join("firmware").join(name));
        candidates.push(manifest.join("../../esp32c2").join(name));
        candidates.push(manifest.join("../../esp32c3-neopixel").join(name));
        candidates.push(
            manifest
                .join("../../esp32c2/target/riscv32imc-unknown-none-elf/release")
                .join(name),
        );
        candidates.push(
            manifest
                .join("../../esp32c3-neopixel/target/riscv32imc-unknown-none-elf/release")
                .join(name),
        );
        candidates.push(
            manifest
                .join("../../esp32c2/target/riscv32imc-unknown-none-elf/release")
                .join(format!("{name}.elf")),
        );
        candidates.push(
            manifest
                .join("../../esp32c3-neopixel/target/riscv32imc-unknown-none-elf/release")
                .join(format!("{name}.elf")),
        );
    }

    for c in candidates {
        if let Ok(canon) = c.canonicalize() {
            if canon.is_file() {
                return Some(canon);
            }
        } else if c.is_file() {
            return Some(c);
        }
    }
    None
}

fn firmware_file_names() -> &'static [&'static str] {
    &[
        "esp32c3-serial",
        "esp32c3-serial.elf",
        "esp32c2-serial",
        "esp32c2-serial.elf",
        "ultilight",
        "ultilight.elf",
        "firmware.elf",
        "firmware.bin",
    ]
}

fn run_espflash(port: &str, firmware: &Path) -> Result<(), String> {
    let mut cmd = Command::new("espflash");
    cmd.arg("flash")
        .arg("--port")
        .arg(port)
        .arg("--baud")
        .arg("921600")
        .arg("--non-interactive")
        .arg(firmware.as_os_str());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = cmd
        .output()
        .map_err(|e| format!("failed to spawn espflash (is it installed?): {e}"))?;

    if output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if !stdout.trim().is_empty() {
            eprintln!("[espflash] {stdout}");
        }
        std::thread::sleep(Duration::from_millis(800));
        return Ok(());
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    Err(format!(
        "espflash exit {:?}: {} {}",
        output.status.code(),
        stderr.trim(),
        stdout.trim()
    )
    .chars()
    .take(500)
    .collect())
}
