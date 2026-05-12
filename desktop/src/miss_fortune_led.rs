//! Miss Fortune — **Q/W:** `NPX:BLIP` (nesil + `led_visual_current`: hızlı kesişim).  
//! **E/R:** `RAINNP` uzun yağmur — **aynı turda async gecikmesinde nesil kaybolmasın** diye komut,
//! `take_led_generation` sonrası **hemen senkron** `send_line` (E/R `npx` nesil filtresi yok).
//! Süre: `ULTI_LIGHT_MF_E_MS` (varsayılan **~5.8 sn**), `ULTI_LIGHT_MF_ULT_MS` (varsayılan ~4.8 sn).

use std::time::Duration;

use tokio::task::yield_now;

use crate::effect_log::EffectSpan;
use crate::led_preempt::{take_led_generation, led_visual_current};
use crate::serial_link::AutoSerialPort;
use crate::services::live_game::AbilitySlot;

fn mf_e_rain_ms() -> u32 {
    std::env::var("ULTI_LIGHT_MF_E_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (2_500..=10_000).contains(&n))
        .unwrap_or(5_800)
}

fn mf_ult_rain_ms() -> u32 {
    std::env::var("ULTI_LIGHT_MF_ULT_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (3_000..=10_000).contains(&n))
        .unwrap_or(4_800)
}

/// Kısa efektler: nesil geçerli değilse gönderme (önceki uzun efekt iptal).
#[inline]
async fn npx(serial: &AutoSerialPort, led_gen: u64, line: &str) -> bool {
    if !led_visual_current(led_gen) {
        return false;
    }
    let ok = serial.send_line(line);
    yield_now().await;
    ok
}

pub fn spawn_miss_fortune_ability(serial: AutoSerialPort, slot: AbilitySlot) {
    match slot {
        AbilitySlot::Q => {
            let led_gen = take_led_generation(&serial);
            tokio::spawn(async move { run_mf_q(serial, led_gen).await });
        }
        AbilitySlot::W => {
            let led_gen = take_led_generation(&serial);
            tokio::spawn(async move { run_mf_w(serial, led_gen).await });
        }
        AbilitySlot::E => spawn_mf_e_rain(serial),
        AbilitySlot::R => spawn_mf_r_rain(serial),
    }
}

async fn run_mf_q(serial: AutoSerialPort, led_gen: u64) {
    let _span = EffectSpan::begin("mf_q");
    let _ = npx(&serial, led_gen, "NPX:BLIP:235,175,45,255,8").await;
}

async fn run_mf_w(serial: AutoSerialPort, led_gen: u64) {
    let _span = EffectSpan::begin("mf_w");
    let _ = npx(&serial, led_gen, "NPX:BLIP:155,55,205,255,8").await;
}

fn spawn_mf_e_rain(serial: AutoSerialPort) {
    let span = EffectSpan::begin("mf_e");
    let _ = take_led_generation(&serial);
    let ms = mf_e_rain_ms().clamp(3_500, 10_000);
    let cmd = format!("NPX:RAINNP:{ms},218,14,32,4,0");
    let _ = serial.send_line(&cmd);
    let wait_ms = u64::from(ms).saturating_add(280);
    tokio::spawn(async move {
        let _span = span;
        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
    });
}

fn spawn_mf_r_rain(serial: AutoSerialPort) {
    let span = EffectSpan::begin("mf_r");
    let _ = take_led_generation(&serial);
    let ms = mf_ult_rain_ms().clamp(3_000, 10_000);
    let cmd = format!("NPX:RAINNP:{ms},242,11,26,0,1");
    let _ = serial.send_line(&cmd);
    let wait_ms = u64::from(ms).saturating_add(200);
    let serial = serial.clone();
    tokio::spawn(async move {
        let _span = span;
        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
        let _ = serial.send_line("NPX:CLEAR");
    });
}
