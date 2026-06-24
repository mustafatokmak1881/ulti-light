pub const LINE_CAP: usize = 192;
/// Complete-line queue: FIFO instead of a single `pending` — in one `drain`, sequences like `A\nc\n` no longer drop the prior line.
pub const LINE_QUEUE_CAP: usize = 16;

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

/// Serial line accumulation (shared by main loop + in-animation RX poll).
pub struct LineAccumulator {
    line: [u8; LINE_CAP],
    len: usize,
    q_lines: [[u8; LINE_CAP]; LINE_QUEUE_CAP],
    q_lens: [usize; LINE_QUEUE_CAP],
    q_head: usize,
    q_count: usize,
}

impl LineAccumulator {
    pub const fn new() -> Self {
        Self {
            line: [0; LINE_CAP],
            len: 0,
            q_lines: [[0; LINE_CAP]; LINE_QUEUE_CAP],
            q_lens: [0; LINE_QUEUE_CAP],
            q_head: 0,
            q_count: 0,
        }
    }

    fn enqueue_completed_line(&mut self, trimmed: &[u8]) {
        if trimmed.is_empty() {
            return;
        }
        let n = trimmed.len().min(LINE_CAP);
        while self.q_count >= LINE_QUEUE_CAP {
            self.drop_oldest_line();
        }
        let tail = (self.q_head + self.q_count) % LINE_QUEUE_CAP;
        self.q_lines[tail][..n].copy_from_slice(&trimmed[..n]);
        self.q_lens[tail] = n;
        self.q_count += 1;
    }

    fn drop_oldest_line(&mut self) {
        if self.q_count == 0 {
            return;
        }
        self.q_head = (self.q_head + 1) % LINE_QUEUE_CAP;
        self.q_count -= 1;
    }

    /// Whether the completed-line queue has a pending entry (animation cut / milestone, etc.).
    #[inline]
    pub fn has_pending_line(&self) -> bool {
        self.q_count > 0
    }

    /// Copy the front complete line without dequeuing.
    #[must_use]
    pub fn peek_front_line(&self, out: &mut [u8; LINE_CAP]) -> Option<usize> {
        if self.q_count == 0 {
            return None;
        }
        let slot = self.q_head;
        let n = self.q_lens[slot];
        out[..n].copy_from_slice(&self.q_lines[slot][..n]);
        Some(n)
    }

    /// Copy and dequeue the front complete line; `None` if empty.
    pub fn pop_front_line(&mut self, out: &mut [u8; LINE_CAP]) -> Option<usize> {
        if self.q_count == 0 {
            return None;
        }
        let slot = self.q_head;
        let n = self.q_lens[slot];
        out[..n].copy_from_slice(&self.q_lines[slot][..n]);
        self.q_head = (self.q_head + 1) % LINE_QUEUE_CAP;
        self.q_count -= 1;
        Some(n)
    }

    /// Single byte (same rules as main loop). Complete lines are enqueued in FIFO order.
    pub fn push_byte(&mut self, byte: u8) {
        match byte {
            b'\r' => {}
            b'\n' => {
                if self.len == 0 {
                    return;
                }
                let nline = self.len;
                let mut scratch = [0u8; LINE_CAP];
                scratch[..nline].copy_from_slice(&self.line[..nline]);
                let trimmed = trim_ascii_ws(&scratch[..nline]);
                self.enqueue_completed_line(trimmed);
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

    /// Completed queue is preserved; only reset the partial-line buffer (at rain start).
    pub fn reset_line_buffer_only(&mut self) {
        self.len = 0;
    }
}
