use crate::constants::{LED_COUNT, USB_SAFE_MAX_BRIGHTNESS};
use crate::led_brightness::{fx_brightness_cap, idle_min_max, idle_level};
use smart_leds::{brightness, RGB8, SmartLedsWrite};

/// Scale effect frame level (0–255) into 0…[`USB_SAFE_MAX_BRIGHTNESS`].
#[inline]
pub fn usb_safe(level: u8) -> u8 {
    let cap = fx_brightness_cap();
    ((level as u16 * cap as u16) / 255) as u8
}

pub fn write_frame<W>(led: &mut W, frame: &[RGB8; LED_COUNT], level: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let _ = led.write(brightness(frame.iter().cloned(), usb_safe(level)));
}

/// Idle ambient: user `BiN` level scales min/max pulse (separate from game effects).
pub fn write_idle_frame<W>(led: &mut W, frame: &[RGB8; LED_COUNT], breath: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let (min, max) = idle_min_max(idle_level());
    if min == 0 && max == 0 {
        clear_leds(led);
        return;
    }
    let span = (max - min) as u16;
    let b = (min + ((breath as u16 * span) / 255) as u8).min(USB_SAFE_MAX_BRIGHTNESS);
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
