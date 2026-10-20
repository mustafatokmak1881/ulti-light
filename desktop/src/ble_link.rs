//! ESP32-C3 BLE (Nordic UART Service): multi-device auto-scan, handshake, line TX/RX.
//!
//! Connects to **all** advertising `ULTI-LIGHT` peripherals and fans every TX out to them.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Once};
use std::thread;
use std::time::Duration;

use btleplug::api::{Central, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures::future::join_all;
use futures::StreamExt;
use parking_lot::Mutex;
use uuid::{uuid, Uuid};

const HANDSHAKE_PROBE: &[u8] = b"ULTI-LIGHT:PROBE\r\n";
const HANDSHAKE_OK: &[u8] = b"ULTI-LIGHT:OK";
const BLE_TX_QUEUE_CAP: usize = 64;
const DEVICE_NAME: &str = "ULTI-LIGHT";
const WRITE_FAIL_LIMIT: u8 = 6;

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

pub const NUS_SERVICE_UUID: Uuid = uuid!("6e400001-b5a3-f393-e0a9-e50e24dcca9e");
pub const NUS_RX_CHAR_UUID: Uuid = uuid!("6e400002-b5a3-f393-e0a9-e50e24dcca9e");
pub const NUS_TX_CHAR_UUID: Uuid = uuid!("6e400003-b5a3-f393-e0a9-e50e24dcca9e");

struct BlePeer {
    peripheral: Peripheral,
    rx_char: Characteristic,
    id: String,
    fail_streak: u8,
}

/// Holds the latest music frame plus its sequence number.
/// Only frames with a strictly newer sequence (wrapping-aware) replace the slot.
/// This kills the "lag tail" from backlog when BLE throughput briefly dips.
struct MusicSlot {
    seq: u16,
    frame: Vec<u8>,
}

#[derive(Clone)]
pub struct BleLink {
    tx: SyncSender<Vec<u8>>,
    prio_tx: SyncSender<Vec<u8>>,
    latest_music: Arc<Mutex<Option<MusicSlot>>>,
    connected: Arc<AtomicBool>,
    phase: Arc<AtomicU8>,
    count: Arc<AtomicUsize>,
    scan_req: Arc<AtomicBool>,
    /// Drop current peers and scan again (WAPPLY / explicit rescan).
    reconnect_req: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
}

impl BleLink {
    pub fn start() -> Self {
        let connected = Arc::new(AtomicBool::new(false));
        let phase = Arc::new(AtomicU8::new(BlePhase::Idle as u8));
        let count = Arc::new(AtomicUsize::new(0));
        let paused = Arc::new(AtomicBool::new(false));
        let scan_req = Arc::new(AtomicBool::new(true));
        let reconnect_req = Arc::new(AtomicBool::new(false));
        let latest_music = Arc::new(Mutex::new(None));
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(BLE_TX_QUEUE_CAP);
        let (prio_tx, prio_rx) = mpsc::sync_channel::<Vec<u8>>(32);
        thread::spawn({
            let connected = connected.clone();
            let phase = phase.clone();
            let count = count.clone();
            let paused = paused.clone();
            let scan_req = scan_req.clone();
            let reconnect_req = reconnect_req.clone();
            let latest_music = latest_music.clone();
            move || {
                ble_runtime(
                    connected,
                    phase,
                    count,
                    paused,
                    scan_req,
                    reconnect_req,
                    rx,
                    prio_rx,
                    latest_music,
                )
            }
        });
        Self {
            tx,
            prio_tx,
            latest_music,
            connected,
            phase,
            count,
            scan_req,
            reconnect_req,
            paused,
        }
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn request_connect(&self) {
        // Always allow — needed after WAPPLY when the ESP drops BLE mid-session.
        eprintln!("[ble] connect requested — drop peers if any, then scan");
        self.reconnect_req.store(true, Ordering::Relaxed);
        self.scan_req.store(true, Ordering::Relaxed);
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    pub fn connected_count(&self) -> usize {
        self.count.load(Ordering::Relaxed)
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

    /// Dispatch a raw payload. Music frames (0x02 0x4D [seq_hi] [seq_lo] + 6 bytes)
    /// are routed into the single-slot, sequence-checked buffer. Everything else goes
    /// into the normal FIFO.
    pub fn send_raw(&self, data: &[u8]) -> bool {
        if data.len() >= 4 && data[0] == 0x02 && data[1] == 0x4D {
            let seq = ((data[2] as u16) << 8) | (data[3] as u16);
            let mut slot = self.latest_music.lock();
            let should_replace = match slot.as_ref() {
                Some(old) => {
                    let diff = seq.wrapping_sub(old.seq);
                    // Wrapping greater-than: accept only if diff is in [1, 32767]
                    diff > 0 && diff < 0x8000
                }
                None => true,
            };
            if should_replace {
                *slot = Some(MusicSlot {
                    seq,
                    frame: data.to_vec(),
                });
            }
            return true;
        }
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

static BLE_RUNTIME_LOG: Once = Once::new();

enum ScanOutcome {
    Found(Adapter, Vec<Peripheral>),
    Unavailable,
    ScanFailed,
    NotFound { devices_seen: usize },
}

fn ble_runtime(
    connected: Arc<AtomicBool>,
    phase: Arc<AtomicU8>,
    count: Arc<AtomicUsize>,
    paused: Arc<AtomicBool>,
    scan_req: Arc<AtomicBool>,
    reconnect_req: Arc<AtomicBool>,
    rx: mpsc::Receiver<Vec<u8>>,
    prio_rx: mpsc::Receiver<Vec<u8>>,
    latest_music: Arc<Mutex<Option<MusicSlot>>>,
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
            eprintln!("[ble] Bluetooth task started — initial Connect scan, then manual only.");
        });
        BlePhase::Idle.store(&phase);

        let mut peers: Vec<BlePeer> = Vec::new();

        loop {
            if paused.load(Ordering::Relaxed) {
                for p in peers.drain(..) {
                    let _ = p.peripheral.disconnect().await;
                }
                connected.store(false, Ordering::Relaxed);
                count.store(0, Ordering::Relaxed);
                BlePhase::Idle.store(&phase);
                tokio::time::sleep(Duration::from_millis(600)).await;
                continue;
            }

            if !peers.is_empty() {
                if reconnect_req.swap(false, Ordering::Relaxed) {
                    eprintln!(
                        "[ble] reconnect requested — disconnecting {} peer(s)",
                        peers.len()
                    );
                    for p in peers.drain(..) {
                        let _ = p.peripheral.disconnect().await;
                    }
                    connected.store(false, Ordering::Relaxed);
                    count.store(0, Ordering::Relaxed);
                    BlePhase::Idle.store(&phase);
                    scan_req.store(true, Ordering::Relaxed);
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    continue;
                }
                connected.store(true, Ordering::Relaxed);
                count.store(peers.len(), Ordering::Relaxed);
                BlePhase::Connected.store(&phase);
                if multi_session_loop(
                    &mut peers,
                    &rx,
                    &prio_rx,
                    &paused,
                    &reconnect_req,
                    &count,
                    &latest_music,
                )
                    .await
                    .is_err()
                {
                    for p in peers.drain(..) {
                        let _ = p.peripheral.disconnect().await;
                    }
                    connected.store(false, Ordering::Relaxed);
                    count.store(0, Ordering::Relaxed);
                    BlePhase::Idle.store(&phase);
                    eprintln!("[ble] session channel closed — idle until Connect");
                    continue;
                }
                count.store(peers.len(), Ordering::Relaxed);
                if peers.is_empty() {
                    connected.store(false, Ordering::Relaxed);
                    BlePhase::Idle.store(&phase);
                }
                continue;
            }

            BlePhase::Idle.store(&phase);
            connected.store(false, Ordering::Relaxed);
            count.store(0, Ordering::Relaxed);
            if !scan_req.swap(false, Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }

            BlePhase::Scanning.store(&phase);
            eprintln!("[ble] Connect pressed — scanning once for ULTI-LIGHT…");
            match scan_all_ulti(false).await {
                ScanOutcome::Found(_adapter, found) => {
                    BlePhase::Connecting.store(&phase);
                    eprintln!(
                        "[ble] connecting to {} ULTI-LIGHT candidate(s)…",
                        found.len()
                    );
                    for (i, peripheral) in found.into_iter().enumerate() {
                        let id = format!("{:?}", peripheral.id());
                        if peers.iter().any(|p| p.id == id) {
                            continue;
                        }
                        if i > 0 {
                            tokio::time::sleep(Duration::from_millis(450)).await;
                        }
                        let mut linked = false;
                        for attempt in 1..=3u8 {
                            eprintln!("[ble] handshake {id} attempt {attempt}/3");
                            if connect_and_handshake(&peripheral).await {
                                if let Some((rx_char, _)) = nus_characteristics(&peripheral) {
                                    eprintln!("[ble] linked ULTI-LIGHT {id}");
                                    let idle = crate::idle_theme::wire_line();
                                    let mut payload = Vec::with_capacity(idle.len() + 2);
                                    payload.extend_from_slice(idle.as_bytes());
                                    payload.extend_from_slice(b"\r\n");
                                    let _ = write_nus_char(&peripheral, &rx_char, &payload).await;
                                    peers.push(BlePeer {
                                        peripheral: peripheral.clone(),
                                        rx_char,
                                        id: id.clone(),
                                        fail_streak: 0,
                                    });
                                    linked = true;
                                    break;
                                }
                                eprintln!("[ble] {id}: NUS chars missing after handshake");
                            }
                            let _ = peripheral.disconnect().await;
                            tokio::time::sleep(Duration::from_millis(500)).await;
                        }
                        if !linked {
                            eprintln!("[ble] gave up on {id}");
                            let _ = peripheral.disconnect().await;
                        }
                    }
                    if peers.is_empty() {
                        eprintln!("[ble] scan found candidates but none completed handshake");
                        BlePhase::Failed.store(&phase);
                        tokio::time::sleep(Duration::from_millis(800)).await;
                        BlePhase::Idle.store(&phase);
                        continue;
                    }
                    if peers.len() == 1 {
                        eprintln!(
                            "[ble] only 1 unit linked — ensure both ESP have unique-MAC firmware, then press Connect again"
                        );
                    }
                }
                ScanOutcome::Unavailable => {
                    eprintln!("[ble] Bluetooth unavailable");
                    BlePhase::Unavailable.store(&phase);
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    BlePhase::Idle.store(&phase);
                    continue;
                }
                ScanOutcome::ScanFailed => {
                    eprintln!("[ble] scan failed");
                    BlePhase::Failed.store(&phase);
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    BlePhase::Idle.store(&phase);
                    continue;
                }
                ScanOutcome::NotFound { devices_seen } => {
                    eprintln!(
                        "[ble] Scan complete — {devices_seen} BLE devices seen, no ULTI-LIGHT."
                    );
                    BlePhase::NotFound.store(&phase);
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    BlePhase::Idle.store(&phase);
                    continue;
                }
            }

            if peers.is_empty() {
                BlePhase::Idle.store(&phase);
                continue;
            }

            connected.store(true, Ordering::Relaxed);
            count.store(peers.len(), Ordering::Relaxed);
            BlePhase::Connected.store(&phase);
            eprintln!(
                "[ble] fleet connected: {} ULTI-LIGHT unit(s) — holding until links die (no auto-rescan)",
                peers.len()
            );
        }
    });
}

async fn scan_all_ulti(already_linked: bool) -> ScanOutcome {
    #[cfg(windows)]
    crate::win_bluetooth::ensure_bluetooth_ready();

    let manager = match Manager::new().await {
        Ok(m) => m,
        Err(e) => {
            eprintln!("[ble] Bluetooth manager failed: {e}");
            #[cfg(windows)]
            crate::win_bluetooth::ensure_bluetooth_ready();
            return ScanOutcome::Unavailable;
        }
    };
    let mut adapters = match manager.adapters().await {
        Ok(a) => a,
        Err(e) => {
            eprintln!("[ble] Bluetooth adapter list failed: {e}");
            return ScanOutcome::Unavailable;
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
            return ScanOutcome::Unavailable;
        }
    };

    let adapter_info = adapter.adapter_info().await.unwrap_or_else(|_| "?".into());
    eprintln!("[ble] Multi-scan starting (adapter: {adapter_info})");

    if let Err(e) = adapter.start_scan(ScanFilter::default()).await {
        eprintln!("[ble] Could not start scan: {e}");
        return ScanOutcome::ScanFailed;
    }

    let scan_secs = if already_linked { 5 } else { 14 };
    let deadline = tokio::time::Instant::now() + Duration::from_secs(scan_secs);
    let mut found: Vec<Peripheral> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut max_devices = 0usize;
    let mut sample_names: Vec<String> = Vec::new();

    while tokio::time::Instant::now() < deadline {
        let peripherals = match adapter.peripherals().await {
            Ok(p) => p,
            Err(e) => {
                eprintln!("[ble] Could not read device list: {e}");
                let _ = adapter.stop_scan().await;
                return ScanOutcome::ScanFailed;
            }
        };
        max_devices = max_devices.max(peripherals.len());
        for p in peripherals {
            let props = match p.properties().await.ok().flatten() {
                Some(v) => v,
                None => continue,
            };
            if let Some(name) = props.local_name.as_deref() {
                if sample_names.len() < 12 && !sample_names.iter().any(|n| n == name) {
                    sample_names.push(name.to_string());
                }
            }
            let name_match = props
                .local_name
                .as_deref()
                .is_some_and(|n| n.to_ascii_uppercase().contains(DEVICE_NAME));
            let service_match = props.services.iter().any(|u| *u == NUS_SERVICE_UUID);
            if !(name_match || service_match) {
                continue;
            }
            let id = format!("{:?}", p.id());
            if seen_ids.insert(id) {
                eprintln!(
                    "[ble] ULTI-LIGHT candidate: {:?}",
                    props.local_name.as_deref().unwrap_or("(unnamed)")
                );
                found.push(p);
            }
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }

    let _ = adapter.stop_scan().await;
    if found.is_empty() {
        if !sample_names.is_empty() {
            eprintln!("[ble] Device names seen: {}", sample_names.join(", "));
        }
        return ScanOutcome::NotFound {
            devices_seen: max_devices,
        };
    }
    eprintln!("[ble] scan found {} ULTI-LIGHT unit(s)", found.len());
    ScanOutcome::Found(adapter, found)
}

async fn connect_and_handshake(peripheral: &Peripheral) -> bool {
    if peripheral.connect().await.is_err() {
        eprintln!("[ble] connect() failed for {:?}", peripheral.id());
        return false;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    if peripheral.discover_services().await.is_err() {
        eprintln!("[ble] discover_services failed for {:?}", peripheral.id());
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
        eprintln!("[ble] subscribe TX failed for {:?}", peripheral.id());
        return false;
    }

    tokio::time::sleep(Duration::from_millis(80)).await;
    if write_nus_char(peripheral, &rx_char, HANDSHAKE_PROBE).await.is_err() {
        eprintln!("[ble] PROBE write failed for {:?}", peripheral.id());
        return false;
    }

    let deadline = tokio::time::Instant::now() + Duration::from_millis(4_000);
    let mut acc = Vec::<u8>::with_capacity(256);
    while tokio::time::Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(remaining, notify.next()).await {
            Ok(Some(n)) if n.uuid == tx_char.uuid => {
                acc.extend_from_slice(&n.value);
                if acc.windows(HANDSHAKE_OK.len()).any(|w| w == HANDSHAKE_OK) {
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

/// Fan-out TX to every connected ULTI-LIGHT peer until the fleet dies or pause.
async fn multi_session_loop(
    peers: &mut Vec<BlePeer>,
    rx: &mpsc::Receiver<Vec<u8>>,
    prio_rx: &mpsc::Receiver<Vec<u8>>,
    paused: &AtomicBool,
    reconnect_req: &AtomicBool,
    count: &AtomicUsize,
    latest_music: &Mutex<Option<MusicSlot>>,
) -> Result<(), ()> {
    const NORMAL_BURST: usize = 2;

    loop {
        if paused.load(Ordering::Relaxed) {
            return Ok(());
        }
        if reconnect_req.load(Ordering::Relaxed) {
            return Ok(());
        }
        if peers.is_empty() {
            return Ok(());
        }

        // Priority (brightness / theme / game FX) always flushes first.
        let mut prio_batch: Vec<Vec<u8>> = Vec::new();
        while let Ok(payload) = prio_rx.try_recv() {
            prio_batch.push(payload);
        }
        // Realtime music: single newest frame only (sequence already checked at insert).
        let music = latest_music.lock().take().map(|s| s.frame);
        let mut normal: Vec<Vec<u8>> = Vec::with_capacity(NORMAL_BURST);
        loop {
            match rx.try_recv() {
                Ok(payload) => {
                    if payload.len() >= 2 && payload[0] == 0x02 && payload[1] == 0x4D {
                        continue;
                    }
                    if normal.len() < NORMAL_BURST {
                        normal.push(payload);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return Err(()),
            }
        }

        let mut batch: Vec<Vec<u8>> = Vec::new();
        batch.extend(prio_batch);
        if let Some(m) = music {
            batch.push(m);
        } else {
            batch.extend(normal);
        }

        if !batch.is_empty() {
            for payload in &batch {
                let results = join_all(peers.iter().map(|peer| {
                    let p = &peer.peripheral;
                    let c = &peer.rx_char;
                    async move { write_nus_char(p, c, payload).await }
                }))
                .await;
                for (idx, res) in results.into_iter().enumerate() {
                    if res.is_err() {
                        peers[idx].fail_streak = peers[idx].fail_streak.saturating_add(1);
                    } else {
                        peers[idx].fail_streak = 0;
                    }
                }
            }
            let mut dead: Vec<usize> = peers
                .iter()
                .enumerate()
                .filter(|(_, p)| p.fail_streak >= WRITE_FAIL_LIMIT)
                .map(|(i, _)| i)
                .collect();
            dead.sort_unstable();
            for idx in dead.into_iter().rev() {
                if idx < peers.len() {
                    eprintln!(
                        "[ble] dropped peer {} after {} write failures",
                        peers[idx].id, WRITE_FAIL_LIMIT
                    );
                    let peer = peers.remove(idx);
                    let _ = peer.peripheral.disconnect().await;
                }
            }
            count.store(peers.len(), Ordering::Relaxed);
        }

        let wait = if batch.is_empty() {
            Duration::from_millis(4)
        } else {
            Duration::from_millis(1)
        };
        tokio::time::sleep(wait).await;
    }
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
