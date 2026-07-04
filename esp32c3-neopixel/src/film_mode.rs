//! Screen-mirror ambient (`M### ### ###` from desktop film capture).

use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::constants::LED_COUNT;
use crate::led_io::write_frame;
use smart_leds::{RGB8, SmartLedsWrite};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static R: AtomicU8 = AtomicU8::new(0);
static G: AtomicU8 = AtomicU8::new(0);
static B: AtomicU8 = AtomicU8::new(0);

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

fn set_rgb(r: u8, g: u8, b: u8) {
    R.store(r, Ordering::Relaxed);
    G.store(g, Ordering::Relaxed);
    B.store(b, Ordering::Relaxed);
    ACTIVE.store(r | g | b != 0, Ordering::Relaxed);
}

fn parse_digits3(d: &[u8]) -> Option<u8> {
    if d.len() != 3 || !d.iter().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let v = (d[0] - b'0') as u16 * 100 + (d[1] - b'0') as u16 * 10 + (d[2] - b'0') as u16;
    Some(v.min(255) as u8)
}

/// `Mrrrgggbbb` (10 bytes) or `M0` / `M000000000` to disable.
pub fn try_parse_line(trimmed: &[u8]) -> bool {
    if trimmed.is_empty() || trimmed[0] != b'M' {
        return false;
    }
    if trimmed.len() == 2 && trimmed[1] == b'0' {
        set_rgb(0, 0, 0);
        return true;
    }
    if trimmed.len() != 10 {
        return false;
    }
    let (Some(r), Some(g), Some(b)) = (
        parse_digits3(&trimmed[1..4]),
        parse_digits3(&trimmed[4..7]),
        parse_digits3(&trimmed[7..10]),
    ) else {
        return false;
    };
    set_rgb(r, g, b);
    true
}

pub fn render<W>(led: &mut W)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    if !active() {
        return;
    }
    let frame = [
        RGB8::new(
            R.load(Ordering::Relaxed),
            G.load(Ordering::Relaxed),
            B.load(Ordering::Relaxed),
        );
        LED_COUNT
    ];
    write_frame(led, &frame, 255);
}
