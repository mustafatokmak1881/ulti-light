//! ESP-NOW RX — full protocol from `esp32c3-master` dongle.
//!
//! Frames (broadcast):
//!   Music 3-band:  [0x55][0x4C]['M'][bass][mid][treble][seq]
//!   Spectrum:      [0x55][0x4C]['S'][seq_hi][seq_lo][6 packed][seq8]
//!   Command line:  [0x55][0x4C]['C'][len][payload…][seq]
//!
//! Pure ESP-NOW (no STA). Channel is set once to match the master (default 1).

use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Instant, Timer};
use esp_println::println;
use esp_radio::esp_now::EspNow;

use crate::constants::LED_COUNT;

const NOW_MAGIC0: u8 = 0x55;
const NOW_MAGIC1: u8 = 0x4C;
const NOW_TYPE_MUSIC: u8 = b'M';
const NOW_TYPE_SPECTRUM: u8 = b'S';
const NOW_TYPE_CMD: u8 = b'C';

/// Fixed channel — must match master (`ESPNOW_CHANNEL`).
pub const ESPNOW_CHANNEL: u8 = 1;

const CMD_LINE_CAP: usize = 96;
const CMD_QUEUE: usize = 16;

/// Host-equivalent ASCII line (no trailing newline).
pub type CmdLine = heapless::Vec<u8, CMD_LINE_CAP>;

/// Queue of command lines from ESP-NOW → device_loop.
pub static CMD_RX: Channel<CriticalSectionRawMutex, CmdLine, CMD_QUEUE> = Channel::new();

static BASS: AtomicU8 = AtomicU8::new(0);
static MID: AtomicU8 = AtomicU8::new(0);
static TREB: AtomicU8 = AtomicU8::new(0);
static LAST_SEQ_M: AtomicU8 = AtomicU8::new(0xFF);
static PENDING_M: AtomicBool = AtomicBool::new(false);

static SPEC_SEQ: core::sync::atomic::AtomicU16 = core::sync::atomic::AtomicU16::new(0xFFFF);
static SPEC_PACKED: [AtomicU8; 6] = [
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
];
static PENDING_S: AtomicBool = AtomicBool::new(false);

/// Latest 3-band music if new since last take.
pub fn try_take_music() -> Option<(u8, u8, u8)> {
    if !PENDING_M.load(Ordering::Acquire) {
        return None;
    }
    PENDING_M.store(false, Ordering::Release);
    Some((
        BASS.load(Ordering::Relaxed),
        MID.load(Ordering::Relaxed),
        TREB.load(Ordering::Relaxed),
    ))
}

/// Latest 12-band spectrum levels (0..255) if new since last take.
pub fn try_take_spectrum() -> Option<[u8; LED_COUNT]> {
    if !PENDING_S.load(Ordering::Acquire) {
        return None;
    }
    PENDING_S.store(false, Ordering::Release);
    let mut bands = [0u8; LED_COUNT];
    for i in 0..6 {
        let b = SPEC_PACKED[i].load(Ordering::Relaxed);
        bands[i * 2] = (b >> 4) * 17;
        bands[i * 2 + 1] = (b & 0x0F) * 17;
    }
    Some(bands)
}

/// Map 3-band levels onto the 12-LED layout (0..3 bass, 3..8 mid, 8..12 treble).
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
            let wave = ((i as u16 * 37 + base as u16) % 64) as u8;
            bands[i] = base.saturating_sub(wave / 4).max(base / 2);
        }
    }
    bands
}

fn accept_frame(data: &[u8]) {
    if data.len() < 4 {
        return;
    }
    if data[0] != NOW_MAGIC0 || data[1] != NOW_MAGIC1 {
        return;
    }
    match data[2] {
        NOW_TYPE_MUSIC => {
            if data.len() < 7 {
                return;
            }
            let bass = data[3];
            let mid = data[4];
            let treb = data[5];
            let seq = data[6];
            let prev = LAST_SEQ_M.load(Ordering::Relaxed);
            if prev != 0xFF && seq == prev {
                return;
            }
            LAST_SEQ_M.store(seq, Ordering::Relaxed);
            BASS.store(bass, Ordering::Relaxed);
            MID.store(mid, Ordering::Relaxed);
            TREB.store(treb, Ordering::Relaxed);
            PENDING_M.store(true, Ordering::Release);
        }
        NOW_TYPE_SPECTRUM => {
            // [S][seq_hi][seq_lo][6 bytes][seq8]  → len >= 12
            if data.len() < 12 {
                return;
            }
            let seq16 = ((data[3] as u16) << 8) | (data[4] as u16);
            let prev = SPEC_SEQ.load(Ordering::Relaxed);
            let diff = seq16.wrapping_sub(prev);
            if prev != 0xFFFF && !(diff > 0 && diff < 0x8000) {
                return;
            }
            SPEC_SEQ.store(seq16, Ordering::Relaxed);
            for i in 0..6 {
                SPEC_PACKED[i].store(data[5 + i], Ordering::Relaxed);
            }
            PENDING_S.store(true, Ordering::Release);
        }
        NOW_TYPE_CMD => {
            // [C][len][payload…][seq]
            if data.len() < 5 {
                return;
            }
            let len = data[3] as usize;
            if len == 0 || data.len() < 5 + len {
                return;
            }
            let payload = &data[4..4 + len];
            let mut v = CmdLine::new();
            let _ = v.extend_from_slice(payload);
            // Drop oldest if full so newest control wins under burst.
            if CMD_RX.try_send(v).is_err() {
                let _ = CMD_RX.try_receive();
                let mut v2 = CmdLine::new();
                let _ = v2.extend_from_slice(payload);
                let _ = CMD_RX.try_send(v2);
            }
        }
        _ => {}
    }
}

/// Forever task: drain ESP-NOW RX into music atomics + command channel.
pub async fn run(esp_now: EspNow<'static>) {
    match esp_now.set_channel(ESPNOW_CHANNEL) {
        Ok(()) => {
            println!("[espnow] channel set to {}", ESPNOW_CHANNEL);
            crate::ulti_log::ok("espnow", "channel locked (no STA/BLE)");
        }
        Err(e) => {
            println!("[espnow] set_channel failed: {:?}", e);
            crate::ulti_log::fail("espnow", "set_channel failed");
        }
    }
    // Match master rate — keeps both ends on the same PHY assumption.
    match esp_now.set_rate(esp_radio::esp_now::WifiPhyRate::Rate1mL) {
        Ok(()) => println!("[espnow] rate=1 Mbps long"),
        Err(e) => println!("[espnow] set_rate failed: {:?}", e),
    }
    println!("[espnow] RX task up — pure ESP-NOW (M/S/C) ch={}", ESPNOW_CHANNEL);
    crate::ulti_log::ok("espnow", "RX ready pure ESP-NOW");

    let mut last_log = Instant::now();
    loop {
        let mut got = 0u32;
        while let Some(pkt) = esp_now.receive() {
            accept_frame(pkt.data());
            got = got.saturating_add(1);
        }
        if got > 0 && last_log.elapsed() > Duration::from_millis(500) {
            println!(
                "[espnow] RX tick frames={} pending_m={} pending_s={}",
                got,
                PENDING_M.load(Ordering::Relaxed),
                PENDING_S.load(Ordering::Relaxed),
            );
            last_log = Instant::now();
        }
        Timer::after(Duration::from_millis(1)).await;
    }
}
