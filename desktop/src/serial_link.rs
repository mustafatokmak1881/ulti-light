//! ESP32-C3 (USB-serial) communication: multi-device port selection, handshake, line TX.
//!
//! Connects to **all** Ulti Light USB devices (Espressif VID / handshake OK).
//! Fixed single port override: `ULTI_LIGHT_PORT` or `cargo run -- COM3`
//!
//! All TX goes through a single queue + writer thread that fans out to every open port.

use std::io::{self, Read, Write};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, Once};
use parking_lot::Mutex as PlMutex;
use std::thread;
use std::time::{Duration, Instant};

use serialport::{available_ports, SerialPortType};

const VID_ESPRESSIF: u16 = 0x303A;
const HANDSHAKE_PROBE: &[u8] = b"ULTI-LIGHT:PROBE\r\n";
const HANDSHAKE_OK: &[u8] = b"ULTI-LIGHT:OK";
const SERIAL_TX_QUEUE_CAP: usize = 64;

struct OpenPort {
    name: String,
    port: Box<dyn serialport::SerialPort>,
    /// Consecutive `available_ports` misses. Windows USB hubs briefly hide sibling
    /// COM ports when one device is unplugged — require several misses before drop.
    missing_scans: u8,
    /// Rate-limit soft read/write warnings (Windows Uncategorized spam freezes the console).
    last_soft_log: Instant,
}

#[derive(Clone)]
pub struct AutoSerialPort {
    tx: SyncSender<Vec<u8>>,
    prio_tx: SyncSender<Vec<u8>>,
    /// Music binary frames — latest only, never queued history.
    latest_music: Arc<PlMutex<Option<Vec<u8>>>>,
    inner: Arc<Mutex<Vec<OpenPort>>>,
}

impl AutoSerialPort {
    pub fn start() -> Self {
        let inner = Arc::new(Mutex::new(Vec::new()));
        let latest_music = Arc::new(PlMutex::new(None));
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(SERIAL_TX_QUEUE_CAP);
        let (prio_tx, prio_rx) = mpsc::sync_channel::<Vec<u8>>(32);
        thread::spawn({
            let inner = inner.clone();
            let prio = prio_tx.clone();
            move || reconnect_loop(inner, prio)
        });
        spawn_drain_rx(inner.clone());
        spawn_serial_writer(inner.clone(), rx, prio_rx, latest_music.clone());
        Self {
            tx,
            prio_tx,
            latest_music,
            inner,
        }
    }

    /// `true` when at least one ESP32 handshake succeeded.
    pub fn is_connected(&self) -> bool {
        self.inner.lock().ok().is_some_and(|g| !g.is_empty())
    }

    /// How many USB Ulti Light devices are currently open.
    pub fn connected_count(&self) -> usize {
        self.inner.lock().ok().map(|g| g.len()).unwrap_or(0)
    }

    fn enqueue(&self, payload: Vec<u8>) -> bool {
        self.tx.try_send(payload).is_ok()
    }

    pub fn send_line_reliable(&self, line: &str) -> bool {
        let mut v = Vec::with_capacity(line.len() + 2);
        v.extend_from_slice(line.as_bytes());
        v.extend_from_slice(b"\r\n");
        self.prio_tx.send(v).is_ok()
    }

    pub fn send_line(&self, line: &str) -> bool {
        let mut v = Vec::with_capacity(line.len() + 2);
        v.extend_from_slice(line.as_bytes());
        v.extend_from_slice(b"\r\n");
        self.enqueue(v)
    }

    pub fn send_raw(&self, data: &[u8]) -> bool {
        if data.len() >= 2 && data[0] == 0x02 && data[1] == 0x4D {
            *self.latest_music.lock() = Some(data.to_vec());
            return true;
        }
        self.enqueue(data.to_vec())
    }

    pub fn send_lines_concatenated(&self, lines: &[&str]) -> bool {
        if lines.is_empty() {
            return true;
        }
        self.send_lines_payload(lines, false)
    }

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

/// Fan-out one payload to every open Ulti Light USB port.
fn write_payload(inner: &Arc<Mutex<Vec<OpenPort>>>, payload: Vec<u8>) {
    let mut guard = match inner.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    if guard.is_empty() {
        return;
    }
    let mut dead: Vec<usize> = Vec::new();
    for (idx, entry) in guard.iter_mut().enumerate() {
        let mut ok = false;
        for _ in 0..8 {
            match entry.port.write_all(&payload) {
                Ok(()) => {
                    for _ in 0..6 {
                        if entry.port.flush().is_ok() {
                            break;
                        }
                        thread::sleep(Duration::from_millis(8));
                    }
                    ok = true;
                    break;
                }
                Err(ref e) if is_transient_serial_error(e) => {
                    thread::sleep(Duration::from_millis(12));
                    continue;
                }
                Err(ref e) if should_drop_serial_port(e) => {
                    dead.push(idx);
                    break;
                }
                Err(ref e) => {
                    // Non-fatal / transient-ish: skip this frame for this port only.
                    if entry.last_soft_log.elapsed() >= Duration::from_secs(10) {
                        entry.last_soft_log = Instant::now();
                        eprintln!(
                            "[serial] write {} -> {:?} (skip frame; muted 10s)",
                            entry.name,
                            e.kind()
                        );
                    }
                    break;
                }
            }
        }
        if !ok && !dead.contains(&idx) {
            // timed out writes — keep port, skip this frame
        }
    }
    for idx in dead.into_iter().rev() {
        if idx < guard.len() {
            eprintln!("[serial] dropped {}", guard[idx].name);
            guard.remove(idx);
        }
    }
}

fn spawn_serial_writer(
    inner: Arc<Mutex<Vec<OpenPort>>>,
    rx: mpsc::Receiver<Vec<u8>>,
    prio_rx: mpsc::Receiver<Vec<u8>>,
    latest_music: Arc<PlMutex<Option<Vec<u8>>>>,
) {
    thread::spawn(move || {
        loop {
            // 1) Priority commands first (brightness / theme / FX) — never starved by music.
            while let Ok(payload) = prio_rx.try_recv() {
                write_payload(&inner, payload);
            }
            // 2) Newest music frame only (latest-wins).
            if let Some(m) = latest_music.lock().take() {
                write_payload(&inner, m);
            }
            match rx.recv_timeout(Duration::from_millis(1)) {
                Ok(payload) => {
                    // Drop stale music that still reached the normal queue.
                    if payload.len() >= 2 && payload[0] == 0x02 && payload[1] == 0x4D {
                        continue;
                    }
                    write_payload(&inner, payload);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if let Some(m) = latest_music.lock().take() {
                        write_payload(&inner, m);
                    }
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

/// All candidate Ulti Light USB serial paths (Espressif first).
fn list_candidate_ports() -> Vec<String> {
    if let Some(forced) = forced_port_from_env_or_argv() {
        return vec![forced];
    }
    let Ok(ports) = available_ports() else {
        return Vec::new();
    };
    let mut scored: Vec<(u8, String)> = Vec::new();
    for p in ports {
        #[cfg(target_os = "macos")]
        if p.port_name.starts_with("/dev/tty.") {
            continue;
        }
        let score = port_score(&p.port_name, &p.port_type);
        if score == 0 {
            continue;
        }
        scored.push((score, p.port_name));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, n)| n).collect()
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
    // Do NOT assert DTR on open: on ESP32-C3 USB-Serial/JTAG, DTR edges reset the chip.
    // Re-opening sibling ports after a hub re-enumeration would cascade-reset the whole fleet.
    let _ = p.write_data_terminal_ready(false);
    let _ = p.write_request_to_send(false);
    Ok(p)
}

static SERIAL_CONNECTED_LOG: Once = Once::new();

fn handshake_verify(port: &mut dyn serialport::SerialPort) -> bool {
    if port.write_all(HANDSHAKE_PROBE).is_err() || port.flush().is_err() {
        return false;
    }
    let deadline = Instant::now() + Duration::from_millis(2_500);
    let mut acc = Vec::<u8>::with_capacity(256);
    let mut buf = [0u8; 128];
    while Instant::now() < deadline {
        match port.read(&mut buf) {
            Ok(0) => {}
            Ok(n) => {
                acc.extend_from_slice(&buf[..n]);
                if acc.windows(HANDSHAKE_OK.len()).any(|w| w == HANDSHAKE_OK) {
                    SERIAL_CONNECTED_LOG.call_once(|| println!("Serial Ulti Light connected."));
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

fn port_still_present(name: &str) -> bool {
    available_ports()
        .ok()
        .is_some_and(|ports| ports.iter().any(|p| p.port_name == name))
}

fn reconnect_loop(inner: Arc<Mutex<Vec<OpenPort>>>, prio_tx: SyncSender<Vec<u8>>) {
    /// How many consecutive `available_ports` misses before treating a port as unplugged.
    /// ~450ms * 4 ≈ 1.8s — longer than a typical Windows hub re-enumeration blip.
    const MISS_LIMIT: u8 = 4;

    loop {
        thread::sleep(Duration::from_millis(450));

        // Drop vanished ports (debounced — one scan miss is not enough).
        if let Ok(mut g) = inner.lock() {
            let mut kept: Vec<OpenPort> = Vec::with_capacity(g.len());
            for mut e in g.drain(..) {
                if port_still_present(&e.name) {
                    e.missing_scans = 0;
                    kept.push(e);
                } else {
                    e.missing_scans = e.missing_scans.saturating_add(1);
                    if e.missing_scans >= MISS_LIMIT {
                        eprintln!(
                            "[serial] unplugged {} (after {} missed scans)",
                            e.name, e.missing_scans
                        );
                        // drop e
                    } else {
                        // Only log first miss to avoid console spam during hub blips.
                        if e.missing_scans == 1 {
                            eprintln!(
                                "[serial] {} briefly missing from port list — keeping handle",
                                e.name
                            );
                        }
                        kept.push(e);
                    }
                }
            }
            *g = kept;
        }

        let open_names: Vec<String> = inner
            .lock()
            .ok()
            .map(|g| g.iter().map(|e| e.name.clone()).collect())
            .unwrap_or_default();

        for path in list_candidate_ports() {
            if open_names.iter().any(|n| n == &path) {
                continue;
            }
            let Ok(mut p) = open_and_configure(&path) else {
                continue;
            };
            if !handshake_verify(&mut *p) {
                continue;
            }
            if let Ok(mut g) = inner.lock() {
                // Re-check race
                if g.iter().any(|e| e.name == path) {
                    continue;
                }
                eprintln!("[serial] linked Ulti Light on {path} (total {})", g.len() + 1);
                g.push(OpenPort {
                    name: path,
                    port: p,
                    missing_scans: 0,
                    last_soft_log: Instant::now()
                        .checked_sub(Duration::from_secs(60))
                        .unwrap_or_else(Instant::now),
                });
                drop(g);
                let line = crate::idle_theme::wire_line();
                let mut payload = Vec::with_capacity(line.len() + 2);
                payload.extend_from_slice(line.as_bytes());
                payload.extend_from_slice(b"\r\n");
                let _ = prio_tx.send(payload);
            }
        }
    }
}

fn spawn_drain_rx(inner: Arc<Mutex<Vec<OpenPort>>>) {
    thread::spawn(move || {
        let mut buf = [0u8; 512];
        loop {
            // 20ms is enough for RX drain; tighter polls + Uncategorized spam locked the UI.
            thread::sleep(Duration::from_millis(20));
            let mut guard = match inner.lock() {
                Ok(g) => g,
                Err(_) => continue,
            };
            let mut dead: Vec<usize> = Vec::new();
            for (idx, entry) in guard.iter_mut().enumerate() {
                match entry.port.read(&mut buf) {
                    Ok(_) => {
                        entry.missing_scans = 0;
                    }
                    Err(ref e) if e.kind() == io::ErrorKind::TimedOut => {}
                    Err(ref e) if is_transient_serial_error(e) => {}
                    Err(ref e) if should_drop_serial_port(e) => dead.push(idx),
                    // Windows often returns Uncategorized on idle COM reads — keep port,
                    // log at most once per 10s so the console does not freeze the app.
                    Err(ref e) => {
                        if entry.last_soft_log.elapsed() >= Duration::from_secs(10) {
                            entry.last_soft_log = Instant::now();
                            eprintln!(
                                "[serial] read {} -> {:?} (keeping port; muted 10s)",
                                entry.name,
                                e.kind()
                            );
                        }
                    }
                }
            }
            for idx in dead.into_iter().rev() {
                if idx < guard.len() {
                    eprintln!("[serial] dropped {} (hard read error)", guard[idx].name);
                    guard.remove(idx);
                }
            }
        }
    });
}
