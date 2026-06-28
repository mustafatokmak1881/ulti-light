//! User brightness 0–100% (`Bi0`…`Bi100` idle, `Bf0`…`Bf100` game effects).

use core::sync::atomic::{AtomicU8, Ordering};

use crate::constants::USB_SAFE_MAX_BRIGHTNESS;

pub const BRIGHTNESS_MAX: u8 = 100;
pub const DEFAULT_IDLE_BRIGHTNESS: u8 = 50;
pub const DEFAULT_FX_BRIGHTNESS: u8 = 100;
pub const DEFAULT_BRIGHTNESS_LEVEL: u8 = DEFAULT_IDLE_BRIGHTNESS;

static IDLE_LEVEL: AtomicU8 = AtomicU8::new(DEFAULT_IDLE_BRIGHTNESS);
static FX_LEVEL: AtomicU8 = AtomicU8::new(DEFAULT_FX_BRIGHTNESS);

#[inline]
pub fn clamp_level(id: u8) -> u8 {
    id.min(BRIGHTNESS_MAX)
}

pub fn idle_level() -> u8 {
    clamp_level(IDLE_LEVEL.load(Ordering::Relaxed))
}

pub fn fx_level() -> u8 {
    clamp_level(FX_LEVEL.load(Ordering::Relaxed))
}

pub fn set_idle_level(id: u8) {
    IDLE_LEVEL.store(clamp_level(id), Ordering::Relaxed);
}

pub fn set_fx_level(id: u8) {
    FX_LEVEL.store(clamp_level(id), Ordering::Relaxed);
}

/// Idle pulse floor/ceiling. **0** = off. **50** = original coaster (10…24).
#[must_use]
pub fn idle_min_max(percent: u8) -> (u8, u8) {
    let p = clamp_level(percent);
    if p == 0 {
        return (0, 0);
    }
    let p = p as u16;
    let cap = USB_SAFE_MAX_BRIGHTNESS as u16;
    let min = 2 + p * 8 / 50;
    let max = 6 + p * 18 / 50;
    (
        min.min(cap) as u8,
        max.min(cap) as u8,
    )
}

/// Game / ability frame cap. **0** = off; linear 1…100% of USB-safe max.
#[must_use]
pub fn fx_brightness_cap() -> u8 {
    let p = clamp_level(fx_level());
    if p == 0 {
        return 0;
    }
    ((USB_SAFE_MAX_BRIGHTNESS as u16 * p as u16) / 100) as u8
}
