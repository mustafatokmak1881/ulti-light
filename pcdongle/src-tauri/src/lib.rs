//! UltiLight PC Dongle (Tauri) — Music only
//!
//! System audio → FFT → USB Serial → ESP32-C3 Master → ESP-NOW → LED slaves
//!
//! Auto-discovery mirrors desktop/src/serial_link.rs:
//!   - Prefer Espressif VID 0x303A
//!   - Continuous scan / reconnect
//!   - Optional manual port override

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use rustfft::{num_complex::Complex, FftPlanner};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use serialport::SerialPortType;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const FFT_SIZE: usize = 512;
const HDR: u8 = 0xAA;
const FTR: u8 = 0x55;
const VID_ESPRESSIF: u16 = 0x303A;
const BAUD: u32 = 115_200;

// ---------------------------------------------------------------------------
// User settings (persisted locally + pushed to ESP as Bm…)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BandMode {
    All,
    Bass,
    Mid,
    Treble,
    Peak,
}

impl BandMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Bass => "bass",
            Self::Mid => "mid",
            Self::Treble => "treble",
            Self::Peak => "peak",
        }
    }

    fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "bass" => Self::Bass,
            "mid" => Self::Mid,
            "treble" => Self::Treble,
            "peak" => Self::Peak,
            _ => Self::All,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppSettings {
    pub mode: BandMode,
    /// Music brightness 0..=100 for each mode (mapped to ESP `Bm`).
    pub brightness_all: u8,
    pub brightness_bass: u8,
    pub brightness_mid: u8,
    pub brightness_treble: u8,
    pub brightness_peak: u8,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            mode: BandMode::All,
            brightness_all: 70,
            brightness_bass: 70,
            brightness_mid: 70,
            brightness_treble: 70,
            brightness_peak: 70,
        }
    }
}

impl AppSettings {
    fn clamp(mut self) -> Self {
        let c = |v: u8| v.min(100);
        self.brightness_all = c(self.brightness_all);
        self.brightness_bass = c(self.brightness_bass);
        self.brightness_mid = c(self.brightness_mid);
        self.brightness_treble = c(self.brightness_treble);
        self.brightness_peak = c(self.brightness_peak);
        self
    }

    fn brightness_for_mode(&self) -> u8 {
        match self.mode {
            BandMode::All => self.brightness_all,
            BandMode::Bass => self.brightness_bass,
            BandMode::Mid => self.brightness_mid,
            BandMode::Treble => self.brightness_treble,
            BandMode::Peak => self.brightness_peak,
        }
    }

    fn bm_line(&self) -> String {
        format!("Bm{}", self.brightness_for_mode())
    }
}

fn settings_path() -> PathBuf {
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(base).join("UltiLight").join("pcdongle-settings.json");
    }
    if let Ok(base) = std::env::var("HOME") {
        return PathBuf::from(base)
            .join(".config")
            .join("UltiLight")
            .join("pcdongle-settings.json");
    }
    PathBuf::from("pcdongle-settings.json")
}

fn load_settings() -> AppSettings {
    let path = settings_path();
    match fs::read_to_string(&path) {
        Ok(s) => serde_json::from_str::<AppSettings>(&s)
            .unwrap_or_default()
            .clamp(),
        Err(_) => AppSettings::default(),
    }
}

fn save_settings(s: &AppSettings) {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(s) {
        let _ = fs::write(path, json);
    }
}

/// Map FFT/peak into the 3-band packet according to selected mode.
fn filter_bands(mode: BandMode, b: u8, m: u8, t: u8, peak: f32) -> [u8; 3] {
    match mode {
        BandMode::All => [b, m, t],
        BandMode::Bass => [b, 0, 0],
        BandMode::Mid => [0, m, 0],
        BandMode::Treble => [0, 0, t],
        BandMode::Peak => {
            let p = (peak.clamp(0.0, 1.0) * 255.0).round() as u8;
            [p, p, p]
        }
    }
}


// ---------------------------------------------------------------------------
// Shared state
// ---------------------------------------------------------------------------

struct BridgeState {
    /// User wants the bridge active (auto-connect when device appears).
    enabled: AtomicBool,
    running: AtomicBool,
    levels: Mutex<[u8; 3]>,
    /// Currently open / target port name
    port_name: Mutex<String>,
    /// Manual override (empty = auto)
    force_port: Mutex<String>,
    last_error: Mutex<String>,
    status_text: Mutex<String>,
    stop_audio: AtomicBool,
    /// WASAPI loopback capture device (default output: speakers or headphones).
    capture_device: Mutex<String>,
    sample_rate: std::sync::atomic::AtomicU32,
    /// Packets successfully written to the master dongle USB serial.
    tx_packets: std::sync::atomic::AtomicU64,
    /// FFT frames processed from captured audio.
    fft_frames: std::sync::atomic::AtomicU64,
    /// Last USB payload hex, e.g. "AA 3C 12 08 55".
    last_packet_hex: Mutex<String>,
    /// Peak mono amplitude 0..1 (is there signal at all?).
    peak_level: Mutex<f32>,
    /// Band mode + per-mode brightness (also mirrored on disk).
    settings: Mutex<AppSettings>,
    /// ASCII lines to push over serial (e.g. `Bm70\r\n`) when the port is open.
    pending_lines: Mutex<Vec<String>>,
}

impl BridgeState {
    fn new() -> Self {
        Self {
            enabled: AtomicBool::new(false),
            running: AtomicBool::new(false),
            levels: Mutex::new([0; 3]),
            port_name: Mutex::new(String::new()),
            force_port: Mutex::new(String::new()),
            last_error: Mutex::new(String::new()),
            status_text: Mutex::new("Kapalı".into()),
            stop_audio: AtomicBool::new(false),
            capture_device: Mutex::new(String::new()),
            sample_rate: std::sync::atomic::AtomicU32::new(0),
            tx_packets: std::sync::atomic::AtomicU64::new(0),
            fft_frames: std::sync::atomic::AtomicU64::new(0),
            last_packet_hex: Mutex::new(String::new()),
            peak_level: Mutex::new(0.0),
            settings: Mutex::new(load_settings()),
            pending_lines: Mutex::new(Vec::new()),
        }
    }

    fn queue_line(&self, line: &str) {
        let mut g = self.pending_lines.lock();
        // Keep only the latest brightness/mode pushes if the queue backs up.
        if g.len() > 16 {
            g.remove(0);
        }
        let cleaned = line.trim().trim_end_matches(['\r', '\n']);
        g.push(cleaned.to_string());
    }

    fn queue_bm_for_current(&self) {
        let line = self.settings.lock().bm_line();
        self.queue_line(&line);
    }
}

static STATE: std::sync::OnceLock<Arc<BridgeState>> = std::sync::OnceLock::new();

fn state() -> Arc<BridgeState> {
    STATE
        .get_or_init(|| Arc::new(BridgeState::new()))
        .clone()
}

// ---------------------------------------------------------------------------
// Port discovery (same scoring idea as serial_link.rs)
// ---------------------------------------------------------------------------

fn normalize_serial_path(path: &str) -> String {
    #[cfg(target_os = "macos")]
    if path.starts_with("/dev/tty.") {
        return path.replace("/dev/tty.", "/dev/cu.");
    }
    path.to_string()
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
        _ if port_name.starts_with("/dev/ttyACM") || port_name.starts_with("/dev/ttyUSB") => 25,
        #[cfg(target_os = "windows")]
        _ if port_name.to_ascii_uppercase().starts_with("COM") => 15,
        _ => 0,
    }
}

/// Ranked candidate ports (best first). Respects force_port if set.
fn list_candidate_ports(force: &str) -> Vec<String> {
    if !force.trim().is_empty() {
        return vec![normalize_serial_path(force.trim())];
    }
    let Ok(ports) = serialport::available_ports() else {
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
        scored.push((score, normalize_serial_path(&p.port_name)));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, n)| n).collect()
}

fn open_serial(path: &str) -> Result<Box<dyn serialport::SerialPort>, String> {
    let mut p = serialport::new(path, BAUD)
        // Windows ERROR_SEM_TIMEOUT (121) is common with short timeouts on USB-JTAG.
        .timeout(Duration::from_millis(200))
        .open()
        .map_err(|e| format!("open {path}: {e}"))?;
    // Do not toggle DTR/RTS — ESP32-C3 USB-Serial/JTAG resets on those edges.
    let _ = p.write_data_terminal_ready(false);
    let _ = p.write_request_to_send(false);
    // Clear any stale bytes from boot log so they do not fill the host buffer.
    let mut trash = [0u8; 256];
    for _ in 0..4 {
        match p.read(&mut trash) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
    Ok(p)
}

fn port_still_present(name: &str) -> bool {
    serialport::available_ports()
        .ok()
        .is_some_and(|ports| ports.iter().any(|p| normalize_serial_path(&p.port_name) == name))
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct PortInfo {
    name: String,
    port_type: String,
    score: u8,
}

#[tauri::command]
fn list_ports() -> Result<Vec<PortInfo>, String> {
    let ports = serialport::available_ports().map_err(|e| e.to_string())?;
    let mut out: Vec<PortInfo> = ports
        .into_iter()
        .filter_map(|p| {
            #[cfg(target_os = "macos")]
            if p.port_name.starts_with("/dev/tty.") {
                return None;
            }
            let score = port_score(&p.port_name, &p.port_type);
            if score == 0 {
                return None;
            }
            let port_type = match &p.port_type {
                SerialPortType::UsbPort(info) => {
                    format!(
                        "USB {}",
                        info.product.as_deref().unwrap_or("device")
                    )
                }
                SerialPortType::PciPort => "PCI".into(),
                SerialPortType::BluetoothPort => "Bluetooth".into(),
                _ => "Other".into(),
            };
            Some(PortInfo {
                name: normalize_serial_path(&p.port_name),
                port_type,
                score,
            })
        })
        .collect();
    out.sort_by(|a, b| b.score.cmp(&a.score).then(a.name.cmp(&b.name)));
    Ok(out)
}

/// Enable auto music bridge. Empty port = automatic Espressif discovery.
#[tauri::command]
fn start_bridge(port: String) -> Result<(), String> {
    let st = state();
    *st.force_port.lock() = port.trim().to_string();
    *st.last_error.lock() = String::new();
    st.stop_audio.store(false, Ordering::SeqCst);
    st.enabled.store(true, Ordering::SeqCst);
    *st.status_text.lock() = if port.trim().is_empty() {
        "Cihaz aranıyor…".into()
    } else {
        format!("Bağlanıyor: {}", port.trim())
    };
    Ok(())
}

#[tauri::command]
fn stop_bridge() -> Result<(), String> {
    let st = state();
    st.enabled.store(false, Ordering::SeqCst);
    st.stop_audio.store(true, Ordering::SeqCst);
    *st.status_text.lock() = "Kapalı".into();
    *st.levels.lock() = [0; 3];
    Ok(())
}

#[derive(Serialize)]
struct Status {
    enabled: bool,
    running: bool,
    port: String,
    bass: u8,
    mid: u8,
    treble: u8,
    status: String,
    error: String,
    capture_device: String,
    sample_rate: u32,
    tx_packets: u64,
    fft_frames: u64,
    last_packet_hex: String,
    peak: f32,
    mode: String,
    brightness: u8,
    settings: AppSettings,
}

#[tauri::command]
fn get_status() -> Status {
    let st = state();
    let levels = *st.levels.lock();
    let port = st.port_name.lock().clone();
    let status = st.status_text.lock().clone();
    let error = st.last_error.lock().clone();
    let capture_device = st.capture_device.lock().clone();
    let last_packet_hex = st.last_packet_hex.lock().clone();
    let peak = *st.peak_level.lock();
    let settings = st.settings.lock().clone();
    Status {
        enabled: st.enabled.load(Ordering::SeqCst),
        running: st.running.load(Ordering::SeqCst),
        port,
        bass: levels[0],
        mid: levels[1],
        treble: levels[2],
        status,
        error,
        capture_device,
        sample_rate: st.sample_rate.load(Ordering::Relaxed),
        tx_packets: st.tx_packets.load(Ordering::Relaxed),
        fft_frames: st.fft_frames.load(Ordering::Relaxed),
        last_packet_hex,
        peak,
        mode: settings.mode.as_str().to_string(),
        brightness: settings.brightness_for_mode(),
        settings,
    }
}

#[tauri::command]
fn get_settings() -> AppSettings {
    state().settings.lock().clone()
}

/// Update band mode and/or one brightness slider; persist + push `Bm` to ESP.
#[tauri::command]
fn set_settings(settings: AppSettings) -> Result<AppSettings, String> {
    let st = state();
    let s = settings.clamp();
    {
        *st.settings.lock() = s.clone();
    }
    save_settings(&s);
    st.queue_bm_for_current();
    Ok(s)
}

#[tauri::command]
fn set_band_mode(mode: String) -> Result<AppSettings, String> {
    let st = state();
    let mut s = st.settings.lock().clone();
    s.mode = BandMode::from_str(&mode);
    s = s.clamp();
    *st.settings.lock() = s.clone();
    save_settings(&s);
    st.queue_bm_for_current();
    Ok(s)
}

#[tauri::command]
fn set_brightness(value: u8) -> Result<AppSettings, String> {
    let st = state();
    let mut s = st.settings.lock().clone();
    let v = value.min(100);
    match s.mode {
        BandMode::All => s.brightness_all = v,
        BandMode::Bass => s.brightness_bass = v,
        BandMode::Mid => s.brightness_mid = v,
        BandMode::Treble => s.brightness_treble = v,
        BandMode::Peak => s.brightness_peak = v,
    }
    *st.settings.lock() = s.clone();
    save_settings(&s);
    st.queue_bm_for_current();
    Ok(s)
}

// ---------------------------------------------------------------------------
// Supervisor: scan → open → run audio until unplug / stop
// ---------------------------------------------------------------------------

fn supervisor_loop(st: Arc<BridgeState>) {
    loop {
        if !st.enabled.load(Ordering::SeqCst) {
            st.running.store(false, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(200));
            continue;
        }

        let force = st.force_port.lock().clone();
        let candidates = list_candidate_ports(&force);

        if candidates.is_empty() {
            *st.status_text.lock() = "Cihaz aranıyor…".into();
            st.running.store(false, Ordering::SeqCst);
            *st.port_name.lock() = String::new();
            thread::sleep(Duration::from_millis(500));
            continue;
        }

        let mut connected = false;
        for path in candidates {
            if !st.enabled.load(Ordering::SeqCst) {
                break;
            }
            match open_serial(&path) {
                Ok(port) => {
                    *st.port_name.lock() = path.clone();
                    *st.status_text.lock() = format!("Bağlı: {path}");
                    *st.last_error.lock() = String::new();
                    st.running.store(true, Ordering::SeqCst);
                    st.stop_audio.store(false, Ordering::SeqCst);
                    // Push current music brightness into ESP flash via master bridge.
                    st.queue_bm_for_current();

                    // Blocks until unplug / stop / write failure
                    if let Err(e) = run_audio_session(st.clone(), port, &path) {
                        *st.last_error.lock() = e;
                    }

                    st.running.store(false, Ordering::SeqCst);
                    *st.levels.lock() = [0; 3];
                    if st.enabled.load(Ordering::SeqCst) {
                        *st.status_text.lock() = "Bağlantı koptu — yeniden aranıyor…".into();
                    }
                    connected = true;
                    break;
                }
                Err(e) => {
                    *st.last_error.lock() = e;
                }
            }
        }

        if !connected {
            *st.status_text.lock() = "Cihaz aranıyor…".into();
            thread::sleep(Duration::from_millis(450));
        } else {
            // Brief pause before re-scan after disconnect
            thread::sleep(Duration::from_millis(300));
        }
    }
}

fn run_audio_session(
    st: Arc<BridgeState>,
    mut port: Box<dyn serialport::SerialPort>,
    path: &str,
) -> Result<(), String> {
    // WASAPI loopback: capture default *output* (speakers OR headphones —
    // whatever Windows is currently routing to). Same idea as desktop music_react.
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or("Varsayılan hoparlör/kulaklık (output) bulunamadı")?;
    let dev_name = device
        .name()
        .unwrap_or_else(|_| "<unknown>".into());
    let config = device
        .default_output_config()
        .map_err(|e| format!("default_output_config ({dev_name}): {e}"))?;
    let sample_format = config.sample_format();
    let sample_rate = config.sample_rate().0 as f32;
    let channels = config.channels() as usize;

    *st.capture_device.lock() = dev_name.clone();
    st.sample_rate.store(sample_rate as u32, Ordering::Relaxed);
    st.tx_packets.store(0, Ordering::Relaxed);
    st.fft_frames.store(0, Ordering::Relaxed);
    *st.last_packet_hex.lock() = String::new();
    *st.peak_level.lock() = 0.0;
    *st.status_text.lock() = format!("Bağlı: {path} | capture: {dev_name}");
    eprintln!(
        "[pcdongle] loopback on \"{dev_name}\" @ {sample_rate} Hz ch={channels} → serial {path}"
    );

    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<f32>>(8);
    let err_fn = |err| eprintln!("[pcdongle] audio error: {err}");

    let mut stream_config: cpal::StreamConfig = config.clone().into();
    let target_buf = (sample_rate as u32 / 150).max(128);
    stream_config.buffer_size = cpal::BufferSize::Fixed(target_buf);

    let stream = match sample_format {
        cpal::SampleFormat::F32 => {
            match build_stream::<f32>(&device, &stream_config, tx.clone(), channels, err_fn) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("[pcdongle] Fixed buffer failed ({e}), default buffer");
                    let fallback: cpal::StreamConfig = config.into();
                    build_stream::<f32>(&device, &fallback, tx, channels, |err| {
                        eprintln!("[pcdongle] audio error: {err}")
                    })?
                }
            }
        }
        cpal::SampleFormat::I16 => {
            match build_stream::<i16>(&device, &stream_config, tx.clone(), channels, err_fn) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("[pcdongle] Fixed buffer failed ({e}), default buffer");
                    let fallback: cpal::StreamConfig = config.into();
                    build_stream::<i16>(&device, &fallback, tx, channels, |err| {
                        eprintln!("[pcdongle] audio error: {err}")
                    })?
                }
            }
        }
        cpal::SampleFormat::U16 => {
            match build_stream::<u16>(&device, &stream_config, tx.clone(), channels, err_fn) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("[pcdongle] Fixed buffer failed ({e}), default buffer");
                    let fallback: cpal::StreamConfig = config.into();
                    build_stream::<u16>(&device, &fallback, tx, channels, |err| {
                        eprintln!("[pcdongle] audio error: {err}")
                    })?
                }
            }
        }
        other => return Err(format!("Unsupported format: {other:?}")),
    };
    stream.play().map_err(|e| format!("stream.play: {e}"))?;

    let mut planner = FftPlanner::new();
    let fft = planner.plan_fft_forward(FFT_SIZE);
    let mut last_send = Instant::now();
    let min_interval = Duration::from_millis(8);
    let mut miss_scans: u8 = 0;
    let mut write_fail_streak: u8 = 0;
    let mut last_presence_check = Instant::now();

    while st.enabled.load(Ordering::SeqCst) && !st.stop_audio.load(Ordering::SeqCst) {
        // Poll device presence only every ~500ms — available_ports() is heavy on Windows
        // and can itself disturb flaky USB-serial links.
        if last_presence_check.elapsed() > Duration::from_millis(500) {
            last_presence_check = Instant::now();
            if !port_still_present(path) {
                miss_scans = miss_scans.saturating_add(1);
                if miss_scans >= 6 {
                    return Err(format!("Cihaz çıkarıldı: {path}"));
                }
            } else {
                miss_scans = 0;
            }
        }

        let mut latest = None;
        while let Ok(chunk) = rx.try_recv() {
            latest = Some(chunk);
        }
        let Some(raw) = latest else {
            thread::sleep(Duration::from_millis(2));
            continue;
        };
        if last_send.elapsed() < min_interval {
            continue;
        }

        let mono: Vec<f32> = if channels <= 1 {
            raw
        } else {
            raw.chunks(channels)
                .map(|c| c.iter().copied().sum::<f32>() / channels as f32)
                .collect()
        };
        if mono.len() < FFT_SIZE {
            continue;
        }

        // Peak for UI: is *any* audio present on the loopback path?
        let mut peak = 0.0f32;
        for &s in &mono[..FFT_SIZE] {
            let a = s.abs();
            if a > peak {
                peak = a;
            }
        }
        *st.peak_level.lock() = peak;

        let mut input: Vec<Complex<f32>> = mono[..FFT_SIZE]
            .iter()
            .map(|&s| Complex { re: s, im: 0.0 })
            .collect();
        fft.process(&mut input);
        st.fft_frames.fetch_add(1, Ordering::Relaxed);

        let bin_hz = sample_rate / FFT_SIZE as f32;
        let bass_end = ((150.0 / bin_hz) as usize).max(2);
        let mid_end = ((2000.0 / bin_hz) as usize).max(bass_end + 1);
        let treb_end = ((8000.0 / bin_hz) as usize)
            .min(FFT_SIZE / 2)
            .max(mid_end + 1);

        let bass = band_energy(&input, 1, bass_end);
        let mid = band_energy(&input, bass_end, mid_end);
        let treb = band_energy(&input, mid_end, treb_end);

        let b_raw = (bass * 12.0).clamp(0.0, 255.0) as u8;
        let m_raw = (mid * 8.0).clamp(0.0, 255.0) as u8;
        let t_raw = (treb * 6.0).clamp(0.0, 255.0) as u8;
        let settings = st.settings.lock().clone();
        let mode = settings.mode;
        let bright = settings.brightness_for_mode() as u16; // 0..=100
        let [b0, m0, t0] = filter_bands(mode, b_raw, m_raw, t_raw, peak);
        // Scale packet levels by brightness % so 250 @ 50% → 125 (PC-side, not only Bm on ESP).
        let scale = |v: u8| -> u8 { ((v as u16 * bright) / 100).min(255) as u8 };
        let b = scale(b0);
        let m = scale(m0);
        let t = scale(t0);
        *st.levels.lock() = [b, m, t];

        // Flush pending ASCII (Bm…) before the music frame so ESP applies brightness first.
        {
            let lines: Vec<String> = {
                let mut q = st.pending_lines.lock();
                q.drain(..).collect()
            };
            for line in lines {
                let mut payload = line.into_bytes();
                payload.push(b'\r');
                payload.push(b'\n');
                if let Err(e) = port.write_all(&payload) {
                    *st.last_error.lock() = format!("Serial cmd: {e}");
                } else {
                    let _ = port.flush();
                }
            }
        }

        let packet = [HDR, b, m, t, FTR];
        let hex = format!(
            "{:02X} {:02X} {:02X} {:02X} {:02X}",
            packet[0], packet[1], packet[2], packet[3], packet[4]
        );
        *st.last_packet_hex.lock() = hex;

        // Retry a few times on Windows SEM_TIMEOUT (121) instead of tearing the session down.
        match port.write_all(&packet) {

            Ok(()) => {
                write_fail_streak = 0;
                let _ = port.flush();
                st.tx_packets.fetch_add(1, Ordering::Relaxed);
            }
            Err(e) => {
                write_fail_streak = write_fail_streak.saturating_add(1);
                *st.last_error.lock() = format!("Serial yazma: {e} (deneme {write_fail_streak})");
                if write_fail_streak >= 8 {
                    return Err(format!("Serial yazma arka arkaya başarısız: {e}"));
                }
                thread::sleep(Duration::from_millis(30));
                continue;
            }
        }

        last_send = Instant::now();
    }

    Ok(())
}

fn band_energy(spectrum: &[Complex<f32>], start: usize, end: usize) -> f32 {
    let end = end.min(spectrum.len());
    if start >= end {
        return 0.0;
    }
    spectrum[start..end].iter().map(|c| c.norm()).sum::<f32>() / (end - start) as f32
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    tx: std::sync::mpsc::SyncSender<Vec<f32>>,
    channels: usize,
    err_fn: impl Fn(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, String>
where
    T: cpal::Sample + cpal::SizedSample + Send + 'static,
    f32: cpal::FromSample<T>,
{
    let mut buffer = Vec::with_capacity(FFT_SIZE * channels);
    device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                for &sample in data {
                    buffer.push(sample.to_sample::<f32>());
                    if buffer.len() >= FFT_SIZE * channels {
                        let chunk: Vec<f32> = buffer.drain(..FFT_SIZE * channels).collect();
                        let _ = tx.try_send(chunk);
                    }
                }
            },
            err_fn,
            None,
        )
        .map_err(|e| format!("build_input_stream: {e}"))
}

// ---------------------------------------------------------------------------
// Tauri entry
// ---------------------------------------------------------------------------

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Background supervisor: auto-scan + reconnect
    let st = state();
    thread::Builder::new()
        .name("dongle-supervisor".into())
        .spawn(move || supervisor_loop(st))
        .ok();

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            list_ports,
            start_bridge,
            stop_bridge,
            get_status,
            get_settings,
            set_settings,
            set_band_mode,
            set_brightness
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
