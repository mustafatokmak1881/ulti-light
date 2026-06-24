//! New visual event: bump generation + ESP `c`; the line after `c` is written under a **single serial lock**
//! (so no other `send_line` can slip between tokio tasks).

use std::sync::atomic::{AtomicU64, Ordering};

use crate::serial_link::AutoSerialPort;

static LED_VISUAL_GENERATION: AtomicU64 = AtomicU64::new(0);

#[inline]
pub fn take_led_generation_with_line(serial: &AutoSerialPort, line: &str) -> u64 {
    let g = LED_VISUAL_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = serial.send_lines_concatenated(&["c", line]);
    g
}
