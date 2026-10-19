//! Visual WiFi / provision feedback on the 12-LED ring (no serial needed).
//!
//! | Phase      | Look            | Meaning                          |
//! |------------|-----------------|----------------------------------|
//! | CredRx     | cyan flash      | WSSID/WPASS/WAPPLY accepted      |
//! | Connecting | yellow chase    | joining AP                       |
//! | Ok         | green solid     | STA connected (brief, then idle) |
//! | Fail       | red blink       | join failed / link lost (sticky) |
//!
//! Ambient idle is **blocked until STA is linked**. While offline the ring
//! always shows connecting (yellow) or fail (red) — never the theme pulse —
//! so the user can tell the device is not on WiFi yet.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use embassy_time::{Duration, Instant};
use smart_leds::{RGB8, SmartLedsWrite};

use crate::constants::LED_COUNT;
use crate::led_io::write_frame;

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WifiLedPhase {
    #[allow(dead_code)]
    Idle = 0,
    CredRx = 1,
    Connecting = 2,
    Ok = 3,
    Fail = 4,
}

static PHASE: AtomicU8 = AtomicU8::new(0);
/// Milliseconds remaining for timed phases (Connecting/Fail are sticky until Ok).
static HOLD_MS_LEFT: AtomicU32 = AtomicU32::new(0);
static LAST_TICK_MS: AtomicU32 = AtomicU32::new(0);
static ANIM: AtomicU32 = AtomicU32::new(0);
/// True only after a successful STA association (cleared on drop / fail / WAPPLY).
static LINK_UP: AtomicBool = AtomicBool::new(false);

fn millis_now() -> u32 {
    Instant::now().as_millis() as u32
}

pub fn set_phase(phase: WifiLedPhase, hold_ms: u32) {
    PHASE.store(phase as u8, Ordering::SeqCst);
    HOLD_MS_LEFT.store(hold_ms, Ordering::SeqCst);
    LAST_TICK_MS.store(millis_now(), Ordering::SeqCst);
}

/// STA link state for LED gate + HTTP status.
pub fn set_link_up(up: bool) {
    LINK_UP.store(up, Ordering::SeqCst);
}

pub fn link_up() -> bool {
    LINK_UP.load(Ordering::SeqCst)
}

pub fn signal_cred_rx() {
    crate::idle_effect::set_suppress_idle(false);
    set_phase(WifiLedPhase::CredRx, 700);
}

pub fn signal_connecting() {
    // Never leave Ls1 black under a sticky yellow chase / reconnect.
    crate::idle_effect::set_suppress_idle(false);
    set_link_up(false);
    set_phase(WifiLedPhase::Connecting, 0); // sticky until Ok/Fail
}

pub fn signal_ok() {
    set_link_up(true);
    set_phase(WifiLedPhase::Ok, 3000);
}

pub fn signal_fail() {
    // Host is gone or join failed — clear Ls1 black, stay on red until reconnect.
    crate::idle_effect::set_suppress_idle(false);
    set_link_up(false);
    // Sticky fail: do **not** fall through to ambient idle (user must see offline).
    set_phase(WifiLedPhase::Fail, 0);
}

/// Human-readable phase for HTTP status page.
pub fn phase_name() -> &'static str {
    match PHASE.load(Ordering::SeqCst) {
        1 => "cred_rx",
        2 => "connecting",
        3 => "ok",
        4 => "fail",
        _ => {
            if link_up() {
                "idle"
            } else {
                "offline"
            }
        }
    }
}

/// Paint status overlay. `true` = skip normal idle/music for this frame.
///
/// While STA is down, always returns `true` (connecting or fail look) so ambient
/// idle never runs and the user can trust the ring as a link indicator.
pub fn render_overlay<W>(led: &mut W) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let mut phase_u = PHASE.load(Ordering::SeqCst);
    let hold = HOLD_MS_LEFT.load(Ordering::SeqCst);
    let now = millis_now();
    let last = LAST_TICK_MS.load(Ordering::SeqCst);
    let dt = now.wrapping_sub(last);

    // Advance hold timer for timed phases (CredRx, Ok).
    if dt > 0 && dt < 5000 {
        LAST_TICK_MS.store(now, Ordering::SeqCst);
        if hold > 0 {
            if dt >= hold {
                PHASE.store(0, Ordering::SeqCst);
                HOLD_MS_LEFT.store(0, Ordering::SeqCst);
                phase_u = 0;
            } else {
                HOLD_MS_LEFT.store(hold - dt, Ordering::SeqCst);
            }
        }
    }

    phase_u = PHASE.load(Ordering::SeqCst);

    // Offline gate: never hand the ring to ambient idle.
    if !link_up() {
        if phase_u == 0 || phase_u == 3 {
            // Ok expired or idle while still offline → keep showing offline state.
            // Prefer fail blink if we already failed once; else yellow chase.
            phase_u = if phase_u == 4 { 4 } else { 2 };
            // Do not clobber an active CredRx flash mid-provision.
            if PHASE.load(Ordering::SeqCst) != 1 {
                PHASE.store(phase_u, Ordering::SeqCst);
            } else {
                phase_u = 1;
            }
        }
    } else if phase_u == 0 {
        // Linked and no timed overlay → ambient idle OK.
        return false;
    }

    let t = ANIM.load(Ordering::Relaxed);
    ANIM.store(t.wrapping_add(1), Ordering::Relaxed);
    let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];

    match phase_u {
        1 => {
            // cyan flash
            if (t / 2) % 2 == 0 {
                for px in frame.iter_mut() {
                    *px = RGB8::new(0, 90, 110);
                }
            }
        }
        2 => {
            // yellow chase = connecting / offline waiting to join
            let i = (t as usize / 2) % LED_COUNT;
            frame[i] = RGB8::new(140, 90, 0);
            frame[(i + 1) % LED_COUNT] = RGB8::new(50, 30, 0);
        }
        3 => {
            for px in frame.iter_mut() {
                *px = RGB8::new(0, 110, 25);
            }
        }
        4 => {
            // red blink = not on WiFi (sticky until connecting/ok)
            if (t / 3) % 2 == 0 {
                for px in frame.iter_mut() {
                    *px = RGB8::new(140, 0, 0);
                }
            }
        }
        _ => return false,
    }

    write_frame(led, &frame, 255);
    let _ = Duration::from_millis(0);
    true
}
