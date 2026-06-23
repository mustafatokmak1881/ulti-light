use crate::constants::{LED_COUNT, USB_SAFE_MAX_BRIGHTNESS};
use smart_leds::{brightness, RGB8, SmartLedsWrite};

#[inline]
pub fn usb_safe(level: u8) -> u8 {
    ((level as u16 * USB_SAFE_MAX_BRIGHTNESS as u16) / 255) as u8
}

pub fn write_frame<W>(led: &mut W, frame: &[RGB8; LED_COUNT], level: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let _ = led.write(brightness(frame.iter().cloned(), usb_safe(level)));
}

/// Idle ambient: `write_frame` + `usb_safe(2..7)` pratikte sıfır parlaklık veriyordu.
/// Burada doğrudan düşük parlaklık (gündüz ~görünmez, gece hafif görünür).
pub fn write_idle_frame<W>(led: &mut W, frame: &[RGB8; LED_COUNT], breath: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    const MIN: u8 = 8;
    const MAX: u8 = 22;
    let span = (MAX - MIN) as u16;
    let b = MIN + ((breath as u16 * span) / 255) as u8;
    let _ = led.write(brightness(frame.iter().cloned(), b));
}

pub fn clear_leds<W>(led: &mut W)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let off = [RGB8::new(0, 0, 0); LED_COUNT];
    let _ = led.write(off.iter().cloned());
}
