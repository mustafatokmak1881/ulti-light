//! Ölüm efekti — `D` tek satır.
//!
//! Akış: keskin kırmızı vuruş → kısa karanlık → giderek zayıflayan kalp atışı (lub-dub),
//! ardından yumuşak sönüm. Gerçek bir kalp atışı patternini taklit eder.

use crate::host_protocol::LineAccumulator;
use crate::led_io::clear_leds;
use crate::primitives::{run_flash, run_solid};
use crate::timing::blocking_ms;
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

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

    // 1) Keskin ilk vuruş: parlak kırmızı patlama (öldürücü darbe).
    if run_solid(led, delay, rx_drain, acc, 255, 25, 25, 255, 280) {
        clear_leds(led);
        return;
    }
    // 2) Hızlı bir kararma flaşı (şok).
    if run_solid(led, delay, rx_drain, acc, 90, 5, 5, 130, 90) {
        clear_leds(led);
        return;
    }
    if run_solid(led, delay, rx_drain, acc, 0, 0, 0, 255, 80) {
        clear_leds(led);
        return;
    }

    // 3) Kalp atışı: 7 tur, her tur lub-dub + dinlenme; her turda zayıflar.
    // (parlak_renk, parlak_br, lub_on, lub_off, dub_on, dub_off, rest_dark)
    let cycles: [((u8, u8, u8), u8, u16, u16, u16, u16, u16); 7] = [
        ((255,  20,  20), 250,  80, 100,  64, 110, 320), // güçlü
        ((230,  15,  15), 235,  90, 120,  72, 130, 400),
        ((195,  10,  10), 215, 110, 145,  84, 158, 500),
        ((150,   8,   8), 180, 132, 175,  98, 188, 620), // zayıflıyor
        ((110,   6,   6), 145, 158, 215, 118, 232, 760),
        (( 70,   4,   4), 105, 195, 260, 138, 290, 950),
        (( 35,   2,   2),  65, 235, 305, 158, 350,1150), // son sönüş
    ];
    for (rgb, br, lub_on, lub_off, dub_on, dub_off, rest_dark) in cycles {
        let (r, g, b) = rgb;
        // Dub (ikinci atış) — biraz daha sönük.
        let dr = (r as u16 * 80 / 100).min(255) as u8;
        let dg = (g as u16 * 80 / 100).min(255) as u8;
        let db = (b as u16 * 80 / 100).min(255) as u8;
        let dub_br = (br as u16 * 75 / 100).min(255) as u8;
        if run_flash(led, delay, rx_drain, acc, r, g, b, br, lub_on, lub_off, 1) {
            clear_leds(led);
            return;
        }
        if run_flash(
            led, delay, rx_drain, acc, dr, dg, db, dub_br, dub_on, dub_off, 1,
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
