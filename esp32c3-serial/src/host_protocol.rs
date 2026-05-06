//! Masaüstünden gelen **satır tabanlı** komutlar (USB CDC, `\n` / `\r\n`).
//!
//! - Yetenek: `Q` `W` `E` `R` (ASCII); ikili `0x01`…`0x0F` (bit7=0). Onay: `0x80 | wire_bit` + `\n`.
//! - **Oto atış / ateş:** tek `A` → kısa tek nabız; onay `0x80 | WIRE_ACK_ATTACK` (bit6, ikili host satırında kullanılmaz).

pub const LINE_CAP: usize = 192;

pub const WIRE_BIT_R: u8 = 1 << 0;
pub const WIRE_BIT_E: u8 = 1 << 1;
pub const WIRE_BIT_Q: u8 = 1 << 2;
pub const WIRE_BIT_W: u8 = 1 << 3;

pub const WIRE_ACK_BASE: u8 = 0x80;
/// Onay bayrağı (yalnız TX); host `A` gönderir, `0x0A` (LF) ile karışmaz.
pub const WIRE_ACK_ATTACK: u8 = 1 << 6;
pub const WIRE_MASK_LOW_NIBBLE: u8 = 0x0F;

#[inline]
pub fn trim_ascii_ws(mut s: &[u8]) -> &[u8] {
    while let Some((&first, rest)) = s.split_first() {
        if first == b' ' || first == b'\t' {
            s = rest;
        } else {
            break;
        }
    }
    while let Some((&last, rest)) = s.split_last() {
        if last == b' ' || last == b'\t' {
            s = rest;
        } else {
            break;
        }
    }
    s
}

#[inline]
fn ascii_upper_byte(b: u8) -> u8 {
    if b >= b'a' && b <= b'z' {
        b - (b'a' - b'A')
    } else {
        b
    }
}

#[inline]
pub fn is_attack_command_letter(b: u8) -> bool {
    ascii_upper_byte(b) == b'A'
}

/// Tek ASCII yetenek harfi → kablo bayrağı (`R` = bit0 … `W` = bit3).
pub fn wire_from_skill_letter(b: u8) -> Option<u8> {
    match ascii_upper_byte(b) {
        b'R' => Some(WIRE_BIT_R),
        b'E' => Some(WIRE_BIT_E),
        b'Q' => Some(WIRE_BIT_Q),
        b'W' => Some(WIRE_BIT_W),
        _ => None,
    }
}

/// Kompakt ikili satır (tek bayt): geçerli yetenek bayrağı maskesi varsa `Some(b)`, yoksa `None`.
pub fn wire_from_binary_line_byte(b: u8) -> Option<u8> {
    if b == 0 || (b & 0x80) != 0 || (b & 0xF0) != 0 {
        return None;
    }
    let flags = b & WIRE_MASK_LOW_NIBBLE;
    if flags == 0 {
        None
    } else {
        Some(b)
    }
}
