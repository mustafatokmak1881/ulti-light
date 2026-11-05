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
//! shows connecting (yellow) or fail (red) — never a permanent cyan lock.
//!
//! Hold timers advance even after long task stalls (previously `dt >= 5000`
//! froze CredRx forever → solid light-blue ring that ignored host commands
//! visually while WiFi was still reconnecting).

#![allow(dead_code)]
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

/// True while provision / join UI owns the ring — ESP-NOW music must not fight it.
pub fn blocks_music() -> bool {
    if link_up() {
        return false;
    }
    matches!(PHASE.load(Ordering::SeqCst), 1 | 2) // CredRx | Connecting
}

pub fn signal_cred_rx() {
    crate::idle_effect::set_suppress_idle(false);
    set_phase(WifiLedPhase::CredRx, 700);
}

pub fn signal_connecting() {
    crate::idle_effect::set_suppress_idle(false);
    set_link_up(false);
    set_phase(WifiLedPhase::Connecting, 0); // sticky until Ok/Fail
}

pub fn signal_ok() {
    set_link_up(true);
    set_phase(WifiLedPhase::Ok, 3000);
}

pub fn signal_fail() {
    crate::idle_effect::set_suppress_idle(false);
    set_link_up(false);
    // Sticky fail until connecting/ok — ambient idle stays blocked offline.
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
pub fn render_overlay<W>(led: &mut W) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let hold = HOLD_MS_LEFT.load(Ordering::SeqCst);
    let now = millis_now();
    let last = LAST_TICK_MS.load(Ordering::SeqCst);
    let dt = now.wrapping_sub(last);

    // Always advance timed phases — including after long stalls (dt can be >> 5s
    // when WiFi/BLE blocked the executor). Old code ignored dt >= 5000 and left
    // CredRx (cyan) stuck forever.
    if hold > 0 && dt > 0 {
        LAST_TICK_MS.store(now, Ordering::SeqCst);
        if dt >= hold {
            PHASE.store(0, Ordering::SeqCst);
            HOLD_MS_LEFT.store(0, Ordering::SeqCst);
        } else {
            HOLD_MS_LEFT.store(hold - dt, Ordering::SeqCst);
        }
    } else if dt > 0 {
        // Keep wall-clock baseline fresh even for sticky phases.
        LAST_TICK_MS.store(now, Ordering::SeqCst);
    }

    let mut phase_u = PHASE.load(Ordering::SeqCst);

    // Offline gate: never hand the ring to ambient idle while STA is down.
    // CredRx is brief only — after hold expires it must not stay cyan.
    if !link_up() {
        match phase_u {
            4 => {
                // Sticky fail stays red.
            }
            1 => {
                // CredRx still timing → cyan flash; if hold already 0, fall through.
                if HOLD_MS_LEFT.load(Ordering::SeqCst) == 0 {
                    phase_u = 2;
                    PHASE.store(2, Ordering::SeqCst);
                }
            }
            _ => {
                phase_u = 2;
                PHASE.store(2, Ordering::SeqCst);
            }
        }
    } else if phase_u == 0 {
        // Linked and no timed overlay → ambient idle / music OK.
        return false;
    }

    let t = ANIM.load(Ordering::Relaxed);
    ANIM.store(t.wrapping_add(1), Ordering::Relaxed);
    let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];

    match phase_u {
        1 => {
            // cyan flash — provision ack only
            if (t / 2) % 2 == 0 {
                for px in frame.iter_mut() {
                    *px = RGB8::new(0, 90, 110);
                }
            }
        }
        2 => {
            // yellow chase = connecting / offline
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
    let _ = Duration::from_millis(0);
    true
}
