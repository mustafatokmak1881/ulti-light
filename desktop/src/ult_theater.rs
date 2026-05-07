//! Ulti (R) için uzun süreli NPX “şov” — varsayılan süre `ULTI_LIGHT_ULT_THEATER_MS`.
//! `run_dramatic_show` Master Yi Highlander gibi ölçülü süreler için de kullanılır.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use tokio::time::{sleep, Duration};

use crate::serial_link::AutoSerialPort;

static THEATER_GENERATION: AtomicU64 = AtomicU64::new(0);

fn ult_theater_duration_ms() -> u64 {
    std::env::var("ULTI_LIGHT_ULT_THEATER_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (2_000..=60_000).contains(&n))
        .unwrap_or(10_000)
}

/// Yeni R her basıldığında artar; eski `tokio` görevi `CLEAR` edip çıkar.
pub fn spawn_ult_theater(serial: AutoSerialPort) {
    let generation = THEATER_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    tokio::spawn(async move { run_ult_theater(serial, generation).await });
}

async fn run_ult_theater(serial: AutoSerialPort, generation: u64) {
    run_dramatic_show(serial, ult_theater_duration_ms(), || {
        THEATER_GENERATION.load(Ordering::SeqCst) == generation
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
        let _ = serial.send_line("NPX:CHASE:255,220,90,250,12,10");
        let _ = serial.send_line("NPX:FLASH:255,200,40,240,38,32,3");
    }
    sleep(Duration::from_millis(420)).await;

    let mut wave: u32 = 0;
    while Instant::now() < deadline {
        if !is_current() {
            let _ = serial.send_line("NPX:CLEAR");
            return;
        }

        match wave % 7 {
            0 => {
                let _ = serial.send_line("NPX:CHASE:255,190,40,248,16,14");
            }
            1 => {
                let _ = serial.send_line("NPX:FLASH:255,255,255,255,55,40,2");
                let _ = serial.send_line("NPX:FLASH:200,120,255,230,45,35,2");
            }
            2 => {
                let _ = serial.send_line("NPX:CHASE:120,80,255,235,18,12");
            }
            3 => {
                let _ = serial.send_line("NPX:FLASH:255,80,40,245,48,38,3");
                let _ = serial.send_line("NPX:FLASH:255,250,200,220,32,28,2");
            }
            4 => {
                let _ = serial.send_line("NPX:SOLID:255,230,130,210,140");
            }
            5 => {
                let _ = serial.send_line("NPX:CHASE:40,200,255,242,14,11");
            }
            _ => {
                let _ = serial.send_line("NPX:FLASH:255,255,255,255,28,60,4");
            }
        }

        let base = 320_u64.saturating_sub((wave.min(28) as u64) * 6);
        sleep(Duration::from_millis(base.max(165))).await;
        wave = wave.wrapping_add(1);
    }

    if is_current() {
        let _ = serial.send_line("NPX:CHASE:255,255,240,248,42,8");
        let _ = serial.send_line("NPX:FLASH:255,255,255,255,90,110,3");
        let _ = serial.send_line("NPX:SOLID:40,35,55,140,520");
        let _ = serial.send_line("NPX:CLEAR");
    }
}
