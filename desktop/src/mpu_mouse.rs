//! Convert MPU6050 angular velocity into relative Windows mouse motion.

use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use crate::device_input::{MpuRawSample, Source};

const CALIBRATION_SAMPLES: usize = 100;
const GYRO_LSB_PER_DPS: f64 = 131.0;
/// Soft dead-zone in °/s — kills hand tremor / gyro bias residual.
const DEAD_ZONE_DPS: f64 = 3.0;
/// Low-pass blend (lower = smoother, slightly less snappy).
const FILTER_ALPHA: f64 = 0.22;
/// Horizontal (yaw) pixels per degree.
const DEFAULT_YAW_SENSITIVITY: f64 = 36.0;
/// Vertical (pitch) is slower on this mount — boost relative to yaw.
const DEFAULT_PITCH_MULTIPLIER: f64 = 2.4;
const MAX_PIXELS_PER_SAMPLE: f64 = 320.0;
/// While USB delivers samples, ignore BLE so the two transports do not fight.
/// If USB goes silent this long, BLE takes over automatically.
const USB_PREFERENCE_WINDOW: Duration = Duration::from_millis(500);

pub(crate) fn start(rx: Receiver<MpuRawSample>) {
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

fn run(rx: Receiver<MpuRawSample>) {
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

    eprintln!(
        "[imu] mouse thread started (yaw {yaw_sensitivity:.1}, pitch {pitch_sensitivity:.1}); keep sensor still"
    );

    while let Ok(sample) = rx.recv() {
        // Prefer USB. Ignore BLE while USB is actively delivering so the two
        // transports do not interleave stale samples and fight each other.
        match sample.source {
            Source::Usb => last_usb = Some(Instant::now()),
            Source::Ble => {
                if last_usb.is_some_and(|t| t.elapsed() < USB_PREFERENCE_WINDOW) {
                    continue;
                }
            }
        }

        // Reset filters/dedup when the driving transport changes (e.g. USB unplugged).
        if active_source != Some(sample.source) {
            eprintln!("[imu] mouse now driven by {}", sample.source.label());
            active_source = Some(sample.source);
            last_sequence = None;
            filtered = [0.0; 3];
            fraction_x = 0.0;
            fraction_y = 0.0;
        }

        received += 1;
        if received == 1 {
            eprintln!("[imu] mouse thread got first sample from transport");
        }

        // Firmware broadcasts over USB and BLE. Sequence filtering prevents
        // moving twice when both transports deliver the same sample.
        if let Some(previous) = last_sequence {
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
                continue;
            }
        }
        last_sequence = Some(sample.sequence);
        last_accepted = Instant::now();

        if calibration_count < CALIBRATION_SAMPLES {
            let accel_squared: i64 = sample
                .accel
                .iter()
                .map(|value| i64::from(*value) * i64::from(*value))
                .sum();
            let gravity_plausible =
                (12_000_i64 * 12_000_i64..=20_000_i64 * 20_000_i64).contains(&accel_squared);

            // Restart calibration if the device is clearly being moved.
            if !gravity_plausible || sample.gyro.iter().any(|value| value.unsigned_abs() > 2_000) {
                calibration_sum = [0; 3];
                calibration_count = 0;
                continue;
            }
            for (sum, value) in calibration_sum.iter_mut().zip(sample.gyro) {
                *sum += i64::from(value);
            }
            calibration_count += 1;
            if calibration_count == CALIBRATION_SAMPLES {
                for axis in 0..3 {
                    bias[axis] = calibration_sum[axis] as f64 / CALIBRATION_SAMPLES as f64;
                }
                last_motion = Instant::now();
                eprintln!(
                    "[imu] calibrated; mouse active (yaw {yaw_sensitivity:.1}, pitch {pitch_sensitivity:.1})"
                );
            }
            continue;
        }

        let now = Instant::now();
        let dt = now
            .duration_since(last_motion)
            .as_secs_f64()
            .clamp(0.005, 0.050);
        last_motion = now;

        for axis in 0..3 {
            let raw_dps = (f64::from(sample.gyro[axis]) - bias[axis]) / GYRO_LSB_PER_DPS;
            // Soft dead-zone before the filter so tremor never enters the LPF.
            let dps = soft_deadzone(raw_dps, DEAD_ZONE_DPS);
            filtered[axis] += FILTER_ALPHA * (dps - filtered[axis]);
            // Second pass after smoothing kills residual crawl/jitter.
            if filtered[axis].abs() < DEAD_ZONE_DPS * 0.35 {
                filtered[axis] = 0.0;
            }
        }

        // Flat mount, labels readable (VCC/GND upright):
        // yaw (Z) → mouse X, pitch (Y) → mouse Y.
        // Negate yaw so turning the gun right moves the cursor right.
        fraction_x += -filtered[2] * dt * yaw_sensitivity;
        fraction_y += filtered[1] * dt * pitch_sensitivity;

        let dx = fraction_x
            .trunc()
            .clamp(-MAX_PIXELS_PER_SAMPLE, MAX_PIXELS_PER_SAMPLE) as i32;
        let dy = fraction_y
            .trunc()
            .clamp(-MAX_PIXELS_PER_SAMPLE, MAX_PIXELS_PER_SAMPLE) as i32;
        fraction_x -= f64::from(dx);
        fraction_y -= f64::from(dy);

        if dx != 0 || dy != 0 {
            move_mouse(dx, dy);
            moved += 1;
            if moved % 50 == 1 {
                eprintln!("[imu] mouse move dx={dx} dy={dy} (moves={moved}, samples={received})");
            }
        }
    }

    eprintln!("[imu] mouse thread stopped (transport channel closed)");
}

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
