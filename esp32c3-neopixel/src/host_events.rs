use crate::constants::{
    MF_E_RAIN_MS, MF_R_RAIN_MS, YI_E_RAIN_MS, YI_Q_ALPHA_STRIKE_MS, YI_R_RAIN_MS,
};
use crate::death_effect::run_death_heartbeat;
use crate::effect_log::EffectTrace;
use crate::host_protocol::{ascii_upper_byte, LineAccumulator};
use crate::lcu_effect::run_lcu_milestone;
use crate::led_io::clear_leds;
use crate::primitives::{run_blip, run_yi_alpha_strike};
use crate::rain_effect::run_rain;
use esp_hal::delay::Delay;
use esp_hal::time::Instant;
use esp_println::println;
use smart_leds::{RGB8, SmartLedsWrite};

#[inline]
fn log_slot_duration_ms(label: &str, started: Instant) {
    let ms = started.elapsed().as_millis();
    println!("[neopixel] {} {} ms", label, ms);
}

pub fn handle_host_event<W, F, Tx>(
    trimmed: &[u8],
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    _tx: &mut Tx,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
    Tx: embedded_io::Write,
{
    if trimmed.is_empty() {
        return;
    }
    if trimmed.len() == 2 && (trimmed[0] == b'Y' || trimmed[0] == b'y') {
        let raw = ascii_upper_byte(trimmed[1]);
        let _trace = EffectTrace::start("yi");
        let t0 = Instant::now();
        match raw {
            b'Q' => {
                let _ = run_yi_alpha_strike(led, delay, rx_drain, acc, YI_Q_ALPHA_STRIKE_MS);
                log_slot_duration_ms("YiQ", t0);
            }
            b'W' => {
                let _ = run_blip(led, delay, rx_drain, acc, 30, 170, 150, 240, 12);
                log_slot_duration_ms("YiW", t0);
            }
            b'E' => {
                let _ = run_rain(
                    led,
                    delay,
                    rx_drain,
                    acc,
                    YI_E_RAIN_MS,
                    208,
                    14,
                    55,
                    false,
                    30,
                    false,
                );
                log_slot_duration_ms("YiE", t0);
            }
            b'R' => {
                let _ = run_rain(
                    led,
                    delay,
                    rx_drain,
                    acc,
                    YI_R_RAIN_MS,
                    246,
                    28,
                    102,
                    false,
                    31,
                    false,
                );
                log_slot_duration_ms("YiR", t0);
            }
            _ => {}
        }
        return;
    }
    if trimmed.len() != 1 {
        return;
    }
    let raw = trimmed[0];
    let _trace = EffectTrace::start("host");

    if raw == b'c' {
        clear_leds(led);
        return;
    }

    if let b'0'..=b'6' = raw {
        run_lcu_milestone(raw, led, delay, rx_drain, acc);
        return;
    }

    match ascii_upper_byte(raw) {
        b'Q' => {
            let t0 = Instant::now();
            let _ = run_blip(led, delay, rx_drain, acc, 0, 255, 40, 255, 8);
            log_slot_duration_ms("Q", t0);
        }
        b'W' => {
            let t0 = Instant::now();
            let _ = run_blip(led, delay, rx_drain, acc, 0, 90, 255, 255, 8);
            log_slot_duration_ms("W", t0);
        }
        b'E' => {
            let t0 = Instant::now();
            let _ = run_rain(
                led,
                delay,
                rx_drain,
                acc,
                MF_E_RAIN_MS,
                218,
                14,
                32,
                false,
                4,
                false,
            );
            log_slot_duration_ms("E", t0);
        }
        b'R' => {
            let t0 = Instant::now();
            let _ = run_rain(
                led,
                delay,
                rx_drain,
                acc,
                MF_R_RAIN_MS,
                242,
                11,
                26,
                true,
                0,
                false,
            );
            log_slot_duration_ms("R", t0);
        }
        b'A' => {
            let _ = run_blip(led, delay, rx_drain, acc, 255, 220, 100, 255, 6);
        }
        b'B' => {
            let _ = run_blip(led, delay, rx_drain, acc, 80, 200, 255, 255, 12);
        }
        b'D' => run_death_heartbeat(led, delay, rx_drain, acc),
        _ => {}
    }
}
