//! System-audio reactivity — WASAPI loopback (Windows) via cpal.
//!
//! Captures the default *output* mix, computes a short-window RMS, and sends
//! `m0`…`m255` lines so the ESP idle theme pulses to the music.
//!
//! Modes (user-selectable from the Tauri UI):
//! - **Auto**  — music only when no recent LoL/CS2 activity (default)
//! - **Game**  — music fully suppressed; games own the LEDs
//! - **Music** — always react to system audio (game effects still preempt on ESP)
//! - **Off**   — never send music packets
//!
//! Runs in a background thread. Game / LCU traffic keeps priority because
//! serial writer + ESP effect dispatcher already preempt idle frames.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};
use serde::{Deserialize, Serialize};

use crate::link_hub::LinkHub;

/// How long after the last game event we still treat the session as "in game".
const GAME_HOLD_SECS: u64 = 18;

/// Silence floor — below this we send 0 and let normal idle pulse resume.
const SILENCE_THRESHOLD: f32 = 0.012;
/// How often we evaluate and (if needed) send a packet.
const TICK_MS: u64 = 45;
/// Minimum level delta to bother sending again (reduces serial spam).
const LEVEL_HYSTERESIS: u8 = 6;
/// Force a keep-alive send even if level is stable (keeps ESP music window alive).
const KEEPALIVE_MS: u64 = 180;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LedMode {
    /// Music when idle; yield to LoL/CS2 when recent game traffic exists.
    Auto,
    /// Never send music; games + idle themes only.
    Game,
    /// Always follow system audio (ESP still lets game FX win visually).
    Music,
    /// No music packets at all.
    Off,
}

impl LedMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Game => "game",
            Self::Music => "music",
            Self::Off => "off",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "game" => Self::Game,
            "music" => Self::Music,
            "off" => Self::Off,
            _ => Self::Auto,
        }
    }
}

impl Default for LedMode {
    fn default() -> Self {
        Self::Auto
    }
}

// 0=Auto, 1=Game, 2=Music, 3=Off
static MODE: AtomicU8 = AtomicU8::new(0);
static LAST_SENT: AtomicU8 = AtomicU8::new(0);
/// Unix-ms of last LoL/CS2 activity (0 = never).
static LAST_GAME_MS: AtomicU64 = AtomicU64::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn mode_from_u8(v: u8) -> LedMode {
    match v {
        1 => LedMode::Game,
        2 => LedMode::Music,
        3 => LedMode::Off,
        _ => LedMode::Auto,
    }
}

fn mode_to_u8(m: LedMode) -> u8 {
    match m {
        LedMode::Auto => 0,
        LedMode::Game => 1,
        LedMode::Music => 2,
        LedMode::Off => 3,
    }
}

pub fn get_mode() -> LedMode {
    mode_from_u8(MODE.load(Ordering::Relaxed))
}

pub fn set_mode(mode: LedMode) {
    MODE.store(mode_to_u8(mode), Ordering::Relaxed);
    if matches!(mode, LedMode::Game | LedMode::Off) {
        // Force ESP back to normal idle pulse on the next tick.
        LAST_SENT.store(0, Ordering::Relaxed);
    }
}

/// Call from the bridge whenever a LoL or CS2 event is handled.
pub fn note_game_activity() {
    LAST_GAME_MS.store(now_ms(), Ordering::Relaxed);
}

fn game_is_active() -> bool {
    let last = LAST_GAME_MS.load(Ordering::Relaxed);
    if last == 0 {
        return false;
    }
    now_ms().saturating_sub(last) < GAME_HOLD_SECS * 1000
}

/// Whether the music loop should currently emit levels.
fn music_allowed() -> bool {
    match get_mode() {
        LedMode::Off | LedMode::Game => false,
        LedMode::Music => true,
        LedMode::Auto => !game_is_active(),
    }
}

/// Start the music-reactive capture + sender. Non-blocking; safe to call once.
pub fn spawn(link: LinkHub) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    thread::Builder::new()
        .name("music-react".into())
        .spawn(move || {
            if let Err(e) = run_loop(link) {
                eprintln!("[music] capture stopped: {e}");
            }
        })
        .expect("spawn music-react thread");
}

fn run_loop(link: LinkHub) -> Result<(), String> {
    let host = cpal::default_host();

    // WASAPI loopback: treat the default *output* device as an input stream.
    let device = host
        .default_output_device()
        .ok_or_else(|| "no default output device".to_string())?;

    let name = device.name().unwrap_or_else(|_| "<unknown>".into());
    eprintln!("[music] loopback on: {name}");

    let config = device
        .default_output_config()
        .map_err(|e| format!("default_output_config: {e}"))?;

    let sample_format = config.sample_format();
    let stream_config: cpal::StreamConfig = config.into();

    let rms = Arc::new(std::sync::Mutex::new(0.0f32));
    let rms_cb = rms.clone();
    let err_fn = |e| eprintln!("[music] stream error: {e}");

    let stream = match sample_format {
        cpal::SampleFormat::F32 => build_stream::<f32>(&device, &stream_config, rms_cb, err_fn)?,
        cpal::SampleFormat::I16 => build_stream::<i16>(&device, &stream_config, rms_cb, err_fn)?,
        cpal::SampleFormat::U16 => build_stream::<u16>(&device, &stream_config, rms_cb, err_fn)?,
        other => return Err(format!("unsupported sample format: {other:?}")),
    };

    stream.play().map_err(|e| format!("play: {e}"))?;
    eprintln!("[music] stream running (mode={:?})", get_mode());

    let mut last_send = Instant::now() - Duration::from_secs(1);
    let mut was_allowed = true;

    loop {
        thread::sleep(Duration::from_millis(TICK_MS));

        let allowed = music_allowed();
        if !allowed {
            // Transition into suppressed state → send m0 once so ESP drops music pulse.
            if was_allowed || LAST_SENT.load(Ordering::Relaxed) != 0 {
                let _ = link.send_line("m0");
                LAST_SENT.store(0, Ordering::Relaxed);
                last_send = Instant::now();
            }
            was_allowed = false;
            continue;
        }
        was_allowed = true;

        let level_f = {
            let g = rms.lock().unwrap_or_else(|e| e.into_inner());
            *g
        };

        let level = if level_f < SILENCE_THRESHOLD {
            0u8
        } else {
            let norm = ((level_f - SILENCE_THRESHOLD) / 0.22).clamp(0.0, 1.0);
            let curved = norm.sqrt();
            (curved * 255.0).round() as u8
        };

        let prev = LAST_SENT.load(Ordering::Relaxed);
        let delta = if level > prev { level - prev } else { prev - level };
        let keepalive = last_send.elapsed() >= Duration::from_millis(KEEPALIVE_MS);

        if level == 0 && prev == 0 {
            continue;
        }
        if delta < LEVEL_HYSTERESIS && !keepalive && level != 0 {
            continue;
        }

        let line = format!("m{level}");
        if link.send_line(&line) {
            LAST_SENT.store(level, Ordering::Relaxed);
            last_send = Instant::now();
        }
    }
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    rms: Arc<std::sync::Mutex<f32>>,
    err_fn: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, String>
where
    T: Sample + SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let channels = config.channels as usize;

    device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                if data.is_empty() {
                    return;
                }
                let mut sum = 0.0f32;
                let mut n = 0usize;
                for frame in data.chunks(channels) {
                    let mut s = 0.0f32;
                    for &sample in frame {
                        let v: f32 = sample.to_sample();
                        s += v * v;
                    }
                    sum += s / channels as f32;
                    n += 1;
                }
                if n == 0 {
                    return;
                }
                let mean_sq = sum / n as f32;
                let value = mean_sq.sqrt();

                if let Ok(mut g) = rms.lock() {
                    *g = *g * 0.55 + value * 0.45;
                }
            },
            err_fn,
            None,
        )
        .map_err(|e| format!("build_input_stream: {e}"))
}
