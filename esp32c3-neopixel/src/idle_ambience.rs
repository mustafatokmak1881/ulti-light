use esp_hal::delay::Delay;
use smart_leds::{brightness, RGB8, SmartLedsWrite};

use crate::yasuo_moves::LED_COUNT;

// Idle modunda daha dusuk akim icin ekstra limit.
const IDLE_MAX_BRIGHTNESS: u8 = 6;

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
    let step_ms = 80u32;
    let steps = core::cmp::max(1, duration_ms / step_ms);

    for t in 0..steps {
        // Donen nokta yerine cok hafif "nefes" efekti.
        let phase = (t % 20) as u8;
        let breath = if phase < 10 {
            phase * 2
        } else {
            (19 - phase) * 2
        };

        let mix = breath as u16; // 0..18 civari
        let inv = 20u16.saturating_sub(mix);
        let blended = RGB8::new(
            ((base.r as u16 * inv + accent.r as u16 * mix) / 20) as u8,
            ((base.g as u16 * inv + accent.g as u16 * mix) / 20) as u8,
            ((base.b as u16 * inv + accent.b as u16 * mix) / 20) as u8,
        );

        for px in &mut frame {
            *px = blended;
        }

        write_idle_frame(led, &frame, 150 + breath);
        delay.delay_millis(step_ms);
    }
}
