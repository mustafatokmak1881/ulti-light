use esp_hal::delay::Delay;
use smart_leds::{brightness, RGB8, SmartLedsWrite};

pub const LED_COUNT: usize = 12;
const USB_SAFE_MAX_BRIGHTNESS: u8 = 32;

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

pub fn q_steel_tempest<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let off = RGB8::new(0, 0, 0);
    let steel = RGB8::new(210, 240, 255);
    let wind = RGB8::new(30, 180, 255);
    let mut frame = [off; LED_COUNT];

    for head in 0..LED_COUNT {
        frame.fill(off);
        frame[head] = steel;
        if head > 0 {
            frame[head - 1] = wind;
        }
        write_frame(led, &frame, 220);
        delay.delay_millis(25);
    }

    clear(led);
}

pub fn w_wind_wall<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let off = RGB8::new(0, 0, 0);
    let wall = RGB8::new(40, 220, 255);
    let edge = RGB8::new(10, 80, 120);
    let mut frame = [off; LED_COUNT];
    let mid = LED_COUNT / 2;

    for radius in 0..=mid {
        frame.fill(off);
        let left = (mid + LED_COUNT - radius) % LED_COUNT;
        let right = (mid + radius) % LED_COUNT;
        frame[left] = wall;
        frame[right] = wall;
        if radius > 0 {
            frame[(left + 1) % LED_COUNT] = edge;
            frame[(right + LED_COUNT - 1) % LED_COUNT] = edge;
        }
        write_frame(led, &frame, 200);
        delay.delay_millis(45);
    }

    for pulse in [170_u8, 220_u8, 170_u8] {
        for px in &mut frame {
            *px = wall;
        }
        write_frame(led, &frame, pulse);
        delay.delay_millis(90);
    }

    clear(led);
}

pub fn e_sweeping_blade<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let off = RGB8::new(0, 0, 0);
    let dash = RGB8::new(255, 220, 130);
    let trail1 = RGB8::new(120, 80, 20);
    let trail2 = RGB8::new(60, 30, 10);
    let mut frame = [off; LED_COUNT];

    for _ in 0..2 {
        for head in 0..LED_COUNT {
            frame.fill(off);
            frame[head] = dash;
            frame[(head + LED_COUNT - 1) % LED_COUNT] = trail1;
            frame[(head + LED_COUNT - 2) % LED_COUNT] = trail2;
            write_frame(led, &frame, 210);
            delay.delay_millis(22);
        }
    }

    clear(led);
}

pub fn r_last_breath<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let off = RGB8::new(0, 0, 0);
    let wind = RGB8::new(0, 255, 210);
    let flash = RGB8::new(255, 255, 255);
    let mut frame = [off; LED_COUNT];

    // Hazirlik girdabi
    for _ in 0..2 {
        for head in 0..LED_COUNT {
            frame.fill(off);
            frame[head] = wind;
            frame[(head + LED_COUNT - 1) % LED_COUNT] = RGB8::new(0, 120, 90);
            frame[(head + LED_COUNT - 2) % LED_COUNT] = RGB8::new(0, 60, 45);
            write_frame(led, &frame, 190);
            delay.delay_millis(28);
        }
    }

    // Havada seri vurus parlamasi
    for _ in 0..4 {
        frame.fill(flash);
        write_frame(led, &frame, 255);
        delay.delay_millis(45);
        frame.fill(wind);
        write_frame(led, &frame, 150);
        delay.delay_millis(45);
    }

    // Sonraki yavas sonus
    frame.fill(wind);
    for b in (0..=180).rev().step_by(12) {
        write_frame(led, &frame, b as u8);
        delay.delay_millis(20);
    }

    clear(led);
}
