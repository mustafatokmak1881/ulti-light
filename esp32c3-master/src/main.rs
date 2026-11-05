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

use embassy_time::{Duration, Timer};
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::timer::timg::TimerGroup;
use esp_hal::usb_serial_jtag::{UsbSerialJtag, UsbSerialJtagRx, UsbSerialJtagTx};
use esp_hal::Blocking;
use esp_println::println;
use esp_radio::esp_now::{EspNow, BROADCAST_ADDRESS};
use esp_radio::wifi::{WifiController, WifiDevice, WifiEvent, WifiStaDevice};
use static_cell::StaticCell;

// Packet from PC
const HDR: u8 = 0xAA;
const FTR: u8 = 0x55;
const PACKET_LEN: usize = 5;

// ESP-NOW payload we send to slaves
// [0x55][0x4C]['M'][bass][mid][treble][seq]
const NOW_MAGIC0: u8 = 0x55;
const NOW_MAGIC1: u8 = 0x4C; // 'L' for UltiLight
const NOW_TYPE_MUSIC: u8 = b'M';

esp_bootloader_esp_idf::esp_app_desc!();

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
    let mut serial = UsbSerialJtag::new(peripherals.USB_DEVICE);
    let (mut usb_rx, mut usb_tx) = serial.split();
    let _ = usb_tx.write(b"[master] USB ready\r\n");

    // --- WiFi radio for ESP-NOW ---
    // We only need the radio; no STA join, no credentials.
    let (mut controller, interfaces) = match esp_radio::wifi::new(peripherals.WIFI, Default::default()) {
        Ok(w) => w,
        Err(e) => {
            println!("[master] wifi::new failed: {:?}", e);
            loop {
                Timer::after(Duration::from_secs(5)).await;
            }
        }
    };

    // Start radio in a minimal way suitable for ESP-NOW
    // (exact API may vary slightly with esp-radio version)
    if let Err(e) = controller.set_mode(esp_radio::wifi::WifiMode::Sta) {
        println!("[master] set_mode failed: {:?}", e);
    }
    if let Err(e) = controller.start() {
        println!("[master] controller.start failed: {:?}", e);
    }

    // ESP-NOW
    let mut esp_now = match EspNow::new(interfaces.esp_now) {
        Ok(e) => e,
        Err(e) => {
            println!("[master] EspNow::new failed: {:?}", e);
            loop {
                Timer::after(Duration::from_secs(5)).await;
            }
        }
    };

    // Optional: add broadcast peer (some stacks require it)
    let _ = esp_now.set_pmk(&[0u8; 16]); // open / no encryption for simplicity
    let _ = esp_now.add_peer(esp_radio::esp_now::PeerInfo {
        interface: esp_radio::esp_now::EspNowWifiInterface::Sta,
        peer_address: BROADCAST_ADDRESS,
        lmk: None,
        channel: None,
        encrypt: false,
    });

    println!("[master] ESP-NOW ready — broadcasting music frames");
    let _ = usb_tx.write(b"[master] ESP-NOW ready\r\n");

    let mut rx_buf = [0u8; 64];
    let mut parse_state = 0u8; // 0=wait HDR, 1=bass, 2=mid, 3=treble, 4=wait FTR
    let mut bass = 0u8;
    let mut mid = 0u8;
    let mut treb = 0u8;
    let mut seq: u8 = 0;
    let mut last_tx = embassy_time::Instant::now();

    loop {
        // Read available USB bytes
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
                        // Valid packet → ESP-NOW broadcast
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
                            Ok(_) => {
                                // rate-limit logs
                                if last_tx.elapsed() > Duration::from_millis(500) {
                                    println!(
                                        "[master] TX seq={} B={} M={} T={}",
                                        seq, bass, mid, treb
                                    );
                                    last_tx = embassy_time::Instant::now();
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

        // Small yield so other tasks / radio can breathe
        Timer::after(Duration::from_millis(1)).await;
    }
}
