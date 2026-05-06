use esp_hal::delay::Delay;
use smart_leds::{brightness, RGB8, SmartLedsWrite};

const LED_COUNT: usize = 12;

// Miss Fortune temasi icin vitrin parlakligi.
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

pub fn q_double_up<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let off = RGB8::new(0, 0, 0);
    let shot = RGB8::new(255, 190, 95);
    let ricochet = RGB8::new(255, 75, 120);
    let mut frame = [off; LED_COUNT];

    for head in [0, 4, 8] {
        frame.fill(off);
        frame[head] = shot;
        frame[(head + 1) % LED_COUNT] = ricochet;
        write_frame(led, &frame, 255);
        delay.delay_millis(40);
    }
    clear(led);
}

pub fn w_strut<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let speed = RGB8::new(255, 95, 150);
    let gold = RGB8::new(255, 210, 90);
    let off = RGB8::new(0, 0, 0);
    let mut frame = [off; LED_COUNT];

    for _ in 0..20 {
        for head in 0..LED_COUNT {
            frame.fill(off);
            frame[head] = speed;
            frame[(head + LED_COUNT - 1) % LED_COUNT] = gold;
            frame[(head + LED_COUNT - 2) % LED_COUNT] = speed;
            write_frame(led, &frame, 220);
            delay.delay_millis(12);
        }
    }
    clear(led);
}

pub fn e_make_it_rain<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let off = RGB8::new(0, 0, 0);
    let rain = RGB8::new(110, 155, 255);
    let danger = RGB8::new(255, 70, 120);
    let mut frame = [off; LED_COUNT];

    for t in 0..20 {
        frame.fill(off);
        for i in 0..LED_COUNT {
            if (i + t) % 3 == 0 {
                frame[i] = rain;
            } else if (i + t) % 4 == 0 {
                frame[i] = danger;
            }
        }
        write_frame(led, &frame, 210);
        delay.delay_millis(100);
    }
    clear(led);
}

pub fn r_bullet_time<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let off = RGB8::new(0, 0, 0);
    let bullet = RGB8::new(255, 220, 120);
    let muzzle = RGB8::new(255, 110, 55);
    let pink = RGB8::new(255, 65, 130);
    let mut frame = [off; LED_COUNT];

    for _ in 0..15 {
        for head in 0..LED_COUNT {
            frame.fill(off);
            frame[head] = bullet;
            frame[(head + 1) % LED_COUNT] = muzzle;
            frame[(head + LED_COUNT - 1) % LED_COUNT] = pink;
            write_frame(led, &frame, 255);
            delay.delay_millis(16);
        }
    }
    clear(led);
}

pub fn death_fade<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let death = RGB8::new(120, 20, 40);
    let mut frame = [death; LED_COUNT];
    write_frame(led, &frame, 180);
    delay.delay_millis(180);
    write_frame(led, &frame, 100);
    delay.delay_millis(180);

    for b in (0..=100).rev().step_by(5) {
        write_frame(led, &frame, b as u8);
        delay.delay_millis(80);
    }

    frame.fill(RGB8::new(0, 0, 0));
    write_frame(led, &frame, 255);
}
