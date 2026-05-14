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
pub fn ascii_upper_byte(b: u8) -> u8 {
    if b >= b'a' && b <= b'z' {
        b - (b'a' - b'A')
    } else {
        b
    }
}

/// Seri satır biriktirme (ana döngü + animasyon içi RX poll ortak).
pub struct LineAccumulator {
    line: [u8; LINE_CAP],
    len: usize,
    pub pending: [u8; LINE_CAP],
    pub pending_len: usize,
    pub has_pending: bool,
}

impl LineAccumulator {
    pub const fn new() -> Self {
        Self {
            line: [0; LINE_CAP],
            len: 0,
            pending: [0; LINE_CAP],
            pending_len: 0,
            has_pending: false,
        }
    }

    /// Tek bayt (ana döngüyle aynı kurallar). Tam satır gelince `pending` dolar.
    pub fn push_byte(&mut self, byte: u8) {
        match byte {
            b'\r' => {}
            b'\n' => {
                if self.len == 0 {
                    return;
                }
                let trimmed = trim_ascii_ws(&self.line[..self.len]);
                if !trimmed.is_empty() {
                    let n = trimmed.len().min(LINE_CAP);
                    self.pending[..n].copy_from_slice(&trimmed[..n]);
                    self.pending_len = n;
                    self.has_pending = true;
                }
                self.len = 0;
            }
            _ => {
                if self.len < LINE_CAP {
                    self.line[self.len] = byte;
                    self.len += 1;
                } else {
                    self.len = 0;
                }
            }
        }
    }

    pub fn push_bytes(&mut self, chunk: &[u8]) {
        for &b in chunk {
            self.push_byte(b);
        }
    }

    /// Uzun `RAIN` öncesi: eski `pending`/yarım satır kaldıysa ilk `interruptible_ms` yanlışlıkla “kesildi” sanır.
    pub fn clear_pending_build(&mut self) {
        self.has_pending = false;
        self.pending_len = 0;
        self.len = 0;
    }

    /// Tamamlanmış `pending` satırını koruyarak yalnızca yarım satır tamponunu sıfırla (yağmur başında).
    pub fn reset_line_buffer_only(&mut self) {
        self.len = 0;
    }
}
