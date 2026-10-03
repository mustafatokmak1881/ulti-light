//! LED brightness 0–100% (`Bi` idle, `Bf` game, `Bm` music) — must match ESP firmware.

use std::sync::atomic::{AtomicU8, Ordering};

pub const BRIGHTNESS_MAX: u8 = 100;
pub const DEFAULT_IDLE_BRIGHTNESS: u8 = 50;
pub const DEFAULT_FX_BRIGHTNESS: u8 = 100;
pub const DEFAULT_MUSIC_BRIGHTNESS: u8 = 100;
pub const DEFAULT_BRIGHTNESS_LEVEL: u8 = DEFAULT_IDLE_BRIGHTNESS;

static IDLE_LEVEL: AtomicU8 = AtomicU8::new(DEFAULT_IDLE_BRIGHTNESS);
static FX_LEVEL: AtomicU8 = AtomicU8::new(DEFAULT_FX_BRIGHTNESS);
static MUSIC_LEVEL: AtomicU8 = AtomicU8::new(DEFAULT_MUSIC_BRIGHTNESS);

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

pub fn music_level() -> u8 {
    clamp_level(MUSIC_LEVEL.load(Ordering::Relaxed))
}

pub fn set_idle_level(id: u8) {
    IDLE_LEVEL.store(clamp_level(id), Ordering::Relaxed);
}

pub fn set_fx_level(id: u8) {
    FX_LEVEL.store(clamp_level(id), Ordering::Relaxed);
}

pub fn set_music_level(id: u8) {
    MUSIC_LEVEL.store(clamp_level(id), Ordering::Relaxed);
}

pub fn wire_idle_brightness(level: u8) -> String {
    format!("Bi{}", clamp_level(level))
}

pub fn wire_fx_brightness(level: u8) -> String {
    format!("Bf{}", clamp_level(level))
}

pub fn wire_music_brightness(level: u8) -> String {
    format!("Bm{}", clamp_level(level))
}
