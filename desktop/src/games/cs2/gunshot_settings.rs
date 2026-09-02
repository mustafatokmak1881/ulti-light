//! CS2 gunshot color + random — wire lines to ESP (`CG…`, `CY0`/`CY1`, `CS0`/`CS1`).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

pub const DEFAULT_R: u8 = 255;
pub const DEFAULT_G: u8 = 180;
pub const DEFAULT_B: u8 = 60;
pub const DEFAULT_RANDOM: bool = true;
pub const DEFAULT_RANDOM_VIVID: bool = true;

static GUN_R: AtomicU8 = AtomicU8::new(DEFAULT_R);
static GUN_G: AtomicU8 = AtomicU8::new(DEFAULT_G);
static GUN_B: AtomicU8 = AtomicU8::new(DEFAULT_B);
static GUN_RANDOM: AtomicBool = AtomicBool::new(DEFAULT_RANDOM);
static GUN_RANDOM_VIVID: AtomicBool = AtomicBool::new(DEFAULT_RANDOM_VIVID);
static RNG: AtomicU32 = AtomicU32::new(0xA5A5_1234);

/// Soft random palette — must match `esp32c3-neopixel/src/games/cs2/gunshot_config.rs`.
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

pub fn set_gunshot_color(r: u8, g: u8, b: u8) {
    GUN_R.store(r, Ordering::Relaxed);
    GUN_G.store(g, Ordering::Relaxed);
    GUN_B.store(b, Ordering::Relaxed);
}

pub fn set_gunshot_random(enabled: bool) {
    GUN_RANDOM.store(enabled, Ordering::Relaxed);
}

pub fn set_gunshot_random_vivid(enabled: bool) {
    GUN_RANDOM_VIVID.store(enabled, Ordering::Relaxed);
}

pub fn gunshot_random() -> bool {
    GUN_RANDOM.load(Ordering::Relaxed)
}

pub fn gunshot_random_vivid() -> bool {
    GUN_RANDOM_VIVID.load(Ordering::Relaxed)
}

/// Same logic as ESP `color_for_shot()` — used for UI mirror preview.
pub fn color_for_shot() -> (u8, u8, u8) {
    if gunshot_random() {
        let palette = if gunshot_random_vivid() {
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

pub fn wire_gunshot_color(r: u8, g: u8, b: u8) -> String {
    format!("CG{r:03}{g:03}{b:03}")
}

pub fn wire_gunshot_random(enabled: bool) -> String {
    if enabled {
        "CY1".to_string()
    } else {
        "CY0".to_string()
    }
}

/// Vivid / bold random palette (`CS0` off, `CS1` on).
pub fn wire_gunshot_random_vivid(enabled: bool) -> String {
    if enabled {
        "CS1".to_string()
    } else {
        "CS0".to_string()
    }
}

pub fn parse_hex_color(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some((r, g, b))
}

pub fn color_to_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}
