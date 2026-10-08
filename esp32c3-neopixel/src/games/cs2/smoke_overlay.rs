//! In-smoke ambient — cool rolling fog (`CU000`…`CU255`).
//!
//! Same host-timeout decay as flash: if `CU000` is lost on the wire the fog
//! clears itself instead of locking the ring forever.

use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use embassy_time::Instant;

use crate::constants::LED_COUNT;
use crate::led_io::write_frame;
use smart_leds::{RGB8, SmartLedsWrite};

static SMOKED_LEVEL: AtomicU8 = AtomicU8::new(0);
static DRIFT: AtomicU32 = AtomicU32::new(0);
static LAST_HOST_MS: AtomicU32 = AtomicU32::new(0);
const STALE_MS: u32 = 3_500;
const DECAY_STEP: u8 = 10;

fn now_ms() -> u32 {
    Instant::now().as_millis() as u32
}

pub fn set_level(level: u8) {
    SMOKED_LEVEL.store(level, Ordering::Relaxed);
    LAST_HOST_MS.store(now_ms(), Ordering::Relaxed);
}

pub fn active() -> bool {
    decay_if_stale();
    SMOKED_LEVEL.load(Ordering::Relaxed) > 8
}

/// `CU000`…`CU255` intensity, or legacy `CU0` / `CU1`.
pub fn try_parse_line(trimmed: &[u8]) -> bool {
    if trimmed.len() == 5 {
        let u = |i| trimmed[i];
        if u(0) == b'C' && (u(1) == b'U' || u(1) == b'u') {
            if let Some(level) = parse_digits3(&trimmed[2..5]) {
                set_level(level);
                return true;
            }
        }
    }
    if trimmed.len() == 3 {
        let u = |i| trimmed[i];
        if u(0) == b'C' && (u(1) == b'U' || u(1) == b'u') {
            if u(2) == b'1' {
                set_level(200);
                return true;
            }
            if u(2) == b'0' {
                set_level(0);
                return true;
            }
        }
    }
    false
}

fn parse_digits3(d: &[u8]) -> Option<u8> {
    if d.len() != 3 || !d.iter().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let v = (d[0] - b'0') as u16 * 100 + (d[1] - b'0') as u16 * 10 + (d[2] - b'0') as u16;
    u8::try_from(v).ok()
}

fn decay_if_stale() {
    let level = SMOKED_LEVEL.load(Ordering::Relaxed);
    if level == 0 {
        return;
    }
    let last = LAST_HOST_MS.load(Ordering::Relaxed);
    if last == 0 {
        return;
    }
    let elapsed = now_ms().wrapping_sub(last);
    if elapsed < STALE_MS {
        return;
    }
    let steps = ((elapsed - STALE_MS) / 70).min(30) as u8;
    let drop = DECAY_STEP.saturating_mul(steps.max(1));
    let next = level.saturating_sub(drop);
    if next != level {
        SMOKED_LEVEL.store(next, Ordering::Relaxed);
        if next == 0 || next <= 8 {
            esp_println::println!("[cs2] smoke overlay stale → decay to {next}");
        }
    }
}

/// CS2 smoked screen — cool blue-gray haze with slow rolling fog (distinct from flash white).
pub fn render<W>(led: &mut W, _breath: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    decay_if_stale();
    let level = SMOKED_LEVEL.load(Ordering::Relaxed);
    if level <= 8 {
        return;
    }

    let drift = DRIFT.load(Ordering::Relaxed);
    DRIFT.store(drift.wrapping_add(1), Ordering::Relaxed);
    let lv = level as u16;
    let phase = (drift % 96) as u16;

    // Slow swell (~6.7 s @ 70 ms tick) — not the idle heartbeat pulse.
    let swell = if phase < 48 {
        phase * 5
    } else {
        (96 - phase) * 5
    };

    let wash = (228 + lv * 22 / 255 + swell / 12).min(255) as u8;
    let base_r = wash.saturating_sub(18);
    let base_g = wash.saturating_sub(6);
    let base_b = wash.saturating_add(14).min(255);

    let mut frame = [RGB8::new(base_r, base_g, base_b); LED_COUNT];
    for (i, px) in frame.iter_mut().enumerate() {
        let t = drift.wrapping_add(i as u32 * 41);
        let cloud = (t.wrapping_mul(17) % 256) as u8;
        let wisp = (t.wrapping_mul(29) % 160) as u8;
        let thicken = cloud / 3;
        let thin = wisp / 5;
        px.r = px.r.saturating_sub(thicken).saturating_add(thin / 4);
        px.g = px.g.saturating_sub(thicken / 2).saturating_add(thin / 5);
        px.b = px.b.saturating_sub(thicken / 4);
    }

    let br = (195 + lv * 60 / 255) as u8;
    write_frame(led, &frame, br);
}
