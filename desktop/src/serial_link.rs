//! ESP32-C3 (USB-serial) communication: port selection, handshake, line TX.
//!
//! Fixed port: `ULTI_LIGHT_PORT` or `cargo run -- /dev/cu...`
//!
//! All TX goes through a single **queue + writer thread**: even if LCU and in-game
//! call `send_line` at once, lines are not interleaved on the wire.

use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, Once};
use std::thread;
use std::time::{Duration, Instant};

use serialport::{SerialPortType, available_ports};

use crate::device_input::{DeviceEvent, DeviceLineDecoder, Source};

const VID_ESPRESSIF: u16 = 0x303A;
const HANDSHAKE_PROBE: &[u8] = b"ULTI-LIGHT:PROBE\r\n";
const HANDSHAKE_OK: &[u8] = b"ULTI-LIGHT:OK";
const SERIAL_TX_QUEUE_CAP: usize = 512;

#[derive(Clone)]
pub struct AutoSerialPort {
    tx: SyncSender<Vec<u8>>,
    /// Idle theme (`i0`…`i9`) — jumps ahead of game/LCU traffic.
    prio_tx: SyncSender<Vec<u8>>,
    inner: Arc<Mutex<Option<Box<dyn serialport::SerialPort>>>>,
    /// When true, reconnect loop must not open the port (USB flash in progress).
    flash_hold: Arc<AtomicBool>,
}

impl AutoSerialPort {
    pub(crate) fn start(device_input: SyncSender<DeviceEvent>) -> Self {
        let inner = Arc::new(Mutex::new(None));
        let flash_hold = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(SERIAL_TX_QUEUE_CAP);
        let (prio_tx, prio_rx) = mpsc::sync_channel::<Vec<u8>>(32);
        thread::spawn({
            let inner = inner.clone();
            let tx = prio_tx.clone();
            let flash_hold = flash_hold.clone();
            move || reconnect_loop(inner, tx, flash_hold)
        });
        spawn_drain_rx(inner.clone(), device_input);
        spawn_serial_writer(inner.clone(), rx, prio_rx);
        Self {
            tx,
            prio_tx,
            inner,
            flash_hold,
        }
    }

    /// `true` when ESP32 handshake succeeded and the port is open.
    pub fn is_connected(&self) -> bool {
        self.inner.lock().ok().is_some_and(|g| g.is_some())
    }

    /// Release the USB serial port and pause reconnect so espflash can take over.
    pub fn begin_flash_hold(&self) {
        self.flash_hold.store(true, Ordering::SeqCst);
        if let Ok(mut g) = self.inner.lock() {
            *g = None;
        }
        thread::sleep(Duration::from_millis(200));
    }

    /// Allow the reconnect loop to claim the port again after flashing.
    pub fn end_flash_hold(&self) {
        self.flash_hold.store(false, Ordering::SeqCst);
    }

    fn enqueue(&self, payload: Vec<u8>) -> bool {
        self.tx.try_send(payload).is_ok()
    }

    /// Low-volume lines that must not be dropped; uses the priority queue (idle themes).
    pub fn send_line_reliable(&self, line: &str) -> bool {
        let mut v = Vec::with_capacity(line.len() + 2);
        v.extend_from_slice(line.as_bytes());
        v.extend_from_slice(b"\r\n");
        self.prio_tx.send(v).is_ok()
    }

    /// Returns `false` when the queue is full (high burst; tune `ULTI_LIGHT_GAME_POLL_MS`).
    pub fn send_line(&self, line: &str) -> bool {
        let mut v = Vec::with_capacity(line.len() + 2);
        v.extend_from_slice(line.as_bytes());
        v.extend_from_slice(b"\r\n");
        self.enqueue(v)
    }

    /// Multiple lines as one USB `write_all` (single queue entry).
    pub fn send_lines_concatenated(&self, lines: &[&str]) -> bool {
        if lines.is_empty() {
            return true;
        }
        self.send_lines_payload(lines, false)
    }

    /// Like [`Self::send_lines_concatenated`] but never dropped (priority queue).
    pub fn send_lines_reliable(&self, lines: &[&str]) -> bool {
        if lines.is_empty() {
            return true;
        }
        self.send_lines_payload(lines, true)
    }

    fn send_lines_payload(&self, lines: &[&str], reliable: bool) -> bool {
        let cap: usize = lines.iter().map(|s| s.len() + 2).sum();
        let mut v = Vec::with_capacity(cap);
        for line in lines {
            v.extend_from_slice(line.as_bytes());
            v.extend_from_slice(b"\r\n");
        }
        if reliable {
            self.prio_tx.send(v).is_ok()
        } else {
            self.enqueue(v)
        }
    }
}

fn is_transient_serial_error(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

/// Only drop the open port when the OS reports the device is really gone.
fn should_drop_serial_port(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::BrokenPipe
            | io::ErrorKind::NotConnected
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::PermissionDenied
    )
}

fn write_payload(inner: &Arc<Mutex<Option<Box<dyn serialport::SerialPort>>>>, payload: Vec<u8>) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if Instant::now() >= deadline {
            eprintln!("[serial] dropped TX (port not ready within 30s)");
            break;
        }
        let mut guard = match inner.lock() {
            Ok(g) => g,
            Err(_) => break,
        };
        let Some(port) = guard.as_mut() else {
            drop(guard);
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        match port.write_all(&payload) {
            Ok(()) => {
                // Flush can fail while the ESP is busy (e.g. applying idle theme).
                // Do not close/reopen the port for that — it causes Windows USB reconnect noise.
                for _ in 0..10 {
                    if port.flush().is_ok() {
                        return;
                    }
                    thread::sleep(Duration::from_millis(15));
                }
                return;
            }
            Err(ref e) if is_transient_serial_error(e) => {
                thread::sleep(Duration::from_millis(20));
                continue;
            }
            Err(ref e) => {
                if should_drop_serial_port(e) {
                    *guard = None;
                }
                return;
            }
        }
    }
}

fn spawn_serial_writer(
    inner: Arc<Mutex<Option<Box<dyn serialport::SerialPort>>>>,
    rx: mpsc::Receiver<Vec<u8>>,
    prio_rx: mpsc::Receiver<Vec<u8>>,
) {
    thread::spawn(move || {
        loop {
            while let Ok(payload) = prio_rx.try_recv() {
                write_payload(&inner, payload);
            }
            match rx.recv_timeout(Duration::from_millis(2)) {
                Ok(payload) => write_payload(&inner, payload),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    while let Ok(payload) = prio_rx.try_recv() {
                        write_payload(&inner, payload);
                    }
                    break;
                }
            }
        }
    });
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
    find_espressif_port()
}

/// Best Espressif USB-serial port for handshake or firmware flash (VID 0x303A preferred).
pub fn find_espressif_port() -> Option<String> {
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
        let replace = best.as_ref().map(|(s, _)| score > *s).unwrap_or(true);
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
            if prod.contains("JTAG") || prod.contains("Serial") || prod.contains("CDC") {
                return 50;
            }
            10
        }
        #[cfg(target_os = "macos")]
        _ if port_name.contains("usbmodem") => 30,
        #[cfg(target_os = "linux")]
        _ if port_name.starts_with("/dev/ttyACM") => 25,
        #[cfg(target_os = "windows")]
        _ if port_name.to_ascii_uppercase().starts_with("COM") => 15,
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

static SERIAL_CONNECTED_LOG: Once = Once::new();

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
                if acc.windows(HANDSHAKE_OK.len()).any(|w| w == HANDSHAKE_OK) {
                    SERIAL_CONNECTED_LOG.call_once(|| println!("Serial port connected."));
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

fn port_still_present(port: &dyn serialport::SerialPort) -> bool {
    let Some(name) = port.name() else {
        return false;
    };
    available_ports()
        .ok()
        .is_some_and(|ports| ports.iter().any(|p| p.port_name == name))
}

fn reconnect_loop(
    inner: Arc<Mutex<Option<Box<dyn serialport::SerialPort>>>>,
    tx: SyncSender<Vec<u8>>,
    flash_hold: Arc<AtomicBool>,
) {
    let forced = forced_port_from_env_or_argv();

    loop {
        thread::sleep(Duration::from_millis(450));

        if flash_hold.load(Ordering::SeqCst) {
            if let Ok(mut g) = inner.lock() {
                *g = None;
            }
            continue;
        }

        if let Ok(mut g) = inner.lock() {
            if let Some(ref port) = *g {
                if !port_still_present(port.as_ref()) {
                    *g = None;
                }
            }
        }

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
            if flash_hold.load(Ordering::SeqCst) {
                continue;
            }
            if let Ok(mut g) = inner.lock() {
                if g.is_none() && !flash_hold.load(Ordering::SeqCst) {
                    *g = Some(p);
                    drop(g);
                    let line = crate::idle_theme::wire_line();
                    let mut payload = Vec::with_capacity(line.len() + 2);
                    payload.extend_from_slice(line.as_bytes());
                    payload.extend_from_slice(b"\r\n");
                    let _ = tx.send(payload);
                }
            }
        }
    }
}

/// Continuously drain RX so the buffer cannot fill and block writes.
fn spawn_drain_rx(
    inner: Arc<Mutex<Option<Box<dyn serialport::SerialPort>>>>,
    device_input: SyncSender<DeviceEvent>,
) {
    thread::spawn(move || {
        let mut buf = [0u8; 512];
        let mut decoder = DeviceLineDecoder::new(Source::Usb);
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
                Ok(n) => decoder.push_bytes(&buf[..n], &device_input),
                Err(ref e) if e.kind() == io::ErrorKind::TimedOut => {}
                Err(ref e) if should_drop_serial_port(e) => *guard = None,
                Err(_) => *guard = None,
            }
        }
    });
}
