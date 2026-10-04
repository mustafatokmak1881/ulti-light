//! ESP32-C3 BLE (Nordic UART Service): auto-scan, handshake, line TX/RX.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Once};
use std::thread;
use std::time::Duration;

use btleplug::api::{Central, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures::StreamExt;
use uuid::{uuid, Uuid};

const HANDSHAKE_PROBE: &[u8] = b"ULTI-LIGHT:PROBE\r\n";
const HANDSHAKE_OK: &[u8] = b"ULTI-LIGHT:OK";
const BLE_TX_QUEUE_CAP: usize = 512;
const DEVICE_NAME: &str = "ULTI-LIGHT";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum BlePhase {
    Idle = 0,
    Scanning = 1,
    Connecting = 2,
    Connected = 3,
    NotFound = 4,
    Failed = 5,
    Unavailable = 6,
}

impl BlePhase {
    #[inline]
    fn store(self, slot: &AtomicU8) {
        slot.store(self as u8, Ordering::Relaxed);
    }

    #[inline]
    pub fn load(slot: &AtomicU8) -> Self {
        match slot.load(Ordering::Relaxed) {
            1 => Self::Scanning,
            2 => Self::Connecting,
            3 => Self::Connected,
            4 => Self::NotFound,
            5 => Self::Failed,
            6 => Self::Unavailable,
            _ => Self::Idle,
        }
    }
}

/// Nordic UART Service (NUS) — same UUIDs as ESP firmware.
pub const NUS_SERVICE_UUID: Uuid = uuid!("6e400001-b5a3-f393-e0a9-e50e24dcca9e");
pub const NUS_RX_CHAR_UUID: Uuid = uuid!("6e400002-b5a3-f393-e0a9-e50e24dcca9e");
pub const NUS_TX_CHAR_UUID: Uuid = uuid!("6e400003-b5a3-f393-e0a9-e50e24dcca9e");

#[derive(Clone)]
pub struct BleLink {
    tx: SyncSender<Vec<u8>>,
    prio_tx: SyncSender<Vec<u8>>,
    connected: Arc<AtomicBool>,
    phase: Arc<AtomicU8>,
    /// When true (USB is up), BLE must not scan or stay connected.
    paused: Arc<AtomicBool>,
}

impl BleLink {
    pub fn start() -> Self {
        let connected = Arc::new(AtomicBool::new(false));
        let phase = Arc::new(AtomicU8::new(BlePhase::Idle as u8));
        let paused = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(BLE_TX_QUEUE_CAP);
        let (prio_tx, prio_rx) = mpsc::sync_channel::<Vec<u8>>(32);
        thread::spawn({
            let connected = connected.clone();
            let phase = phase.clone();
            let paused = paused.clone();
            move || ble_runtime(connected, phase, paused, rx, prio_rx)
        });
        Self {
            tx,
            prio_tx,
            connected,
            phase,
            paused,
        }
    }

    /// USB bağlıyken true: tarama/bağlantı yok, mevcut BLE oturumu kapanır.
    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    pub fn phase(&self) -> BlePhase {
        BlePhase::load(&self.phase)
    }

    pub fn send_line_reliable(&self, line: &str) -> bool {
        self.send_payload(line.as_bytes(), true)
    }

    pub fn send_line(&self, line: &str) -> bool {
        self.send_payload(line.as_bytes(), false)
    }

    /// Raw binary payload (no CR/LF appended).
    pub fn send_raw(&self, data: &[u8]) -> bool {
        self.tx.try_send(data.to_vec()).is_ok()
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

    fn send_payload(&self, line: &[u8], reliable: bool) -> bool {
        let mut v = Vec::with_capacity(line.len() + 2);
        v.extend_from_slice(line);
        v.extend_from_slice(b"\r\n");
        if reliable {
            self.prio_tx.send(v).is_ok()
        } else {
            self.tx.try_send(v).is_ok()
        }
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
            self.tx.try_send(v).is_ok()
        }
    }
}

static BLE_CONNECTED_LOG: Once = Once::new();
static BLE_RUNTIME_LOG: Once = Once::new();

enum FindOutcome {
    Found(Adapter, Peripheral),
    Unavailable,
    ScanFailed,
    NotFound { devices_seen: usize },
}

fn ble_runtime(
    connected: Arc<AtomicBool>,
    phase: Arc<AtomicU8>,
    paused: Arc<AtomicBool>,
    rx: mpsc::Receiver<Vec<u8>>,
    prio_rx: mpsc::Receiver<Vec<u8>>,
) {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("[ble] tokio runtime: {e}");
            return;
        }
    };

    rt.block_on(async move {
        BLE_RUNTIME_LOG.call_once(|| {
            eprintln!("[ble] Bluetooth background task started — looking for ULTI-LIGHT.");
        });
        loop {
            connected.store(false, Ordering::Relaxed);
            BlePhase::Idle.store(&phase);
            tokio::time::sleep(Duration::from_millis(400)).await;

            // USB tercih: bağlıyken BLE tarama / radyo açma yok.
            if paused.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(600)).await;
                continue;
            }

            BlePhase::Scanning.store(&phase);
            match find_device().await {
                FindOutcome::Found(adapter, peripheral) => {
                    BlePhase::Connecting.store(&phase);
                    if connect_and_handshake(&adapter, &peripheral).await {
                        BLE_CONNECTED_LOG.call_once(|| println!("BLE device connected."));
                        connected.store(true, Ordering::Relaxed);
                        BlePhase::Connected.store(&phase);
                        let idle = crate::idle_theme::wire_line();
                        let mut payload = Vec::with_capacity(idle.len() + 2);
                        payload.extend_from_slice(idle.as_bytes());
                        payload.extend_from_slice(b"\r\n");
                        let _ = write_nus(&peripheral, &payload).await;
                        if session_loop(&peripheral, &rx, &prio_rx, &paused).await.is_err() {
                            let _ = peripheral.disconnect().await;
                        }
                    } else {
                        eprintln!("[ble] Connection or handshake failed.");
                        BlePhase::Failed.store(&phase);
                        let _ = peripheral.disconnect().await;
                    }
                }
                FindOutcome::Unavailable => {
                    BlePhase::Unavailable.store(&phase);
                    tokio::time::sleep(Duration::from_millis(5_000)).await;
                    continue;
                }
                FindOutcome::ScanFailed => {
                    BlePhase::Failed.store(&phase);
                    tokio::time::sleep(Duration::from_millis(3_000)).await;
                    continue;
                }
                FindOutcome::NotFound { devices_seen } => {
                    eprintln!(
                        "[ble] Scan complete — {devices_seen} BLE devices seen, no ULTI-LIGHT."
                    );
                    BlePhase::NotFound.store(&phase);
                    tokio::time::sleep(Duration::from_millis(2_000)).await;
                    continue;
                }
            }

            connected.store(false, Ordering::Relaxed);
            BlePhase::Idle.store(&phase);
            tokio::time::sleep(Duration::from_millis(800)).await;
        }
    });
}

async fn find_device() -> FindOutcome {
    #[cfg(windows)]
    crate::win_bluetooth::ensure_bluetooth_ready();

    let manager = match Manager::new().await {
        Ok(m) => m,
        Err(e) => {
            eprintln!("[ble] Bluetooth manager failed: {e}");
            #[cfg(windows)]
            crate::win_bluetooth::ensure_bluetooth_ready();
            return FindOutcome::Unavailable;
        }
    };
    let mut adapters = match manager.adapters().await {
        Ok(a) => a,
        Err(e) => {
            eprintln!("[ble] Bluetooth adapter list failed: {e}");
            return FindOutcome::Unavailable;
        }
    };
    if adapters.is_empty() {
        eprintln!("[ble] No Bluetooth adapter yet — requesting radio ON and retrying…");
        #[cfg(windows)]
        {
            crate::win_bluetooth::ensure_bluetooth_ready();
            tokio::time::sleep(Duration::from_secs(2)).await;
            adapters = match manager.adapters().await {
                Ok(a) => a,
                Err(_) => Vec::new(),
            };
        }
    }
    let adapter = match adapters.into_iter().next() {
        Some(a) => a,
        None => {
            eprintln!("[ble] Bluetooth adapter not found — enable Bluetooth in Windows Settings.");
            #[cfg(windows)]
            crate::win_bluetooth::ensure_bluetooth_ready();
            return FindOutcome::Unavailable;
        }
    };

    let adapter_info = adapter.adapter_info().await.unwrap_or_else(|_| "?".into());
    eprintln!("[ble] Scan starting (adapter: {adapter_info})");

    // Scan all devices; Windows often omits service UUIDs in advertisements.
    if let Err(e) = adapter.start_scan(ScanFilter::default()).await {
        eprintln!("[ble] Could not start scan: {e}");
        return FindOutcome::ScanFailed;
    }

    let deadline = tokio::time::Instant::now() + Duration::from_secs(12);
    let mut found: Option<Peripheral> = None;
    let mut max_devices = 0usize;
    let mut sample_names: Vec<String> = Vec::new();
    let mut ticks = 0u32;

    while tokio::time::Instant::now() < deadline {
        let peripherals = match adapter.peripherals().await {
            Ok(p) => p,
            Err(e) => {
                eprintln!("[ble] Could not read device list: {e}");
                let _ = adapter.stop_scan().await;
                return FindOutcome::ScanFailed;
            }
        };
        max_devices = max_devices.max(peripherals.len());
        for p in peripherals {
            let props = match p.properties().await.ok().flatten() {
                Some(v) => v,
                None => continue,
            };
            if let Some(name) = props.local_name.as_deref() {
                if sample_names.len() < 8 && !sample_names.iter().any(|n| n == name) {
                    sample_names.push(name.to_string());
                }
            }
            let name_match = props
                .local_name
                .as_deref()
                .is_some_and(|n| n.to_ascii_uppercase().contains(DEVICE_NAME));
            let service_match = props.services.iter().any(|u| *u == NUS_SERVICE_UUID);
            if name_match || service_match {
                eprintln!(
                    "[ble] ULTI-LIGHT candidate found: {:?}",
                    props.local_name.as_deref().unwrap_or("(unnamed)")
                );
                found = Some(p);
                break;
            }
        }
        if found.is_some() {
            break;
        }
        ticks += 1;
        if ticks % 5 == 0 {
            eprintln!(
                "[ble] Scan in progress… {max_devices} devices so far, sample names: {}",
                if sample_names.is_empty() {
                    "(none yet)".into()
                } else {
                    sample_names.join(", ")
                }
            );
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }

    let _ = adapter.stop_scan().await;
    if let Some(p) = found {
        return FindOutcome::Found(adapter, p);
    }
    if !sample_names.is_empty() {
        eprintln!("[ble] Device names seen: {}", sample_names.join(", "));
    }
    FindOutcome::NotFound {
        devices_seen: max_devices,
    }
}

async fn connect_and_handshake(adapter: &Adapter, peripheral: &Peripheral) -> bool {
    if peripheral.connect().await.is_err() {
        return false;
    }
    if peripheral.discover_services().await.is_err() {
        return false;
    }

    let Some((rx_char, tx_char)) = nus_characteristics(peripheral) else {
        eprintln!("[ble] NUS characteristics not found");
        return false;
    };

    let mut notify = match peripheral.notifications().await {
        Ok(s) => s,
        Err(_) => return false,
    };
    if peripheral.subscribe(&tx_char).await.is_err() {
        return false;
    }

    if write_nus_char(peripheral, &rx_char, HANDSHAKE_PROBE).await.is_err() {
        return false;
    }

    let deadline = tokio::time::Instant::now() + Duration::from_millis(2_500);
    let mut acc = Vec::<u8>::with_capacity(256);
    while tokio::time::Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(remaining, notify.next()).await {
            Ok(Some(n)) if n.uuid == tx_char.uuid => {
                acc.extend_from_slice(&n.value);
                if acc.windows(HANDSHAKE_OK.len()).any(|w| w == HANDSHAKE_OK) {
                    let _ = adapter;
                    return true;
                }
                if acc.len() > 1024 {
                    acc.drain(..acc.len().saturating_sub(512));
                }
            }
            Ok(Some(_)) => {}
            Ok(None) => return false,
            Err(_) => break,
        }
    }
    false
}

async fn session_loop(
    peripheral: &Peripheral,
    rx: &mpsc::Receiver<Vec<u8>>,
    prio_rx: &mpsc::Receiver<Vec<u8>>,
    paused: &AtomicBool,
) -> Result<(), ()> {
    let Some((rx_char, tx_char)) = nus_characteristics(peripheral) else {
        return Err(());
    };

    let mut notify = peripheral.notifications().await.map_err(|_| ())?;
    // Cap normal-queue burst so priority (brightness/theme) is not starved.
    const NORMAL_BURST: usize = 2;
    loop {
        // USB geldiyse BLE oturumunu bırak.
        if paused.load(Ordering::Relaxed) {
            eprintln!("[ble] USB connected — disconnecting BLE session.");
            return Err(());
        }
        let mut wrote = false;
        while let Ok(payload) = prio_rx.try_recv() {
            if write_nus_char(peripheral, &rx_char, &payload).await.is_err() {
                return Err(());
            }
            wrote = true;
        }

        // Coalesce music spectrum frames — only the newest matters (kills multi-second lag).
        let mut batch: Vec<Vec<u8>> = Vec::with_capacity(NORMAL_BURST + 4);
        let mut latest_music: Option<Vec<u8>> = None;
        loop {
            match rx.try_recv() {
                Ok(payload) => {
                    if payload.len() >= 2 && payload[0] == 0x02 && payload[1] == 0x4D {
                        latest_music = Some(payload);
                    } else {
                        if let Some(m) = latest_music.take() {
                            batch.push(m);
                        }
                        batch.push(payload);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return Err(()),
            }
        }
        if let Some(m) = latest_music {
            batch.push(m);
        }

        for (i, payload) in batch.into_iter().enumerate() {
            if i >= NORMAL_BURST {
                break;
            }
            if write_nus_char(peripheral, &rx_char, &payload).await.is_err() {
                return Err(());
            }
            wrote = true;
        }

        let wait = if wrote {
            Duration::from_millis(1)
        } else {
            Duration::from_millis(12)
        };
        match tokio::time::timeout(wait, notify.next()).await {
            Ok(Some(n)) if n.uuid == tx_char.uuid => {
                // Drain device TX notifications so the stack does not stall.
                let _ = n.value;
            }
            Ok(Some(_)) => {}
            Ok(None) => return Err(()),
            Err(_) => {}
        }
    }
}

async fn write_nus(peripheral: &Peripheral, payload: &[u8]) -> Result<(), ()> {
    let Some((rx_char, _)) = nus_characteristics(peripheral) else {
        return Err(());
    };
    write_nus_char(peripheral, &rx_char, payload).await
}

async fn write_nus_char(
    peripheral: &Peripheral,
    rx_char: &Characteristic,
    payload: &[u8],
) -> Result<(), ()> {
    const CHUNK: usize = 180;
    for chunk in payload.chunks(CHUNK) {
        peripheral
            .write(rx_char, chunk, WriteType::WithoutResponse)
            .await
            .map_err(|_| ())?;
    }
    Ok(())
}

fn nus_characteristics(peripheral: &Peripheral) -> Option<(Characteristic, Characteristic)> {
    let chars: Vec<Characteristic> = peripheral
        .services()
        .iter()
        .filter(|s| s.uuid == NUS_SERVICE_UUID)
        .flat_map(|s| s.characteristics.iter().cloned())
        .collect();
    let rx = chars.iter().find(|c| c.uuid == NUS_RX_CHAR_UUID)?.clone();
    let tx = chars.iter().find(|c| c.uuid == NUS_TX_CHAR_UUID)?.clone();
    Some((rx, tx))
}
