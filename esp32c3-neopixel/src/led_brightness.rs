//! User brightness 0–100% (`Bi` idle, `Bf` game, `Bm` music).

use core::sync::atomic::{AtomicU8, Ordering};

use crate::constants::USB_SAFE_MAX_BRIGHTNESS;

pub const BRIGHTNESS_MAX: u8 = 100;
pub const DEFAULT_IDLE_BRIGHTNESS: u8 = 30;
pub const DEFAULT_FX_BRIGHTNESS: u8 = 100;
pub const DEFAULT_MUSIC_BRIGHTNESS: u8 = 70;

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

#[must_use]
pub fn idle_min_max(percent: u8) -> (u8, u8) {
    let t = effect_strength(percent);
    if t == 0 {
        return (0, 0);
    }
    let cap = USB_SAFE_MAX_BRIGHTNESS as u16;
    let min = 1 + t * 9 / 50;
    let mut max = 2 + t * 22 / 50;
    if t == 1 {
        max = min;
    }
    (min.min(cap) as u8, max.min(cap) as u8)
}

#[must_use]
pub fn fx_brightness_cap() -> u8 {
    brightness_cap_from_percent(fx_level())
}

/// Music visualizer ceiling — driven only by `Bm` / music slider, never game FX.
#[must_use]
pub fn music_brightness_cap() -> u8 {
    brightness_cap_from_percent(music_level())
}

#[must_use]
fn brightness_cap_from_percent(p: u8) -> u8 {
    let p = clamp_level(p);
    if p == 0 {
        return 0;
    }
    if p >= 50 {
        return USB_SAFE_MAX_BRIGHTNESS;
    }
    let t = effect_strength(p).max(2);
    let cap = ((USB_SAFE_MAX_BRIGHTNESS as u32 * t as u32) / 100) as u8;
    cap.max(20) // low Bm still visible on VU
}
