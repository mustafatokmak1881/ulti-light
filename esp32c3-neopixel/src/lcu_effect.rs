use crate::host_protocol::LineAccumulator;
use crate::led_io::clear_leds;
use crate::primitives::{run_flash, run_solid};
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

/// Masaüstü `lcu_led_effects`: `0`…`6` tek satır.
pub fn run_lcu_milestone<W, F>(
    digit: u8,
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    match digit {
        b'0' => {
            let _ = run_flash(led, delay, rx_drain, acc, 40, 160, 255, 220, 70, 70, 2);
            let _ = run_flash(led, delay, rx_drain, acc, 20, 100, 200, 200, 50, 50, 2);
        }
        b'1' => {
            let _ = run_flash(led, delay, rx_drain, acc, 255, 160, 40, 230, 32, 28, 2);
            let _ = run_flash(led, delay, rx_drain, acc, 255, 160, 40, 230, 32, 28, 2);
        }
        b'2' => {
            let _ = run_flash(led, delay, rx_drain, acc, 160, 100, 255, 210, 38, 32, 2);
        }
        b'3' => {
            let _ = run_flash(led, delay, rx_drain, acc, 255, 200, 90, 245, 55, 55, 3);
            let _ = run_flash(led, delay, rx_drain, acc, 255, 200, 90, 235, 40, 36, 2);
        }
        b'4' => {
            let _ = run_flash(led, delay, rx_drain, acc, 50, 190, 215, 215, 36, 32, 2);
            let _ = run_flash(led, delay, rx_drain, acc, 210, 235, 255, 195, 45, 50, 2);
            let _ = run_solid(led, delay, rx_drain, acc, 30, 120, 150, 120, 180);
        }
        b'5' => {
            let _ = run_solid(led, delay, rx_drain, acc, 30, 255, 95, 255, 180);
            let _ = run_flash(led, delay, rx_drain, acc, 255, 245, 80, 245, 38, 34, 4);
            let _ = run_flash(led, delay, rx_drain, acc, 70, 255, 130, 240, 32, 28, 2);
            let _ = run_flash(led, delay, rx_drain, acc, 240, 255, 255, 230, 48, 40, 3);
            let _ = run_solid(led, delay, rx_drain, acc, 40, 200, 100, 200, 420);
        }
        b'6' => {
            let _ = run_solid(led, delay, rx_drain, acc, 90, 40, 120, 245, 220);
            let _ = run_flash(led, delay, rx_drain, acc, 140, 80, 200, 200, 95, 95, 2);
            let _ = run_flash(led, delay, rx_drain, acc, 60, 55, 110, 175, 40, 36, 2);
            let _ = run_flash(led, delay, rx_drain, acc, 40, 50, 95, 150, 120, 130, 2);
            let _ = run_solid(led, delay, rx_drain, acc, 15, 25, 55, 95, 650);
        }
        _ => {}
    }
    clear_leds(led);
}
