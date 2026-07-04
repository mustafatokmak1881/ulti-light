//! Primary monitor capture (via `screenshots` crate).

use super::analyze;

pub fn sample_average_rgb() -> Option<(u8, u8, u8)> {
    let screens = screenshots::Screen::all().ok()?;
    let screen = screens.first()?;
    let image = screen.capture().ok()?;
    let w = image.width();
    let h = image.height();
    let raw = analyze::average_rgba(image.as_raw(), w, h)?;
    Some(analyze::grade_for_leds(raw.0, raw.1, raw.2))
}
