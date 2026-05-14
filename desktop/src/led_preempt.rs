//! Yeni görsel olay: nesil artır + ESP’de şerit temizle (`c`).

use std::sync::atomic::{AtomicU64, Ordering};

use crate::serial_link::AutoSerialPort;

static LED_VISUAL_GENERATION: AtomicU64 = AtomicU64::new(0);

#[inline]
pub fn take_led_generation(serial: &AutoSerialPort) -> u64 {
    let g = LED_VISUAL_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = serial.send_line("c");
    g
}
