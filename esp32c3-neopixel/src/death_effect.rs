use crate::host_protocol::LineAccumulator;
use crate::led_io::clear_leds;
use crate::primitives::{run_flash, run_solid};
use crate::timing::blocking_ms;
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

/// Masaüstü ölüm nabzı (`D` tek satır).
pub fn run_death_heartbeat<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.clear_pending_build();
    if run_solid(led, delay, rx_drain, acc, 255, 0, 0, 255, 820) {
        clear_leds(led);
        return;
    }
    if run_solid(led, delay, rx_drain, acc, 0, 0, 0, 255, 95) {
        clear_leds(led);
        return;
    }
    let cycles: [((u8, u8, u8), u8, u16, u16, u16, u16, u16); 7] = [
        ((248, 0, 0), 248, 105, 108, 78, 118, 360),
        ((228, 0, 0), 230, 118, 128, 84, 138, 440),
        ((195, 0, 0), 205, 138, 158, 94, 172, 540),
        ((155, 0, 0), 170, 158, 185, 104, 200, 630),
        ((118, 0, 0), 130, 172, 225, 118, 248, 740),
        ((72, 0, 0), 88, 205, 270, 138, 310, 980),
        ((38, 0, 0), 58, 238, 310, 158, 368, 1180),
    ];
    for (rgb, br, lub_on, lub_off, dub_on, dub_off, rest_dark) in cycles {
        let (r, g, b) = rgb;
        let dr = (r as u16 * 85 / 100).min(255) as u8;
        let dg = (g as u16 * 85 / 100).min(255) as u8;
        let db = (b as u16 * 85 / 100).min(255) as u8;
        let dub_br = (br as u16 * 78 / 100).min(255) as u8;
        if run_flash(led, delay, rx_drain, acc, r, g, b, br, lub_on, lub_off, 1) {
            clear_leds(led);
            return;
        }
        if run_flash(
            led,
            delay,
            rx_drain,
            acc,
            dr,
            dg,
            db,
            dub_br,
            dub_on,
            dub_off,
            1,
        ) {
            clear_leds(led);
            return;
        }
        if run_solid(led, delay, rx_drain, acc, 0, 0, 0, 255, rest_dark) {
            clear_leds(led);
            return;
        }
        blocking_ms(delay, 40);
    }
    clear_leds(led);
}
