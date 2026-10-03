//! System-audio reactivity — WASAPI loopback (Windows) via cpal.
//!
//! Captures the default *output* mix, computes a short-window RMS, and sends
//! `m0`…`m255` lines so the ESP idle theme pulses to the music.
//!
//! Runs in a background thread. Game / LCU traffic keeps priority because
//! serial writer + ESP effect dispatcher already preempt idle frames.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};

use crate::link_hub::LinkHub;

/// Global enable switch (default on). Can be toggled later from UI if desired.
static ENABLED: AtomicBool = AtomicBool::new(true);

/// Last level we actually sent (for change detection / rate limiting).
static LAST_SENT: AtomicU8 = AtomicU8::new(0);

/// Silence floor — below this we send 0 and let normal idle pulse resume.
const SILENCE_THRESHOLD: f32 = 0.012;
/// How often we evaluate and (if needed) send a packet.
const TICK_MS: u64 = 45;
/// Minimum level delta to bother sending again (reduces serial spam).
const LEVEL_HYSTERESIS: u8 = 6;
/// Force a keep-alive send even if level is stable (keeps ESP music window alive).
const KEEPALIVE_MS: u64 = 180;

/// Start the music-reactive capture + sender. Non-blocking; returns immediately.
pub fn spawn(link: LinkHub) {
    thread::Builder::new()
        .name("music-react".into())
        .spawn(move || {
            if let Err(e) = run_loop(link) {
                eprintln!("[music] capture stopped: {e}");
            }
        })
        .expect("spawn music-react thread");
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    if !on {
        LAST_SENT.store(0, Ordering::Relaxed);
    }
}

pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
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

    // Shared latest RMS (updated from audio callback, read by sender).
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
    eprintln!("[music] stream running");

    let mut last_send = Instant::now() - Duration::from_secs(1);

    loop {
        thread::sleep(Duration::from_millis(TICK_MS));

        if !ENABLED.load(Ordering::Relaxed) {
            // If disabled, force level 0 once so ESP returns to normal idle.
            if LAST_SENT.load(Ordering::Relaxed) != 0 {
                let _ = link.send_line("m0");
                LAST_SENT.store(0, Ordering::Relaxed);
            }
            continue;
        }

        let level_f = {
            let g = rms.lock().unwrap_or_else(|e| e.into_inner());
            *g
        };

        let level = if level_f < SILENCE_THRESHOLD {
            0u8
        } else {
            // Map roughly-linear RMS into 0–255 with a gentle curve so
            // normal listening volumes already reach mid-high brightness.
            let norm = ((level_f - SILENCE_THRESHOLD) / 0.22).clamp(0.0, 1.0);
            let curved = norm.sqrt(); // more sensitive to quiet music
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
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let channels = config.channels as usize;

    device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                // Interleaved samples → mean-square across all channels.
                if data.is_empty() {
                    return;
                }
                let mut sum = 0.0f32;
                let mut n = 0usize;
                for frame in data.chunks(channels) {
                    let mut s = 0.0f32;
                    for &sample in frame {
                        let v = f32::from_sample(sample);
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

                // Light exponential smoothing so the LED doesn't jitter.
                if let Ok(mut g) = rms.lock() {
                    *g = *g * 0.55 + value * 0.45;
                }
            },
            err_fn,
            None,
        )
        .map_err(|e| format!("build_input_stream: {e}"))
}
