//! ESP32-C3 (USB-serial) ile konuşma: port seçimi, el sıkışma, satır gönderimi.
//!
//! Sabit port: `ULTI_LIGHT_PORT` veya `cargo run -- /dev/cu...`

use std::io::{self, Read};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serialport::{available_ports, SerialPortType};

const VID_ESPRESSIF: u16 = 0x303A;
const HANDSHAKE_PROBE: &[u8] = b"ULTI-LIGHT:PROBE\r\n";
const HANDSHAKE_OK: &[u8] = b"ULTI-LIGHT:OK";

#[derive(Clone)]
pub struct AutoSerialPort {
    inner: Arc<Mutex<Option<Box<dyn serialport::SerialPort>>>>,
}

impl AutoSerialPort {
    pub fn start() -> Self {
        let inner = Arc::new(Mutex::new(None));
        thread::spawn({
            let inner = inner.clone();
            move || reconnect_loop(inner)
        });
        spawn_drain_rx(inner.clone());
        Self { inner }
    }

    /// Bağlı değilse veya I/O hatasında `false`; hata durumunda port sıfırlanır.
    pub fn send_line(&self, line: &str) -> bool {
        self.with_port(|port| {
            port.write_all(line.as_bytes())?;
            port.write_all(b"\r\n")?;
            port.flush()
        })
    }

    fn with_port(&self, op: impl FnOnce(&mut dyn serialport::SerialPort) -> io::Result<()>) -> bool {
        let mut guard = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return false,
        };
        let Some(port) = guard.as_mut() else {
            return false;
        };
        match op(&mut **port) {
            Ok(()) => true,
            Err(_) => {
                *guard = None;
                false
            }
        }
    }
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
        return path.replace("/dev/tty.", "/dev/cu.");
    }
    path.to_string()
}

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
                    println!("Seri port bağlandı.");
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

fn reconnect_loop(inner: Arc<Mutex<Option<Box<dyn serialport::SerialPort>>>>) {
    let forced = forced_port_from_env_or_argv();

    loop {
        thread::sleep(Duration::from_millis(450));

        let needs_port = match inner.lock() {
            Ok(g) => g.is_none(),
            Err(_) => continue,
        };
        if !needs_port {
            continue;
        }

        let candidate = forced
            .as_ref()
            .map(|p| p.clone())
            .or_else(|| pick_auto_port());

        let Some(path) = candidate else {
            continue;
        };

        if let Ok(mut p) = open_and_configure(&path) {
            if !handshake_verify(&mut *p) {
                continue;
            }
            if let Ok(mut g) = inner.lock() {
                if g.is_none() {
                    *g = Some(p);
                }
            }
        }
    }
}

/// RX’i sürekli oku; tampon dolmasını ve taşan yanıtların yazmayı kilitlemesini önle.
fn spawn_drain_rx(inner: Arc<Mutex<Option<Box<dyn serialport::SerialPort>>>>) {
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
                Ok(n) if n > 0 => {}
                Err(ref e) if e.kind() == io::ErrorKind::TimedOut => {}
                Err(_) => *guard = None,
                _ => {}
            }
        }
    });
}
