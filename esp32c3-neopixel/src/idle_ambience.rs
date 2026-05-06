use esp_hal::delay::Delay;
use smart_leds::{brightness, RGB8, SmartLedsWrite};

use crate::yasuo_moves::LED_COUNT;

// Idle modunda daha dusuk akim icin ekstra limit.
const IDLE_MAX_BRIGHTNESS: u8 = 20;

#[inline]
fn idle_safe(level: u8) -> u8 {
    ((level as u16 * IDLE_MAX_BRIGHTNESS as u16) / 255) as u8
}

#[inline]
fn write_idle_frame<W>(led: &mut W, frame: &[RGB8; LED_COUNT], level: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    led.write(brightness(frame.iter().cloned(), idle_safe(level)))
        .unwrap();
}

pub fn idle_breeze<W>(led: &mut W, delay: &Delay, duration_ms: u32, base: RGB8, accent: RGB8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    if duration_ms == 0 {
        return;
    }

    let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];
    let step_ms = 40u32;
    let steps = core::cmp::max(1, duration_ms / step_ms);

    for t in 0..steps {
        let head = (t as usize) % LED_COUNT;

        for px in &mut frame {
            *px = base;
        }

        frame[head] = accent;
        frame[(head + LED_COUNT - 1) % LED_COUNT] = RGB8::new(
            ((accent.r as u16 * 2 + base.r as u16) / 3) as u8,
            ((accent.g as u16 * 2 + base.g as u16) / 3) as u8,
            ((accent.b as u16 * 2 + base.b as u16) / 3) as u8,
        );
        frame[(head + LED_COUNT - 2) % LED_COUNT] = RGB8::new(
            ((accent.r as u16 + base.r as u16 * 2) / 3) as u8,
            ((accent.g as u16 + base.g as u16 * 2) / 3) as u8,
            ((accent.b as u16 + base.b as u16 * 2) / 3) as u8,
        );

        write_idle_frame(led, &frame, 255);
        delay.delay_millis(step_ms);
    }
}
