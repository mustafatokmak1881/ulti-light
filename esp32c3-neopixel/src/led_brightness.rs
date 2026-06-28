//! User brightness (`Bi0`…`Bi9` idle, `Bf0`…`Bf9` QWER / game effects).

use core::sync::atomic::{AtomicU8, Ordering};

use crate::constants::USB_SAFE_MAX_BRIGHTNESS;

pub const BRIGHTNESS_LEVEL_COUNT: u8 = 10;
/// Slider centre — matches first-ship idle (10…24) + full USB-safe game effects.
pub const DEFAULT_BRIGHTNESS_LEVEL: u8 = 5;

static IDLE_LEVEL: AtomicU8 = AtomicU8::new(DEFAULT_BRIGHTNESS_LEVEL);
static FX_LEVEL: AtomicU8 = AtomicU8::new(DEFAULT_BRIGHTNESS_LEVEL);

#[inline]
pub fn clamp_level(id: u8) -> u8 {
    id.min(BRIGHTNESS_LEVEL_COUNT - 1)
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

/// Idle pulse floor/ceiling for level 0 (off) … 9 (bright).
/// Level **0** = LEDs off. Level **5** = original coaster (10…24).
#[must_use]
pub fn idle_min_max(level: u8) -> (u8, u8) {
    let l = clamp_level(level);
    if l == 0 {
        return (0, 0);
    }
    let l = l as u16;
    let cap = USB_SAFE_MAX_BRIGHTNESS as u16;
    let min = 2 + l * 8 / 5;
    let max = 6 + l * 18 / 5;
    (
        min.min(cap) as u8,
        max.min(cap) as u8,
    )
}

/// Cap for game / ability frames. Level **0** = off; level **5+** = full USB-safe (100).
#[must_use]
pub fn fx_brightness_cap() -> u8 {
    let l = clamp_level(fx_level());
    if l == 0 {
        return 0;
    }
    if l >= 5 {
        return USB_SAFE_MAX_BRIGHTNESS;
    }
    let l = l as u16;
    let pct = 12 + l * (100 - 12) / 5;
    ((USB_SAFE_MAX_BRIGHTNESS as u16 * pct) / 100) as u8
}
