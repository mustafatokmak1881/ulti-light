//! C4 planted — accelerating amber/red blink until defuse or explode (`CB` / `CB0`).

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::constants::LED_COUNT;
use crate::led_io::{clear_leds, write_frame};
use smart_leds::{RGB8, SmartLedsWrite};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static TICK: AtomicU32 = AtomicU32::new(0);

pub fn set_active(active: bool) {
    ACTIVE.store(active, Ordering::Relaxed);
    if active {
        TICK.store(0, Ordering::Relaxed);
    }
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// `CB` (2-char via dispatch) or `CB1` on, `CB0` off.
pub fn try_parse_line(trimmed: &[u8]) -> bool {
    if trimmed.len() == 3 {
        let u = |i| trimmed[i];
        if u(0) == b'C' && (u(1) == b'B' || u(1) == b'b') {
            if u(2) == b'1' {
                set_active(true);
                return true;
            }
            if u(2) == b'0' {
                set_active(false);
                return true;
            }
        }
    }
    false
}

pub fn start() {
    set_active(true);
}

/// Accelerating blink — slow at plant, very fast near boom (~40 s C4).
pub fn render<W>(led: &mut W)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let t = TICK.load(Ordering::Relaxed);
    TICK.store(t.wrapping_add(1), Ordering::Relaxed);
    // 45 ticks (~3.1 s) → 3 ticks (~210 ms) half-period at end.
    let period = 45u32.saturating_sub(t / 11).max(3);
    let phase = t % (period * 2);
    let on = phase < period;

    if on {
        let urgency = (45 - period.min(45)) * 5;
        let g = 130u8.saturating_sub(urgency as u8);
        let br = (160 + urgency).min(255) as u8;
        let frame = [RGB8::new(255, g, 8); LED_COUNT];
        write_frame(led, &frame, br);
    } else {
        clear_leds(led);
    }
}
