//! Ulti (R) için uzun süreli NPX “şov” — varsayılan süre `ULTI_LIGHT_ULT_THEATER_MS` (~5,2 sn).
//! `run_dramatic_show` Master Yi Highlander gibi ölçülü süreler için de kullanılır. **Halkada dönen `CHASE` yok** (tam halka `FLASH` / `SOLID`).

use std::time::Instant;

use tokio::time::{sleep, Duration};

use crate::led_preempt::{led_visual_current, take_led_generation};
use crate::serial_link::AutoSerialPort;

fn ult_theater_duration_ms() -> u64 {
    std::env::var("ULTI_LIGHT_ULT_THEATER_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (1_500..=60_000).contains(&n))
        .unwrap_or(5_200)
}

/// Yeni şov: `led_preempt` ile önceki uzun görevler iptal + strip temizlenir.
pub fn spawn_ult_theater(serial: AutoSerialPort) {
    let generation = take_led_generation(&serial);
    tokio::spawn(async move { run_ult_theater(serial, generation).await });
}

async fn run_ult_theater(serial: AutoSerialPort, generation: u64) {
    run_dramatic_show(serial, ult_theater_duration_ms(), || {
        led_visual_current(generation)
    })
    .await;
}

/// Altın / mor / beyaz “goro” döngüsü; `is_current()` false olunca hemen çıkıp CLEAR.
pub async fn run_dramatic_show<F>(serial: AutoSerialPort, duration_ms: u64, mut is_current: F)
where
    F: FnMut() -> bool + Send,
{
    let deadline = Instant::now() + Duration::from_millis(duration_ms.max(400));

    if is_current() {
        let _ = serial.send_line("NPX:FLASH:255,255,255,255,70,45,4");
        let _ = serial.send_line("NPX:FLASH:255,220,90,250,28,24,2");
        let _ = serial.send_line("NPX:FLASH:255,200,40,240,38,32,3");
    }
    sleep(Duration::from_millis(260)).await;

    let mut wave: u32 = 0;
    while Instant::now() < deadline {
        if !is_current() {
            let _ = serial.send_line("NPX:CLEAR");
            return;
        }

        match wave % 7 {
            0 => {
                let _ = serial.send_line("NPX:FLASH:255,190,40,248,30,26,2");
            }
            1 => {
                let _ = serial.send_line("NPX:FLASH:255,255,255,255,55,40,2");
                let _ = serial.send_line("NPX:FLASH:200,120,255,230,45,35,2");
            }
            2 => {
                let _ = serial.send_line("NPX:FLASH:120,80,255,235,32,28,2");
            }
            3 => {
                let _ = serial.send_line("NPX:FLASH:255,80,40,245,48,38,3");
                let _ = serial.send_line("NPX:FLASH:255,250,200,220,32,28,2");
            }
            4 => {
                let _ = serial.send_line("NPX:SOLID:255,230,130,210,140");
            }
            5 => {
                let _ = serial.send_line("NPX:FLASH:40,200,255,242,30,26,2");
            }
            _ => {
                let _ = serial.send_line("NPX:FLASH:255,255,255,255,28,60,4");
            }
        }

        let base = 280_u64.saturating_sub((wave.min(24) as u64) * 7);
        sleep(Duration::from_millis(base.max(110))).await;
        wave = wave.wrapping_add(1);
    }

    if is_current() {
        let _ = serial.send_line("NPX:FLASH:255,255,240,248,42,38,2");
        let _ = serial.send_line("NPX:FLASH:255,255,255,255,70,85,2");
        let _ = serial.send_line("NPX:SOLID:40,35,55,140,200");
        let _ = serial.send_line("NPX:CLEAR");
    }
}
