//! User brightness (`Bi0`…`Bi9` idle, `Bf0`…`Bf9` QWER / game effects).

use core::sync::atomic::{AtomicU8, Ordering};

use crate::constants::USB_SAFE_MAX_BRIGHTNESS;

pub const BRIGHTNESS_LEVEL_COUNT: u8 = 10;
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

/// Idle pulse floor/ceiling for level 0 (dim) … 9 (bright).
#[must_use]
pub fn idle_min_max(level: u8) -> (u8, u8) {
    let l = clamp_level(level) as u16;
    let min = 2 + l * 3;
    let max = 6 + l * 8;
    (min as u8, max.min(120) as u8)
}

/// Cap passed to `smart_leds::brightness` for game / ability frames.
#[must_use]
pub fn fx_brightness_cap() -> u8 {
    let l = clamp_level(fx_level()) as u16;
    // 12% … 100% of USB-safe max
    let pct = 12 + l * 88 / 9;
    ((USB_SAFE_MAX_BRIGHTNESS as u16 * pct) / 100).min(255) as u8
}
