//! Convert MPU6050 angular velocity into relative Windows mouse motion.

use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use crate::device_input::{DeviceEvent, MpuRawSample, Source};

const CALIBRATION_SAMPLES: usize = 150;
const GYRO_LSB_PER_DPS: f64 = 131.0;
/// Soft dead-zone in °/s — kills tremor; kept moderate so tiny aim turns still register.
const DEAD_ZONE_DPS: f64 = 3.5;
const FILTER_ALPHA: f64 = 0.20;
/// Continuous bias leak while still (slow, always on).
const BIAS_ADAPT: f64 = 0.04;
/// After this long motionless, snap bias to a fresh resting average (fixes warm drift).
const STILL_RECALIB_AFTER: Duration = Duration::from_millis(450);
const STILL_RECALIB_SAMPLES: usize = 40;
/// Horizontal (yaw / Z) — high gain for gun-like micro turns.
const DEFAULT_YAW_SENSITIVITY: f64 = 110.0;
/// Pitch relative to yaw (absolute pitch ≈ yaw * this).
const DEFAULT_PITCH_MULTIPLIER: f64 = 1.8;
const MAX_PIXELS_PER_SAMPLE: f64 = 500.0;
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

fn run(rx: Receiver<DeviceEvent>) {
    let yaw_sensitivity = std::env::var("ULTI_LIGHT_MPU_SENSITIVITY")
        .ok()
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(DEFAULT_YAW_SENSITIVITY);
    let pitch_multiplier = std::env::var("ULTI_LIGHT_MPU_PITCH_MULT")
        .ok()
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(DEFAULT_PITCH_MULTIPLIER);
    let pitch_sensitivity = yaw_sensitivity * pitch_multiplier;

    let mut last_sequence = None;
    let mut last_accepted = Instant::now();
    let mut calibration_sum = [0_i64; 3];
    let mut calibration_count = 0usize;
    let mut bias = [0.0_f64; 3];
    let mut filtered = [0.0_f64; 3];
    let mut fraction_x = 0.0_f64;
    let mut fraction_y = 0.0_f64;
    let mut last_motion = Instant::now();
    let mut received = 0u64;
    let mut moved = 0u64;
    let mut last_usb: Option<Instant> = None;
    let mut active_source: Option<Source> = None;
    let mut fire_down = false;

    // Online recalibration while the gun is held still.
    let mut still_since: Option<Instant> = None;
    let mut still_sum = [0.0_f64; 3];
    let mut still_count = 0usize;
    let mut last_recalib_log = Instant::now()
        .checked_sub(Duration::from_secs(10))
        .unwrap_or_else(Instant::now);

    eprintln!(
        "[imu] mouse ready (yaw {yaw_sensitivity:.0}, pitch {pitch_sensitivity:.0}); hold still ~3s, then auto-recalib while idle"
    );

    while let Ok(event) = rx.recv() {
        match event {
            DeviceEvent::Fire { pressed, .. } => {
                // USB+BLE both emit UFIR — ignore duplicate same-state events.
                if pressed && !fire_down {
                    fire_down = true;
                    set_left_button(true);
                } else if !pressed && fire_down {
                    fire_down = false;
                    set_left_button(false);
                }
                continue;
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
                    &mut filtered,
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
    filtered: &mut [f64; 3],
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
        *filtered = [0.0; 3];
        *fraction_x = 0.0;
        *fraction_y = 0.0;
        *still_since = None;
        *still_count = 0;
        *still_sum = [0.0; 3];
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
        if (forward == 0 || forward >= half_range) && last_accepted.elapsed() < Duration::from_secs(2)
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
            *last_motion = Instant::now();
            eprintln!(
                "[imu] calibrated; mouse active (yaw {yaw_sensitivity:.0}, pitch {pitch_sensitivity:.0})"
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

    let mut gated = [0.0_f64; 3];
    let mut all_still = true;
    for axis in 0..3 {
        let raw_dps = (f64::from(sample.gyro[axis]) - bias[axis]) / GYRO_LSB_PER_DPS;
        gated[axis] = soft_deadzone(raw_dps, DEAD_ZONE_DPS);
        if gated[axis] != 0.0 {
            all_still = false;
        }
    }

    if all_still {
        let since = still_since.get_or_insert(now);
        for axis in 0..3 {
            bias[axis] += BIAS_ADAPT * (f64::from(sample.gyro[axis]) - bias[axis]);
            filtered[axis] = 0.0;
            still_sum[axis] += f64::from(sample.gyro[axis]);
        }
        *still_count += 1;
        *fraction_x = 0.0;
        *fraction_y = 0.0;

        if since.elapsed() >= STILL_RECALIB_AFTER && *still_count >= STILL_RECALIB_SAMPLES {
            for axis in 0..3 {
                bias[axis] = still_sum[axis] / *still_count as f64;
            }
            *still_sum = [0.0; 3];
            *still_count = 0;
            *since = Instant::now();
            if last_recalib_log.elapsed() > Duration::from_secs(3) {
                eprintln!("[imu] bias auto-refreshed (hold still anytime to recalibrate)");
                *last_recalib_log = Instant::now();
            }
        }
        return;
    }

    *still_since = None;
    *still_count = 0;
    *still_sum = [0.0; 3];

    for axis in 0..3 {
        filtered[axis] += FILTER_ALPHA * (gated[axis] - filtered[axis]);
        if filtered[axis].abs() < DEAD_ZONE_DPS * 0.35 {
            filtered[axis] = 0.0;
        }
    }

    *fraction_x += -filtered[2] * dt * yaw_sensitivity;
    *fraction_y += -filtered[0] * dt * pitch_sensitivity;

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
        if *moved % 80 == 1 {
            eprintln!("[imu] mouse move dx={dx} dy={dy} (moves={}, samples={})", *moved, *received);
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

    // SAFETY: `input` is a fully initialized INPUT_MOUSE structure and the
    // element size passed to Win32 matches the INPUT type.
    unsafe {
        let _ = SendInput(&[input], size_of::<INPUT>() as i32);
    }
}

#[cfg(not(windows))]
fn move_mouse(_dx: i32, _dy: i32) {}
