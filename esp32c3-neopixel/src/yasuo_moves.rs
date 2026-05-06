use esp_hal::delay::Delay;
use smart_leds::{brightness, RGB8, SmartLedsWrite};

pub const LED_COUNT: usize = 12;
// Karanlik oda sunumu icin yuksek ama halen USB dostu global tavan.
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

pub fn q_steel_tempest<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let off = RGB8::new(0, 0, 0);
    let steel = RGB8::new(230, 245, 255);
    let wind = RGB8::new(40, 200, 255);
    let violet = RGB8::new(95, 70, 210);
    let mut frame = [off; LED_COUNT];

    for _ in 0..2 {
        for head in 0..LED_COUNT {
            frame.fill(off);
            frame[head] = steel;
            frame[(head + LED_COUNT - 1) % LED_COUNT] = wind;
            frame[(head + LED_COUNT - 2) % LED_COUNT] = violet;
            write_frame(led, &frame, 235);
            delay.delay_millis(12);
        }
    }

    // Q ucunda kisa bir "cizgi patlamasi"
    for _ in 0..2 {
        for (idx, px) in frame.iter_mut().enumerate() {
            *px = if idx % 2 == 0 { steel } else { violet };
        }
        write_frame(led, &frame, 255);
        delay.delay_millis(16);
        frame.fill(off);
        write_frame(led, &frame, 120);
        delay.delay_millis(16);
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
    let wall = RGB8::new(70, 220, 255);
    let edge = RGB8::new(30, 130, 200);
    let violet = RGB8::new(80, 95, 200);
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
            if radius > 1 {
                frame[(left + 2) % LED_COUNT] = violet;
                frame[(right + LED_COUNT - 2) % LED_COUNT] = violet;
            }
        }
        write_frame(led, &frame, 230);
        delay.delay_millis(35);
    }

    // Duvar aktifken enerji darbeleri
    for pulse in [180_u8, 255_u8, 190_u8, 240_u8] {
        for (idx, px) in frame.iter_mut().enumerate() {
            *px = if idx % 3 == 0 { violet } else { wall };
        }
        write_frame(led, &frame, pulse);
        delay.delay_millis(70);
    }

    // Gercekte W duvari bir sure sahada kalir.
    for _ in 0..17 {
        for (idx, px) in frame.iter_mut().enumerate() {
            *px = if idx % 3 == 0 { violet } else { wall };
        }
        write_frame(led, &frame, 170);
        delay.delay_millis(190);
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
    let dash = RGB8::new(235, 245, 255);
    let trail1 = RGB8::new(70, 170, 255);
    let trail2 = RGB8::new(30, 80, 180);
    let spark = RGB8::new(180, 230, 255);
    let mut frame = [off; LED_COUNT];

    for _ in 0..3 {
        for head in 0..LED_COUNT {
            frame.fill(off);
            frame[head] = dash;
            frame[(head + LED_COUNT - 1) % LED_COUNT] = trail1;
            frame[(head + LED_COUNT - 2) % LED_COUNT] = trail2;
            frame[(head + 2) % LED_COUNT] = spark;
            write_frame(led, &frame, 240);
            delay.delay_millis(4);
        }
    }

    // Dash sonundaki mini impact
    for _ in 0..2 {
        for (idx, px) in frame.iter_mut().enumerate() {
            *px = if idx % 2 == 0 { dash } else { spark };
        }
        write_frame(led, &frame, 250);
        delay.delay_millis(20);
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
    let wind = RGB8::new(20, 235, 255);
    let flash = RGB8::new(255, 255, 255);
    let violet = RGB8::new(95, 90, 230);
    let gold = RGB8::new(210, 230, 255);
    let mut frame = [off; LED_COUNT];

    // Hazirlik girdabi
    for _ in 0..2 {
        for head in 0..LED_COUNT {
            frame.fill(off);
            frame[head] = wind;
            frame[(head + LED_COUNT - 1) % LED_COUNT] = RGB8::new(0, 120, 90);
            frame[(head + LED_COUNT - 2) % LED_COUNT] = violet;
            write_frame(led, &frame, 220);
            delay.delay_millis(14);
        }
    }

    // Havada seri vuruslar: beyaz + mor + altin
    for _ in 0..5 {
        frame.fill(flash);
        write_frame(led, &frame, 255);
        delay.delay_millis(20);

        for (idx, px) in frame.iter_mut().enumerate() {
            *px = if idx % 2 == 0 { violet } else { wind };
        }
        write_frame(led, &frame, 210);
        delay.delay_millis(20);

        for (idx, px) in frame.iter_mut().enumerate() {
            *px = if idx % 3 == 0 { gold } else { wind };
        }
        write_frame(led, &frame, 220);
        delay.delay_millis(20);
    }

    // Final patlama ve sonus
    frame.fill(flash);
    write_frame(led, &frame, 255);
    delay.delay_millis(30);

    for b in (0..=200).rev().step_by(10) {
        for (idx, px) in frame.iter_mut().enumerate() {
            *px = if idx % 2 == 0 { wind } else { violet };
        }
        write_frame(led, &frame, b as u8);
        delay.delay_millis(9);
    }

    clear(led);
}

pub fn death_fade<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    W::Error: core::fmt::Debug,
{
    let death = RGB8::new(40, 70, 120);
    let frame = [death; LED_COUNT];
    write_frame(led, &frame, 180);
    delay.delay_millis(170);
    write_frame(led, &frame, 110);
    delay.delay_millis(170);

    for b in (0..=110).rev().step_by(5) {
        write_frame(led, &frame, b as u8);
        delay.delay_millis(75);
    }
    clear(led);
}
