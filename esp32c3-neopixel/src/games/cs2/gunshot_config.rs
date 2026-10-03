//! CS2 gunshot color + random mode (stored on ESP, set via `CG…` / `CY…` / `CS…`).

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

/// Default: warm gold (not red — death uses red).
pub const DEFAULT_R: u8 = 255;
pub const DEFAULT_G: u8 = 180;
pub const DEFAULT_B: u8 = 60;

static GUN_R: AtomicU8 = AtomicU8::new(DEFAULT_R);
static GUN_G: AtomicU8 = AtomicU8::new(DEFAULT_G);
static GUN_B: AtomicU8 = AtomicU8::new(DEFAULT_B);
static GUN_RANDOM: AtomicBool = AtomicBool::new(true);
static GUN_RANDOM_VIVID: AtomicBool = AtomicBool::new(true);
static RNG: AtomicU32 = AtomicU32::new(0xA5A5_1234);

/// Soft random palette (pastel / mixed — avoids pure primaries).
const RANDOM_PALETTE: [(u8, u8, u8); 10] = [
    (255, 200, 80),
    (255, 220, 120),
    (80, 255, 160),
    (60, 220, 255),
    (160, 120, 255),
    (255, 140, 220),
    (120, 255, 220),
    (255, 180, 60),
    (200, 255, 100),
    (100, 200, 255),
];

/// Bold random palette — full primaries / saturated (only when vivid random is on).
const RANDOM_VIVID_PALETTE: [(u8, u8, u8); 10] = [
    (255, 0, 0),
    (0, 0, 255),
    (0, 255, 0),
    (255, 255, 0),
    (0, 255, 255),
    (255, 0, 255),
    (255, 128, 0),
    (128, 0, 255),
    (0, 200, 80),
    (255, 255, 255),
];

pub fn set_color(r: u8, g: u8, b: u8) {
    GUN_R.store(r, Ordering::Relaxed);
    GUN_G.store(g, Ordering::Relaxed);
    GUN_B.store(b, Ordering::Relaxed);
}

pub fn set_random(enabled: bool) {
    GUN_RANDOM.store(enabled, Ordering::Relaxed);
}

pub fn set_random_vivid(enabled: bool) {
    GUN_RANDOM_VIVID.store(enabled, Ordering::Relaxed);
}

#[inline]
pub fn color() -> (u8, u8, u8) {
    (
        GUN_R.load(Ordering::Relaxed),
        GUN_G.load(Ordering::Relaxed),
        GUN_B.load(Ordering::Relaxed),
    )
}

#[inline]
pub fn random() -> bool {
    GUN_RANDOM.load(Ordering::Relaxed)
}

#[inline]
pub fn random_vivid() -> bool {
    GUN_RANDOM_VIVID.load(Ordering::Relaxed)
}

pub fn color_for_shot() -> (u8, u8, u8) {
    if GUN_RANDOM.load(Ordering::Relaxed) {
        let palette = if GUN_RANDOM_VIVID.load(Ordering::Relaxed) {
            &RANDOM_VIVID_PALETTE
        } else {
            &RANDOM_PALETTE
        };
        let idx = next_random_index(palette.len());
        palette[idx]
    } else {
        (
            GUN_R.load(Ordering::Relaxed),
            GUN_G.load(Ordering::Relaxed),
            GUN_B.load(Ordering::Relaxed),
        )
    }
}

fn next_random_index(palette_len: usize) -> usize {
    let mut x = RNG.load(Ordering::Relaxed);
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    RNG.store(x, Ordering::Relaxed);
    (x as usize) % palette_len
}

/// `CG255180060` — nine digit RGB.
pub fn try_parse_config_line(trimmed: &[u8]) -> bool {
    if trimmed.len() == 11 {
        let u = |i| trimmed[i];
        if u(0) == b'C' && (u(1) == b'G' || u(1) == b'g') {
            if let Some((r, g, b)) = parse_digits3(&trimmed[2..5], &trimmed[5..8], &trimmed[8..11]) {
                set_color(r, g, b);
                crate::settings::save();
                return true;
            }
        }
    }
    if trimmed.len() == 3 {
        let u = |i| trimmed[i];
        if u(0) == b'C' && (u(1) == b'Y' || u(1) == b'y') {
            set_random(u(2) == b'1');
            crate::settings::save();
            return true;
        }
        if u(0) == b'C' && (u(1) == b'S' || u(1) == b's') {
            set_random_vivid(u(2) == b'1');
            crate::settings::save();
            return true;
        }
    }
    false
}

fn parse_digits3(a: &[u8], b: &[u8], c: &[u8]) -> Option<(u8, u8, u8)> {
    let r = parse_digits3_one(a)?;
    let g = parse_digits3_one(b)?;
    let bl = parse_digits3_one(c)?;
    Some((r, g, bl))
}

fn parse_digits3_one(d: &[u8]) -> Option<u8> {
    if d.len() != 3 || !d.iter().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let v = (d[0] - b'0') as u16 * 100 + (d[1] - b'0') as u16 * 10 + (d[2] - b'0') as u16;
    u8::try_from(v).ok()
}
