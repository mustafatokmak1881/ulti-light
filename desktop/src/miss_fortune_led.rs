//! Miss Fortune Q/W/E/R ve **büyücü D/F** — süreler kabaca **oyun verisi** (Mobafire / LoL Wiki).  
//! **R (Bullet Time):** `NPX:MFULT:ms` — VOUT + yağmur ESP’de tek komutta (VOUT ile RAIN arasında `yield` yok; RAIN satırı kaybolmaz).  
//! **R sonrası kuyruk:** ESP seri gelen `SOLID`/`CLEAR` ile yağmuru keser (`interruptible_ms`) → kanal süresi kadar **`sleep`**, sonra kuyruk.  
//! **D** ince/hızlı (Flash hissi), **F** yeşil‑mint nabız (Heal / can dolması).  
//! Diğer slotlar: `RAIN` / `FLASH` / `VOUT`; `take_led_generation` + `yield_now` ile önleme.

use std::time::Duration;

use tokio::task::yield_now;

use crate::led_preempt::{led_visual_current, take_led_generation};
use crate::serial_link::AutoSerialPort;
use crate::services::live_game::{AbilitySlot, SummonerSlot};

/// Double Up: isabet + zıplama ipucu — toplam ~0,55 sn (Mobafire “ani” his).
fn mf_q_total_ms() -> u32 {
    std::env::var("ULTI_LIGHT_MF_Q_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (200..=1_800).contains(&n))
        .unwrap_or(550)
}

/// Strut (W) aktif saldırı hızı süresi — wiki ~**4 sn**.
fn mf_w_rain_ms() -> u32 {
    std::env::var("ULTI_LIGHT_MF_W_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (1_500..=6_000).contains(&n))
        .unwrap_or(4_000)
}

/// Make It Rain (E) — alan + görsel yağmur oyundaki süreye yakın (**~3 sn** varsayılan; `ULTI_LIGHT_MF_E_MS`).
fn mf_e_rain_ms() -> u32 {
    std::env::var("ULTI_LIGHT_MF_E_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (800..=6_500).contains(&n))
        .unwrap_or(3_000)
}

/// Bullet Time (R) kanal süresi — varsayılan **3 sn**; daha kısa env değerleri yok sayılır (ESP önlem kesmesi için masaüstü de aynı süre bekler).
fn mf_ult_rain_ms() -> u32 {
    std::env::var("ULTI_LIGHT_MF_ULT_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (3_000..=8_000).contains(&n))
        .unwrap_or(3_000)
}

#[inline]
async fn npx(serial: &AutoSerialPort, led_gen: u64, line: &str) -> bool {
    if !led_visual_current(led_gen) {
        return false;
    }
    let ok = serial.send_line(line);
    // Aynı poll içinde ardışık satırlar gönderilmesin; yeni yetenek CLEAR’ı araya sokabilsin.
    yield_now().await;
    ok
}

pub fn spawn_miss_fortune_summoner(serial: AutoSerialPort, slot: SummonerSlot) {
    let led_gen = take_led_generation(&serial);
    match slot {
        SummonerSlot::D => {
            tokio::spawn(async move { run_mf_summoner_d(serial, led_gen).await });
        }
        SummonerSlot::F => {
            tokio::spawn(async move { run_mf_summoner_f(serial, led_gen).await });
        }
    }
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

/// D yuvası (çoğunlukla Flash): çok kısa beyaz + **ince adım** CHASE + altın kıvılcım.
async fn run_mf_summoner_d(serial: AutoSerialPort, led_gen: u64) {
    if !npx(
        &serial,
        led_gen,
        "NPX:FLASH:255,255,255,255,12,8,1",
    )
    .await
    {
        return;
    }
    let _ = npx(&serial, led_gen, "NPX:FLASH:240,248,255,255,8,6,1").await;
    let _ = npx(&serial, led_gen, "NPX:CHASE:255,255,255,255,3,2").await;
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,175,35,255,14,10,1").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// F yuvası (çoğunlukla Heal): yumuşak **yeşil‑mint** nabız — can doluyor hissi.
async fn run_mf_summoner_f(serial: AutoSerialPort, led_gen: u64) {
    if !npx(
        &serial,
        led_gen,
        "NPX:FLASH:110,255,175,200,22,18,2",
    )
    .await
    {
        return;
    }
    let _ = npx(&serial, led_gen, "NPX:SOLID:95,255,185,200,95").await;
    let _ = npx(&serial, led_gen, "NPX:SOLID:150,255,215,235,130").await;
    let _ = npx(
        &serial,
        led_gen,
        "NPX:FLASH:210,255,235,245,32,28,2",
    )
    .await;
    let _ = npx(&serial, led_gen, "NPX:SOLID:45,95,70,100,110").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// Q: çift patlama + çok kısa koni + kısa yağmur; toplam süre `mf_q_total_ms`.
async fn run_mf_q(serial: AutoSerialPort, led_gen: u64) {
    let budget = mf_q_total_ms();
    let rain = (budget.saturating_sub(220)).clamp(80, 600);
    if !npx(
        &serial,
        led_gen,
        "NPX:FLASH:255,255,240,255,18,14,2",
    )
    .await
    {
        return;
    }
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,90,18,255,32,24,2").await;
    let _ = npx(&serial, led_gen, "NPX:VOUT:255,200,70,255,8,1").await;
    let _ = npx(
        &serial,
        led_gen,
        &format!("NPX:RAIN:{rain},255,10,36"),
    )
    .await;
    let _ = npx(&serial, led_gen, "NPX:SOLID:40,18,8,90,70").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// W: nabız + **~4 sn** yağmur (Strut aktif süresi wiki).
async fn run_mf_w(serial: AutoSerialPort, led_gen: u64) {
    let total = mf_w_rain_ms();
    const OPEN_MS: u32 = 90;
    const TAIL_MS: u32 = 200;
    let rain_ms = total.saturating_sub(OPEN_MS).saturating_sub(TAIL_MS).max(500);
    if !npx(&serial, led_gen, "NPX:FLASH:255,50,25,255,22,18,2").await {
        return;
    }
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,215,95,255,18,16,2").await;
    let _ = npx(
        &serial,
        led_gen,
        &format!("NPX:RAIN:{rain_ms},252,12,56"),
    )
    .await;
    let _ = npx(&serial, led_gen, "NPX:SOLID:55,28,12,110,160").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// E: uzun yağmur (`mf_e_rain_ms`) + kısa turuncu sönüm — sürenin çoğu **RAIN** satırında.
async fn run_mf_e(serial: AutoSerialPort, led_gen: u64) {
    let total = mf_e_rain_ms();
    const TAIL_MS: u32 = 120;
    let rain_ms = total.saturating_sub(TAIL_MS).max(600);
    let cmd = format!("NPX:RAIN:{rain_ms},255,12,52");
    if !npx(&serial, led_gen, &cmd).await {
        return;
    }
    let _ = npx(
        &serial,
        led_gen,
        "NPX:SOLID:200,85,28,210,160",
    )
    .await;
    let _ = npx(&serial, led_gen, "NPX:SOLID:42,16,6,85,130").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// R: Bullet Time — `MFULT` ile **tam `mf_ult_rain_ms()`** kanal yağmuru; ESP RX kesmesin diye süre dolana kadar satır gönderilmez.
async fn run_mf_r(serial: AutoSerialPort, led_gen: u64) {
    let ms = mf_ult_rain_ms();
    let cmd = format!("NPX:MFULT:{ms}");
    if !npx(&serial, led_gen, &cmd).await {
        return;
    }
    tokio::time::sleep(Duration::from_millis(u64::from(ms))).await;
    if !led_visual_current(led_gen) {
        return;
    }
    let _ = npx(&serial, led_gen, "NPX:SOLID:55,20,8,95,115").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}
