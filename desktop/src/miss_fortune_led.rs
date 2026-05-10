//! Miss Fortune Q / W / E / R — Bullet Time için strip ortasından uçlara **V** (`NPX:VOUT`); sarı–turuncu–kırmızı mermi paleti.

use std::time::Instant;

use tokio::time::{sleep, Duration};

use crate::led_preempt::{led_visual_current, take_led_generation};
use crate::serial_link::AutoSerialPort;
use crate::services::live_game::AbilitySlot;

fn mf_bullet_show_ms() -> u64 {
    std::env::var("ULTI_LIGHT_MF_BULLET_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (2_800..=14_000).contains(&n))
        .unwrap_or(6_200)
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

/// Double Up: çift patlama + keskin turuncu–altın kuyruk.
async fn run_mf_q(serial: AutoSerialPort, led_gen: u64) {
    if !npx(
        &serial,
        led_gen,
        "NPX:FLASH:255,255,235,255,26,20,3",
    )
    .await
    {
        return;
    }
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,110,25,255,42,32,2").await;
    let _ = npx(&serial, led_gen, "NPX:CHASE:255,210,70,255,9,5").await;
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,200,90,248,18,16,2").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// W (Vicious Strikes): hızlı kırmızı–turuncu “çift tabanca” nabızları.
async fn run_mf_w(serial: AutoSerialPort, led_gen: u64) {
    if !npx(&serial, led_gen, "NPX:FLASH:255,70,35,255,30,24,2").await {
        return;
    }
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,200,80,255,24,20,2").await;
    let _ = npx(&serial, led_gen, "NPX:CHASE:255,95,40,252,11,6").await;
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,255,220,250,16,14,3").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// Make It Rain: yoğun altın + kırmızı mermi yağmuru.
async fn run_mf_e(serial: AutoSerialPort, led_gen: u64) {
    if !npx(&serial, led_gen, "NPX:SOLID:255,170,55,255,180").await {
        return;
    }
    for _ in 0..4 {
        if !npx(&serial, led_gen, "NPX:CHASE:255,190,60,255,10,3").await {
            return;
        }
        if !npx(&serial, led_gen, "NPX:CHASE:255,60,30,248,12,3").await {
            return;
        }
    }
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,255,240,255,20,18,4").await;
    let _ = npx(&serial, led_gen, "NPX:CHASE:255,150,45,250,14,4").await;
    let _ = npx(&serial, led_gen, "NPX:CLEAR").await;
}

/// Bullet Time: `VOUT` koni dalgaları + uzun altın dolgu + beyaz sıcak parlamalar.
async fn run_mf_r(serial: AutoSerialPort, led_gen: u64) {
    let deadline = Instant::now() + Duration::from_millis(mf_bullet_show_ms());

    if !npx(&serial, led_gen, "NPX:VOUT:255,210,55,255,20,4").await {
        return;
    }
    let _ = npx(&serial, led_gen, "NPX:FLASH:255,255,255,255,55,35,2").await;
    let _ = npx(&serial, led_gen, "NPX:SOLID:255,195,45,255,520").await;
    let _ = npx(&serial, led_gen, "NPX:VOUT:255,120,30,255,16,5").await;
    let _ = npx(&serial, led_gen, "NPX:CHASE:255,185,65,255,8,6").await;

    while Instant::now() < deadline {
        if !led_visual_current(led_gen) {
            let _ = serial.send_line("NPX:CLEAR");
            return;
        }
        let _ = npx(
            &serial,
            led_gen,
            "NPX:FLASH:255,250,210,248,22,18,2",
        )
        .await;
        let _ = npx(&serial, led_gen, "NPX:VOUT:255,95,25,255,18,3").await;
        let _ = npx(&serial, led_gen, "NPX:CHASE:255,160,50,255,9,4").await;
        sleep(Duration::from_millis(120)).await;
    }

    if led_visual_current(led_gen) {
        let _ = serial.send_line("NPX:SOLID:120,55,20,200,280");
        let _ = serial.send_line("NPX:FLASH:255,220,160,220,40,50,2");
        let _ = serial.send_line("NPX:CLEAR");
    }
}
