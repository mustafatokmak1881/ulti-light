//! ESP-NOW music RX — packets from `esp32c3-master` (pcdongle path).
//!
//! Master payload (7 bytes):
//!   [0x55] [0x4C] ['M'] [bass] [mid] [treble] [seq]
//!
//! Channel is fixed to 1 (same as master). When the device is associated to a
//! Wi-Fi AP, the radio stays on the AP channel; ESP-NOW only works if that AP
//! is also on channel 1 (or the AP path is unused and only ESP-NOW is needed).

use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use embassy_time::{Duration, Instant, Timer};
use esp_println::println;
use esp_radio::esp_now::EspNow;

use crate::constants::LED_COUNT;

const NOW_MAGIC0: u8 = 0x55;
const NOW_MAGIC1: u8 = 0x4C;
const NOW_TYPE_MUSIC: u8 = b'M';
const ESPNOW_CHANNEL: u8 = 1;

static BASS: AtomicU8 = AtomicU8::new(0);
static MID: AtomicU8 = AtomicU8::new(0);
static TREB: AtomicU8 = AtomicU8::new(0);
static LAST_SEQ: AtomicU8 = AtomicU8::new(0xFF);
static PENDING: AtomicBool = AtomicBool::new(false);

/// Latest B/M/T frame if a new seq arrived since last take.
/// Returns `(bass, mid, treble)`.
pub fn try_take() -> Option<(u8, u8, u8)> {
    // ESP32-C3: AtomicBool::swap is not always available — load+store like the rest of the crate.
    if !PENDING.load(Ordering::Acquire) {
        return None;
    }
    PENDING.store(false, Ordering::Release);
    Some((
        BASS.load(Ordering::Relaxed),
        MID.load(Ordering::Relaxed),
        TREB.load(Ordering::Relaxed),
    ))
}

/// Map 3-band master levels onto the 12-LED spectrum layout used by idle_effect
/// (0..3 bass, 3..8 mid, 8..12 treble).
pub fn bands_from_bmt(bass: u8, mid: u8, treble: u8) -> [u8; LED_COUNT] {
    let mut bands = [0u8; LED_COUNT];
    for i in 0..LED_COUNT {
        let base = if i < 3 {
            bass
        } else if i < 8 {
            mid
        } else {
            treble
        };
        if base == 0 {
            bands[i] = 0;
        } else {
            // Mild per-LED variation (same spirit as set_music_level).
            let wave = ((i as u16 * 37 + base as u16) % 64) as u8;
            bands[i] = base.saturating_sub(wave / 4).max(base / 2);
        }
    }
    bands
}

fn accept_frame(data: &[u8]) {
    if data.len() < 7 {
        return;
    }
    if data[0] != NOW_MAGIC0 || data[1] != NOW_MAGIC1 || data[2] != NOW_TYPE_MUSIC {
        return;
    }
    let bass = data[3];
    let mid = data[4];
    let treb = data[5];
    let seq = data[6];

    let prev = LAST_SEQ.load(Ordering::Relaxed);
    // Accept first frame (0xFF sentinel) or any seq change (lossy link; wrap ok).
    if prev != 0xFF && seq == prev {
        return;
    }
    LAST_SEQ.store(seq, Ordering::Relaxed);
    BASS.store(bass, Ordering::Relaxed);
    MID.store(mid, Ordering::Relaxed);
    TREB.store(treb, Ordering::Relaxed);
    PENDING.store(true, Ordering::Release);
}

/// Forever task: drain ESP-NOW RX queue into shared B/M/T atomics.
pub async fn run(esp_now: EspNow<'static>) {
    match esp_now.set_channel(ESPNOW_CHANNEL) {
        Ok(()) => {
            println!("[espnow] channel={ESPNOW_CHANNEL} — listening for master music");
            crate::ulti_log::ok("espnow", "channel set, RX ready");
        }
        Err(e) => {
            // Typical when already associated to an AP on another channel.
            println!("[espnow] set_channel({ESPNOW_CHANNEL}) failed: {:?} (AP channel wins if STA up)", e);
            crate::ulti_log::warn("espnow", "set_channel failed — may still RX on AP channel");
        }
    }

    let mut last_log = Instant::now();
    loop {
        let mut got = 0u32;
        while let Some(pkt) = esp_now.receive() {
            accept_frame(pkt.data());
            got = got.saturating_add(1);
        }
        if got > 0 && last_log.elapsed() > Duration::from_millis(500) {
            println!(
                "[espnow] RX B={} M={} T={} seq={}",
                BASS.load(Ordering::Relaxed),
                MID.load(Ordering::Relaxed),
                TREB.load(Ordering::Relaxed),
                LAST_SEQ.load(Ordering::Relaxed),
            );
            last_log = Instant::now();
        }
        Timer::after(Duration::from_millis(1)).await;
    }
}
