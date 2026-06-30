//! C4 planted — blink synced to GSI bomb countdown (`CB` / `CB0` / `CB001`…`CB040`).

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use crate::constants::LED_COUNT;
use crate::led_io::{clear_leds, write_frame};
use smart_leds::{RGB8, SmartLedsWrite};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static TICK: AtomicU32 = AtomicU32::new(0);
static COUNTDOWN_SECS: AtomicU8 = AtomicU8::new(40);

pub fn set_active(active: bool) {
    ACTIVE.store(active, Ordering::Relaxed);
    if active {
        TICK.store(0, Ordering::Relaxed);
    } else {
        COUNTDOWN_SECS.store(40, Ordering::Relaxed);
    }
}

pub fn set_countdown_secs(secs: u8) {
    COUNTDOWN_SECS.store(secs.max(1), Ordering::Relaxed);
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// `CB` on (dispatch), `CB0` off, `CB040`…`CB001` seconds remaining.
pub fn try_parse_line(trimmed: &[u8]) -> bool {
    if trimmed.len() == 5 {
        let u = |i| trimmed[i];
        if u(0) == b'C' && (u(1) == b'B' || u(1) == b'b') {
            if let Some(secs) = parse_digits3(&trimmed[2..5]) {
                set_active(true);
                set_countdown_secs(secs);
                return true;
            }
        }
    }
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

fn parse_digits3(d: &[u8]) -> Option<u8> {
    if d.len() != 3 || !d.iter().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let v = (d[0] - b'0') as u16 * 100 + (d[1] - b'0') as u16 * 10 + (d[2] - b'0') as u16;
    u8::try_from(v).ok()
}

pub fn start() {
    set_active(true);
}

/// Half-period in idle ticks (70 ms) — accelerates as `COUNTDOWN_SECS` drops.
fn blink_half_period(secs: u32) -> u32 {
    match secs {
        0..=3 => 1,
        4..=7 => 2,
        8..=12 => 3,
        13..=18 => 5,
        19..=25 => 8,
        26..=32 => 12,
        _ => 18,
    }
}

/// Blink speeds up as C4 timer runs down; color shifts amber → red.
pub fn render<W>(led: &mut W)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let t = TICK.load(Ordering::Relaxed);
    TICK.store(t.wrapping_add(1), Ordering::Relaxed);

    let secs = COUNTDOWN_SECS.load(Ordering::Relaxed).max(1) as u32;
    let period = blink_half_period(secs);
    let phase = t % (period * 2);
    let on = phase < period;

    if on {
        let urgency = 40u32.saturating_sub(secs.min(40));
        let g = 150u8.saturating_sub((urgency * 4) as u8);
        let b = 20u8.saturating_sub((urgency / 4) as u8);
        let br = (140 + urgency * 3).min(255) as u8;
        let frame = [RGB8::new(255, g, b); LED_COUNT];
        write_frame(led, &frame, br);
    } else {
        clear_leds(led);
    }
}
