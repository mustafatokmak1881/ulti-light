//! İsteğe bağlı seri port: ESP32-C3 (`ULTI_LIGHT_PORT` veya ilk komut satırı argümanı).
//! Arka planda gelen baytları stdout'a yazdırır (`[LOL]` satırları burada görünür).

use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub struct OptionalSerialPort {
    port: Option<Arc<Mutex<Box<dyn serialport::SerialPort>>>>,
}

impl OptionalSerialPort {
    pub fn try_open() -> Self {
        let path = std::env::var("ULTI_LIGHT_PORT")
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(|| {
                std::env::args()
                    .nth(1)
                    .filter(|s| !s.starts_with('-'))
            });

        let Some(path) = path else {
            eprintln!(
                "Seri port kapalı. ESP için: ULTI_LIGHT_PORT=/dev/cu.usbmodem… \
                 veya `cargo run --release -- /dev/cu.usbmodem…`"
            );
            return Self { port: None };
        };

        match serialport::new(&path, 115_200)
            .timeout(Duration::from_millis(25))
            .open()
        {
            Ok(p) => {
                println!("ESP seri: {path} @ 115200 (ESP → stdout aktif)");
                let arc = Arc::new(Mutex::new(p));
                spawn_stdout_mirror(arc.clone());
                Self { port: Some(arc) }
            }
            Err(e) => {
                eprintln!("Seri port açılamadı ({path}): {e}");
                Self { port: None }
            }
        }
    }

    pub fn send_line(&self, line: &str) {
        if let Some(port) = &self.port {
            if let Ok(mut g) = port.lock() {
                let _ = g.write_all(line.as_bytes());
                let _ = g.write_all(b"\n");
                let _ = g.flush();
            }
        }
    }
}

fn spawn_stdout_mirror(port: Arc<Mutex<Box<dyn serialport::SerialPort>>>) {
    thread::spawn(move || {
        let mut buf = [0u8; 512];
        loop {
            let n = {
                let mut g = match port.lock() {
                    Ok(g) => g,
                    Err(_) => {
                        thread::sleep(Duration::from_millis(50));
                        continue;
                    }
                };
                match g.read(&mut buf) {
                    Ok(n) => n,
                    Err(ref e) if e.kind() == io::ErrorKind::TimedOut => 0,
                    Err(_) => 0,
                }
            };
            if n > 0 {
                print!("{}", String::from_utf8_lossy(&buf[..n]));
                let _ = io::stdout().flush();
            }
            thread::sleep(Duration::from_millis(5));
        }
    });
}

pub fn ascii_snippet(s: &str, max_chars: usize) -> String {
    s.chars()
        .take(max_chars)
        .map(|c| if c.is_ascii() && !c.is_control() { c } else { '?' })
        .collect()
}
