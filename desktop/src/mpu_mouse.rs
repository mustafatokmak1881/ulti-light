//! Convert MPU6050 motion into relative Windows mouse aim for CS2-style FPS.
//!
//! Tremor comes from both the MPU6050 noise floor and human hand shake, then
//! gets amplified by high sensitivity. We kill it with:
//! 1) soft dead-zone + hysteresis (ignore micro noise)
//! 2) One Euro filter (stable when slow, responsive when flicking)
//! 3) speed curve (precision near center, full gain on flicks)
//!
//! Pitch still uses accel+gyro fusion with a soft physical clamp so looking
//! past the game's vertical limit cannot wind up phantom mouse debt.

use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use crate::device_input::{DeviceEvent, MpuRawSample, Source};

const CALIBRATION_SAMPLES: usize = 180;
const ACCEL_LSB_PER_G: f64 = 16_384.0;
const GYRO_LSB_PER_DPS: f64 = 131.0;

/// Ignore rates below this (°/s) — MPU6050 rest noise + light hand tremor.
const DEAD_ZONE_ENTER_DPS: f64 = 5.5;
/// Must exceed this to leave "still" — stops edge chatter.
const DEAD_ZONE_EXIT_DPS: f64 = 8.0;
/// After soft-deadzone, kill anything under this so residual bias cannot crawl.
const RESIDUAL_GATE_DPS: f64 = 1.2;
/// Yaw gets a fatter gate — constant slow spin is almost always Z bias, not aim.
const YAW_SOFT_DEADZONE_DPS: f64 = 6.0;
const YAW_RESIDUAL_GATE_DPS: f64 = 2.5;
/// If only yaw is "turning" slowly while pitch/roll are quiet, fold it into bias
/// instead of spinning the crosshair. Intentional yaw is faster / has hand noise.
const YAW_CRAWL_ABSORB_DPS: f64 = 10.0;
const BIAS_ADAPT_YAW_CRAWL: f64 = 0.06;

/// Gyro Z → A/D strafe: enter hold above this (°/s after filters).
const STRAFE_ENTER_DPS: f64 = 14.0;
/// Release A/D below this (°/s) — hysteresis vs enter.
const STRAFE_EXIT_DPS: f64 = 8.0;
const VK_A: u16 = 0x41;
const VK_D: u16 = 0x44;
const VK_W: u16 = 0x57;
const VK_S: u16 = 0x53;

/// One Euro: lower min-cutoff = smoother idle aim (more lag on tiny moves).
const DEFAULT_ONE_EURO_MINCUTOFF: f64 = 0.8;
/// One Euro: higher beta = faster catch-up on flicks.
const DEFAULT_ONE_EURO_BETA: f64 = 0.007;
const ONE_EURO_DCUTOFF: f64 = 1.0;

const PITCH_GYRO_WEIGHT: f64 = 0.96;
/// Full-still bias snap (only when the whole IMU is quiet).
const BIAS_ADAPT_STILL: f64 = 0.10;
/// Per-axis slow track while that axis alone is quiet — fights thermal drift
/// without waiting for a full pause (and without poisoning during flicks).
const BIAS_ADAPT_QUIET: f64 = 0.015;
const QUIET_AXIS_DPS: f64 = 2.5;
/// Gyro LSB must stay under this to treat a sample as "held still" for bias snap.
const QUIET_GYRO_LSB: u16 = 400;
const STILL_RECALIB_AFTER: Duration = Duration::from_millis(450);
const STILL_RECALIB_SAMPLES: usize = 40;

/// Tuned for tracking heads, not maximum flick speed. Raise via env if needed.
const DEFAULT_YAW_SENSITIVITY: f64 = 95.0;
const DEFAULT_PITCH_SENSITIVITY: f64 = 120.0;
const DEFAULT_PITCH_SOFT_LIMIT_DEG: f64 = 40.0;

const MAX_PIXELS_PER_SAMPLE: f64 = 500.0;
const USB_PREFERENCE_WINDOW: Duration = Duration::from_millis(500);
/// Hold to freeze aim and realign gun with the in-game view; release to resync.
/// Default VK_V (0x56) — not a default CS2 combat bind. Override with ULTI_LIGHT_MPU_RESYNC_VK.
const DEFAULT_RESYNC_VK: i32 = 0x56; // 'V'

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

fn residual_gate(value: f64, gate: f64) -> f64 {
    if value.abs() < gate {
        0.0
    } else {
        value
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum YawMode {
    /// Look (mouse) + WASD while rotating the gun.
    Hybrid,
    /// WASD only (no mouse look from IMU).
    Ad,
    /// Mouse look only (no WASD).
    Mouse,
}

fn yaw_mode_from_env() -> YawMode {
    match std::env::var("ULTI_LIGHT_MPU_YAW_MODE")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "ad" | "strafe" | "wasd" | "keys" => YawMode::Ad,
        "mouse" | "aim" | "x" => YawMode::Mouse,
        // default + "hybrid" / "both" / empty
        _ => YawMode::Hybrid,
    }
}

/// Digital hold for one axis: negative value → `vk_neg`, positive → `vk_pos`.
struct AxisKeys {
    vk_neg: u16,
    vk_pos: u16,
    neg_down: bool,
    pos_down: bool,
    enter_dps: f64,
    exit_dps: f64,
}

impl AxisKeys {
    fn ad() -> Self {
        Self {
            vk_neg: VK_A,
            vk_pos: VK_D,
            neg_down: false,
            pos_down: false,
            enter_dps: STRAFE_ENTER_DPS,
            exit_dps: STRAFE_EXIT_DPS,
        }
    }

    fn ws() -> Self {
        Self {
            vk_neg: VK_W,
            vk_pos: VK_S,
            neg_down: false,
            pos_down: false,
            enter_dps: STRAFE_ENTER_DPS,
            exit_dps: STRAFE_EXIT_DPS,
        }
    }

    fn release_all(&mut self) {
        if self.neg_down {
            set_key(self.vk_neg, false);
            self.neg_down = false;
        }
        if self.pos_down {
            set_key(self.vk_pos, false);
            self.pos_down = false;
        }
    }

    fn update(&mut self, rate: f64) {
        let held = self.neg_down || self.pos_down;
        let want = if held {
            if rate > self.exit_dps {
                Some(false) // pos
            } else if rate < -self.exit_dps {
                Some(true) // neg
            } else {
                None
            }
        } else if rate > self.enter_dps {
            Some(false)
        } else if rate < -self.enter_dps {
            Some(true)
        } else {
            None
        };

        match want {
            Some(true) => {
                if self.pos_down {
                    set_key(self.vk_pos, false);
                    self.pos_down = false;
                }
                if !self.neg_down {
                    set_key(self.vk_neg, true);
                    self.neg_down = true;
                }
            }
            Some(false) => {
                if self.neg_down {
                    set_key(self.vk_neg, false);
                    self.neg_down = false;
                }
                if !self.pos_down {
                    set_key(self.vk_pos, true);
                    self.pos_down = true;
                }
            }
            None => self.release_all(),
        }
    }
}

struct WasdKeys {
    ad: AxisKeys,
    ws: AxisKeys,
}

impl WasdKeys {
    fn new() -> Self {
        Self {
            ad: AxisKeys::ad(),
            ws: AxisKeys::ws(),
        }
    }

    fn release_all(&mut self) {
        self.ad.release_all();
        self.ws.release_all();
    }
}

/// Slowly pull bias toward raw gyro on axes that are currently quiet.
fn track_quiet_axis_bias(bias: &mut [f64; 3], gyro: [i16; 3]) {
    for axis in 0..3 {
        let dps = (f64::from(gyro[axis]) - bias[axis]) / GYRO_LSB_PER_DPS;
        if dps.abs() < QUIET_AXIS_DPS {
            bias[axis] += BIAS_ADAPT_QUIET * (f64::from(gyro[axis]) - bias[axis]);
        }
    }
}

/// Kill the classic "slowly spins right forever" failure: Z bias that is large
/// enough to look like motion, but pitch/roll are quiet so it isn't a real turn.
fn absorb_yaw_crawl(bias: &mut [f64; 3], gyro: [i16; 3], raw_dps: &mut [f64; 3]) {
    let pitch_roll_quiet =
        raw_dps[0].abs() < DEAD_ZONE_ENTER_DPS && raw_dps[1].abs() < DEAD_ZONE_ENTER_DPS;
    if pitch_roll_quiet && raw_dps[2].abs() < YAW_CRAWL_ABSORB_DPS {
        bias[2] += BIAS_ADAPT_YAW_CRAWL * (f64::from(gyro[2]) - bias[2]);
        raw_dps[2] = (f64::from(gyro[2]) - bias[2]) / GYRO_LSB_PER_DPS;
    }
}

fn gyro_is_quiet(gyro: [i16; 3]) -> bool {
    gyro.iter().all(|value| value.unsigned_abs() < QUIET_GYRO_LSB)
}

fn snap_bias_if_quiet(bias: &mut [f64; 3], gyro: [i16; 3]) -> bool {
    if !gyro_is_quiet(gyro) {
        return false;
    }
    for axis in 0..3 {
        bias[axis] = f64::from(gyro[axis]);
    }
    true
}

/// Precision near rest, full gain on intentional flicks.
fn speed_curve(rate_dps: f64) -> f64 {
    let t = (rate_dps.abs() / 55.0).clamp(0.0, 1.0);
    let s = t * t * (3.0 - 2.0 * t);
    0.25 + 0.75 * s
}

/// Kill cross-axis bleed: yaw turns must not wiggle pitch (and vice versa).
/// This is the main reason horizontal aim felt "shaky" vertically.
fn decouple_axes(yaw: f64, pitch: f64) -> (f64, f64) {
    let ya = yaw.abs();
    let pa = pitch.abs();
    const DOMINANCE: f64 = 1.55;
    const FLOOR: f64 = 4.0; // °/s — below this, treat as noise on the weak axis

    if ya >= pa * DOMINANCE && ya > FLOOR {
        (yaw, 0.0)
    } else if pa >= ya * DOMINANCE && pa > FLOOR {
        (0.0, pitch)
    } else if ya >= pa && ya > 1e-6 {
        let w = (pa / ya).clamp(0.0, 1.0);
        (yaw, pitch * w * w)
    } else if pa > 1e-6 {
        let w = (ya / pa).clamp(0.0, 1.0);
        (yaw * w * w, pitch)
    } else {
        (0.0, 0.0)
    }
}

fn env_f64(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(default)
}

fn accel_pitch_deg(accel: [i16; 3]) -> f64 {
    let ax = f64::from(accel[0]) / ACCEL_LSB_PER_G;
    let ay = f64::from(accel[1]) / ACCEL_LSB_PER_G;
    let az = f64::from(accel[2]) / ACCEL_LSB_PER_G;
    ax.atan2((ay * ay + az * az).sqrt()).to_degrees()
}

/// Casiez et al. One Euro Filter — industry default for pointer jitter.
struct OneEuro {
    min_cutoff: f64,
    beta: f64,
    d_cutoff: f64,
    x_prev: Option<f64>,
    dx_prev: Option<f64>,
}

impl OneEuro {
    fn new(min_cutoff: f64, beta: f64) -> Self {
        Self {
            min_cutoff,
            beta,
            d_cutoff: ONE_EURO_DCUTOFF,
            x_prev: None,
            dx_prev: None,
        }
    }

    fn reset(&mut self) {
        self.x_prev = None;
        self.dx_prev = None;
    }

    fn alpha(cutoff: f64, dt: f64) -> f64 {
        let tau = 1.0 / (2.0 * std::f64::consts::PI * cutoff.max(1e-6));
        1.0 / (1.0 + tau / dt.max(1e-4))
    }

    fn lowpass(prev: f64, x: f64, alpha: f64) -> f64 {
        alpha * x + (1.0 - alpha) * prev
    }

    fn filter(&mut self, x: f64, dt: f64) -> f64 {
        let dx = match self.x_prev {
            Some(prev) => (x - prev) / dt.max(1e-4),
            None => 0.0,
        };
        let edx = match self.dx_prev {
            Some(prev) => Self::lowpass(prev, dx, Self::alpha(self.d_cutoff, dt)),
            None => dx,
        };
        self.dx_prev = Some(edx);

        let cutoff = self.min_cutoff + self.beta * edx.abs();
        let filtered = match self.x_prev {
            Some(prev) => Self::lowpass(prev, x, Self::alpha(cutoff, dt)),
            None => x,
        };
        self.x_prev = Some(filtered);
        filtered
    }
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

        // Keep an absolute pitch estimate honest with accel…
        let integrated = self.fused_deg + gyro_x_dps * dt;
        self.fused_deg =
            PITCH_GYRO_WEIGHT * integrated + (1.0 - PITCH_GYRO_WEIGHT) * accel_pitch;

        // …but never move the mouse from that accel pull. Accel correction was the
        // "slow sink after looking down": fused drifts toward gravity and each tiny
        // correction became dy. Cursor follows gyro only; soft-clamp still applies.
        if gyro_x_dps.abs() < QUIET_AXIS_DPS {
            self.last_effective_deg = self.fused_deg.clamp(-soft_limit, soft_limit);
            return 0.0;
        }

        let proposed = self.last_effective_deg + gyro_x_dps * dt;
        let effective = proposed.clamp(-soft_limit, soft_limit);
        let delta = effective - self.last_effective_deg;
        self.last_effective_deg = effective;
        delta
    }
}

fn run(rx: Receiver<DeviceEvent>) {
    let yaw_sensitivity = env_f64("ULTI_LIGHT_MPU_SENSITIVITY", DEFAULT_YAW_SENSITIVITY);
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
    let one_euro_min = env_f64("ULTI_LIGHT_MPU_SMOOTH", DEFAULT_ONE_EURO_MINCUTOFF);
    let one_euro_beta = env_f64("ULTI_LIGHT_MPU_FLICK", DEFAULT_ONE_EURO_BETA);
    let yaw_mode = yaw_mode_from_env();

    let mut last_sequence = None;
    let mut last_accepted = Instant::now();
    let mut calibration_sum = [0_i64; 3];
    let mut calibration_count = 0usize;
    let mut bias = [0.0_f64; 3];
    let mut fraction_x = 0.0_f64;
    let mut fraction_y = 0.0_f64;
    let mut last_motion = Instant::now();
    let mut received = 0u64;
    let mut moved = 0u64;
    let mut last_usb: Option<Instant> = None;
    let mut active_source: Option<Source> = None;
    let mut fire_down = false;
    let mut wasd = WasdKeys::new();
    let mut pitch = PitchAim::new();
    let mut yaw_euro = OneEuro::new(one_euro_min, one_euro_beta);
    // Pitch gets a lower cutoff (stronger smoothing) — vertical bleed is the common complaint.
    let mut pitch_euro = OneEuro::new((one_euro_min * 1.6).max(1.1), one_euro_beta * 0.7);
    let mut moving = false;

    let mut still_since: Option<Instant> = None;
    let mut still_sum = [0.0_f64; 3];
    let mut still_count = 0usize;
    let mut last_recalib_log = Instant::now()
        .checked_sub(Duration::from_secs(10))
        .unwrap_or_else(Instant::now);
    let mut resync_held = false;
    let mut pending_resync = false;
    let mut last_sample: Option<MpuRawSample> = None;
    let resync_vk = std::env::var("ULTI_LIGHT_MPU_RESYNC_VK")
        .ok()
        .and_then(|value| {
            let value = value.trim();
            if let Some(hex) = value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")) {
                i32::from_str_radix(hex, 16).ok()
            } else if value.len() == 1 {
                Some(value.as_bytes()[0].to_ascii_uppercase() as i32)
            } else {
                value.parse().ok()
            }
        })
        .unwrap_or(DEFAULT_RESYNC_VK);

    eprintln!(
        "[imu] precision aim (yaw {yaw_sensitivity:.0}, pitch {pitch_sensitivity:.0}, smooth {one_euro_min:.2})"
    );
    match yaw_mode {
        YawMode::Hybrid => eprintln!(
            "[imu] move mode=hybrid — mouse look + WASD while aiming (ULTI_LIGHT_MPU_YAW_MODE=mouse|wasd)"
        ),
        YawMode::Ad => eprintln!("[imu] move mode=WASD — keys only, no mouse look from IMU"),
        YawMode::Mouse => eprintln!("[imu] move mode=mouse — look only, no WASD"),
    }
    eprintln!(
        "[imu] hold V (vk=0x{resync_vk:02X}) to freeze aim, align gun to crosshair, release to resync"
    );

    loop {
        let key_down = is_resync_key_down(resync_vk);
        if key_down && !resync_held {
            resync_held = true;
            pending_resync = false;
            fraction_x = 0.0;
            fraction_y = 0.0;
            moving = false;
            yaw_euro.reset();
            pitch_euro.reset();
            wasd.release_all();
            if fire_down {
                fire_down = false;
                set_left_button(false);
            }
            eprintln!("[imu] RESYNC HOLD — aim frozen; match gun to screen, then release V");
        } else if !key_down && resync_held {
            resync_held = false;
            pending_resync = true;
        }

        let event = match rx.recv_timeout(Duration::from_millis(8)) {
            Ok(event) => event,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if pending_resync {
                    if let Some(sample) = last_sample {
                        apply_manual_resync(
                            sample,
                            &mut bias,
                            &mut pitch,
                            &mut yaw_euro,
                            &mut pitch_euro,
                            &mut fraction_x,
                            &mut fraction_y,
                            &mut moving,
                            &mut still_since,
                            &mut still_sum,
                            &mut still_count,
                            pitch_soft_limit,
                        );
                        pending_resync = false;
                    }
                }
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };

        match event {
            DeviceEvent::Fire { pressed, .. } => {
                if resync_held {
                    // Don't inject clicks while the player is realigning.
                    continue;
                }
                if pressed && !fire_down {
                    fire_down = true;
                    set_left_button(true);
                } else if !pressed && fire_down {
                    fire_down = false;
                    set_left_button(false);
                }
            }
            DeviceEvent::Mpu(sample) => {
                last_sample = Some(sample);
                if resync_held {
                    // Do NOT adapt bias while aligning — moving the gun would poison
                    // the zero and cause continuous yaw/pitch crawl after release.
                    // Pitch tracker follows accel only so release lands on the pose.
                    pitch.reset_to_accel(sample.accel, pitch_soft_limit);
                    continue;
                }
                if pending_resync {
                    apply_manual_resync(
                        sample,
                        &mut bias,
                        &mut pitch,
                        &mut yaw_euro,
                        &mut pitch_euro,
                        &mut fraction_x,
                        &mut fraction_y,
                        &mut moving,
                        &mut still_since,
                        &mut still_sum,
                        &mut still_count,
                        pitch_soft_limit,
                    );
                    pending_resync = false;
                }
                handle_mpu_sample(
                    sample,
                    &mut last_usb,
                    &mut active_source,
                    &mut last_sequence,
                    &mut last_accepted,
                    &mut calibration_sum,
                    &mut calibration_count,
                    &mut bias,
                    &mut pitch,
                    &mut yaw_euro,
                    &mut pitch_euro,
                    &mut moving,
                    &mut fraction_x,
                    &mut fraction_y,
                    &mut last_motion,
                    &mut received,
                    &mut moved,
                    &mut still_since,
                    &mut still_sum,
                    &mut still_count,
                    &mut last_recalib_log,
                    &mut wasd,
                    yaw_mode,
                    yaw_sensitivity,
                    pitch_sensitivity,
                    pitch_soft_limit,
                );
            }
        }
    }

    wasd.release_all();
    if fire_down {
        set_left_button(false);
    }
    eprintln!("[imu] mouse thread stopped (transport channel closed)");
}

fn apply_manual_resync(
    sample: MpuRawSample,
    bias: &mut [f64; 3],
    pitch: &mut PitchAim,
    yaw_euro: &mut OneEuro,
    pitch_euro: &mut OneEuro,
    fraction_x: &mut f64,
    fraction_y: &mut f64,
    moving: &mut bool,
    still_since: &mut Option<Instant>,
    still_sum: &mut [f64; 3],
    still_count: &mut usize,
    pitch_soft_limit: f64,
) {
    // Current pose becomes the new "matched to crosshair" zero for pitch/soft-clamp.
    pitch.reset_to_accel(sample.accel, pitch_soft_limit);
    if snap_bias_if_quiet(bias, sample.gyro) {
        eprintln!("[imu] RESYNC RELEASE — aim live (bias snapped, gun quiet)");
    } else {
        // Keep previous good bias; quiet-axis tracker will finish the job.
        eprintln!("[imu] RESYNC RELEASE — aim live (pose synced; hold still a moment for bias)");
    }
    yaw_euro.reset();
    pitch_euro.reset();
    *fraction_x = 0.0;
    *fraction_y = 0.0;
    *moving = false;
    *still_since = None;
    *still_count = 0;
    *still_sum = [0.0; 3];
}

#[cfg(windows)]
fn is_resync_key_down(vk: i32) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    // High bit set => key is currently down.
    unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 }
}

#[cfg(not(windows))]
fn is_resync_key_down(_vk: i32) -> bool {
    false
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
    pitch: &mut PitchAim,
    yaw_euro: &mut OneEuro,
    pitch_euro: &mut OneEuro,
    moving: &mut bool,
    fraction_x: &mut f64,
    fraction_y: &mut f64,
    last_motion: &mut Instant,
    received: &mut u64,
    moved: &mut u64,
    still_since: &mut Option<Instant>,
    still_sum: &mut [f64; 3],
    still_count: &mut usize,
    last_recalib_log: &mut Instant,
    strafe: &mut WasdKeys,
    yaw_mode: YawMode,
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
        *fraction_x = 0.0;
        *fraction_y = 0.0;
        *still_since = None;
        *still_count = 0;
        *still_sum = [0.0; 3];
        *moving = false;
        pitch.ready = false;
        yaw_euro.reset();
        pitch_euro.reset();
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

        if !gravity_plausible || sample.gyro.iter().any(|value| value.unsigned_abs() > 1_200) {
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
            yaw_euro.reset();
            pitch_euro.reset();
            *last_motion = Instant::now();
            eprintln!("[imu] calibrated — precision filters armed");
        }
        return;
    }

    let now = Instant::now();
    let dt = now
        .duration_since(*last_motion)
        .as_secs_f64()
        .clamp(0.005, 0.050);
    *last_motion = now;

    // Thermal drift fix: quietly re-zero each axis that isn't currently rotating.
    track_quiet_axis_bias(bias, sample.gyro);

    let mut raw_dps = [0.0_f64; 3];
    for axis in 0..3 {
        raw_dps[axis] = (f64::from(sample.gyro[axis]) - bias[axis]) / GYRO_LSB_PER_DPS;
    }
    // Fold slow yaw-only spin into Z bias before still/motion decisions.
    absorb_yaw_crawl(bias, sample.gyro, &mut raw_dps);

    let rate_mag = (raw_dps[0] * raw_dps[0]
        + raw_dps[1] * raw_dps[1]
        + raw_dps[2] * raw_dps[2])
        .sqrt();

    // Hysteresis: different thresholds to enter/leave motion.
    // Yaw-only crawl must not keep us "moving" forever (that was the right-spin bug).
    let pitch_roll_mag = (raw_dps[0] * raw_dps[0] + raw_dps[1] * raw_dps[1]).sqrt();
    if *moving {
        if pitch_roll_mag < DEAD_ZONE_ENTER_DPS && raw_dps[2].abs() < YAW_CRAWL_ABSORB_DPS {
            *moving = false;
        } else if rate_mag < DEAD_ZONE_ENTER_DPS {
            *moving = false;
        }
    } else if pitch_roll_mag > DEAD_ZONE_EXIT_DPS || raw_dps[2].abs() > YAW_CRAWL_ABSORB_DPS {
        *moving = true;
    }

    if !*moving {
        let since = still_since.get_or_insert(now);
        for axis in 0..3 {
            bias[axis] += BIAS_ADAPT_STILL * (f64::from(sample.gyro[axis]) - bias[axis]);
            still_sum[axis] += f64::from(sample.gyro[axis]);
        }
        *still_count += 1;
        *fraction_x = 0.0;
        *fraction_y = 0.0;
        yaw_euro.reset();
        pitch_euro.reset();
        strafe.release_all();
        // Hold pitch tracker at accel while still so soft-clamp has no phantom debt,
        // but do not inject mouse — that was the "slow sink" after looking down.
        pitch.reset_to_accel(sample.accel, pitch_soft_limit);

        if since.elapsed() >= STILL_RECALIB_AFTER && *still_count >= STILL_RECALIB_SAMPLES {
            for axis in 0..3 {
                bias[axis] = still_sum[axis] / *still_count as f64;
            }
            *still_sum = [0.0; 3];
            *still_count = 0;
            *since = Instant::now();
            pitch.reset_to_accel(sample.accel, pitch_soft_limit);
            if last_recalib_log.elapsed() > Duration::from_secs(4) {
                eprintln!("[imu] bias+pitch resynced");
                *last_recalib_log = Instant::now();
            }
        }
        return;
    }

    *still_since = None;
    *still_count = 0;
    *still_sum = [0.0; 3];

    let yaw_raw = residual_gate(
        soft_deadzone(-raw_dps[2], YAW_SOFT_DEADZONE_DPS),
        YAW_RESIDUAL_GATE_DPS,
    );
    let yaw = yaw_euro.filter(yaw_raw, dt);

    // Always advance the pitch tracker so soft-clamp state stays honest, but we may
    // discard the mouse delta when yaw dominates (prevents catch-up spikes later).
    let pitch_delta_raw = pitch.update(sample.accel, raw_dps[0], dt, pitch_soft_limit);
    let pitch_rate = pitch_delta_raw / dt.max(1e-4);
    // Pitch needs a fatter dead-zone — hand roll during yaw shows up here.
    let pitch_rate_gated = residual_gate(
        soft_deadzone(-pitch_rate, DEAD_ZONE_ENTER_DPS * 0.95),
        RESIDUAL_GATE_DPS,
    );
    let pitch_rate_f = pitch_euro.filter(pitch_rate_gated, dt);

    let (yaw_out, pitch_out) = decouple_axes(yaw, pitch_rate_f);
    let yaw_out = residual_gate(yaw_out, YAW_RESIDUAL_GATE_DPS);
    let pitch_out = residual_gate(pitch_out, RESIDUAL_GATE_DPS * 0.5);
    let yaw_gain = speed_curve(yaw_out);
    let pitch_gain = speed_curve(pitch_out);

    match yaw_mode {
        YawMode::Ad => {
            // Keys only: yaw→A/D, pitch→W/S (neg pitch_out = look up → W).
            strafe.ad.update(yaw_out);
            strafe.ws.update(pitch_out);
            *fraction_x = 0.0;
            *fraction_y = 0.0;
        }
        YawMode::Mouse => {
            strafe.release_all();
            *fraction_x += yaw_out * dt * yaw_sensitivity * yaw_gain;
            *fraction_y += pitch_out * dt * pitch_sensitivity * pitch_gain;
        }
        YawMode::Hybrid => {
            // Same motion: mouse look + WASD hold.
            strafe.ad.update(yaw_out);
            strafe.ws.update(pitch_out);
            *fraction_x += yaw_out * dt * yaw_sensitivity * yaw_gain;
            *fraction_y += pitch_out * dt * pitch_sensitivity * pitch_gain;
        }
    }

    let mouse_look = matches!(yaw_mode, YawMode::Mouse | YawMode::Hybrid);
    let dx = if mouse_look {
        fraction_x
            .trunc()
            .clamp(-MAX_PIXELS_PER_SAMPLE, MAX_PIXELS_PER_SAMPLE) as i32
    } else {
        0
    };
    let dy = if mouse_look {
        fraction_y
            .trunc()
            .clamp(-MAX_PIXELS_PER_SAMPLE, MAX_PIXELS_PER_SAMPLE) as i32
    } else {
        0
    };
    if mouse_look {
        *fraction_x -= f64::from(dx);
        *fraction_y -= f64::from(dy);
    }

    if dx != 0 || dy != 0 {
        move_mouse(dx, dy);
        *moved += 1;
    }
}

#[cfg(windows)]
fn set_key(vk: u16, down: bool) {
    use std::mem::size_of;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, SendInput,
    };

    let flags = if down {
        Default::default()
    } else {
        KEYEVENTF_KEYUP
    };
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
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
fn set_key(_vk: u16, _down: bool) {}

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
