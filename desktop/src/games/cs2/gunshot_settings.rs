//! CS2 gunshot color + random — wire lines to ESP (`CG…`, `CY0`/`CY1`, `CS0`/`CS1`).

pub const DEFAULT_R: u8 = 255;
pub const DEFAULT_G: u8 = 180;
pub const DEFAULT_B: u8 = 60;
pub const DEFAULT_RANDOM: bool = true;
pub const DEFAULT_RANDOM_VIVID: bool = true;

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
