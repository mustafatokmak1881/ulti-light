//! LED brightness levels (`Bi0`…`Bi9` idle, `Bf0`…`Bf9` game effects) — must match ESP firmware.

use std::sync::atomic::{AtomicU8, Ordering};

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

pub fn wire_idle_brightness(level: u8) -> String {
    format!("Bi{}", clamp_level(level))
}

pub fn wire_fx_brightness(level: u8) -> String {
    format!("Bf{}", clamp_level(level))
}
