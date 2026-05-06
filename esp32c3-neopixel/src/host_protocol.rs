pub const LINE_CAP: usize = 192;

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
    if b.is_ascii_lowercase() {
        b - (b'a' - b'A')
    } else {
        b
    }
}

#[inline]
pub fn is_attack_command_letter(b: u8) -> bool {
    ascii_upper_byte(b) == b'A'
}

pub fn wire_from_skill_letter(b: u8) -> Option<u8> {
    match ascii_upper_byte(b) {
        b'Q' => Some(b'Q'),
        b'W' => Some(b'W'),
        b'E' => Some(b'E'),
        b'R' => Some(b'R'),
        _ => None,
    }
}
