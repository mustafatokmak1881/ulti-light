//! ESP32-C3 Master Dongle — Music path only
//!
//! Receives audio FFT packets from the PC bridge over USB Serial-JTAG:
//!   [0xAA][bass][mid][treble][0x55]
//!
//! Broadcasts them via ESP-NOW to all UltiLight LED slaves.
//!
//! Scope: MUSIC REACTIVE ONLY.
//! Game effects, idle themes and control commands stay on the
//! existing USB / BLE paths and never go through this dongle.
//!
//! No WiFi credentials, no AP, pure peer-to-peer.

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

// Packet from PC
const HDR: u8 = 0xAA;
const FTR: u8 = 0x55;

// ESP-NOW payload → slaves
// [0x55][0x4C]['M'][bass][mid][treble][seq]
const NOW_MAGIC0: u8 = 0x55;
const NOW_MAGIC1: u8 = 0x4C;
const NOW_TYPE_MUSIC: u8 = b'M';

/// Fixed channel so master + slaves meet without an AP.
const ESPNOW_CHANNEL: u8 = 1;

const USB_TX_SPINS: u32 = 20_000;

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

#[esp_rtos::main]
async fn main(_spawner: embassy_executor::Spawner) {
    esp_println::logger::init_logger(log::LevelFilter::Info);
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    esp_alloc::heap_allocator!(size: 64 * 1024);

    println!("[master] UltiLight ESP-NOW Master Dongle starting...");

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    #[cfg(target_arch = "riscv32")]
    let software_interrupt =
        esp_hal::interrupt::software::SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);

    esp_rtos::start(
        timg0.timer0,
        #[cfg(target_arch = "riscv32")]
        software_interrupt.software_interrupt0,
    );

    // --- USB Serial ---
    let serial = UsbSerialJtag::new(peripherals.USB_DEVICE);
    let (mut usb_rx, mut usb_tx) = serial.split();
    usb_write(&mut usb_tx, b"[master] USB ready\r\n");

    // --- WiFi radio (needed by ESP-NOW). Default config is STA; no join/credentials. ---
    // Keep `controller` alive for the whole lifetime of the radio.
    let (_controller, interfaces) = match esp_radio::wifi::new(peripherals.WIFI, Default::default())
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

    let mut esp_now = interfaces.esp_now;

    // Meet slaves on a fixed channel (no AP association).
    match esp_now.set_channel(ESPNOW_CHANNEL) {
        Ok(()) => println!("[master] ESP-NOW channel={}", ESPNOW_CHANNEL),
        Err(e) => println!("[master] set_channel failed: {:?}", e),
    }

    // Broadcast peer is already added inside EspNow::new_internal().
    println!("[master] ESP-NOW ready — broadcasting music frames");
    usb_write(&mut usb_tx, b"[master] ESP-NOW ready\r\n");

    let mut rx_buf = [0u8; 64];
    let mut parse_state = 0u8;
    let mut bass = 0u8;
    let mut mid = 0u8;
    let mut treb = 0u8;
    let mut seq: u8 = 0;
    let mut last_log = Instant::now();

    loop {
        let mut n = 0;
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
            match parse_state {
                0 => {
                    if b == HDR {
                        parse_state = 1;
                    }
                }
                1 => {
                    bass = b;
                    parse_state = 2;
                }
                2 => {
                    mid = b;
                    parse_state = 3;
                }
                3 => {
                    treb = b;
                    parse_state = 4;
                }
                4 => {
                    if b == FTR {
                        seq = seq.wrapping_add(1);
                        let payload = [
                            NOW_MAGIC0,
                            NOW_MAGIC1,
                            NOW_TYPE_MUSIC,
                            bass,
                            mid,
                            treb,
                            seq,
                        ];

                        match esp_now.send(&BROADCAST_ADDRESS, &payload) {
                            Ok(waiter) => {
                                // CRITICAL: SendWaiter::drop busy-waits for the TX callback.
                                // If the radio is slow/unready that freezes this task and
                                // USB Serial stops being polled → Windows error 121 timeouts.
                                // Music is lossy; fire-and-forget is correct here.
                                core::mem::forget(waiter);
                                if last_log.elapsed() > Duration::from_millis(500) {
                                    println!(
                                        "[master] TX seq={} B={} M={} T={}",
                                        seq, bass, mid, treb
                                    );
                                    last_log = Instant::now();
                                }
                            }
                            Err(e) => {
                                println!("[master] esp-now send err: {:?}", e);
                            }
                        }
                    }
                    parse_state = 0;
                }
                _ => parse_state = 0,
            }
        }

        Timer::after(Duration::from_millis(1)).await;
    }
}
