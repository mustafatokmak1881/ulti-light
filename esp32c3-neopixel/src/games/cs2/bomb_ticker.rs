//! C4 planted — accelerating heartbeat (`CB` / `CB0` / `CB001`…`CB400`).
//!
//! Pulse speed is driven by **elapsed ticks since plant** (~40 s C4), so acceleration
//! works even when GSI countdown wire updates are missing.

use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering};

use embassy_time::Instant;

use crate::constants::LED_COUNT;
use crate::led_io::{clear_leds, write_frame};
use smart_leds::{RGB8, SmartLedsWrite};

/// Idle frame interval — keep in sync with [`crate::idle_effect::IDLE_TICK_MS`].
const IDLE_TICK_MS: u32 = 70;
/// ~40 s C4 at 70 ms per idle frame.
const C4_TICKS: u32 = 40_000 / IDLE_TICK_MS;
/// Host gone mid-plant (no CB update) — clear ticker so ring is not stuck red forever.
const HOST_STALE_MS: u32 = 12_000;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static TICK: AtomicU32 = AtomicU32::new(0);
static WIRE_TENTHS: AtomicU16 = AtomicU16::new(0);
static LAST_HOST_MS: AtomicU32 = AtomicU32::new(0);

fn now_ms() -> u32 {
    Instant::now().as_millis() as u32
}

fn touch_host() {
    LAST_HOST_MS.store(now_ms(), Ordering::Relaxed);
}

pub fn set_active(active: bool) {
    ACTIVE.store(active, Ordering::Relaxed);
    if active {
        TICK.store(0, Ordering::Relaxed);
        if WIRE_TENTHS.load(Ordering::Relaxed) == 0 {
            WIRE_TENTHS.store(400, Ordering::Relaxed);
        }
        touch_host();
    } else {
        TICK.store(0, Ordering::Relaxed);
        WIRE_TENTHS.store(0, Ordering::Relaxed);
    }
}

pub fn set_countdown_tenths(tenths: u16) {
    if tenths == 0 {
        set_active(false);
        return;
    }
    WIRE_TENTHS.store(tenths, Ordering::Relaxed);
    touch_host();
}

pub fn active() -> bool {
    if !ACTIVE.load(Ordering::Relaxed) {
        return false;
    }
    let last = LAST_HOST_MS.load(Ordering::Relaxed);
    if last != 0 {
        let elapsed = now_ms().wrapping_sub(last);
        if elapsed >= HOST_STALE_MS {
            esp_println::println!("[cs2] bomb ticker host-stale ({elapsed} ms) → off");
            set_active(false);
            return false;
        }
    }
    true
}

/// `CB` on (dispatch), `CB0` off, `CB400` = 40.0 s remaining.
pub fn try_parse_line(trimmed: &[u8]) -> bool {
    if trimmed.len() == 5 {
        let u = |i| trimmed[i];
        if u(0) == b'C' && (u(1) == b'B' || u(1) == b'b') {
            if let Some(tenths) = parse_digits3(&trimmed[2..5]) {
                if tenths == 0 {
                    set_active(false);
                } else if !active() {
                    set_active(true);
                    set_countdown_tenths(tenths);
                } else {
                    set_countdown_tenths(tenths);
                }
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

fn parse_digits3(d: &[u8]) -> Option<u16> {
    if d.len() != 3 || !d.iter().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let v = (d[0] - b'0') as u32 * 100 + (d[1] - b'0') as u32 * 10 + (d[2] - b'0') as u32;
    u16::try_from(v).ok()
}

pub fn start() {
    set_active(true);
}

/// Half-period (idle ticks) — shrinks linearly from ~2 s to ~70 ms over C4 timer.
fn pulse_half_period(elapsed: u32) -> u32 {
    let e = elapsed.min(C4_TICKS);
    let start = 28u32;
    let end = 1u32;
    start.saturating_sub(e * (start - end) / C4_TICKS.max(1))
        .max(end)
}

fn pulse_is_on(elapsed: u32, half_period: u32) -> bool {
    let cycle = (half_period * 2).max(2);
    let p = elapsed % cycle;

    // Last ~18 s: lub-dub double-beat.
    let lub_dub = elapsed >= C4_TICKS * 55 / 100 || half_period <= 5;
    if lub_dub {
        let beat = 1u32.max(half_period / 2);
        let lub_end = beat;
        let gap_end = lub_end + beat;
        let dub_end = gap_end + beat;
        if p < lub_end {
            return true;
        }
        if p < gap_end {
            return false;
        }
        if p < dub_end {
            return true;
        }
        return false;
    }

    p < half_period
}

/// C4 countdown — accelerates every frame; stops on `CB0` / wire 0 / timeout.
pub fn render<W>(led: &mut W)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    if !active() {
        return;
    }

    let elapsed = TICK.load(Ordering::Relaxed);
    TICK.store(elapsed.wrapping_add(1), Ordering::Relaxed);

    if elapsed > C4_TICKS + 20 {
        set_active(false);
        clear_leds(led);
        return;
    }

    let wire = WIRE_TENTHS.load(Ordering::Relaxed) as u32;
    let est_tenths = 400u32.saturating_sub(elapsed * 400 / C4_TICKS.max(1));
    let tenths = if wire > 0 {
        wire.min(est_tenths.saturating_add(30))
    } else {
        est_tenths
    };

    let half = pulse_half_period(elapsed);
    let on = pulse_is_on(elapsed, half);

    if on {
        let secs_left = (tenths / 10).min(40);
        let urgency = 40u32.saturating_sub(secs_left);
        let g = 155u8.saturating_sub((urgency * 4) as u8);
        let b = 24u8.saturating_sub((urgency / 3) as u8);
        let br = (130 + urgency * 3).min(255) as u8;
        let frame = [RGB8::new(255, g, b); LED_COUNT];
        write_frame(led, &frame, br);
    } else {
        clear_leds(led);
    }
}
