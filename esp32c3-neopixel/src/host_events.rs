use crate::constants::{
    AHRI_E_CHARM_MS, AHRI_R_RUSH_MS, AHRI_W_FOXFIRE_MS, EZREAL_R_TRUESHOT_MS, EZREAL_W_FLUX_MS,
    JINX_E_CHOMPERS_MS, JINX_R_ROCKET_MS, LUX_E_SINGULARITY_MS, LUX_R_FINAL_SPARK_MS,
    LUX_W_BARRIER_MS, MF_E_RAIN_MS, MF_R_RAIN_MS, SHACO_E_POISON_MS, SHACO_Q_DECEIVE_MS,
    SHACO_R_CLONE_MS, THEMED_R_MS, THEMED_W_MS, THRESH_R_BOX_MS, THRESH_W_LANTERN_MS,
    YI_E_WUJU_MS, YI_R_HIGHLANDER_MS, YI_W_MEDITATE_MS,
};
use crate::death_effect::run_death_heartbeat;
use crate::idle_effect::{IdleAnimator, IDLE_THEME_COUNT};
use crate::effect_log::EffectTrace;
use crate::host_protocol::{ascii_upper_byte, LineAccumulator};
use crate::lcu_effect::run_lcu_milestone;
use crate::led_io::clear_leds;
use crate::primitives::{
    run_ahri_charm, run_ahri_foxfire, run_ahri_orb, run_ahri_spirit_rush, run_blip,
    run_ezreal_arcane_shift, run_ezreal_essence_flux, run_ezreal_mystic_shot, run_ezreal_trueshot,
    run_jinx_chompers, run_jinx_rocket, run_jinx_switcheroo, run_jinx_zap, run_lux_final_spark,
    run_lux_light_binding, run_lux_prismatic_barrier, run_lux_singularity, run_mf_double_up,
    run_shaco_deceive, run_shaco_hallucinate, run_shaco_jack_in_box, run_shaco_two_shiv,
    run_themed_e, run_themed_q, run_themed_r, run_themed_w, run_thresh_box, run_thresh_flay,
    run_thresh_hook, run_thresh_lantern, run_yi_alpha_strike, run_yi_highlander, run_yi_w_meditate,
    run_yi_wuju_style, ThemePalette, PALETTE_ANNIE, PALETTE_ASHE, PALETTE_BRAND, PALETTE_CAITLYN,
    PALETTE_DIANA, PALETTE_JANNA, PALETTE_LULU, PALETTE_MORGANA, PALETTE_SONA, PALETTE_VAYNE,
    PALETTE_VEIGAR,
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

/// Themed palette ile generic Q/W/E/R efektleri çalıştır + slot timing logla.
fn handle_themed_dispatch<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    raw_slot: u8,
    palette: ThemePalette,
    champion_label: &str,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let t0 = Instant::now();
    match raw_slot {
        b'Q' => {
            let _ = run_themed_q(led, delay, rx_drain, acc, palette);
        }
        b'W' => {
            let _ = run_themed_w(led, delay, rx_drain, acc, palette, THEMED_W_MS);
        }
        b'E' => {
            let _ = run_themed_e(led, delay, rx_drain, acc, palette);
        }
        b'R' => {
            let _ = run_themed_r(led, delay, rx_drain, acc, palette, THEMED_R_MS);
        }
        _ => return,
    }
    log_slot_duration_ms(champion_label, t0);
}

pub fn handle_host_event<W, F, Tx>(
    trimmed: &[u8],
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    _tx: &mut Tx,
    idle: &mut IdleAnimator,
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
        if prefix == b'I' && raw.is_ascii_digit() {
            let digit = raw - b'0';
            if digit < IDLE_THEME_COUNT {
                idle.set_theme(digit);
            }
            return;
        }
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
            b'L' => {
                let _trace = EffectTrace::start("lux");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        let _ = run_lux_light_binding(led, delay, rx_drain, acc);
                        log_slot_duration_ms("LuxQ", t0);
                    }
                    b'W' => {
                        let _ = run_lux_prismatic_barrier(led, delay, rx_drain, acc, LUX_W_BARRIER_MS);
                        log_slot_duration_ms("LuxW", t0);
                    }
                    b'E' => {
                        let _ = run_lux_singularity(led, delay, rx_drain, acc, LUX_E_SINGULARITY_MS);
                        log_slot_duration_ms("LuxE", t0);
                    }
                    b'R' => {
                        let _ = run_lux_final_spark(led, delay, rx_drain, acc);
                        log_slot_duration_ms("LuxR", t0);
                        let _ = LUX_R_FINAL_SPARK_MS; // sabit referansı tutulsun.
                    }
                    _ => {}
                }
                return;
            }
            b'J' => {
                let _trace = EffectTrace::start("jinx");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        let _ = run_jinx_switcheroo(led, delay, rx_drain, acc);
                        log_slot_duration_ms("JinxQ", t0);
                    }
                    b'W' => {
                        let _ = run_jinx_zap(led, delay, rx_drain, acc);
                        log_slot_duration_ms("JinxW", t0);
                    }
                    b'E' => {
                        let _ = run_jinx_chompers(led, delay, rx_drain, acc, JINX_E_CHOMPERS_MS);
                        log_slot_duration_ms("JinxE", t0);
                    }
                    b'R' => {
                        let _ = run_jinx_rocket(led, delay, rx_drain, acc);
                        log_slot_duration_ms("JinxR", t0);
                        let _ = JINX_R_ROCKET_MS;
                    }
                    _ => {}
                }
                return;
            }
            b'H' => {
                let _trace = EffectTrace::start("ahri");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        let _ = run_ahri_orb(led, delay, rx_drain, acc);
                        log_slot_duration_ms("AhriQ", t0);
                    }
                    b'W' => {
                        let _ = run_ahri_foxfire(led, delay, rx_drain, acc, AHRI_W_FOXFIRE_MS);
                        log_slot_duration_ms("AhriW", t0);
                    }
                    b'E' => {
                        let _ = run_ahri_charm(led, delay, rx_drain, acc);
                        log_slot_duration_ms("AhriE", t0);
                        let _ = AHRI_E_CHARM_MS;
                    }
                    b'R' => {
                        let _ = run_ahri_spirit_rush(led, delay, rx_drain, acc, AHRI_R_RUSH_MS);
                        log_slot_duration_ms("AhriR", t0);
                    }
                    _ => {}
                }
                return;
            }
            b'X' => {
                let _trace = EffectTrace::start("ezreal");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        let _ = run_ezreal_mystic_shot(led, delay, rx_drain, acc);
                        log_slot_duration_ms("EzQ", t0);
                    }
                    b'W' => {
                        let _ = run_ezreal_essence_flux(led, delay, rx_drain, acc, EZREAL_W_FLUX_MS);
                        log_slot_duration_ms("EzW", t0);
                    }
                    b'E' => {
                        let _ = run_ezreal_arcane_shift(led, delay, rx_drain, acc);
                        log_slot_duration_ms("EzE", t0);
                    }
                    b'R' => {
                        let _ = run_ezreal_trueshot(led, delay, rx_drain, acc);
                        log_slot_duration_ms("EzR", t0);
                        let _ = EZREAL_R_TRUESHOT_MS;
                    }
                    _ => {}
                }
                return;
            }
            b'T' => {
                let _trace = EffectTrace::start("thresh");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        let _ = run_thresh_hook(led, delay, rx_drain, acc);
                        log_slot_duration_ms("ThreshQ", t0);
                    }
                    b'W' => {
                        let _ = run_thresh_lantern(led, delay, rx_drain, acc, THRESH_W_LANTERN_MS);
                        log_slot_duration_ms("ThreshW", t0);
                    }
                    b'E' => {
                        let _ = run_thresh_flay(led, delay, rx_drain, acc);
                        log_slot_duration_ms("ThreshE", t0);
                    }
                    b'R' => {
                        let _ = run_thresh_box(led, delay, rx_drain, acc, THRESH_R_BOX_MS);
                        log_slot_duration_ms("ThreshR", t0);
                    }
                    _ => {}
                }
                return;
            }
            // ── Themed palette şampiyonları (her biri kendi karaktere özgü palet kullanır) ──
            b'N' => {
                let _trace = EffectTrace::start("annie");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_ANNIE, "Annie");
                return;
            }
            b'O' => {
                let _trace = EffectTrace::start("brand");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_BRAND, "Brand");
                return;
            }
            b'G' => {
                let _trace = EffectTrace::start("veigar");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_VEIGAR, "Veigar");
                return;
            }
            b'F' => {
                let _trace = EffectTrace::start("ashe");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_ASHE, "Ashe");
                return;
            }
            b'I' => {
                let _trace = EffectTrace::start("janna");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_JANNA, "Janna");
                return;
            }
            b'V' => {
                let _trace = EffectTrace::start("vayne");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_VAYNE, "Vayne");
                return;
            }
            b'P' => {
                let _trace = EffectTrace::start("morgana");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_MORGANA, "Morgana");
                return;
            }
            b'K' => {
                let _trace = EffectTrace::start("caitlyn");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_CAITLYN, "Caitlyn");
                return;
            }
            b'U' => {
                let _trace = EffectTrace::start("sona");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_SONA, "Sona");
                return;
            }
            b'M' => {
                let _trace = EffectTrace::start("diana");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_DIANA, "Diana");
                return;
            }
            b'Z' => {
                let _trace = EffectTrace::start("lulu");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_LULU, "Lulu");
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

    if raw == b'i' || raw == b'I' {
        // Açık idle isteği: efekt yok; ana döngü ambient'e döner.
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
