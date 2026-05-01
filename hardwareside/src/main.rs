//! LoL masaüstü uygulamasından USB-serial ile komut alır:
//! - `ULTI` → R atılınca LED ~1.2s yanar.
//! - `STAT:…` → özet satır USB TX ile `[LOL] …` olarak yazılır (ikinci monitörde görmek için).
//!
//! Satır sonu: `\n` veya `\r\n`

#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_hal::{
    clock::CpuClock,
    gpio::{Level, Output, OutputConfig},
    main,
    time::{Duration, Instant},
    usb_serial_jtag::UsbSerialJtag,
};

esp_bootloader_esp_idf::esp_app_desc!();

const LINE_CAP: usize = 192;
const ULTI_LED_MS: u64 = 1200;

#[main]
fn main() -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    let mut led = Output::new(peripherals.GPIO8, Level::Low, OutputConfig::default());

    let mut serial = UsbSerialJtag::new(peripherals.USB_DEVICE);
    let _ = serial.write(b"\r\n[hardwareside] LoL bridge. ULTI | STAT:...\r\n");
    let _ = serial.flush_tx();

    let (mut rx, mut tx) = serial.split();

    let mut line = [0u8; LINE_CAP];
    let mut line_len: usize = 0;
    let mut ulti_until: Option<Instant> = None;

    loop {
        if let Some(until) = ulti_until {
            if Instant::now() >= until {
                ulti_until = None;
                led.set_low();
            }
        }

        let mut chunk = [0u8; 64];
        let n = rx.drain_rx_fifo(&mut chunk);
        for &b in chunk.iter().take(n) {
            if b == b'\r' {
                continue;
            }
            if b == b'\n' {
                if line_len > 0 {
                    let l = &line[..line_len];
                    if l == b"ULTI" {
                        led.set_high();
                        ulti_until = Some(Instant::now() + Duration::from_millis(ULTI_LED_MS));
                        let _ = tx.write(b"[hardwareside] ULTI -> LED\r\n");
                        let _ = tx.flush_tx();
                    } else {
                        if l.starts_with(b"STAT:") {
                            let _ = tx.write(b"[LOL] ");
                            let _ = tx.write(&l[b"STAT:".len()..]);
                            let _ = tx.write(b"\r\n");
                            let _ = tx.flush_tx();
                        }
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

        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(10) {}
    }
}
