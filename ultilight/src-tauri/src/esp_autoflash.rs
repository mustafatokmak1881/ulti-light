//! One-shot firmware program on first app launch when an ESP USB port is present.
//!
//! Looks for a release ELF under `esp32c2/` or `esp32c3-neopixel/` (workspace or
//! next to the executable), then runs `espflash flash` once. Result is stored in
//! SQLite (`esp_autoflash_done`) so it never repeats.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::db::AppDb;

const DB_KEY: &str = "esp_autoflash_done";

/// Espressif USB-JTAG/serial and common USB-UART bridges used with SuperMini boards.
const ESP_VIDS: &[u16] = &[
    0x303A, // Espressif
    0x10C4, // Silicon Labs CP210x
    0x1A86, // WCH CH340
    0x0403, // FTDI
    0x067B, // Prolific
];

/// Call from Tauri `setup` on a background thread.
pub fn maybe_autoflash_once(db: &AppDb) {
    match db.get(DB_KEY) {
        Ok(Some(v)) if v == "1" => {
            eprintln!("[espflash] skip — already programmed once on this PC");
            return;
        }
        Ok(_) => {}
        Err(e) => {
            eprintln!("[espflash] db read failed: {e}");
            return;
        }
    }

    let Some(firmware) = resolve_firmware() else {
        eprintln!(
            "[espflash] no firmware binary found (looked for esp32c2 / esp32c3-neopixel release builds)"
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
        eprintln!("[espflash] no ESP USB serial port — will retry next launch until done");
        return;
    }

    // Prefer Espressif VID if present.
    let port = ports
        .iter()
        .find(|p| p.vid == Some(0x303A))
        .or_else(|| ports.first())
        .map(|p| p.name.clone())
        .unwrap();

    eprintln!("[espflash] programming {} → port {port} (one-shot)…", firmware.display());
    match run_espflash(&port, &firmware) {
        Ok(()) => {
            if let Err(e) = db.set(DB_KEY, "1") {
                eprintln!("[espflash] flash OK but failed to mark done: {e}");
            } else {
                eprintln!("[espflash] OK — marked esp_autoflash_done");
            }
            ulti_light::log_app("ESP firmware auto-flashed once via espflash");
        }
        Err(e) => {
            eprintln!("[espflash] failed: {e}");
            ulti_light::log_app(&format!("ESP autoflash failed: {e}"));
            // Do not set DB flag — retry next app start if a port is present.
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
                // Some Windows drivers expose Uncategorized — still try if name looks like COM.
                #[cfg(windows)]
                {
                    let n = p.port_name.to_ascii_uppercase();
                    if n.starts_with("COM") {
                        // Skip pure Bluetooth COM if we can; otherwise leave for last resort.
                        out.push(PortInfo {
                            name: p.port_name,
                            vid: None,
                        });
                    }
                }
            }
        }
    }
    // USB VID matches first; drop anonymous COM if we already have VID matches.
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
            // Dev: target/debug → walk up to repo root
            candidates.push(dir.join("../../../esp32c2/target/riscv32imc-unknown-none-elf/release/esp32c3-serial"));
            candidates.push(dir.join("../../../esp32c3-neopixel/target/riscv32imc-unknown-none-elf/release/esp32c3-serial"));
            candidates.push(dir.join("../../../../esp32c2/target/riscv32imc-unknown-none-elf/release/esp32c3-serial"));
            candidates.push(dir.join("../../../../esp32c3-neopixel/target/riscv32imc-unknown-none-elf/release/esp32c3-serial"));
        }
    }

    // Compile-time path from src-tauri crate
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for name in firmware_file_names() {
        // Preferred: src-tauri/firmware/esp32c3-serial (bundled copy)
        candidates.push(manifest.join("firmware").join(name));
        candidates.push(manifest.join("../../esp32c2").join(name));
        candidates.push(manifest.join("../../esp32c3-neopixel").join(name));
        candidates.push(
            manifest.join("../../esp32c2/target/riscv32imc-unknown-none-elf/release").join(name),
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
    // Prefer `espflash` on PATH (cargo install espflash).
    let mut cmd = Command::new("espflash");
    cmd.arg("flash")
        .arg("--port")
        .arg(port)
        .arg("--baud")
        .arg("921600")
        .arg("--non-interactive")
        .arg(firmware.as_os_str());

    // Avoid hanging forever if the tool waits on stdin.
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
        // Give USB-serial a moment to re-enumerate after reset.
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
