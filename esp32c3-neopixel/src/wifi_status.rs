//! Visual WiFi / provision feedback on the 12-LED ring (no serial needed).
//!
//! | Phase      | Look            | Meaning                          |
//! |------------|-----------------|----------------------------------|
//! | CredRx     | cyan flash      | WSSID/WPASS/WAPPLY accepted      |
//! | Connecting | yellow chase    | joining AP                       |
//! | Ok         | green solid     | STA connected (+ IP when known)  |
//! | Fail       | red blink       | join/config failed / link lost   |
//!
//! On Fail we also clear `suppress_idle` so the ring does not stay pure black
//! after the host (PC) disappears while Game/Music mode had sent `Ls1`.

use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};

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
/// Milliseconds remaining for timed phases (Connecting is sticky until Ok/Fail).
static HOLD_MS_LEFT: AtomicU32 = AtomicU32::new(0);
static LAST_TICK_MS: AtomicU32 = AtomicU32::new(0);
static ANIM: AtomicU32 = AtomicU32::new(0);

fn millis_now() -> u32 {
    Instant::now().as_millis() as u32
}

pub fn set_phase(phase: WifiLedPhase, hold_ms: u32) {
    PHASE.store(phase as u8, Ordering::SeqCst);
    HOLD_MS_LEFT.store(hold_ms, Ordering::SeqCst);
    LAST_TICK_MS.store(millis_now(), Ordering::SeqCst);
}

pub fn signal_cred_rx() {
    crate::idle_effect::set_suppress_idle(false);
    set_phase(WifiLedPhase::CredRx, 700);
}

pub fn signal_connecting() {
    // Never leave Ls1 black under a sticky yellow chase / reconnect.
    crate::idle_effect::set_suppress_idle(false);
    set_phase(WifiLedPhase::Connecting, 0); // sticky
}

pub fn signal_ok() {
    set_phase(WifiLedPhase::Ok, 3000);
}

pub fn signal_fail() {
    // Host is gone or join failed — do not leave the ring black under Ls1.
    // Ambient idle resumes after the red blink overlay expires.
    crate::idle_effect::set_suppress_idle(false);
    set_phase(WifiLedPhase::Fail, 5000);
}

/// Human-readable phase for HTTP status page.
pub fn phase_name() -> &'static str {
    match PHASE.load(Ordering::SeqCst) {
        1 => "cred_rx",
        2 => "connecting",
        3 => "ok",
        4 => "fail",
        _ => "idle",
    }
}

/// Paint status overlay. `true` = skip normal idle/music for this frame.
pub fn render_overlay<W>(led: &mut W) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let phase_u = PHASE.load(Ordering::SeqCst);
    if phase_u == 0 {
        return false;
    }

    // Advance hold timer for non-sticky phases
    let hold = HOLD_MS_LEFT.load(Ordering::SeqCst);
    let now = millis_now();
    let last = LAST_TICK_MS.load(Ordering::SeqCst);
    let dt = now.wrapping_sub(last);
    if dt > 0 && dt < 5000 {
        LAST_TICK_MS.store(now, Ordering::SeqCst);
        if hold > 0 {
            if dt >= hold {
                PHASE.store(0, Ordering::SeqCst);
                HOLD_MS_LEFT.store(0, Ordering::SeqCst);
                return false;
            }
            HOLD_MS_LEFT.store(hold - dt, Ordering::SeqCst);
        }
    }

    let phase_u = PHASE.load(Ordering::SeqCst);
    if phase_u == 0 {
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
            // yellow chase = connecting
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
            if (t / 3) % 2 == 0 {
                for px in frame.iter_mut() {
                    *px = RGB8::new(140, 0, 0);
                }
            }
        }
        _ => return false,
    }

    write_frame(led, &frame, 255);
    let _ = Duration::from_millis(0); // keep embassy_time import used on all paths
    true
}
