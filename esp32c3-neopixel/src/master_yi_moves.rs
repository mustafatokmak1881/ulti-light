use esp_hal::delay::Delay;
use smart_leds::{brightness, RGB8, SmartLedsWrite};

const LED_COUNT: usize = 12;

// Karanlik odada "Highlander" parlakligini vermek icin yuksek tavan.
const USB_SAFE_MAX_BRIGHTNESS: u8 = 48;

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

#[inline]
fn clear<W>(led: &mut W)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let off = RGB8::new(0, 0, 0);
    let frame = [off; LED_COUNT];
    write_frame(led, &frame, 255);
}

pub fn q_alpha_strike<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let off = RGB8::new(0, 0, 0);
    let gold = RGB8::new(255, 220, 95);
    let cyan = RGB8::new(80, 255, 160);
    let mut frame = [off; LED_COUNT];

    for _ in 0..2 {
        for jump in [0, 3, 6, 9] {
            frame.fill(off);
            frame[jump] = gold;
            frame[(jump + 1) % LED_COUNT] = cyan;
            frame[(jump + LED_COUNT - 1) % LED_COUNT] = cyan;
            write_frame(led, &frame, 255);
            delay.delay_millis(50);
        }
    }
    clear(led);
}

pub fn w_meditate<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let calm = RGB8::new(30, 200, 120);
    let aura = RGB8::new(255, 225, 130);
    let mut frame = [calm; LED_COUNT];

    for pulse in [120_u8, 170, 220, 170] {
        for (i, px) in frame.iter_mut().enumerate() {
            *px = if i % 2 == 0 { calm } else { aura };
        }
        write_frame(led, &frame, pulse);
        delay.delay_millis(150);
    }

    for _ in 0..14 {
        for (i, px) in frame.iter_mut().enumerate() {
            *px = if i % 3 == 0 { aura } else { calm };
        }
        write_frame(led, &frame, 140);
        delay.delay_millis(200);
    }
    clear(led);
}

pub fn e_wuju_style<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let blade = RGB8::new(255, 245, 170);
    let spark = RGB8::new(70, 255, 150);
    let mut frame = [blade; LED_COUNT];

    for _ in 0..3 {
        for (i, px) in frame.iter_mut().enumerate() {
            *px = if i % 2 == 0 { blade } else { spark };
        }
        write_frame(led, &frame, 255);
        delay.delay_millis(50);
        write_frame(led, &frame, 170);
        delay.delay_millis(50);
    }
    clear(led);
}

pub fn r_highlander<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let off = RGB8::new(0, 0, 0);
    let rush = RGB8::new(255, 235, 120);
    let trail = RGB8::new(70, 255, 150);
    let mut frame = [off; LED_COUNT];

    for _ in 0..2 {
        for head in 0..LED_COUNT {
            frame.fill(off);
            frame[head] = rush;
            frame[(head + LED_COUNT - 1) % LED_COUNT] = trail;
            frame[(head + LED_COUNT - 2) % LED_COUNT] = trail;
            write_frame(led, &frame, 250);
            delay.delay_millis(35);
        }
    }

    frame.fill(rush);
    write_frame(led, &frame, 255);
    delay.delay_millis(80);
    clear(led);
}

pub fn death_fade<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let death = RGB8::new(70, 80, 45);
    let frame = [death; LED_COUNT];
    write_frame(led, &frame, 190);
    delay.delay_millis(170);
    write_frame(led, &frame, 110);
    delay.delay_millis(170);

    for b in (0..=110).rev().step_by(5) {
        write_frame(led, &frame, b as u8);
        delay.delay_millis(75);
    }
    clear(led);
}
