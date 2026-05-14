use crate::host_protocol::LineAccumulator;
use crate::led_io::{clear_leds, write_frame};
use crate::timing::{blocking_ms, interruptible_ms};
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

/// Master Yi **Alpha Strike** — `total_ms` boyunca yeşil yanıp sönüş (LoL’deki süre sabitine yaklaşır).
pub fn run_yi_alpha_strike<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(1);
    let on_base: u32 = 50;
    let off_base: u32 = 72;
    let bright = [RGB8::new(38, 255, 108); crate::constants::LED_COUNT];
    let ping = [RGB8::new(55, 245, 92); crate::constants::LED_COUNT];
    let mut spent: u32 = 0;
    let mut phase: u32 = 0;
    while spent < total_ms {
        let rem = total_ms - spent;
        let chunk = if phase % 2 == 0 {
            on_base.min(rem)
        } else {
            off_base.min(rem)
        };
        if phase % 2 == 0 {
            let on_i = phase / 2;
            let br = (236u8).saturating_add((on_i % 4) as u8 * 5).min(255);
            if on_i % 3 == 1 {
                write_frame(led, &ping, br);
            } else {
                write_frame(led, &bright, br);
            }
        } else {
            clear_leds(led);
        }
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led);
            return true;
        }
        spent += chunk;
        phase = phase.wrapping_add(1);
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
