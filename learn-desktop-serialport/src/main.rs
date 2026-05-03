//! Desktop `serial_link` ile aynı seri ayarları: DTR/RTS, `ULTI-LIGHT:PROBE` → `OK`, sonra `R\r\n`.
//! `R` gönderdikten sonra kısa süre bekler; yoksa program çıkınca USB kapanır ve kart reset / efekt kesilir.

use std::io::{self, Write};
use std::thread;
use std::time::{Duration, Instant};

use serialport::{SerialPortInfo, SerialPortType};

const HANDSHAKE_PROBE: &[u8] = b"ULTI-LIGHT:PROBE\r\n";
const HANDSHAKE_OK: &[u8] = b"ULTI-LIGHT:OK";
/// `hardwareside` yetenek efekti ~3000 ms; port erken kapanmasın diye marj.
const SKILL_EFFECT_WAIT_MS: u64 = 3500;

/// macOS: `tty.*` → `cu.*` (busy / açılamama riskini azaltır).
fn normalize_serial_path(path: &str) -> String {
    #[cfg(target_os = "macos")]
    if path.starts_with("/dev/tty.") {
        return path.replace("/dev/tty.", "/dev/cu.");
    }
    path.to_string()
}

fn is_esp32c3supermini(p: &SerialPortInfo) -> bool {
    if let SerialPortType::UsbPort(info) = &p.port_type {
        return info.vid == 0x303a && info.pid == 0x1001;
    }
    false
}

/// `desktop/src/serial_link.rs` ile aynı: PROBE gönder, tamponda `ULTI-LIGHT:OK` ara.
fn handshake_verify(port: &mut dyn serialport::SerialPort) -> bool {
    if port.write_all(HANDSHAKE_PROBE).is_err() || port.flush().is_err() {
        return false;
    }
    let mut acc = Vec::<u8>::with_capacity(256);
    let deadline = Instant::now() + Duration::from_millis(1500);
    let mut buf = [0u8; 128];
    while Instant::now() < deadline {
        match port.read(&mut buf) {
            Ok(0) => {}
            Ok(n) => {
                acc.extend_from_slice(&buf[..n]);
                if acc
                    .windows(HANDSHAKE_OK.len())
                    .any(|w| w == HANDSHAKE_OK)
                {
                    return true;
                }
                if acc.len() > 1024 {
                    acc.drain(..acc.len().saturating_sub(512));
                }
            }
            Err(ref e) if e.kind() == io::ErrorKind::TimedOut => {}
            Err(_) => return false,
        }
        thread::sleep(Duration::from_millis(10));
    }
    false
}

fn main() {
    let ports = match serialport::available_ports() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Portlar listelenemedi: {:?}", e);
            return;
        }
    };

    let found_port = ports.iter().find(|&p| is_esp32c3supermini(p));

    match found_port {
        Some(p) => {
            println!("ESP32-C3 SuperMini bulundu.");

            let path = normalize_serial_path(&p.port_name);
            if path != p.port_name {
                println!("Port: {} → {}", p.port_name, path);
            } else {
                println!("Port: {path}");
            }

            let mut port = match serialport::new(&path, 115_200)
                .timeout(Duration::from_millis(40))
                .open()
            {
                Ok(port) => port,
                Err(e) => {
                    eprintln!("Seri port açılamadı ({path}): {e}");
                    eprintln!("Başka süreç portu kullanıyor olabilir (ör. ulti-light); `lsof {path}` ile bak.");
                    return;
                }
            };

            let _ = port.write_data_terminal_ready(true);
            let _ = port.write_request_to_send(false);

            if !handshake_verify(&mut *port) {
                eprintln!("El sıkışma başarısız (ULTI-LIGHT:OK gelmedi). Yine de R deneniyor…");
            } else {
                println!("El sıkışma tamam (ULTI-LIGHT:OK).");
            }

            // `desktop` `send_line("R")` ile birebir: tek satır `R` + CRLF
            port.write_all(b"R\r\n").expect("R satırı yazılamadı");
            port.flush().expect("flush başarısız");

            println!("Gönderildi (desktop ile aynı bayt dizisi): R\\r\\n");
            // Ulti-light masaüstü seri portu **oyun boyunca açık** tutar; bu program hemen çıkınca USB
            // kapanır — bazı kartlarda DTR/EN ile **reset** veya efektin (≈3 s yanıp sönme) yarıda kesilmesi
            // görülür (“sadece LED yanıyor”). Tam efekti görmek için portu bir süre açık bırak.
            println!("Efektin bitmesi için {} ms bekleniyor (port açık kalacak)…", SKILL_EFFECT_WAIT_MS);
            thread::sleep(Duration::from_millis(SKILL_EFFECT_WAIT_MS));
        }
        None => {
            println!("ESP32-C3 SuperMini bulunamadı (VID 0x303A, PID 0x1001).");
        }
    }
}
