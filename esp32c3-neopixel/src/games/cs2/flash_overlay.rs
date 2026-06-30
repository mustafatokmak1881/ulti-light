//! Blinded by flashbang — warm white wash (`CF000`…`CF255`), mirrors smoke overlay flow.

use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use crate::constants::LED_COUNT;
use crate::led_io::write_frame;
use smart_leds::{RGB8, SmartLedsWrite};

static FLASHED_LEVEL: AtomicU8 = AtomicU8::new(0);
static DRIFT: AtomicU32 = AtomicU32::new(0);

pub fn set_level(level: u8) {
    FLASHED_LEVEL.store(level, Ordering::Relaxed);
}

pub fn active() -> bool {
    FLASHED_LEVEL.load(Ordering::Relaxed) > 8
}

/// `CF000`…`CF255` intensity.
pub fn try_parse_line(trimmed: &[u8]) -> bool {
    if trimmed.len() != 5 {
        return false;
    }
    let u = |i| trimmed[i];
    if u(0) != b'C' || (u(1) != b'F' && u(1) != b'f') {
        return false;
    }
    if let Some(level) = parse_digits3(&trimmed[2..5]) {
        set_level(level);
        return true;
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

/// CS2 flash blind — warm bright white (distinct from cool gray smoke).
pub fn render<W>(led: &mut W, _breath: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let level = FLASHED_LEVEL.load(Ordering::Relaxed);
    if level <= 8 {
        return;
    }

    let drift = DRIFT.load(Ordering::Relaxed);
    DRIFT.store(drift.wrapping_add(1), Ordering::Relaxed);
    let lv = level as u16;
    let phase = (drift % 80) as u16;

    let swell = if phase < 40 {
        phase * 6
    } else {
        (80 - phase) * 6
    };

    let wash = (232 + lv * 23 / 255 + swell / 10).min(255) as u8;
    let base_r = wash;
    let base_g = wash.saturating_sub(4);
    let base_b = wash.saturating_sub(18);

    let mut frame = [RGB8::new(base_r, base_g, base_b); LED_COUNT];
    for (i, px) in frame.iter_mut().enumerate() {
        let t = drift.wrapping_add(i as u32 * 37);
        let glare = (t.wrapping_mul(19) % 200) as u8;
        let dim = glare / 6;
        px.r = px.r.saturating_sub(dim / 2);
        px.g = px.g.saturating_sub(dim / 2);
        px.b = px.b.saturating_sub(dim);
    }

    let br = (210 + lv * 45 / 255) as u8;
    write_frame(led, &frame, br);
}
