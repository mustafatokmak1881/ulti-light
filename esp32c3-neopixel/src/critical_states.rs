use esp_hal::delay::Delay;
use smart_leds::{brightness, RGB8, SmartLedsWrite};

use crate::yasuo_moves::LED_COUNT;

const USB_SAFE_MAX_BRIGHTNESS: u8 = 48;

pub const LOW_HP_DURATION_MS: u32 = 1600;
pub const LOW_MANA_DURATION_MS: u32 = 1800;
pub const DEATH_DURATION_MS: u32 = 2200;

#[inline]
fn usb_safe(level: u8) -> u8 {
    ((level as u16 * USB_SAFE_MAX_BRIGHTNESS as u16) / 255) as u8
}

#[inline]
fn write_frame<W>(led: &mut W, frame: &[RGB8; LED_COUNT], level: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    led.write(brightness(frame.iter().cloned(), usb_safe(level)))
        .unwrap();
}

pub fn low_hp_heartbeat<W>(led: &mut W, delay: &Delay, hp_color: RGB8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let off = RGB8::new(0, 0, 0);
    let mut frame = [off; LED_COUNT];

    for _ in 0..4 {
        frame.fill(hp_color);
        write_frame(led, &frame, 255);
        delay.delay_millis(90);
        write_frame(led, &frame, 80);
        delay.delay_millis(80);
        write_frame(led, &frame, 230);
        delay.delay_millis(90);
        frame.fill(off);
        write_frame(led, &frame, 255);
        delay.delay_millis(140);
    }
}

pub fn low_mana_wave<W>(led: &mut W, delay: &Delay, mana_color: RGB8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let off = RGB8::new(0, 0, 0);
    let mut frame = [off; LED_COUNT];

    for _ in 0..3 {
        for head in 0..LED_COUNT {
            frame.fill(off);
            frame[head] = mana_color;
            frame[(head + LED_COUNT - 1) % LED_COUNT] = RGB8::new(
                (mana_color.r as u16 / 2) as u8,
                (mana_color.g as u16 / 2) as u8,
                (mana_color.b as u16 / 2) as u8,
            );
            write_frame(led, &frame, 200);
            delay.delay_millis(50);
        }
    }
}

pub fn death_fade<W>(led: &mut W, delay: &Delay, accent: RGB8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let mut frame = [accent; LED_COUNT];

    write_frame(led, &frame, 220);
    delay.delay_millis(180);
    write_frame(led, &frame, 120);
    delay.delay_millis(180);

    for b in (0..=110).rev().step_by(5) {
        write_frame(led, &frame, b as u8);
        delay.delay_millis(70);
    }

    frame.fill(RGB8::new(0, 0, 0));
    write_frame(led, &frame, 255);
}
