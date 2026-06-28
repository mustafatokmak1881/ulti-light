//! LED brightness 0–100% (`Bi0`…`Bi100` idle, `Bf0`…`Bf100` game effects) — must match ESP firmware.

use std::sync::atomic::{AtomicU8, Ordering};

/// Brightness percent 0 (off) … 100 (max).
pub const BRIGHTNESS_MAX: u8 = 100;
/// Idle coaster default — matches original pulse (10…24).
pub const DEFAULT_IDLE_BRIGHTNESS: u8 = 50;
/// Game effects default — matches original full USB-safe cap.
pub const DEFAULT_FX_BRIGHTNESS: u8 = 100;
/// Legacy single default (idle); prefer [`DEFAULT_IDLE_BRIGHTNESS`] / [`DEFAULT_FX_BRIGHTNESS`].
pub const DEFAULT_BRIGHTNESS_LEVEL: u8 = DEFAULT_IDLE_BRIGHTNESS;

static IDLE_LEVEL: AtomicU8 = AtomicU8::new(DEFAULT_IDLE_BRIGHTNESS);
static FX_LEVEL: AtomicU8 = AtomicU8::new(DEFAULT_FX_BRIGHTNESS);

#[inline]
pub fn clamp_level(id: u8) -> u8 {
    id.min(BRIGHTNESS_MAX)
}

/// Old DB/UI stored 0–9; map to percent.
pub fn migrate_stored_level(raw: u8) -> u8 {
    if raw <= 9 {
        raw.saturating_mul(10)
    } else {
        clamp_level(raw)
    }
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

pub fn wire_idle_brightness(level: u8) -> String {
    format!("Bi{}", clamp_level(level))
}

pub fn wire_fx_brightness(level: u8) -> String {
    format!("Bf{}", clamp_level(level))
}
