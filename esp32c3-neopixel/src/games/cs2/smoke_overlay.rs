//! In-smoke ambient — replaces idle while `player.state.smoked` is active (`CU1` / `CU0`).

use core::sync::atomic::{AtomicBool, Ordering};

use crate::constants::LED_COUNT;
use crate::led_io::write_idle_frame;
use smart_leds::{RGB8, SmartLedsWrite};

static IN_SMOKE: AtomicBool = AtomicBool::new(false);

pub fn set_active(active: bool) {
    IN_SMOKE.store(active, Ordering::Relaxed);
}

pub fn active() -> bool {
    IN_SMOKE.load(Ordering::Relaxed)
}

/// `CU1` on, `CU0` off.
pub fn try_parse_line(trimmed: &[u8]) -> bool {
    if trimmed.len() == 3 {
        let u = |i| trimmed[i];
        if u(0) == b'C' && (u(1) == b'U' || u(1) == b'u') {
            set_active(u(2) == b'1');
            return true;
        }
    }
    false
}

/// Gray / white haze — mimics smoked screen (uses idle `Bi` brightness).
pub fn render<W>(led: &mut W, breath: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let t = breath as u16;
    let r = (200 + t * 55 / 255) as u8;
    let g = (205 + t * 50 / 255) as u8;
    let b = (210 + t * 40 / 255) as u8;
    let frame = [RGB8::new(r, g, b); LED_COUNT];
    write_idle_frame(led, &frame, breath);
}
