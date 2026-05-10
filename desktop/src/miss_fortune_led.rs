//! Miss Fortune — dönen `CHASE` yok; **yağmur** (`NPX:RAIN`), nabız `FLASH`, kısa **VOUT**.
//! Süreler kabaca oyun içi hissi (E ~3 sn, R ~3 sn); ESP tarafında RX ile animasyon kesilir.

use crate::led_preempt::{led_visual_current, take_led_generation};
use crate::serial_link::AutoSerialPort;
use crate::services::live_game::AbilitySlot;

fn mf_e_rain_ms() -> u32 {
    std::env::var("ULTI_LIGHT_MF_E_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (1_200..=5_000).contains(&n))
        .unwrap_or(3_000)
}

fn mf_ult_rain_ms() -> u32 {
    std::env::var("ULTI_LIGHT_MF_ULT_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (1_500..=6_000).contains(&n))
        .unwrap_or(3_000)
}

#[inline]
async fn npx(serial: &AutoSerialPort, led_gen: u64, line: &str) -> bool {
    if !led_visual_current(led_gen) {
        return false;
    }
    let _ = serial.send_line(line);
    true
}

pub fn spawn_miss_fortune_ability(serial: AutoSerialPort, slot: AbilitySlot) {
    let led_gen = take_led_generation(&serial);
    match slot {
        AbilitySlot::Q => {
            tokio::spawn(async move { run_mf_q(serial, led_gen).await });
        }
        AbilitySlot::W => {
            tokio::spawn(async move { run_mf_w(serial, led_gen).await });
        }
        AbilitySlot::E => {
            tokio::spawn(async move { run_mf_e(serial, led_gen).await });
        }
        AbilitySlot::R => {
            tokio::spawn(async move { run_mf_r(serial, led_gen).await });
        }
    }
}

/// Double Up: patlayan altın–beyaz, kısa koni “sıçrama”, ardından çok kısa yağmur (dönüş yok).
async fn run_mf_q(serial: AutoSerialPort, led_gen: u64) {
    if !npx(
        &serial,
        led_gen,
        "NPX:FLASH:255,255,240,255,22,18,2",
    )
    .await
    {
        return;
    }
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,95,20,255,38,28,2").await;
    let _ = npx(&serial, led_gen, "NPX:VOUT:255,200,70,255,11,1").await;
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,210,100,248,16,14,2").await;
    let _ = npx(&serial, led_gen, "NPX:RAIN:420,255,14,42").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// W: kırmızı–altın nabız + kısa ateş yağmuru (CHASE yok).
async fn run_mf_w(serial: AutoSerialPort, led_gen: u64) {
    if !npx(&serial, led_gen, "NPX:FLASH:255,55,30,255,26,22,2").await {
        return;
    }
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,210,90,255,22,18,2").await;
    let _ = npx(&serial, led_gen, "NPX:RAIN:780,252,16,55").await;
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,250,220,245,14,12,2").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// Make It Rain: tek uzun `RAIN` (~3 sn varsayılan) — gökyüzünden seyrek düşen mermi/alev damlaları.
async fn run_mf_e(serial: AutoSerialPort, led_gen: u64) {
    let ms = mf_e_rain_ms();
    let cmd = format!("NPX:RAIN:{ms},255,20,72");
    if !npx(&serial, led_gen, &cmd).await {
        return;
    }
    let _ = npx(
        &serial,
        led_gen,
        "NPX:FLASH:255,245,210,248,18,16,2",
    )
    .await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// Bullet Time: kısa V açılışı + ~3 sn yoğun yağmur + kapanış (toplam ~oyun ult süresi).
async fn run_mf_r(serial: AutoSerialPort, led_gen: u64) {
    if !npx(&serial, led_gen, "NPX:VOUT:255,205,55,255,10,2").await {
        return;
    }
    let ms = mf_ult_rain_ms();
    let rain = format!("NPX:RAIN:{ms},255,18,68");
    let _ = npx(&serial, led_gen, &rain).await;
    let _ = npx(
        &serial,
        led_gen,
        "NPX:FLASH:255,255,255,255,42,28,2",
    )
    .await;
    let _ = npx(&serial, led_gen, "NPX:SOLID:90,40,12,160,220").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}
