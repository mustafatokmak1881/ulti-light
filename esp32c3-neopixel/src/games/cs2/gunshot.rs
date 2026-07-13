//! Indoor gunshot muzzle flash — user color from [`gunshot_config`].
//!
//! Wire: `F` (fire), `CGrrrgggbbb` (color), `CY0`/`CY1` (random).

use crate::games::cs2::gunshot_config;
use crate::host_protocol::LineAccumulator;
use crate::led_io::{clear_leds, write_frame};
use crate::timing::blocking_ms_drain_rx;
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

const FLASH_MS: u32 = 16;
const EMBER_MS: u32 = 10;
const TAIL_MS: u32 = 6;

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

    let (r, g, b) = gunshot_config::color_for_shot();
    let hot = [
        RGB8::new(
            brighten(r, 20),
            brighten(g, 30),
            brighten(b, 40),
        );
        crate::constants::LED_COUNT
    ];
    write_frame(led, &hot, 255);
    // Drain during flash so spray `F`s queue instead of overflowing BLE/USB FIFOs.
    blocking_ms_drain_rx(delay, rx_drain, acc, FLASH_MS);

    let ember = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
    write_frame(led, &ember, 200);
    blocking_ms_drain_rx(delay, rx_drain, acc, EMBER_MS);

    let tail = [
        RGB8::new(r / 2, g / 3, b / 4);
        crate::constants::LED_COUNT
    ];
    write_frame(led, &tail, 80);
    blocking_ms_drain_rx(delay, rx_drain, acc, TAIL_MS);

    clear_leds(led);
}

#[inline]
fn brighten(c: u8, add: u8) -> u8 {
    c.saturating_add(add).min(255)
}
