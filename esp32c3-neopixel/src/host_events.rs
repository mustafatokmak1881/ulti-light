use crate::constants::{
    MF_E_RAIN_MS, MF_R_RAIN_MS, SHACO_E_POISON_MS, SHACO_Q_DECEIVE_MS, SHACO_R_CLONE_MS,
    YI_E_WUJU_MS, YI_R_HIGHLANDER_MS, YI_W_MEDITATE_MS,
};
use crate::death_effect::run_death_heartbeat;
use crate::effect_log::EffectTrace;
use crate::host_protocol::{ascii_upper_byte, LineAccumulator};
use crate::lcu_effect::run_lcu_milestone;
use crate::led_io::clear_leds;
use crate::primitives::{
    run_blip, run_mf_double_up, run_shaco_deceive, run_shaco_hallucinate, run_shaco_jack_in_box,
    run_shaco_two_shiv, run_yi_alpha_strike, run_yi_highlander, run_yi_w_meditate,
    run_yi_wuju_style,
};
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
    if trimmed.len() == 2 {
        let prefix = ascii_upper_byte(trimmed[0]);
        let raw = ascii_upper_byte(trimmed[1]);
        match prefix {
            b'Y' => {
                let _trace = EffectTrace::start("yi");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        let _ = run_yi_alpha_strike(led, delay, rx_drain, acc);
                        log_slot_duration_ms("YiQ", t0);
                    }
                    b'W' => {
                        run_yi_w_meditate(led, delay, rx_drain, acc, YI_W_MEDITATE_MS);
                        log_slot_duration_ms("YiW", t0);
                    }
                    b'E' => {
                        // Wuju Style buff — kırmızı/altın pulslayan saldırgan nabız (~5 sn).
                        let _ = run_yi_wuju_style(led, delay, rx_drain, acc, YI_E_WUJU_MS);
                        log_slot_duration_ms("YiE", t0);
                    }
                    b'R' => {
                        // Highlander buff — dönen gökkuşağı (~7 sn).
                        let _ = run_yi_highlander(led, delay, rx_drain, acc, YI_R_HIGHLANDER_MS);
                        log_slot_duration_ms("YiR", t0);
                    }
                    _ => {}
                }
                return;
            }
            b'S' => {
                let _trace = EffectTrace::start("shaco");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        // Deceive — kayboluş, görünmez ambient, tekrar belirme (~3.5 sn).
                        let _ = run_shaco_deceive(led, delay, rx_drain, acc, SHACO_Q_DECEIVE_MS);
                        log_slot_duration_ms("ShacoQ", t0);
                    }
                    b'W' => {
                        // Jack In The Box — palyaço wind-up + POP! + sahte gülüş (~1.1 sn).
                        let _ = run_shaco_jack_in_box(led, delay, rx_drain, acc);
                        log_slot_duration_ms("ShacoW", t0);
                    }
                    b'E' => {
                        // Two-Shiv Poison — hançer flaşı + zehir nabzı (~2.5 sn).
                        let _ = run_shaco_two_shiv(led, delay, rx_drain, acc, SHACO_E_POISON_MS);
                        log_slot_duration_ms("ShacoE", t0);
                    }
                    b'R' => {
                        // Hallucinate — Shaco ↔ klon alternasyonu (~18 sn).
                        let _ = run_shaco_hallucinate(led, delay, rx_drain, acc, SHACO_R_CLONE_MS);
                        log_slot_duration_ms("ShacoR", t0);
                    }
                    _ => {}
                }
                return;
            }
            _ => return,
        }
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
            // MF Double Up — 2 hızlı rastgele renkli darbe (sıçrayan mermi).
            let t0 = Instant::now();
            let _ = run_mf_double_up(led, delay, rx_drain, acc);
            log_slot_duration_ms("Q", t0);
        }
        b'W' => {
            // MF Strut — hızlı parlak camgöbeği "hız" flaşı (movement burst).
            let t0 = Instant::now();
            let _ = run_blip(led, delay, rx_drain, acc, 80, 220, 255, 255, 12);
            log_slot_duration_ms("W", t0);
        }
        b'E' => {
            // MF Make It Rain — turuncu/kırmızı mermi yağmuru.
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
                3,
                false,
            );
            log_slot_duration_ms("E", t0);
        }
        b'R' => {
            // MF Bullet Time — yoğun ateş rengi sürekli mermi akışı.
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
            // Oto atış — sıcak sarı kısa parıltı (vuruşa eşlik).
            let _ = run_blip(led, delay, rx_drain, acc, 255, 220, 100, 255, 6);
        }
        b'B' => {
            // Recall — sakin mavi parıltı (eve dönüş).
            let _ = run_blip(led, delay, rx_drain, acc, 80, 200, 255, 255, 12);
        }
        b'D' => run_death_heartbeat(led, delay, rx_drain, acc),
        _ => {}
    }
}
