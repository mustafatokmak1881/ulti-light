//! Indoor gunshot muzzle flash — warm white/orange burst that fades quickly.
//!
//! Wire: `F` (from desktop `games/cs2/wire.rs`).

use crate::host_protocol::LineAccumulator;
use crate::led_io::{clear_leds, write_frame};
use crate::timing::blocking_ms;
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

const FLASH_MS: u32 = 16;
const EMBER_MS: u32 = 10;
const TAIL_MS: u32 = 6;

/// Short non-preemptible burst so spray fire still feels snappy.
pub fn run_gunshot<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();

    let hot = [RGB8::new(255, 245, 220); crate::constants::LED_COUNT];
    write_frame(led, &hot, 255);
    blocking_ms(delay, FLASH_MS);

    let ember = [RGB8::new(255, 140, 40); crate::constants::LED_COUNT];
    write_frame(led, &ember, 200);
    blocking_ms(delay, EMBER_MS);

    let tail = [RGB8::new(120, 30, 8); crate::constants::LED_COUNT];
    write_frame(led, &tail, 80);
    blocking_ms(delay, TAIL_MS);

    clear_leds(led);
    let mut buf = [0u8; 128];
    loop {
        let n = rx_drain(&mut buf);
        if n == 0 {
            break;
        }
        acc.push_bytes(&buf[..n]);
    }
}
