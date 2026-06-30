//! Blinded by flashbang — pure white wash (`CF000`…`CF255`).

use core::sync::atomic::{AtomicU8, Ordering};

use crate::constants::LED_COUNT;
use crate::led_io::write_frame;
use smart_leds::{RGB8, SmartLedsWrite};

static FLASHED_LEVEL: AtomicU8 = AtomicU8::new(0);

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

/// CS2 flash blind — harsh white peak, warm gray afterimage while fading.
pub fn render<W>(led: &mut W, breath: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let level = FLASHED_LEVEL.load(Ordering::Relaxed);
    if level <= 8 {
        return;
    }

    let lv = level as u16;
    let breath = breath as u16;

    // Fade tail: warm cream afterimage (low lv); peak: neutral white.
    let fade = (255 - lv).min(140);
    let warmth = fade * 18 / 140;
    let base = 228 + lv * 27 / 255;
    let harsh = if lv > 170 { (breath % 24) / 12 } else { 0 };
    let soft = breath * 10 / 255;
    let wash = (base + soft).saturating_sub(harsh).min(255) as u8;
    let r = wash;
    let g = wash.saturating_sub((warmth / 3) as u8);
    let b = wash.saturating_sub((warmth / 2) as u8);

    let mut frame = [RGB8::new(r, g, b); LED_COUNT];
    if lv > 200 {
        for px in frame.iter_mut() {
            *px = RGB8::new(255, 255, 255);
        }
    } else {
        for (i, px) in frame.iter_mut().enumerate() {
            let n = ((i as u16 * 3 + breath) % 3) as u8;
            px.r = px.r.saturating_sub(n);
            px.g = px.g.saturating_sub(n);
            px.b = px.b.saturating_sub(n);
        }
    }

    let br = (210 + lv * 45 / 255) as u8;
    write_frame(led, &frame, br);
}
