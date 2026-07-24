//! Convert MPU6050 motion into relative Windows mouse aim for CS2-style FPS.
//!
//! Yaw stays gyro-relative (unlimited horizontally in-game).
//! Pitch uses accel+gyro fusion with a soft physical clamp so looking past the
//! game's vertical limit cannot "wind up" phantom mouse debt.

use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use crate::device_input::{DeviceEvent, MpuRawSample, Source};

const CALIBRATION_SAMPLES: usize = 150;
const ACCEL_LSB_PER_G: f64 = 16_384.0;
const GYRO_LSB_PER_DPS: f64 = 131.0;

/// Soft dead-zone in °/s for yaw (and for "still" detection).
const DEAD_ZONE_DPS: f64 = 2.5;
const YAW_FILTER_ALPHA: f64 = 0.28;
/// Gyro trust in complementary pitch filter (higher = snappier, more gyro).
const PITCH_GYRO_WEIGHT: f64 = 0.97;

const BIAS_ADAPT: f64 = 0.05;
const STILL_RECALIB_AFTER: Duration = Duration::from_millis(400);
const STILL_RECALIB_SAMPLES: usize = 35;

/// Horizontal pixels per degree — gun-like micro turns.
const DEFAULT_YAW_SENSITIVITY: f64 = 160.0;
/// Vertical pixels per degree of *effective* (clamped) pitch.
const DEFAULT_PITCH_SENSITIVITY: f64 = 220.0;
/// Physical pitch outside ±this (deg) no longer adds vertical mouse debt.
const DEFAULT_PITCH_SOFT_LIMIT_DEG: f64 = 42.0;

const MAX_PIXELS_PER_SAMPLE: f64 = 650.0;
const USB_PREFERENCE_WINDOW: Duration = Duration::from_millis(500);

pub(crate) fn start(rx: Receiver<DeviceEvent>) {
    thread::Builder::new()
        .name("ulti-mpu-mouse".into())
        .spawn(move || run(rx))
        .expect("MPU mouse thread");
}

fn soft_deadzone(value: f64, dead_zone: f64) -> f64 {
    let magnitude = value.abs();
    if magnitude <= dead_zone {
        0.0
    } else {
        value.signum() * (magnitude - dead_zone)
    }
}

fn env_f64(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(default)
}

/// Absolute pitch from gravity for flat mount (labels readable / VCC·GND upright).
/// Nose-up is positive, matching the previous gyro-X mapping.
fn accel_pitch_deg(accel: [i16; 3]) -> f64 {
    let ax = f64::from(accel[0]) / ACCEL_LSB_PER_G;
    let ay = f64::from(accel[1]) / ACCEL_LSB_PER_G;
    let az = f64::from(accel[2]) / ACCEL_LSB_PER_G;
    // Pitch around X: tip up/down. Use horizontal gravity components for stability.
    ax.atan2((ay * ay + az * az).sqrt()).to_degrees()
}

struct PitchAim {
    fused_deg: f64,
    last_effective_deg: f64,
    ready: bool,
}

impl PitchAim {
    fn new() -> Self {
        Self {
            fused_deg: 0.0,
            last_effective_deg: 0.0,
            ready: false,
        }
    }

    fn reset_to_accel(&mut self, accel: [i16; 3], soft_limit: f64) {
        let pitch = accel_pitch_deg(accel);
        self.fused_deg = pitch;
        self.last_effective_deg = pitch.clamp(-soft_limit, soft_limit);
        self.ready = true;
    }

    /// Returns degrees of *effective* pitch change to apply as mouse (before sensitivity).
    fn update(
        &mut self,
        accel: [i16; 3],
        gyro_x_dps: f64,
        dt: f64,
        soft_limit: f64,
    ) -> f64 {
        let accel_pitch = accel_pitch_deg(accel);
        if !self.ready {
            self.reset_to_accel(accel, soft_limit);
            return 0.0;
        }

        // Complementary filter: gyro for short-term, accel for absolute horizon.
        let integrated = self.fused_deg + gyro_x_dps * dt;
        self.fused_deg =
            PITCH_GYRO_WEIGHT * integrated + (1.0 - PITCH_GYRO_WEIGHT) * accel_pitch;

        let effective = self.fused_deg.clamp(-soft_limit, soft_limit);
        let delta = effective - self.last_effective_deg;
        self.last_effective_deg = effective;
        delta
    }
}

fn run(rx: Receiver<DeviceEvent>) {
    let yaw_sensitivity = env_f64("ULTI_LIGHT_MPU_SENSITIVITY", DEFAULT_YAW_SENSITIVITY);
    // Prefer dedicated pitch sens; fall back to legacy multiplier if set alone.
    let pitch_sensitivity = std::env::var("ULTI_LIGHT_MPU_PITCH_SENS")
        .ok()
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .or_else(|| {
            std::env::var("ULTI_LIGHT_MPU_PITCH_MULT")
                .ok()
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite() && *value > 0.0)
                .map(|mult| yaw_sensitivity * mult)
        })
        .unwrap_or(DEFAULT_PITCH_SENSITIVITY);
    let pitch_soft_limit = env_f64("ULTI_LIGHT_MPU_PITCH_LIMIT", DEFAULT_PITCH_SOFT_LIMIT_DEG);

    let mut last_sequence = None;
    let mut last_accepted = Instant::now();
    let mut calibration_sum = [0_i64; 3];
    let mut calibration_count = 0usize;
    let mut bias = [0.0_f64; 3];
    let mut yaw_filtered = 0.0_f64;
    let mut fraction_x = 0.0_f64;
    let mut fraction_y = 0.0_f64;
    let mut last_motion = Instant::now();
    let mut received = 0u64;
    let mut moved = 0u64;
    let mut last_usb: Option<Instant> = None;
    let mut active_source: Option<Source> = None;
    let mut fire_down = false;
    let mut pitch = PitchAim::new();

    let mut still_since: Option<Instant> = None;
    let mut still_sum = [0.0_f64; 3];
    let mut still_count = 0usize;
    let mut last_recalib_log = Instant::now()
        .checked_sub(Duration::from_secs(10))
        .unwrap_or_else(Instant::now);

    eprintln!(
        "[imu] aim ready (yaw {yaw_sensitivity:.0} px/deg, pitch {pitch_sensitivity:.0} px/deg, soft-limit ±{pitch_soft_limit:.0}°)"
    );
    eprintln!(
        "[imu] tip: hold still ~0.4s anytime to refresh gyro bias + resync pitch (fixes clamp drift)"
    );

    while let Ok(event) = rx.recv() {
        match event {
            DeviceEvent::Fire { pressed, .. } => {
                if pressed && !fire_down {
                    fire_down = true;
                    set_left_button(true);
                } else if !pressed && fire_down {
                    fire_down = false;
                    set_left_button(false);
                }
            }
            DeviceEvent::Mpu(sample) => {
                handle_mpu_sample(
                    sample,
                    &mut last_usb,
                    &mut active_source,
                    &mut last_sequence,
                    &mut last_accepted,
                    &mut calibration_sum,
                    &mut calibration_count,
                    &mut bias,
                    &mut yaw_filtered,
                    &mut pitch,
                    &mut fraction_x,
                    &mut fraction_y,
                    &mut last_motion,
                    &mut received,
                    &mut moved,
                    &mut still_since,
                    &mut still_sum,
                    &mut still_count,
                    &mut last_recalib_log,
                    yaw_sensitivity,
                    pitch_sensitivity,
                    pitch_soft_limit,
                );
            }
        }
    }

    if fire_down {
        set_left_button(false);
    }
    eprintln!("[imu] mouse thread stopped (transport channel closed)");
}

fn handle_mpu_sample(
    sample: MpuRawSample,
    last_usb: &mut Option<Instant>,
    active_source: &mut Option<Source>,
    last_sequence: &mut Option<u32>,
    last_accepted: &mut Instant,
    calibration_sum: &mut [i64; 3],
    calibration_count: &mut usize,
    bias: &mut [f64; 3],
    yaw_filtered: &mut f64,
    pitch: &mut PitchAim,
    fraction_x: &mut f64,
    fraction_y: &mut f64,
    last_motion: &mut Instant,
    received: &mut u64,
    moved: &mut u64,
    still_since: &mut Option<Instant>,
    still_sum: &mut [f64; 3],
    still_count: &mut usize,
    last_recalib_log: &mut Instant,
    yaw_sensitivity: f64,
    pitch_sensitivity: f64,
    pitch_soft_limit: f64,
) {
    match sample.source {
        Source::Usb => *last_usb = Some(Instant::now()),
        Source::Ble => {
            if last_usb.is_some_and(|t| t.elapsed() < USB_PREFERENCE_WINDOW) {
                return;
            }
        }
    }

    if *active_source != Some(sample.source) {
        eprintln!("[imu] mouse now driven by {}", sample.source.label());
        *active_source = Some(sample.source);
        *last_sequence = None;
        *yaw_filtered = 0.0;
        *fraction_x = 0.0;
        *fraction_y = 0.0;
        *still_since = None;
        *still_count = 0;
        *still_sum = [0.0; 3];
        pitch.ready = false;
    }

    *received += 1;

    if let Some(previous) = *last_sequence {
        let (forward, half_range) = match sample.source {
            Source::Usb => (sample.sequence.wrapping_sub(previous), u32::MAX / 2),
            Source::Ble => (
                (sample.sequence as u16).wrapping_sub(previous as u16) as u32,
                u16::MAX as u32 / 2,
            ),
        };
        if (forward == 0 || forward >= half_range)
            && last_accepted.elapsed() < Duration::from_secs(2)
        {
            return;
        }
    }
    *last_sequence = Some(sample.sequence);
    *last_accepted = Instant::now();

    if *calibration_count < CALIBRATION_SAMPLES {
        let accel_squared: i64 = sample
            .accel
            .iter()
            .map(|value| i64::from(*value) * i64::from(*value))
            .sum();
        let gravity_plausible =
            (12_000_i64 * 12_000_i64..=20_000_i64 * 20_000_i64).contains(&accel_squared);

        if !gravity_plausible || sample.gyro.iter().any(|value| value.unsigned_abs() > 1_500) {
            *calibration_sum = [0; 3];
            *calibration_count = 0;
            return;
        }
        for (sum, value) in calibration_sum.iter_mut().zip(sample.gyro) {
            *sum += i64::from(value);
        }
        *calibration_count += 1;
        if *calibration_count == CALIBRATION_SAMPLES {
            for axis in 0..3 {
                bias[axis] = calibration_sum[axis] as f64 / CALIBRATION_SAMPLES as f64;
            }
            pitch.reset_to_accel(sample.accel, pitch_soft_limit);
            *last_motion = Instant::now();
            eprintln!(
                "[imu] calibrated; soft pitch clamp ±{pitch_soft_limit:.0}° (yaw {yaw_sensitivity:.0}, pitch {pitch_sensitivity:.0})"
            );
        }
        return;
    }

    let now = Instant::now();
    let dt = now
        .duration_since(*last_motion)
        .as_secs_f64()
        .clamp(0.005, 0.050);
    *last_motion = now;

    let mut raw_dps = [0.0_f64; 3];
    let mut gated = [0.0_f64; 3];
    let mut all_still = true;
    for axis in 0..3 {
        raw_dps[axis] = (f64::from(sample.gyro[axis]) - bias[axis]) / GYRO_LSB_PER_DPS;
        gated[axis] = soft_deadzone(raw_dps[axis], DEAD_ZONE_DPS);
        if gated[axis] != 0.0 {
            all_still = false;
        }
    }

    if all_still {
        let since = still_since.get_or_insert(now);
        for axis in 0..3 {
            bias[axis] += BIAS_ADAPT * (f64::from(sample.gyro[axis]) - bias[axis]);
            still_sum[axis] += f64::from(sample.gyro[axis]);
        }
        *yaw_filtered = 0.0;
        *still_count += 1;
        *fraction_x = 0.0;
        *fraction_y = 0.0;
        // Gravity wins while idle — keeps pitch tracker aligned without sending mouse.
        pitch.reset_to_accel(sample.accel, pitch_soft_limit);

        if since.elapsed() >= STILL_RECALIB_AFTER && *still_count >= STILL_RECALIB_SAMPLES {
            for axis in 0..3 {
                bias[axis] = still_sum[axis] / *still_count as f64;
            }
            *still_sum = [0.0; 3];
            *still_count = 0;
            *since = Instant::now();
            pitch.reset_to_accel(sample.accel, pitch_soft_limit);
            if last_recalib_log.elapsed() > Duration::from_secs(3) {
                eprintln!("[imu] bias+pitch resynced (hold still anytime)");
                *last_recalib_log = Instant::now();
            }
        }
        return;
    }

    *still_since = None;
    *still_count = 0;
    *still_sum = [0.0; 3];

    *yaw_filtered += YAW_FILTER_ALPHA * (gated[2] - *yaw_filtered);
    if yaw_filtered.abs() < DEAD_ZONE_DPS * 0.3 {
        *yaw_filtered = 0.0;
    }

    // Yaw: relative gyro. Pitch: fused absolute with soft clamp (no wind-up past game limit).
    *fraction_x += -*yaw_filtered * dt * yaw_sensitivity;
    let pitch_delta_deg = pitch.update(sample.accel, raw_dps[0], dt, pitch_soft_limit);
    // Same sign as before: nose up → cursor up (negative Windows dy).
    *fraction_y += -pitch_delta_deg * pitch_sensitivity;

    let dx = fraction_x
        .trunc()
        .clamp(-MAX_PIXELS_PER_SAMPLE, MAX_PIXELS_PER_SAMPLE) as i32;
    let dy = fraction_y
        .trunc()
        .clamp(-MAX_PIXELS_PER_SAMPLE, MAX_PIXELS_PER_SAMPLE) as i32;
    *fraction_x -= f64::from(dx);
    *fraction_y -= f64::from(dy);

    if dx != 0 || dy != 0 {
        move_mouse(dx, dy);
        *moved += 1;
        if *moved % 100 == 1 {
            eprintln!(
                "[imu] move dx={dx} dy={dy} pitch={:.1}° eff={:.1}°",
                pitch.fused_deg, pitch.last_effective_deg
            );
        }
    }
}

#[cfg(windows)]
fn set_left_button(down: bool) {
    use std::mem::size_of;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
        SendInput,
    };

    let flags = if down {
        MOUSEEVENTF_LEFTDOWN
    } else {
        MOUSEEVENTF_LEFTUP
    };
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    unsafe {
        let _ = SendInput(&[input], size_of::<INPUT>() as i32);
    }
}

#[cfg(not(windows))]
fn set_left_button(_down: bool) {}

#[cfg(windows)]
fn move_mouse(dx: i32, dy: i32) {
    use std::mem::size_of;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput,
    };

    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                dwFlags: MOUSEEVENTF_MOVE,
                ..Default::default()
            },
        },
    };
    unsafe {
        let _ = SendInput(&[input], size_of::<INPUT>() as i32);
    }
}

#[cfg(not(windows))]
fn move_mouse(_dx: i32, _dy: i32) {}
