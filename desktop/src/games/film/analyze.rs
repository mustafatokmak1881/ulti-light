//! Downscale screen buffer → average RGB with luma-aware grading.

use crate::led_brightness;

/// Weighted average over RGBA buffer (step-sampled).
pub fn average_rgba(rgba: &[u8], width: u32, height: u32) -> Option<(u8, u8, u8)> {
    if width == 0 || height == 0 {
        return None;
    }
    let step_x = (width / 48).max(1);
    let step_y = (height / 48).max(1);
    let mut r_sum = 0u64;
    let mut g_sum = 0u64;
    let mut b_sum = 0u64;
    let mut n = 0u64;

    let mut y = 0u32;
    while y < height {
        let mut x = 0u32;
        while x < width {
            let i = ((y * width + x) * 4) as usize;
            if i + 3 >= rgba.len() {
                break;
            }
            r_sum += rgba[i] as u64;
            g_sum += rgba[i + 1] as u64;
            b_sum += rgba[i + 2] as u64;
            n += 1;
            x += step_x;
        }
        y += step_y;
    }
    if n == 0 {
        return None;
    }
    Some((
        (r_sum / n) as u8,
        (g_sum / n) as u8,
        (b_sum / n) as u8,
    ))
}

/// Perceived brightness (Rec.709) 0…255.
fn luminance(r: u8, g: u8, b: u8) -> f32 {
    0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32
}

/// Map screen average → LED color using FX brightness cap + soft gamma for dark scenes.
pub fn grade_for_leds(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let luma = luminance(r, g, b);
    if luma < 4.0 {
        return (0, 0, 0);
    }

    let fx_cap = led_brightness::fx_level() as f32 / 100.0;
    let gain = (luma / 255.0).powf(0.65) * fx_cap;
    let gain = gain.clamp(0.02, 1.0);

    (
        (r as f32 * gain).min(255.0) as u8,
        (g as f32 * gain).min(255.0) as u8,
        (b as f32 * gain).min(255.0) as u8,
    )
}
