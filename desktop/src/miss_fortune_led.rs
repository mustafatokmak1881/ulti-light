//! Miss Fortune Q/W/E/R ve **büyücü D/F** — süreler kabaca **oyun verisi** (Mobafire / LoL Wiki).  
//! Her yetenek **farklı animasyon tipi** (aynı “yağmur / rastgele” hissi yok):  
//! - **Q:** çift **FLASH** (geniş → keskin vuruş) + uzun **SOLID** sönüm — dönüş / RNG yok.  
//! - **W:** `NPX:BREATHENP` — halkada **nefes** (parlaklık üçgeni), Strut süresi boyunca.  
//! - **E:** `NPX:CHASESNP` — **yumuşak kuyruklu** dönen komet (Make It Rain).  
//! - **R:** `NPX:MFULT` — yumuşak **VOUT** koni + **deterministik ritimli** ateş akışı (RNG yağmur değil).  
//! **R sonrası kuyruk:** ESP seri gelen `SOLID`/`CLEAR` ile uzun kanalı keser (`interruptible_ms`) → masaüstü `sleep`, sonra kuyruk.  
//! **D** ince/hızlı (Flash hissi), **F** yeşil‑mint nabız (Heal / can dolması).  
//! **İnce ayar (isteğe bağlı env):** `ULTI_LIGHT_MF_W_MS`, `ULTI_LIGHT_MF_W_BREATHE_MS`, `ULTI_LIGHT_MF_E_MS`, `ULTI_LIGHT_MF_E_CHASE_STEP_MS`, `ULTI_LIGHT_MF_ULT_MS`.

/// Yuvarlak LED sayısı — `CHASESNP` süresini masaüstünde tahmin etmek için (`esp32c3-neopixel` ile aynı).
const MF_LED_RING: u32 = 12;

use std::time::Duration;

use tokio::task::yield_now;

use crate::led_preempt::{led_visual_current, take_led_generation};
use crate::serial_link::AutoSerialPort;
use crate::services::live_game::{AbilitySlot, SummonerSlot};

/// Strut (W) aktif saldırı hızı süresi — wiki ~**4 sn**.
fn mf_w_rain_ms() -> u32 {
    std::env::var("ULTI_LIGHT_MF_W_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (1_500..=6_000).contains(&n))
        .unwrap_or(4_000)
}

/// Make It Rain (E) — `NPX:RAIN` süresi (ms); oyunda alan **~3,5 sn** ile hizalı (**3500** varsayılan, `ULTI_LIGHT_MF_E_MS`).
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

/// Strut nefes periyodu (üçgen parlaklık tam tur), ms — `ULTI_LIGHT_MF_W_BREATHE_MS` ile 400–4000.
fn mf_w_breathe_period_ms() -> u32 {
    std::env::var("ULTI_LIGHT_MF_W_BREATHE_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (400..=4_000).contains(&n))
        .unwrap_or(780)
}

/// Make It Rain — yumuşak chase adımı (ESP `CHASESNP` ile uyumlu).
fn mf_e_chase_step_ms() -> u32 {
    std::env::var("ULTI_LIGHT_MF_E_CHASE_STEP_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (28..=90).contains(&n))
        .unwrap_or(52)
}

/// Bir tam tur ≈ `MF_LED_RING * step_ms`; toplam süreye göre tur sayısı.
fn mf_e_chase_loops(total_ms: u32) -> u16 {
    let step = mf_e_chase_step_ms().max(1);
    let cycle = MF_LED_RING.saturating_mul(step).max(1);
    let n = (u64::from(total_ms).saturating_add(u64::from(cycle) - 1) / u64::from(cycle))
        .clamp(1, 400);
    n as u16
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

/// Q: Double Up — **iki kademeli nabız** (geniş altın → sıkı altın vuruşu) + uzun SOLID sönüm; dönen / yağmur yok.
async fn run_mf_q(serial: AutoSerialPort, led_gen: u64) {
    if !npx(
        &serial,
        led_gen,
        "NPX:FLASH:255,246,220,175,68,16,1",
    )
    .await
    {
        return;
    }
    let _ = npx(
        &serial,
        led_gen,
        "NPX:FLASH:255,178,42,228,38,26,1",
    )
    .await;
    let _ = npx(&serial, led_gen, "NPX:SOLID:36,30,10,52,240").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// W: Strut — girişte kısa **yumuşak** parıltı, sonra tam süre **nefes** (`BREATHENP`).
async fn run_mf_w(serial: AutoSerialPort, led_gen: u64) {
    let total = mf_w_rain_ms();
    let period = mf_w_breathe_period_ms();
    if !npx(
        &serial,
        led_gen,
        "NPX:FLASH:255,58,122,118,72,34,1",
    )
    .await
    {
        return;
    }
    let _ = npx(
        &serial,
        led_gen,
        &format!("NPX:BREATHENP:255,72,148,182,{period},{total}"),
    )
    .await;
    let _ = npx(&serial, led_gen, "NPX:SOLID:20,6,16,48,165").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// E: Make It Rain — **yumuşak kuyruklu dönüş** (`CHASESNP`), RNG yağmur yok.
async fn run_mf_e(serial: AutoSerialPort, led_gen: u64) {
    let total_ms = mf_e_rain_ms().clamp(600, 12_000);
    let step = mf_e_chase_step_ms();
    let loops = mf_e_chase_loops(total_ms);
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
        &format!("NPX:CHASESNP:228,76,30,195,{step},{loops}"),
    )
    .await;
    let _ = npx(&serial, led_gen, "NPX:SOLID:44,14,8,68,155").await;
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
