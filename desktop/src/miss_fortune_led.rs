//! Miss Fortune Q/W/E/R ve **büyücü D/F** — süreler kabaca **oyun verisi** (Mobafire / LoL Wiki).  
//! **R:** `NPX:MFULT`; masaüstü kanal süresi kadar bekleyip kuyruk.  
//! **D / F:** büyücü slotları — mevcut kısa efektler.  
//! `take_led_generation` + `yield_now`.  
//! **İnce ayar:** `ULTI_LIGHT_MF_E_MS`, `ULTI_LIGHT_MF_E_CHASE_STEP_MS`, `ULTI_LIGHT_MF_ULT_MS`.  
//! **Q / W:** Tek **`FLASH`**, `count=1` — bir yanıp sönme; **Q** sıcak altın (Double Up), **W** soğuk mor (Strut); renkler bilinçli zıt, E/R değişmez.

use std::time::Duration;

use tokio::task::yield_now;

use crate::effect_log::EffectSpan;
use crate::led_preempt::{led_visual_current, take_led_generation};
use crate::serial_link::AutoSerialPort;
use crate::services::live_game::{AbilitySlot, SummonerSlot};

/// Make It Rain (E) — `CHASESNPD` süresi (ms); oyunda alan **~3,5 sn** ile hizalı (**3500** varsayılan, `ULTI_LIGHT_MF_E_MS`).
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

/// Make It Rain — yumuşak chase adımı (ESP `CHASESNPD` ile uyumlu).
fn mf_e_chase_step_ms() -> u32 {
    std::env::var("ULTI_LIGHT_MF_E_CHASE_STEP_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (28..=90).contains(&n))
        .unwrap_or(52)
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
    let _span = EffectSpan::begin("mf_summoner_d_flash_chase");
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
    let _span = EffectSpan::begin("mf_summoner_f_heal_mint");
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

/// Q — Double Up: tek flaş (`FLASH` ×1), sıcak **altın / madeni para** tonu (W’deki soğuk morla zıt).
async fn run_mf_q(serial: AutoSerialPort, led_gen: u64) {
    let _span = EffectSpan::begin("mf_q_double_up_flash");
    if !npx(
        &serial,
        led_gen,
        "NPX:FLASH:255,195,55,248,20,14,1",
    )
    .await
    {
        return;
    }
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// W — Strut: tek flaş (`FLASH` ×1), **soğuk mor / eflatun** (Q altınından bariz ayrışır, MF hız buff hissi).
async fn run_mf_w(serial: AutoSerialPort, led_gen: u64) {
    let _span = EffectSpan::begin("mf_w_strut_flash");
    if !npx(
        &serial,
        led_gen,
        "NPX:FLASH:165,85,255,242,20,14,1",
    )
    .await
    {
        return;
    }
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// E: Make It Rain — kuyruklu dönüş **yağmur süresi dolana kadar** (`CHASESNPD` = tam `mf_e_rain_ms()`).
async fn run_mf_e(serial: AutoSerialPort, led_gen: u64) {
    let _span = EffectSpan::begin("mf_e_make_it_rain");
    let total_ms = mf_e_rain_ms().clamp(600, 12_000);
    let step = mf_e_chase_step_ms();
    if !npx(
        &serial,
        led_gen,
        "NPX:FLASH:198,68,36,105,68,40,1",
    )
    .await
    {
        return;
    }
    let _ = npx(
        &serial,
        led_gen,
        &format!("NPX:CHASESNPD:228,76,30,195,{step},{total_ms}"),
    )
    .await;
    let _ = npx(&serial, led_gen, "NPX:SOLID:44,14,8,68,155").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// R: Bullet Time — `MFULT` ile **tam `mf_ult_rain_ms()`** kanal yağmuru; ESP RX kesmesin diye süre dolana kadar satır gönderilmez.
async fn run_mf_r(serial: AutoSerialPort, led_gen: u64) {
    let _span = EffectSpan::begin("mf_r_bullet_time");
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
