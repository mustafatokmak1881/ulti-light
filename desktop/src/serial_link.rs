//! ESP32-C3 (Super Mini) için otomatik seri port: listeleme, Espressif VID önceliği,
//! kopunca yeniden bağlanma, USB takılınca tekrar bulma.
//!
//! Sabit port için: `ULTI_LIGHT_PORT` veya `cargo run -- /dev/cu...`

use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serialport::{available_ports, SerialPortType};

/// Espressif USB cihazları (çoğu ESP32-C3 dahili USB).
const VID_ESPRESSIF: u16 = 0x303A;

/// Masaüstü ↔ firmware el sıkışması (yanıt gelmezse port yanlış veya eski firmware).
const HANDSHAKE_PROBE: &[u8] = b"ULTI-LIGHT:PROBE\r\n";
const HANDSHAKE_OK: &[u8] = b"ULTI-LIGHT:OK";

/// Tek bayt kablo yükü: alt 7 bit yetenek kenarı (bit7=0). ESP LED + `0x80|flags` + LF ile onaylar.
/// - `0x01` = R (ulti), `0x02` = E, `0x04` = Q — aynı tick’te OR ile birleşir (örn. R+E → `0x03`).
/// - MB2 vb. farklı tuş: LoL API slotunu `main.rs` içindeki bayrak sabitlerini değiştirerek eşle.
pub const WIRE_BIT_R: u8 = 1 << 0;
pub const WIRE_BIT_E: u8 = 1 << 1;
pub const WIRE_BIT_Q: u8 = 1 << 2;

/// ESP onayı: `0x80 | flags` (tek bayt).
pub const WIRE_ACK_BASE: u8 = 0x80;

pub struct AutoSerialPort {
    inner: Arc<Mutex<Option<Box<dyn serialport::SerialPort>>>>,
}

impl AutoSerialPort {
    pub fn start() -> Self {
        print_available_ports();

        let inner = Arc::new(Mutex::new(None));
        let inner_reconnect = inner.clone();
        thread::spawn(move || reconnect_loop(inner_reconnect));

        spawn_stdout_mirror(inner.clone());

        Self { inner }
    }

    /// Bağlı değilse veya yazım hatasında `false`; port sıfırlanır ve yeniden bağlanma döngüsü devreye girer.
    pub fn send_line(&self, line: &str) -> bool {
        let mut guard = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return false,
        };
        let Some(port) = guard.as_mut() else {
            return false;
        };
        let ok = port.write_all(line.as_bytes()).is_ok()
            && port.write_all(b"\r\n").is_ok()
            && port.flush().is_ok();
        if !ok {
            *guard = None;
            eprintln!("Seri yazım hatası — bağlantı sıfırlandı, yeniden aranıyor...");
        }
        ok
    }

    /// Metin satırı değil; `\r\n` eklenmez (ham bayt, örn. ulti `0x01\n`).
    pub fn send_bytes(&self, data: &[u8]) -> bool {
        let mut guard = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return false,
        };
        let Some(port) = guard.as_mut() else {
            return false;
        };
        let ok = port.write_all(data).is_ok() && port.flush().is_ok();
        if !ok {
            *guard = None;
            eprintln!("Seri yazım hatası — bağlantı sıfırlandı, yeniden aranıyor...");
        }
        ok
    }
}

fn print_available_ports() {
    println!("--- Seri portlar ---");
    match available_ports() {
        Ok(ports) => {
            if ports.is_empty() {
                println!("(hiç port yok)");
            }
            for p in ports {
                let extra = match &p.port_type {
                    SerialPortType::UsbPort(u) => format!(
                        " USB VID:PID {:04x}:{:04x} | {:?} | {:?}",
                        u.vid,
                        u.pid,
                        u.manufacturer.as_deref().unwrap_or(""),
                        u.product.as_deref().unwrap_or("")
                    ),
                    SerialPortType::BluetoothPort => String::from(" Bluetooth"),
                    SerialPortType::Unknown => String::new(),
                    SerialPortType::PciPort => String::from(" PCI"),
                };
                println!("  {} {}", p.port_name, extra);
            }
        }
        Err(e) => eprintln!("Port listesi alınamadı: {e}"),
    }
    println!("--------------------");
}

fn forced_port_from_env_or_argv() -> Option<String> {
    std::env::var("ULTI_LIGHT_PORT")
        .ok()
        .filter(|s| !s.is_empty())
        .map(|s| normalize_serial_path(&s))
        .or_else(|| {
            std::env::args()
                .nth(1)
                .filter(|s| !s.starts_with('-'))
                .map(|s| normalize_serial_path(&s))
        })
}

fn normalize_serial_path(path: &str) -> String {
    #[cfg(target_os = "macos")]
    if path.starts_with("/dev/tty.") {
        eprintln!(
            "Not: macOS'ta yazmak için /dev/cu.* kullanılıyor: {}",
            path.replace("/dev/tty.", "/dev/cu.")
        );
        return path.replace("/dev/tty.", "/dev/cu.");
    }
    path.to_string()
}

/// Ortam / argv yoksa: Espressif veya uygun USB modem portunu seçer (macOS'ta `cu.` tercih).
fn pick_auto_port() -> Option<String> {
    let ports = available_ports().ok()?;
    let mut best: Option<(u8, String)> = None;

    for p in ports {
        #[cfg(target_os = "macos")]
        if p.port_name.starts_with("/dev/tty.") {
            continue;
        }

        let score = port_score(&p.port_name, &p.port_type);
        if score == 0 {
            continue;
        }
        let replace = best
            .as_ref()
            .map(|(s, _)| score > *s)
            .unwrap_or(true);
        if replace {
            best = Some((score, p.port_name));
        }
    }

    best.map(|(_, path)| path)
}

fn port_score(port_name: &str, ty: &SerialPortType) -> u8 {
    match ty {
        SerialPortType::UsbPort(u) => {
            if u.vid == VID_ESPRESSIF {
                return 100;
            }
            let m = u.manufacturer.as_deref().unwrap_or("");
            let prod = u.product.as_deref().unwrap_or("");
            if m.contains("Espressif") || prod.contains("Espressif") {
                return 90;
            }
            if prod.contains("JTAG")
                || prod.contains("Serial")
                || prod.contains("CDC")
            {
                return 50;
            }
            10
        }
        #[cfg(target_os = "macos")]
        _ if port_name.contains("usbmodem") => 30,
        #[cfg(target_os = "linux")]
        _ if port_name.starts_with("/dev/ttyACM") => 25,
        _ => 0,
    }
}

fn open_and_configure(path: &str) -> Result<Box<dyn serialport::SerialPort>, serialport::Error> {
    let mut p = serialport::new(path, 115_200)
        .timeout(Duration::from_millis(40))
        .open()?;
    let _ = p.write_data_terminal_ready(true);
    let _ = p.write_request_to_send(false);
    Ok(p)
}

/// Port açık olsa bile gerçekten ulti-light firmware'i yanıtlıyor mu kontrol eder.
fn handshake_verify(port: &mut dyn serialport::SerialPort) -> bool {
    println!("El sıkışması: ESP'ye PROBE gönderiliyor, ULTI-LIGHT:OK bekleniyor…");
    if port.write_all(HANDSHAKE_PROBE).is_err() || port.flush().is_err() {
        eprintln!("El sıkışması: yazılamadı.");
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
                    println!("El sıkışması başarılı — bağlantı aktif.");
                    return true;
                }
                if acc.len() > 1024 {
                    acc.drain(..acc.len().saturating_sub(512));
                }
            }
            Err(ref e) if e.kind() == io::ErrorKind::TimedOut => {}
            Err(e) => {
                eprintln!("El sıkışması okuma hatası: {e}");
                return false;
            }
        }
        thread::sleep(Duration::from_millis(10));
    }

    eprintln!(
        "El sıkışması zaman aşımı — bu port ulti-light ESP firmware'i olmayabilir (FLASH güncel mi?)."
    );
    false
}

fn reconnect_loop(inner: Arc<Mutex<Option<Box<dyn serialport::SerialPort>>>>) {
    let forced = forced_port_from_env_or_argv();
    if let Some(ref path) = forced {
        println!("Sabit seri hedefi (yeniden bağlanma bu portta): {path}");
    } else {
        println!("Otomatik ESP seri portu aranıyor (USB takılınca bağlanır)…");
    }

    loop {
        thread::sleep(Duration::from_millis(450));

        let needs_port = match inner.lock() {
            Ok(g) => g.is_none(),
            Err(_) => continue,
        };
        if !needs_port {
            continue;
        }

        let candidate = if let Some(ref path) = forced {
            Some(path.clone())
        } else {
            pick_auto_port()
        };

        let Some(path) = candidate else {
            continue;
        };

        println!("Bağlantı deneniyor: {path}");
        match open_and_configure(&path) {
            Ok(mut p) => {
                if !handshake_verify(&mut *p) {
                    continue;
                }
                if let Ok(mut g) = inner.lock() {
                    if g.is_none() {
                        *g = Some(p);
                        println!("Bağlantı sağlandı (doğrulandı): {path} @ 115200");
                    }
                }
            }
            Err(_) => {}
        }
    }
}

fn spawn_stdout_mirror(inner: Arc<Mutex<Option<Box<dyn serialport::SerialPort>>>>) {
    thread::spawn(move || {
        let mut buf = [0u8; 512];
        loop {
            thread::sleep(Duration::from_millis(5));
            let mut guard = match inner.lock() {
                Ok(g) => g,
                Err(_) => continue,
            };
            let Some(port) = guard.as_mut() else {
                continue;
            };
            match port.read(&mut buf) {
                Ok(n) if n > 0 => {
                    print!("{}", String::from_utf8_lossy(&buf[..n]));
                    let _ = io::stdout().flush();
                }
                Err(ref e) if e.kind() == io::ErrorKind::TimedOut => {}
                Err(_) => {
                    *guard = None;
                    eprintln!("ESP seri okuma koptu — yeniden bağlanılıyor…");
                }
                _ => {}
            }
        }
    });
}

pub fn ascii_snippet(s: &str, max_chars: usize) -> String {
    s.chars()
        .take(max_chars)
        .map(|c| if c.is_ascii() && !c.is_control() { c } else { '?' })
        .collect()
}
