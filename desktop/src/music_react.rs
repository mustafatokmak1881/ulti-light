//! System-audio visualizer — WASAPI loopback (Windows) via cpal.
//!
//! Real FFT spectrum → 12 LED bands, packed as **4-bit** binary frame
//! for minimal wire traffic and near-zero latency.
//!
//! Wire format (binary, 10 bytes total, no CR/LF):
//!   [0x02] [0x4D] [seq_hi] [seq_lo] [6 bytes packed 4-bit levels]
//!
//! Each nibble = 0..15 intensity (ESP expands ×17 → 0..255).
//! Sequence number allows ESP to drop stale frames on BLE/WiFi reordering.
//!
//! Modes:
//! - **Auto**  — spectrum only when no recent LoL/CS2 activity
//! - **Game**  — never
//! - **Music** — always
//! - **Off**   — never

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};
use parking_lot::Mutex;
use realfft::num_complex::Complex;
use realfft::RealFftPlanner;
use serde::{Deserialize, Serialize};

use crate::link_hub::LinkHub;
use crate::led_mirror::{mirror_event, LedMirrorEvent};

type MirrorHook = std::sync::Arc<dyn Fn(LedMirrorEvent) + Send + Sync>;
static MIRROR: std::sync::Mutex<Option<MirrorHook>> = std::sync::Mutex::new(None);

pub fn set_mirror_hook(hook: Option<MirrorHook>) {
    if let Ok(mut g) = MIRROR.lock() {
        *g = hook;
    }
}

fn emit_music_mirror_levels(levels4: &[u8; LED_BANDS], sent: bool) {
    if !sent {
        return;
    }
    let mut full = [0u8; LED_BANDS];
    for i in 0..LED_BANDS {
        full[i] = levels4[i].saturating_mul(17);
    }
    let line = encode_legacy_hex(&full);
    if let Ok(g) = MIRROR.lock() {
        if let Some(ref hook) = *g {
            hook(mirror_event(&line, true, 1));
        }
    }
}

const LED_BANDS: usize = 12;
const GAME_HOLD_SECS: u64 = 18;

const FFT_N: usize = 512;
const TICK_MS_USB: u64 = 8;
const TICK_MS_BLE: u64 = 12;
const KEEPALIVE_MS_USB: u64 = 50;
const SILENCE_FLOOR: f32 = 0.006;
/// Number of silence frames to burst when music ends or mode changes.
/// BLE can drop packets; repeating ensures ESP exits music mode promptly.
const SILENCE_BURST_COUNT: usize = 3;
/// While music is allowed but audio is quiet, still poke the ESP often enough
/// that `STALE_SUPPRESS_MS` (4s) never releases Ls1 back to ambient idle.
const QUIET_HOST_KEEPALIVE_MS: u64 = 1500;
/// Re-assert Ls1 (or Ls0) while suppress must stay on — must be < ESP STALE_SUPPRESS_MS.
const SUPPRESS_RESYNC_MS: u64 = 2000;

const BIN_STX: u8 = 0x02;
const BIN_M: u8 = 0x4D;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LedMode {
    Auto,
    Game,
    Music,
    Idle,
}

impl LedMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Game => "game",
            Self::Music => "music",
            Self::Idle => "idle",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "game" => Self::Game,
            "music" => Self::Music,
            "idle" | "off" => Self::Idle,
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
        3 => LedMode::Idle,
        _ => LedMode::Auto,
    }
}

fn mode_to_u8(m: LedMode) -> u8 {
    match m {
        LedMode::Auto => 0,
        LedMode::Game => 1,
        LedMode::Music => 2,
        LedMode::Idle => 3,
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
        LedMode::Music => true,
        LedMode::Auto => !game_is_active(),
        LedMode::Game | LedMode::Idle => false,
    }
}

pub fn game_allowed() -> bool {
    match get_mode() {
        LedMode::Game | LedMode::Auto => true,
        LedMode::Music | LedMode::Idle => false,
    }
}

pub fn idle_ambient_allowed() -> bool {
    match get_mode() {
        LedMode::Auto | LedMode::Idle => true,
        LedMode::Game | LedMode::Music => false,
    }
}

pub fn idle_suppress_wire_line() -> &'static str {
    if idle_ambient_allowed() {
        "Ls0"
    } else {
        "Ls1"
    }
}

struct AudioRing {
    buf: Vec<f32>,
    write: usize,
    capacity: usize,
    filled: bool,
}

impl AudioRing {
    fn new(capacity: usize) -> Self {
        Self {
            buf: vec![0.0; capacity],
            write: 0,
            capacity,
            filled: false,
        }
    }

    fn push_mono(&mut self, samples: impl Iterator<Item = f32>) {
        for s in samples {
            self.buf[self.write] = s;
            self.write += 1;
            if self.write >= self.capacity {
                self.write = 0;
                self.filled = true;
            }
        }
    }

    fn snapshot(&self, out: &mut [f32; FFT_N]) -> bool {
        if !self.filled && self.write < FFT_N {
            return false;
        }
        let start = if self.write >= FFT_N {
            self.write - FFT_N
        } else {
            self.capacity - (FFT_N - self.write)
        };
        for i in 0..FFT_N {
            let idx = (start + i) % self.capacity;
            out[i] = self.buf[idx];
        }
        true
    }
}

const BAND_FREQS: [f32; LED_BANDS] = [
    60.0, 100.0, 160.0, 250.0, 400.0, 630.0, 1000.0, 1600.0, 2500.0, 4000.0, 6300.0, 10000.0,
];

fn spectrum_from_fft(
    spectrum: &[Complex<f32>],
    sample_rate: u32,
) -> [f32; LED_BANDS] {
    let sr = sample_rate.max(8000) as f32;
    let n = FFT_N as f32;
    let mut bands = [0.0f32; LED_BANDS];
    let half = spectrum.len().min(FFT_N / 2);

    for (bi, &freq) in BAND_FREQS.iter().enumerate() {
        let k = (freq * n / sr).round() as usize;
        let k = k.clamp(1, half.saturating_sub(1));
        let radius = if bi < 3 { 3usize } else if bi < 8 { 2 } else { 1 };
        let lo = k.saturating_sub(radius);
        let hi = (k + radius).min(half - 1);
        let mut sum = 0.0f32;
        let mut cnt = 0u32;
        for i in lo..=hi {
            let c = spectrum[i];
            sum += (c.re * c.re + c.im * c.im).sqrt();
            cnt += 1;
        }
        bands[bi] = if cnt > 0 { sum / cnt as f32 } else { 0.0 };
    }
    bands
}

fn samples_to_vu4(samples: &[f32; FFT_N]) -> u8 {
    let mut e = 0.0f32;
    for &s in samples {
        e += s * s;
    }
    let rms = (e / FFT_N as f32).sqrt();
    if rms < SILENCE_FLOOR {
        return 0;
    }
    let n = ((rms - SILENCE_FLOOR) / 0.30).clamp(0.0, 1.0);
    let n = n.powf(1.25);
    (n * 15.0).round().min(15.0) as u8
}

fn bands_to_levels4(bands: &[f32; LED_BANDS], vu: u8) -> [u8; LED_BANDS] {
    if vu == 0 {
        return [0u8; LED_BANDS];
    }
    let mut peak = SILENCE_FLOOR;
    for &b in bands {
        if b > peak {
            peak = b;
        }
    }
    if peak < SILENCE_FLOOR {
        return [vu; LED_BANDS];
    }

    let mut levels = [0u8; LED_BANDS];
    for (i, &b) in bands.iter().enumerate() {
        let rel = (b / peak).clamp(0.0, 1.0);
        let shape = 0.35 + 0.65 * rel;
        let v = (vu as f32 * shape).round().min(15.0) as u8;
        levels[i] = if v == 0 && vu > 0 { 1 } else { v };
    }
    if let Some(m) = levels.iter_mut().max() {
        *m = (*m).max(vu);
    }
    levels
}

fn pack_4bit(levels: &[u8; LED_BANDS]) -> [u8; 6] {
    let mut out = [0u8; 6];
    for i in 0..6 {
        let hi = levels[i * 2] & 0x0F;
        let lo = levels[i * 2 + 1] & 0x0F;
        out[i] = (hi << 4) | lo;
    }
    out
}

/// 10-byte binary frame: [STX] [M] [seq_hi] [seq_lo] [6 × 4-bit packed]
fn encode_binary_frame(levels4: &[u8; LED_BANDS], seq: u16) -> [u8; 10] {
    let packed = pack_4bit(levels4);
    [
        BIN_STX,
        BIN_M,
        (seq >> 8) as u8,
        (seq & 0xFF) as u8,
        packed[0],
        packed[1],
        packed[2],
        packed[3],
        packed[4],
        packed[5],
    ]
}

fn encode_legacy_hex(levels: &[u8; LED_BANDS]) -> String {
    let mut s = String::with_capacity(1 + LED_BANDS * 2);
    s.push('M');
    for &l in levels {
        s.push(core::char::from_digit((l >> 4) as u32, 16).unwrap_or('0'));
        s.push(core::char::from_digit((l & 0x0f) as u32, 16).unwrap_or('0'));
    }
    s
}

fn levels_delta4(a: &[u8; LED_BANDS], b: &[u8; LED_BANDS]) -> u32 {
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


fn device_name(dev: &cpal::Device) -> String {
    dev.name().unwrap_or_else(|_| "<unknown>".into())
}

fn open_capture_stream(
    device: &cpal::Device,
    ring: Arc<Mutex<AudioRing>>,
) -> Result<(cpal::Stream, u32, String), String> {
    let name = device_name(device);
    let config = device
        .default_output_config()
        .map_err(|e| format!("default_output_config ({name}): {e}"))?;
    let sample_rate = config.sample_rate().0;
    let sample_format = config.sample_format();

    let mut stream_config: cpal::StreamConfig = config.clone().into();
    let target_buf = (sample_rate as u32 / 150).max(128);
    stream_config.buffer_size = cpal::BufferSize::Fixed(target_buf);

    let err_fn = |e| eprintln!("[music] stream error: {e}");

    let try_build = |cfg: &cpal::StreamConfig| -> Result<cpal::Stream, String> {
        match sample_format {
            cpal::SampleFormat::F32 => build_stream::<f32>(device, cfg, ring.clone(), err_fn),
            cpal::SampleFormat::I16 => build_stream::<i16>(device, cfg, ring.clone(), err_fn),
            cpal::SampleFormat::U16 => build_stream::<u16>(device, cfg, ring.clone(), err_fn),
            other => Err(format!("unsupported sample format: {other:?}")),
        }
    };

    let stream = match try_build(&stream_config) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[music] Fixed buffer failed ({e}), using default buffer");
            let fallback: cpal::StreamConfig = config.into();
            try_build(&fallback)?
        }
    };
    stream.play().map_err(|e| format!("play ({name}): {e}"))?;
    Ok((stream, sample_rate, name))
}

fn run_loop(link: LinkHub) -> Result<(), String> {
    let host = cpal::default_host();
    let ring_cap = FFT_N * 4;
    let ring = Arc::new(Mutex::new(AudioRing::new(ring_cap)));

    let mut planner = RealFftPlanner::<f32>::new();
    let r2c = planner.plan_fft_forward(FFT_N);
    let mut indata = r2c.make_input_vec();
    let mut spectrum = r2c.make_output_vec();
    let mut window = [0.0f32; FFT_N];
    for i in 0..FFT_N {
        window[i] = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT_N as f32).cos();
    }

    let mut last_send = Instant::now() - Duration::from_secs(1);
    let mut last_sent = [0u8; LED_BANDS];
    let mut was_allowed = true;
    let silence = [0u8; LED_BANDS];
    let mut time_samples = [0.0f32; FFT_N];
    let mut music_seq: u16 = 0;

    loop {
        let device = loop {
            match host.default_output_device() {
                Some(d) => break d,
                None => {
                    eprintln!("[music] no default output device — retry in 2s");
                    thread::sleep(Duration::from_secs(2));
                }
            }
        };

        let (stream, sample_rate, name) = match open_capture_stream(&device, ring.clone()) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("[music] open failed: {e} — retry in 2s");
                thread::sleep(Duration::from_secs(2));
                continue;
            }
        };

        eprintln!(
            "[music] loopback on \"{name}\" @ {sample_rate} Hz | tick usb/{}ms ble/{}ms",
            TICK_MS_USB, TICK_MS_BLE
        );

        let mut last_device_check = Instant::now();
        let mut last_state_resync = Instant::now() - Duration::from_secs(30);
        let mut last_usb_count = if link.is_connected() { 1 } else { 0 };
        loop {
            // Runtime path is USB/WiFi only — always near-realtime ticks.
            let on_ble = false;
            let tick_ms = TICK_MS_USB;
            let keepalive_ms = KEEPALIVE_MS_USB;
            let min_delta = 1u32;
            let min_interval_ms = 0u64;

            thread::sleep(Duration::from_millis(tick_ms));

            // Re-push mode when a WiFi device appears (full resync).
            // Theme only on discovery — repeated `iN` would hit ESP flash save path.
            // While Game/Music mode holds Ls1, re-assert suppress every SUPPRESS_RESYNC_MS
            // so ESP STALE_SUPPRESS_MS (4s) cannot fall back to ambient idle.
            let usb_n = if link.is_connected() { 1 } else { 0 };
            let wifi_grew = usb_n > last_usb_count;
            last_usb_count = usb_n;
            let wifi_n = usb_n;
            let need_suppress = !idle_ambient_allowed();
            if link.is_connected() && wifi_grew {
                last_state_resync = Instant::now();
                let _ = link.send_line_reliable(idle_suppress_wire_line());
                let _ = link.send_line_reliable(&crate::idle_theme::wire_line_for(
                    crate::idle_theme::get(),
                ));
                eprintln!("[music] full state resync after WiFi discovery (n={wifi_n})");
            } else if link.is_connected()
                && last_state_resync.elapsed()
                    >= Duration::from_millis(if need_suppress {
                        SUPPRESS_RESYNC_MS
                    } else {
                        45_000
                    })
            {
                last_state_resync = Instant::now();
                let _ = link.send_line_reliable(idle_suppress_wire_line());
            }

            if last_device_check.elapsed() >= Duration::from_millis(800) {
                last_device_check = Instant::now();
                let changed = match host.default_output_device() {
                    None => true,
                    Some(cur) => device_name(&cur) != name,
                };
                if changed {
                    eprintln!("[music] default output changed — switching capture");
                    break;
                }
            }

            let allowed = music_allowed();
            if !allowed {
                if was_allowed || last_sent != silence {
                    // Burst silence frames to ensure ESP exits music mode over lossy BLE
                    for _ in 0..SILENCE_BURST_COUNT {
                        let frame = encode_binary_frame(&silence, music_seq);
                        music_seq = music_seq.wrapping_add(1);
                        if link.send_raw(&frame) {
                            emit_music_mirror_levels(&silence, true);
                        }
                    }
                    last_sent = silence;
                    last_send = Instant::now();
                }
                was_allowed = false;
                continue;
            }
            was_allowed = true;

            {
                let g = ring.lock();
                if !g.snapshot(&mut time_samples) {
                    continue;
                }
            }

            for i in 0..FFT_N {
                indata[i] = time_samples[i] * window[i];
            }
            if r2c.process(&mut indata, &mut spectrum).is_err() {
                continue;
            }

            let vu = samples_to_vu4(&time_samples);
            let bands = spectrum_from_fft(&spectrum, sample_rate);
            let levels = bands_to_levels4(&bands, vu);

            let all_quiet = vu == 0 || levels.iter().all(|&l| l == 0);

            if all_quiet {
                let need_burst = last_sent.iter().any(|&l| l != 0);
                let need_host_ping =
                    last_send.elapsed() >= Duration::from_millis(QUIET_HOST_KEEPALIVE_MS);
                if need_burst || need_host_ping {
                    // Burst on edge; single frame on keepalive so ESP note_host_activity
                    // keeps Ls1 from auto-releasing to ambient idle (Music/Game modes).
                    let n = if need_burst { SILENCE_BURST_COUNT } else { 1 };
                    for _ in 0..n {
                        let frame = encode_binary_frame(&silence, music_seq);
                        music_seq = music_seq.wrapping_add(1);
                        if link.send_raw(&frame) {
                            emit_music_mirror_levels(&silence, true);
                        } else {
                            // UDP failed — TCP legacy silence so suppress still sees traffic.
                            let _ = link.send_line("m0");
                        }
                    }
                    last_sent = silence;
                    last_send = Instant::now();
                }
                continue;
            }

            let delta = levels_delta4(&levels, &last_sent);
            let mut bass_delta = 0u32;
            for i in 0..3.min(LED_BANDS) {
                bass_delta += (levels[i] as i16 - last_sent[i] as i16).unsigned_abs() as u32;
            }
            let bass_hit = on_ble && bass_delta >= 2;
            let keepalive = last_send.elapsed() >= Duration::from_millis(keepalive_ms);

            if delta < min_delta && !bass_hit && !keepalive {
                continue;
            }
            if min_interval_ms > 0
                && !bass_hit
                && last_send.elapsed() < Duration::from_millis(min_interval_ms)
            {
                continue;
            }

            let frame = encode_binary_frame(&levels, music_seq);
            music_seq = music_seq.wrapping_add(1);
            let mut sent = link.send_raw(&frame);
            if !sent {
                // UDP music path failed (filter / no route) — drive spectrum over TCP control.
                let hex = encode_legacy_hex(&levels.map(|l| l.saturating_mul(17)));
                sent = link.send_line(&hex);
            }
            if sent {
                emit_music_mirror_levels(&levels, true);
                last_sent = levels;
                last_send = Instant::now();
            }
        }

        drop(stream);
        {
            let mut g = ring.lock();
            *g = AudioRing::new(ring_cap);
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
                ring.lock().push_mono(mono);
            },
            err_fn,
            None,
        )
        .map_err(|e| format!("build_input_stream: {e}"))
}
