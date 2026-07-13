//! User brightness 0–100% (`Bi0`…`Bi100` idle, `Bf0`…`Bf100` game effects).

use core::sync::atomic::{AtomicU8, Ordering};

use crate::constants::USB_SAFE_MAX_BRIGHTNESS;

pub const BRIGHTNESS_MAX: u8 = 100;
pub const DEFAULT_IDLE_BRIGHTNESS: u8 = 50;
pub const DEFAULT_FX_BRIGHTNESS: u8 = 100;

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

/// UI 0–100 → effective 0–100. **0** = off; **1** = barely visible; **50** unchanged.
#[must_use]
fn effect_strength(percent: u8) -> u16 {
    let p = clamp_level(percent) as u32;
    if p == 0 {
        return 0;
    }
    if p <= 50 {
        (((p * p + 49) / 50).max(1).min(50)) as u16
    } else {
        (50 + (p - 50)) as u16
    }
}

/// Idle pulse floor/ceiling. **0** = off. **50** @ USB_SAFE=100 = original coaster (10…24).
/// Scales with [`USB_SAFE_MAX_BRIGHTNESS`] so raising the USB cap also brightens ambient.
#[must_use]
pub fn idle_min_max(percent: u8) -> (u8, u8) {
    let t = effect_strength(percent);
    if t == 0 {
        return (0, 0);
    }
    let cap = USB_SAFE_MAX_BRIGHTNESS as u16;
    // Baseline formulas were tuned for USB_SAFE=100; scale when the cap changes.
    let min = ((1 + t * 9 / 50) * cap / 100).max(1);
    let mut max = (2 + t * 22 / 50) * cap / 100;
    if t == 1 {
        max = min;
    }
    if max < min {
        max = min;
    }
    (
        min.min(cap) as u8,
        max.min(cap) as u8,
    )
}

/// Game / ability cap. **0** = off; **50+** = full USB-safe; low end uses [`effect_strength`].
#[must_use]
pub fn fx_brightness_cap() -> u8 {
    let p = clamp_level(fx_level());
    if p == 0 {
        return 0;
    }
    if p >= 50 {
        return USB_SAFE_MAX_BRIGHTNESS;
    }
    let t = effect_strength(p);
    if t <= 1 {
        return 0;
    }
    ((USB_SAFE_MAX_BRIGHTNESS as u32 * t as u32) / 100) as u8
}
