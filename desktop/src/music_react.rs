//! System-audio visualizer — WASAPI loopback (Windows) via cpal.
//!
//! Independent of the slow idle heartbeat. Themes only supply a color palette
//! on the ESP; this module streams a **12-band spectrum** so each NeoPixel can
//! light a different color at a different intensity (Discord-style).
//!
//! Wire format (one line):
//!   `M` + 24 hex chars  →  12 bytes, LED 0…11 intensity 0x00–0xFF
//! Example: `M00040810204080C0FFEE...`
//!
//! Modes:
//! - **Auto**  — spectrum only when no recent LoL/CS2 activity
//! - **Game**  — never
//! - **Music** — always
//! - **Off**   — never

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};
use serde::{Deserialize, Serialize};

use crate::link_hub::LinkHub;
use crate::led_mirror::{mirror_event, LedMirrorEvent};

type MirrorHook = std::sync::Arc<dyn Fn(LedMirrorEvent) + Send + Sync>;
static MIRROR: std::sync::Mutex<Option<MirrorHook>> = std::sync::Mutex::new(None);

/// Optional UI diagnostic mirror (same strip preview as game events).
pub fn set_mirror_hook(hook: Option<MirrorHook>) {
    if let Ok(mut g) = MIRROR.lock() {
        *g = hook;
    }
}

fn emit_music_mirror(line: &str, sent: bool) {
    if !sent {
        return;
    }
    if let Ok(g) = MIRROR.lock() {
        if let Some(ref hook) = *g {
            hook(mirror_event(line, true, 1));
        }
    }
}

const LED_BANDS: usize = 12;
const GAME_HOLD_SECS: u64 = 18;
const TICK_MS: u64 = 40;
/// Send even if levels barely moved (keeps ESP music window alive).
const KEEPALIVE_MS: u64 = 120;
/// Ring buffer length for lightweight spectrum (power-of-two).
const FFT_N: usize = 512;
const SILENCE_FLOOR: f32 = 0.008;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LedMode {
    Auto,
    Game,
    Music,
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

static MODE: AtomicU8 = AtomicU8::new(0);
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
}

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

fn music_allowed() -> bool {
    match get_mode() {
        LedMode::Off | LedMode::Game => false,
        LedMode::Music => true,
        LedMode::Auto => !game_is_active(),
    }
}

/// Shared mono PCM ring + write cursor (audio callback → analyzer).
struct AudioRing {
    buf: [f32; FFT_N],
    write: usize,
    filled: bool,
}

impl AudioRing {
    fn new() -> Self {
        Self {
            buf: [0.0; FFT_N],
            write: 0,
            filled: false,
        }
    }

    fn push_mono(&mut self, samples: impl Iterator<Item = f32>) {
        for s in samples {
            self.buf[self.write] = s;
            self.write += 1;
            if self.write >= FFT_N {
                self.write = 0;
                self.filled = true;
            }
        }
    }

    fn snapshot(&self) -> Option<[f32; FFT_N]> {
        if !self.filled && self.write < FFT_N / 4 {
            return None;
        }
        let mut out = [0.0f32; FFT_N];
        let mut i = self.write;
        for slot in out.iter_mut() {
            *slot = self.buf[i];
            i += 1;
            if i >= FFT_N {
                i = 0;
            }
        }
        Some(out)
    }
}

/// 12-band magnitudes from a real rectangular DFT (low CPU, good enough for LEDs).
fn spectrum_12(samples: &[f32; FFT_N], sample_rate: u32) -> [f32; LED_BANDS] {
    // Target center frequencies (Hz) — bass → treble, roughly log-spaced.
    const FREQS: [f32; LED_BANDS] = [
        60.0, 100.0, 160.0, 250.0, 400.0, 630.0, 1000.0, 1600.0, 2500.0, 4000.0, 6300.0, 10000.0,
    ];
    let sr = sample_rate.max(8000) as f32;
    let n = FFT_N as f32;
    let mut bands = [0.0f32; LED_BANDS];

    // Hann window energy compensation roughly absorbed into AGC later.
    for (bi, &freq) in FREQS.iter().enumerate() {
        let k = (freq * n / sr).round().clamp(1.0, (FFT_N / 2 - 1) as f32);
        let w = std::f32::consts::TAU * k / n;
        let mut re = 0.0f32;
        let mut im = 0.0f32;
        for (i, &x) in samples.iter().enumerate() {
            // Light Hann
            let hann = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n).cos();
            let xw = x * hann;
            re += xw * (w * i as f32).cos();
            im -= xw * (w * i as f32).sin();
        }
        // Magnitude, normalized
        bands[bi] = (re * re + im * im).sqrt() / (n * 0.25);
    }
    bands
}

fn bands_to_levels(bands: &[f32; LED_BANDS]) -> [u8; LED_BANDS] {
    // Quiet → very dim; bass / loud hits → clear jump in brightness.
    let mut peak = SILENCE_FLOOR;
    let mut bass_peak = SILENCE_FLOOR;
    for (i, &b) in bands.iter().enumerate() {
        if b > peak {
            peak = b;
        }
        if i < 3 && b > bass_peak {
            bass_peak = b;
        }
    }
    let gain = if peak < SILENCE_FLOOR {
        0.0
    } else {
        // Slightly less aggressive AGC so absolute loudness still matters
        (0.95 / peak).min(40.0)
    };

    let mut levels = [0u8; LED_BANDS];
    if gain == 0.0 {
        return levels;
    }

    for (i, &b) in bands.iter().enumerate() {
        let mut n = (b * gain).clamp(0.0, 1.0);
        // Bass rides louder; mids/highs stay restrained until real energy
        if i < 3 {
            n = (n * 1.25).min(1.0);
        } else {
            n *= 0.72;
        }
        // Expansive curve: soft material stays low, peaks pop
        n = n.powf(1.55);
        // Higher gate so "hafif müzik" almost sleeps
        if n < 0.12 {
            n = 0.0;
        } else {
            // Compress the usable range into ~15–100% so dim base is obvious
            n = 0.12 + (n - 0.12) * 0.88;
        }
        levels[i] = (n * 220.0).round().min(220.0) as u8;
    }

    // Extra bass slam when kick is strong relative to the rest
    if bass_peak > peak * 0.55 {
        for i in 0..3.min(LED_BANDS) {
            let boosted = (levels[i] as u16).saturating_add(levels[i] as u16 / 3);
            levels[i] = boosted.min(240) as u8;
        }
    }

    levels
}

fn encode_spectrum_line(levels: &[u8; LED_BANDS]) -> String {
    let mut s = String::with_capacity(1 + LED_BANDS * 2);
    s.push('M');
    for &l in levels {
        s.push(core::char::from_digit((l >> 4) as u32, 16).unwrap_or('0'));
        s.push(core::char::from_digit((l & 0x0f) as u32, 16).unwrap_or('0'));
    }
    s
}

fn levels_delta(a: &[u8; LED_BANDS], b: &[u8; LED_BANDS]) -> u32 {
    let mut d = 0u32;
    for i in 0..LED_BANDS {
        d += (a[i] as i16 - b[i] as i16).unsigned_abs() as u32;
    }
    d
}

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
    let device = host
        .default_output_device()
        .ok_or_else(|| "no default output device".to_string())?;
    let name = device.name().unwrap_or_else(|_| "<unknown>".into());
    eprintln!("[music] spectrum loopback on: {name}");

    let config = device
        .default_output_config()
        .map_err(|e| format!("default_output_config: {e}"))?;
    let sample_rate = config.sample_rate().0;
    let sample_format = config.sample_format();
    let stream_config: cpal::StreamConfig = config.into();

    let ring = Arc::new(Mutex::new(AudioRing::new()));
    let ring_cb = ring.clone();
    let err_fn = |e| eprintln!("[music] stream error: {e}");

    let stream = match sample_format {
        cpal::SampleFormat::F32 => build_stream::<f32>(&device, &stream_config, ring_cb, err_fn)?,
        cpal::SampleFormat::I16 => build_stream::<i16>(&device, &stream_config, ring_cb, err_fn)?,
        cpal::SampleFormat::U16 => build_stream::<u16>(&device, &stream_config, ring_cb, err_fn)?,
        other => return Err(format!("unsupported sample format: {other:?}")),
    };
    stream.play().map_err(|e| format!("play: {e}"))?;
    eprintln!("[music] spectrum running @ {sample_rate} Hz (mode={:?})", get_mode());

    let mut last_send = Instant::now() - Duration::from_secs(1);
    let mut last_levels = [0u8; LED_BANDS];
    let mut was_allowed = true;
    let silence = [0u8; LED_BANDS];

    loop {
        thread::sleep(Duration::from_millis(TICK_MS));

        let allowed = music_allowed();
        if !allowed {
            if was_allowed || last_levels != silence {
                let line = encode_spectrum_line(&silence);
                if link.send_line(&line) {
                    emit_music_mirror(&line, true);
                }
                last_levels = silence;
                last_send = Instant::now();
            }
            was_allowed = false;
            continue;
        }
        was_allowed = true;

        let snap = {
            let g = ring.lock().unwrap_or_else(|e| e.into_inner());
            g.snapshot()
        };
        let Some(samples) = snap else {
            continue;
        };

        let bands = spectrum_12(&samples, sample_rate);
        let levels = bands_to_levels(&bands);

        let delta = levels_delta(&levels, &last_levels);
        let keepalive = last_send.elapsed() >= Duration::from_millis(KEEPALIVE_MS);
        let all_quiet = levels.iter().all(|&l| l < 4);

        if all_quiet && last_levels.iter().all(|&l| l < 4) {
            continue;
        }
        // ~1.5 average delta per LED
        if delta < 18 && !keepalive && !all_quiet {
            continue;
        }

        let line = encode_spectrum_line(&levels);
        if link.send_line(&line) {
            emit_music_mirror(&line, true);
            last_levels = levels;
            last_send = Instant::now();
        }
    }
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    ring: Arc<Mutex<AudioRing>>,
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
                if data.is_empty() || channels == 0 {
                    return;
                }
                let mono = data.chunks(channels).map(|frame| {
                    let mut s = 0.0f32;
                    for &sample in frame {
                        s += sample.to_sample::<f32>();
                    }
                    s / channels as f32
                });
                if let Ok(mut g) = ring.lock() {
                    g.push_mono(mono);
                }
            },
            err_fn,
            None,
        )
        .map_err(|e| format!("build_input_stream: {e}"))
}
