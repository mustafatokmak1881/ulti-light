//! Miss Fortune Q/W/E/R ve **büyücü D/F** — süreler kabaca **oyun verisi** (Mobafire / LoL Wiki).  
//! **R (Bullet Time):** `NPX:MFULT:ms` — ESP’de tek komutta kanal; masaüstü süre boyunca `sleep`, sonra kuyruk.  
//! **Q:** `RAIN` + palet **1** (altın); **W/E:** `RAINNP` — **W** palet **2**, **E** palet **3** (tam `ULTI_LIGHT_MF_E_MS` yağmur).  
//! ESP yağmur paleti: `NPX:RAIN*` isteğe bağlı 5. alan (`esp32c3-neopixel`).  
//! **D** Flash hissi, **F** yeşil‑mint nabız.  
//! `take_led_generation` + `yield_now` (NPX satırları arasında).  
//! **İnce ayar (isteğe bağlı env):** `ULTI_LIGHT_MF_Q_MS`, `ULTI_LIGHT_MF_W_MS`, `ULTI_LIGHT_MF_E_MS`, `ULTI_LIGHT_MF_ULT_MS`.

use std::time::Duration;

use tokio::task::yield_now;

use crate::led_preempt::{led_visual_current, take_led_generation};
use crate::serial_link::AutoSerialPort;
use crate::services::live_game::{AbilitySlot, SummonerSlot};

/// Double Up — toplam ~0,55 sn (Mobafire); `ULTI_LIGHT_MF_Q_MS` ile 200–1800.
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

/// Make It Rain (E) — `RAINNP` süresi (ms); oyunda alan **~3,5 sn** (**3500** varsayılan, `ULTI_LIGHT_MF_E_MS`).
fn mf_e_rain_ms() -> u32 {
    std::env::var("ULTI_LIGHT_MF_E_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (800..=6_500).contains(&n))
        .unwrap_or(3_500)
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

/// Q: Double Up — çift patlama + kısa koni + **altın** yağmur paleti (`1`).
async fn run_mf_q(serial: AutoSerialPort, led_gen: u64) {
    let budget = mf_q_total_ms();
    let rain = (budget.saturating_sub(220)).clamp(80, 600);
    if !npx(
        &serial,
        led_gen,
        "NPX:FLASH:255,252,235,255,16,12,2",
    )
    .await
    {
        return;
    }
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,205,55,255,26,18,2").await;
    let _ = npx(&serial, led_gen, "NPX:VOUT:255,228,90,255,8,1").await;
    let _ = npx(
        &serial,
        led_gen,
        &format!("NPX:RAIN:{rain},255,10,36,1"),
    )
    .await;
    let _ = npx(&serial, led_gen, "NPX:SOLID:55,42,12,95,70").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// W: Strut — nabız + uzun **yağmur** paleti `2`.
async fn run_mf_w(serial: AutoSerialPort, led_gen: u64) {
    let total = mf_w_rain_ms();
    const OPEN_MS: u32 = 90;
    const TAIL_MS: u32 = 200;
    let rain_ms = total.saturating_sub(OPEN_MS).saturating_sub(TAIL_MS).max(500);
    if !npx(&serial, led_gen, "NPX:FLASH:255,55,145,255,22,18,2").await {
        return;
    }
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,140,205,255,18,14,2").await;
    let _ = npx(
        &serial,
        led_gen,
        &format!("NPX:RAINNP:{rain_ms},248,10,48,2"),
    )
    .await;
    let _ = npx(&serial, led_gen, "NPX:SOLID:72,18,48,105,160").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// E: Make It Rain — **tam süre yağmur** (`RAINNP`, palet `3`); chase / nefes yok.
async fn run_mf_e(serial: AutoSerialPort, led_gen: u64) {
    let rain_ms = mf_e_rain_ms().clamp(600, 12_000);
    let cmd = format!("NPX:RAINNP:{rain_ms},255,11,54,3");
    if !npx(&serial, led_gen, &cmd).await {
        return;
    }
    let _ = npx(
        &serial,
        led_gen,
        "NPX:SOLID:215,62,22,205,160",
    )
    .await;
    let _ = npx(&serial, led_gen, "NPX:SOLID:48,14,8,85,130").await;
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
    let _ = npx(&serial, led_gen, "NPX:SOLID:42,16,10,62,130").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}
