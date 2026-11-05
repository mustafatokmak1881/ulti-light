//! UltiLight PC Dongle (Tauri)
//!
//! Music-only path:
//!   System audio → FFT (Bass/Mid/Treble) → USB Serial → ESP32-C3 Master → ESP-NOW → LED slaves
//!
//! Game / idle / control stay on the main UltiLight app (BLE/USB). This app only feeds music.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use rustfft::{num_complex::Complex, FftPlanner};
use serde::Serialize;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const FFT_SIZE: usize = 512;
const HDR: u8 = 0xAA;
const FTR: u8 = 0x55;

// ---------------------------------------------------------------------------
// Shared state
// ---------------------------------------------------------------------------

struct BridgeState {
    running: AtomicBool,
    /// Last levels for UI: [bass, mid, treble]
    levels: Mutex<[u8; 3]>,
    port_name: Mutex<String>,
    last_error: Mutex<String>,
    stop_flag: AtomicBool,
}

impl BridgeState {
    fn new() -> Self {
        Self {
            running: AtomicBool::new(false),
            levels: Mutex::new([0; 3]),
            port_name: Mutex::new(String::new()),
            last_error: Mutex::new(String::new()),
            stop_flag: AtomicBool::new(false),
        }
    }
}

static STATE: once_cell_polyfill::OnceCell<Arc<BridgeState>> = once_cell_polyfill::OnceCell::new();

// tiny once_cell replacement so we don't add another dep
mod once_cell_polyfill {
    use std::sync::OnceLock;
    pub struct OnceCell<T>(OnceLock<T>);
    impl<T> OnceCell<T> {
        pub const fn new() -> Self {
            Self(OnceLock::new())
        }
        pub fn get_or_init<F: FnOnce() -> T>(&self, f: F) -> &T {
            self.0.get_or_init(f)
        }
        pub fn get(&self) -> Option<&T> {
            self.0.get()
        }
    }
}

fn state() -> Arc<BridgeState> {
    STATE
        .get_or_init(|| Arc::new(BridgeState::new()))
        .clone()
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct PortInfo {
    name: String,
    port_type: String,
}

#[tauri::command]
fn list_ports() -> Result<Vec<PortInfo>, String> {
    let ports = serialport::available_ports().map_err(|e| e.to_string())?;
    Ok(ports
        .into_iter()
        .map(|p| {
            let port_type = match p.port_type {
                serialport::SerialPortType::UsbPort(info) => {
                    format!(
                        "USB {}",
                        info.product.unwrap_or_else(|| "device".into())
                    )
                }
                serialport::SerialPortType::PciPort => "PCI".into(),
                serialport::SerialPortType::BluetoothPort => "Bluetooth".into(),
                _ => "Other".into(),
            };
            PortInfo {
                name: p.port_name,
                port_type,
            }
        })
        .collect())
}

#[tauri::command]
fn start_bridge(port: String) -> Result<(), String> {
    let st = state();
    if st.running.load(Ordering::SeqCst) {
        return Err("Bridge already running".into());
    }
    if port.trim().is_empty() {
        return Err("Port name is empty".into());
    }

    st.stop_flag.store(false, Ordering::SeqCst);
    *st.last_error.lock() = String::new();
    *st.port_name.lock() = port.clone();

    let st2 = st.clone();
    thread::Builder::new()
        .name("music-bridge".into())
        .spawn(move || {
            if let Err(e) = run_bridge_loop(st2.clone(), port) {
                *st2.last_error.lock() = e;
            }
            st2.running.store(false, Ordering::SeqCst);
            *st2.levels.lock() = [0; 3];
        })
        .map_err(|e| e.to_string())?;

    // Give the thread a moment to open the port / audio
    thread::sleep(Duration::from_millis(80));
    if !st.running.load(Ordering::SeqCst) {
        let err = st.last_error.lock().clone();
        return Err(if err.is_empty() {
            "Failed to start bridge".into()
        } else {
            err
        });
    }
    Ok(())
}

#[tauri::command]
fn stop_bridge() -> Result<(), String> {
    let st = state();
    st.stop_flag.store(true, Ordering::SeqCst);
    // Wait briefly for clean exit
    for _ in 0..50 {
        if !st.running.load(Ordering::SeqCst) {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

#[derive(Serialize)]
struct Status {
    running: bool,
    port: String,
    bass: u8,
    mid: u8,
    treble: u8,
    error: String,
}

#[tauri::command]
fn get_status() -> Status {
    let st = state();
    let levels = *st.levels.lock();
    Status {
        running: st.running.load(Ordering::SeqCst),
        port: st.port_name.lock().clone(),
        bass: levels[0],
        mid: levels[1],
        treble: levels[2],
        error: st.last_error.lock().clone(),
    }
}

// ---------------------------------------------------------------------------
// Bridge worker
// ---------------------------------------------------------------------------

fn run_bridge_loop(st: Arc<BridgeState>, port_name: String) -> Result<(), String> {
    // Serial
    let mut port = serialport::new(&port_name, 115_200)
        .timeout(Duration::from_millis(20))
        .open()
        .map_err(|e| format!("Serial open failed ({port_name}): {e}"))?;

    // Audio
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or("No default input device (enable Stereo Mix / loopback)?")?;
    let config = device
        .default_input_config()
        .map_err(|e| format!("Audio config: {e}"))?;
    let sample_rate = config.sample_rate().0 as f32;
    let channels = config.channels() as usize;

    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<f32>>(4);

    let err_fn = |err| eprintln!("[pcdongle] audio stream error: {err}");

    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => {
            build_stream::<f32>(&device, &config.into(), tx, channels, err_fn)?
        }
        cpal::SampleFormat::I16 => {
            build_stream::<i16>(&device, &config.into(), tx, channels, err_fn)?
        }
        cpal::SampleFormat::U16 => {
            build_stream::<u16>(&device, &config.into(), tx, channels, err_fn)?
        }
        other => return Err(format!("Unsupported sample format: {other:?}")),
    };
    stream.play().map_err(|e| format!("stream.play: {e}"))?;

    st.running.store(true, Ordering::SeqCst);

    let mut planner = FftPlanner::new();
    let fft = planner.plan_fft_forward(FFT_SIZE);
    let mut last_send = Instant::now();
    let min_interval = Duration::from_millis(8);

    while !st.stop_flag.load(Ordering::SeqCst) {
        // Keep only the newest audio chunk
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

        let mut input: Vec<Complex<f32>> = mono[..FFT_SIZE]
            .iter()
            .map(|&s| Complex { re: s, im: 0.0 })
            .collect();
        fft.process(&mut input);

        let bin_hz = sample_rate / FFT_SIZE as f32;
        let bass_end = ((150.0 / bin_hz) as usize).max(2);
        let mid_end = ((2000.0 / bin_hz) as usize).max(bass_end + 1);
        let treb_end = ((8000.0 / bin_hz) as usize)
            .min(FFT_SIZE / 2)
            .max(mid_end + 1);

        let bass = band_energy(&input, 1, bass_end);
        let mid = band_energy(&input, bass_end, mid_end);
        let treb = band_energy(&input, mid_end, treb_end);

        let b = (bass * 12.0).clamp(0.0, 255.0) as u8;
        let m = (mid * 8.0).clamp(0.0, 255.0) as u8;
        let t = (treb * 6.0).clamp(0.0, 255.0) as u8;

        *st.levels.lock() = [b, m, t];

        let packet = [HDR, b, m, t, FTR];
        if let Err(e) = port.write_all(&packet) {
            *st.last_error.lock() = format!("Serial write: {e}");
            // keep trying; dongle may be re-plugged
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
                        let _ = tx.try_send(chunk); // drop if UI thread is slow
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
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            list_ports,
            start_bridge,
            stop_bridge,
            get_status
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
