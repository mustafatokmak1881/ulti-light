//! ESP32-C3 Master Dongle — full UltiLight ESP-NOW bridge
//!
//! PC talks USB Serial-JTAG to this dongle only. Everything is broadcast
//! via ESP-NOW to all LED slaves. No WiFi credentials, no BLE, no AP.
//!
//! USB → ESP-NOW mapping
//! ---------------------
//! Music 3-band (legacy):
//!   RX  [0xAA][bass][mid][treble][0x55]
//!   TX  [0x55][0x4C]['M'][bass][mid][treble][seq]
//!
//! Music spectrum (desktop music_react):
//!   RX  [0x02][0x4D][seq_hi][seq_lo][6 packed nibbles]
//!   TX  [0x55][0x4C]['S'][seq_hi][seq_lo][6 bytes][seq8]
//!
//! ASCII command line (idle, game, brightness, …):
//!   RX  bytes … \n  (CR ignored)
//!   TX  [0x55][0x4C]['C'][len][payload…][seq]
//!
//! Probe:
//!   RX  ULTI-LIGHT:PROBE\n  →  TX reply ULTI-LIGHT:OK\r\n on USB (no ESP-NOW)

#![no_std]
#![no_main]

extern crate alloc;

use embassy_time::{Duration, Instant, Timer};
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::timer::timg::TimerGroup;
use esp_hal::usb_serial_jtag::UsbSerialJtag;
use esp_hal::Blocking;
use esp_println::println;
use esp_radio::esp_now::BROADCAST_ADDRESS;

const NOW_MAGIC0: u8 = 0x55;
const NOW_MAGIC1: u8 = 0x4C;
const NOW_TYPE_MUSIC: u8 = b'M';
const NOW_TYPE_SPECTRUM: u8 = b'S';
const NOW_TYPE_CMD: u8 = b'C';

const LEGACY_HDR: u8 = 0xAA;
const LEGACY_FTR: u8 = 0x55;
const SPEC_STX: u8 = 0x02;
const SPEC_M: u8 = 0x4D;

const ESPNOW_CHANNEL: u8 = 1;
const USB_TX_SPINS: u32 = 20_000;
const LINE_CAP: usize = 96;
const ESPNOW_MAX: usize = 250;

esp_bootloader_esp_idf::esp_app_desc!();

fn usb_write(tx: &mut esp_hal::usb_serial_jtag::UsbSerialJtagTx<'_, Blocking>, data: &[u8]) {
    for &b in data {
        let mut spins = 0u32;
        loop {
            match tx.write_byte_nb(b) {
                Ok(()) => break,
                Err(nb::Error::WouldBlock) => {
                    spins = spins.saturating_add(1);
                    if spins >= USB_TX_SPINS {
                        let _ = tx.flush_tx_nb();
                        return;
                    }
                }
                Err(nb::Error::Other(_)) => {
                    let _ = tx.flush_tx_nb();
                    return;
                }
            }
        }
    }
    let _ = tx.flush_tx_nb();
}

fn espnow_send(esp_now: &mut esp_radio::esp_now::EspNow<'_>, payload: &[u8]) {
    match esp_now.send(&BROADCAST_ADDRESS, payload) {
        Ok(waiter) => {
            // Fire-and-forget: waiting on TX callback can starve USB RX.
            core::mem::forget(waiter);
        }
        Err(e) => println!("[master] esp-now send err: {:?}", e),
    }
}

fn is_probe(line: &[u8]) -> bool {
    line.eq_ignore_ascii_case(b"ULTI-LIGHT:PROBE")
}

#[esp_rtos::main]
async fn main(_spawner: embassy_executor::Spawner) {
    esp_println::logger::init_logger(log::LevelFilter::Info);
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    esp_alloc::heap_allocator!(size: 64 * 1024);

    println!("[master] UltiLight ESP-NOW Master (full bridge) starting...");

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    #[cfg(target_arch = "riscv32")]
    let software_interrupt =
        esp_hal::interrupt::software::SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);

    esp_rtos::start(
        timg0.timer0,
        #[cfg(target_arch = "riscv32")]
        software_interrupt.software_interrupt0,
    );

    let serial = UsbSerialJtag::new(peripherals.USB_DEVICE);
    let (mut usb_rx, mut usb_tx) = serial.split();
    usb_write(&mut usb_tx, b"[master] USB ready\r\n");

    let (mut controller, interfaces) = match esp_radio::wifi::new(peripherals.WIFI, Default::default())
    {
        Ok(w) => w,
        Err(e) => {
            println!("[master] wifi::new failed: {:?}", e);
            usb_write(&mut usb_tx, b"[master] wifi::new FAILED\r\n");
            loop {
                Timer::after(Duration::from_secs(5)).await;
            }
        }
    };

    // Max legal TX power: unit is 0.25 dBm, 84 → 20 dBm. Helps SuperMini PCB antennas.
    match controller.set_max_tx_power(84) {
        Ok(()) => {
            println!("[master] max_tx_power=20 dBm");
            usb_write(&mut usb_tx, b"[master] TX 20dBm\r\n");
        }
        Err(e) => println!("[master] set_max_tx_power failed: {:?}", e),
    }

    // Keep controller alive for the radio lifetime.
    let _controller = controller;

    let mut esp_now = interfaces.esp_now;
    match esp_now.set_channel(ESPNOW_CHANNEL) {
        Ok(()) => println!("[master] ESP-NOW channel={}", ESPNOW_CHANNEL),
        Err(e) => println!("[master] set_channel failed: {:?}", e),
    }
    // Lowest robust 802.11 rate → better range through weak onboard antennas.
    match esp_now.set_rate(esp_radio::esp_now::WifiPhyRate::Rate1mL) {
        Ok(()) => println!("[master] ESP-NOW rate=1 Mbps long"),
        Err(e) => println!("[master] set_rate failed: {:?}", e),
    }

    println!("[master] ESP-NOW ready — full command + music bridge");
    usb_write(&mut usb_tx, b"[master] ESP-NOW ready (M/S/C) 20dBm 1M\r\n");

    // --- parsers ---
    // legacy 3-band: state 0..4
    let mut leg_state = 0u8;
    let mut leg_bass = 0u8;
    let mut leg_mid = 0u8;
    let mut leg_treb = 0u8;

    // spectrum: after STX+M, collect 8 bytes
    let mut spec_state = 0u8; // 0 idle, 1 got STX, 2..9 collecting
    let mut spec_buf = [0u8; 8];

    // ASCII line
    let mut line = [0u8; LINE_CAP];
    let mut line_len = 0usize;

    let mut seq = 0u8;
    let mut last_log = Instant::now();
    let mut rx_buf = [0u8; 128];

    loop {
        let mut n = 0usize;
        while n < rx_buf.len() {
            match usb_rx.read_byte() {
                Ok(b) => {
                    rx_buf[n] = b;
                    n += 1;
                }
                Err(nb::Error::WouldBlock) => break,
                Err(_) => break,
            }
        }

        for &b in &rx_buf[..n] {
            // --- spectrum binary takes priority when in progress ---
            if spec_state == 1 {
                if b == SPEC_M {
                    spec_state = 2;
                    continue;
                } else {
                    spec_state = 0;
                    // fall through to treat `b` as normal
                }
            } else if spec_state >= 2 {
                let idx = (spec_state - 2) as usize;
                if idx < 8 {
                    spec_buf[idx] = b;
                }
                spec_state += 1;
                if spec_state >= 10 {
                    seq = seq.wrapping_add(1);
                    let mut payload = [0u8; 12];
                    payload[0] = NOW_MAGIC0;
                    payload[1] = NOW_MAGIC1;
                    payload[2] = NOW_TYPE_SPECTRUM;
                    payload[3..11].copy_from_slice(&spec_buf);
                    payload[11] = seq;
                    espnow_send(&mut esp_now, &payload);
                    if last_log.elapsed() > Duration::from_millis(500) {
                        println!("[master] TX spectrum seq={}", seq);
                        last_log = Instant::now();
                    }
                    spec_state = 0;
                }
                continue;
            }

            // --- legacy 3-band machine ---
            if leg_state > 0 {
                match leg_state {
                    1 => {
                        leg_bass = b;
                        leg_state = 2;
                    }
                    2 => {
                        leg_mid = b;
                        leg_state = 3;
                    }
                    3 => {
                        leg_treb = b;
                        leg_state = 4;
                    }
                    4 => {
                        if b == LEGACY_FTR {
                            seq = seq.wrapping_add(1);
                            let payload = [
                                NOW_MAGIC0,
                                NOW_MAGIC1,
                                NOW_TYPE_MUSIC,
                                leg_bass,
                                leg_mid,
                                leg_treb,
                                seq,
                            ];
                            espnow_send(&mut esp_now, &payload);
                            if last_log.elapsed() > Duration::from_millis(500) {
                                println!(
                                    "[master] TX M seq={} B={} M={} T={}",
                                    seq, leg_bass, leg_mid, leg_treb
                                );
                                last_log = Instant::now();
                            }
                        }
                        leg_state = 0;
                    }
                    _ => leg_state = 0,
                }
                continue;
            }

            // --- start markers ---
            if b == SPEC_STX {
                // If we were mid-line, abandon partial ASCII (binary takes over).
                line_len = 0;
                spec_state = 1;
                continue;
            }
            if b == LEGACY_HDR {
                line_len = 0;
                leg_state = 1;
                continue;
            }

            // --- ASCII ---
            if b == b'\r' {
                continue;
            }
            if b == b'\n' {
                if line_len == 0 {
                    continue;
                }
                let trimmed = {
                    let mut s = &line[..line_len];
                    while let Some((&f, rest)) = s.split_first() {
                        if f == b' ' || f == b'\t' {
                            s = rest;
                        } else {
                            break;
                        }
                    }
                    while let Some((&l, rest)) = s.split_last() {
                        if l == b' ' || l == b'\t' {
                            s = rest;
                        } else {
                            break;
                        }
                    }
                    s
                };
                if !trimmed.is_empty() {
                    if is_probe(trimmed) {
                        usb_write(&mut usb_tx, b"ULTI-LIGHT:OK\r\n");
                    } else {
                        let len = trimmed.len().min(ESPNOW_MAX - 5);
                        let mut payload = [0u8; ESPNOW_MAX];
                        payload[0] = NOW_MAGIC0;
                        payload[1] = NOW_MAGIC1;
                        payload[2] = NOW_TYPE_CMD;
                        payload[3] = len as u8;
                        payload[4..4 + len].copy_from_slice(&trimmed[..len]);
                        seq = seq.wrapping_add(1);
                        payload[4 + len] = seq;
                        espnow_send(&mut esp_now, &payload[..5 + len]);
                        println!(
                            "[master] TX C seq={} len={} {:?}",
                            seq,
                            len,
                            core::str::from_utf8(&trimmed[..len]).unwrap_or("?")
                        );
                    }
                }
                line_len = 0;
                continue;
            }
            if line_len < LINE_CAP {
                line[line_len] = b;
                line_len += 1;
            } else {
                line_len = 0;
            }
        }

        Timer::after(Duration::from_millis(1)).await;
    }
}
