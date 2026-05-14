use crate::host_protocol::LineAccumulator;
use crate::led_io::{clear_leds, write_frame};
use crate::timing::{blocking_ms, blocking_ms_drain_rx, interruptible_ms};
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

pub fn run_solid<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    hold_ms: u16,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
    write_frame(led, &frame, brightness_level);
    interruptible_ms(delay, rx_drain, acc, hold_ms as u32)
}

pub fn run_flash<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    on_ms: u16,
    off_ms: u16,
    count: u8,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let on = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
    let off = [RGB8::new(0, 0, 0); crate::constants::LED_COUNT];
    let total = on_ms as u32 + off_ms as u32;
    let short_nonpreempt = count == 1 && total > 0 && total <= 120;
    if short_nonpreempt {
        // `clear_pending_build` kısa milestone’da tüm RX FIFO’sunu siliyordu (E sonrası bekleyen `R` vb.).
        acc.reset_line_buffer_only();
    }
    for _ in 0..count {
        write_frame(led, &on, brightness_level);
        if short_nonpreempt {
            blocking_ms(delay, on_ms as u32);
        } else if interruptible_ms(delay, rx_drain, acc, on_ms as u32) {
            return true;
        }
        write_frame(led, &off, 255);
        if short_nonpreempt {
            blocking_ms(delay, off_ms as u32);
        } else if interruptible_ms(delay, rx_drain, acc, off_ms as u32) {
            return true;
        }
    }
    if short_nonpreempt {
        let mut buf = [0u8; 128];
        loop {
            let n = rx_drain(&mut buf);
            if n == 0 {
                break;
            }
            acc.push_bytes(&buf[..n]);
        }
    }
    false
}

/// Tek satır: tüm halka renk + kısa blok + sönük. Kesinti → `true`, `acc`’de son komut kalır.
pub fn run_blip<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    br: u8,
    on_ms: u16,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // Yarım satırı temizle; tam satır FIFO’sunu silme — yağmur sonrası kuyrukta `R`/`c`/milestone varken
    // bir `A` blip’i tüm bekleyen komutları yok ediyordu.
    acc.reset_line_buffer_only();
    let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
    write_frame(led, &frame, br);
    let ms = (on_ms as u32).clamp(3, 14);
    if interruptible_ms(delay, rx_drain, acc, ms) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    let mut buf = [0u8; 128];
    loop {
        let n = rx_drain(&mut buf);
        if n == 0 {
            break;
        }
        acc.push_bytes(&buf[..n]);
    }
    false
}

/// Master Yi **Alpha Strike** — ardışık yeşil yanıp sönüşler (sıçrama vurgusu).
pub fn run_yi_alpha_strike<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(
        led,
        delay,
        rx_drain,
        acc,
        40,
        255,
        112,
        255,
        48,
        22,
        4,
    ) {
        clear_leds(led);
        return true;
    }
    if interruptible_ms(delay, rx_drain, acc, 22) {
        clear_leds(led);
        return true;
    }
    if run_flash(
        led,
        delay,
        rx_drain,
        acc,
        55,
        235,
        95,
        255,
        38,
        20,
        3,
    ) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    let mut buf = [0u8; 128];
    loop {
        let n = rx_drain(&mut buf);
        if n == 0 {
            break;
        }
        acc.push_bytes(&buf[..n]);
    }
    false
}

/// Master Yi **Meditate**. Kesinti kullanmaz — `interruptible_ms` sıradaki **`YW`** satırına ilk efekti bölerek “çift basış” hissini yaratıyordu.
pub fn run_yi_w_meditate<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(1);
    let period = 760u32.max(2);
    let half = period / 2;
    let mut spent: u32 = 0;
    const TICK: u32 = 44;

    while spent < total_ms {
        let cycle_t = spent % period;
        let phase_u16: u16 = if cycle_t < half {
            ((cycle_t as u32 * 256 / half) as u16).min(256)
        } else {
            (((period - cycle_t) as u32 * 256 / half) as u16).min(256)
        };
        let p = phase_u16 as u32;
        let r = (16u32 + p * 95 / 256).min(255) as u8;
        let g = (48u32 + p * 130 / 256).min(255) as u8;
        let b = (130u32 + p * 110 / 256).min(255) as u8;
        let br = (88u32 + p * (255 - 88) / 256).min(255) as u8;
        let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
        write_frame(led, &frame, br);

        let chunk = TICK.min(total_ms - spent);
        blocking_ms_drain_rx(delay, rx_drain, acc, chunk);
        spent += chunk;
    }
    clear_leds(led);
}
