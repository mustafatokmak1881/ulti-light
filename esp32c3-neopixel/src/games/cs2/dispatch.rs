//! Route `C?` wire lines to CS2 effects (`CK`, `CH`, `CX`, …).

use super::effects;
use super::gunshot;
use crate::host_protocol::{ascii_upper_byte, LineAccumulator};
use esp_hal::delay::Delay;
use smart_leds::{SmartLedsWrite, RGB8};

pub fn run_cs2_command<W, F>(
    slot: u8,
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    match ascii_upper_byte(slot) {
        b'K' => effects::run_kill(led, delay, rx_drain, acc),
        b'H' => effects::run_headshot(led, delay, rx_drain, acc),
        b'I' => effects::run_hit(led, delay, rx_drain, acc),
        b'X' => effects::run_death(led, delay, rx_drain, acc),
        b'V' => effects::run_hurt(led, delay, rx_drain, acc),
        b'A' => effects::run_assist(led, delay, rx_drain, acc),
        b'R' => effects::run_round_live(led, delay, rx_drain, acc),
        b'W' => effects::run_round_won(led, delay, rx_drain, acc),
        b'L' => effects::run_round_lost(led, delay, rx_drain, acc),
        b'B' => {
            super::bomb_ticker::start();
            acc.reset_line_buffer_only();
        }
        b'D' => effects::run_bomb_defused(led, delay, rx_drain, acc),
        b'M' => effects::run_smoke_thrown(led, delay, rx_drain, acc),
        b'J' => effects::run_flash_thrown(led, delay, rx_drain, acc),
        b'E' => effects::run_he_thrown(led, delay, rx_drain, acc),
        b'F' => gunshot::run_gunshot(led, delay, rx_drain, acc),
        _ => {}
    }
}
