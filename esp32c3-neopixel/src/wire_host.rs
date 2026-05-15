//! Host üretimi: `F:<72 hex RRGGBB×12>:<parlaklık>` çerçeve, `W:<ms>` bekleme (UART kesilebilir).

use crate::constants::LED_COUNT;
use crate::host_protocol::LineAccumulator;
use crate::led_io::{clear_leds, write_frame};
use crate::timing::interruptible_ms;
use esp_hal::delay::Delay;
use esp_println::println;
use smart_leds::{RGB8, SmartLedsWrite};

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(10 + (b - b'a')),
        b'A'..=b'F' => Some(10 + (b - b'A')),
        _ => None,
    }
}

fn parse_hex_byte(a: u8, b: u8) -> Option<u8> {
    let hi = hex_val(a)?;
    let lo = hex_val(b)?;
    Some(hi * 16 + lo)
}

/// `F:` satırı başarıyla gösterildiyse `true`.
pub fn try_wire_host_frame<W>(trimmed: &[u8], led: &mut W) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    if trimmed.len() < 2 + 72 + 1 + 1 {
        return false;
    }
    if !trimmed[..2].eq_ignore_ascii_case(b"F:") {
        return false;
    }
    let rest = &trimmed[2..];
    if rest.len() < 72 + 1 {
        return false;
    }
    let (hex72, after) = rest.split_at(72);
    if after.first() != Some(&b':') {
        return false;
    }
    let br_slice = &after[1..];
    if br_slice.is_empty() || br_slice.len() > 3 {
        return false;
    }
    let mut br: u32 = 0;
    for &b in br_slice {
        if !b.is_ascii_digit() {
            return false;
        }
        br = br * 10 + u32::from(b - b'0');
        if br > 255 {
            return false;
        }
    }
    let br = br as u8;

    let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];
    for i in 0..LED_COUNT {
        let o = i * 6;
        let Some(r) = parse_hex_byte(hex72[o], hex72[o + 1]) else {
            return false;
        };
        let Some(g) = parse_hex_byte(hex72[o + 2], hex72[o + 3]) else {
            return false;
        };
        let Some(b) = parse_hex_byte(hex72[o + 4], hex72[o + 5]) else {
            return false;
        };
        frame[i] = RGB8::new(r, g, b);
    }

    write_frame(led, &frame, br);
    println!("[neopixel] F frame");
    true
}

fn parse_decimal_u32(s: &[u8]) -> Option<u32> {
    if s.is_empty() || s.len() > 7 {
        return None;
    }
    let mut v: u64 = 0;
    for &b in s {
        if !b.is_ascii_digit() {
            return None;
        }
        v = v * 10 + u64::from(b - b'0');
        if v > 600_000 {
            return None;
        }
    }
    Some(v as u32)
}

/// `W:<ms>` masaüstü gecikmesi. Yeni satır gelirse kesilir, halka söner.
pub fn try_wire_host_wait<W, F>(
    trimmed: &[u8],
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
    if trimmed.len() < 3 {
        return false;
    }
    if !trimmed[..2].eq_ignore_ascii_case(b"W:") {
        return false;
    }
    let Some(ms) = parse_decimal_u32(&trimmed[2..]) else {
        return false;
    };
    println!("[neopixel] W {ms} ms");
    if ms == 0 {
        return true;
    }
    if interruptible_ms(delay, rx_drain, acc, ms) {
        clear_leds(led);
    }
    true
}
