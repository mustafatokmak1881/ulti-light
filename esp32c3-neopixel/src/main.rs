#![no_std]
#![no_main]

mod ble_nus;
mod ble_trace;
mod champion_registry;
mod constants;
mod death_effect;
mod dispatch;
mod effect_log;
mod games;
mod host_events;
mod host_mux;
mod host_protocol;
mod idle_effect;
mod led_brightness;
mod lcu_effect;
mod led_io;
mod primitives;
mod rain_effect;
mod settings;
mod rng_rain;
mod timing;
mod usb_tx;
mod ws2812_rmt;

use dispatch::dispatch_line;
use embassy_executor::Spawner;
use embassy_futures::join::join;
use embassy_time::Timer;
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::delay::Delay;
use esp_hal::rmt::Rmt;
use esp_hal::time::Rate;
use esp_hal::timer::timg::TimerGroup;
use esp_hal::usb_serial_jtag::{UsbSerialJtag, UsbSerialJtagRx, UsbSerialJtagTx};
use esp_hal::Blocking;
use esp_println::println;
use esp_radio::ble::controller::BleConnector;
use host_mux::MuxTx;
use host_protocol::{trim_ascii_ws, LineAccumulator, LINE_CAP};
use idle_effect::{IdleAnimator, IDLE_TICK_MS};
use led_io::{clear_leds, write_frame};
use smart_leds::{RGB8, SmartLedsWrite};
use ws2812_rmt::{buffer_size, Ws2812Strip};

use crate::constants::LED_COUNT;

esp_bootloader_esp_idf::esp_app_desc!();

#[esp_rtos::main]
async fn main(_spawner: Spawner) {
    esp_println::logger::init_logger(log::LevelFilter::Info);
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    esp_alloc::heap_allocator!(size: 80 * 1024);

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    #[cfg(target_arch = "riscv32")]
    let software_interrupt =
        esp_hal::interrupt::software::SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);

    esp_rtos::start(
        timg0.timer0,
        #[cfg(target_arch = "riscv32")]
        software_interrupt.software_interrupt0,
    );

    println!("[neopixel] ULTI-LIGHT | USB + BLE | ws2812 v1-timing | tag=2026-07-13-usb-noblock");

    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).expect("rmt");
    let mut led = Ws2812Strip::<{ buffer_size(LED_COUNT) }>::new(rmt.channel0, peripherals.GPIO21)
        .expect("led");

    clear_leds(&mut led);
    Timer::after_millis(2).await;
    clear_leds(&mut led);
    boot_led_sanity(&mut led).await;

    // Restore last UI settings from flash (theme, brightness, gunshot) — no Tauri required.
    crate::settings::load_at_boot();

    // v1-publish: idle.render() runs here, before USB/BLE — keeps strip off twilight, not garbage.
    let mut boot_idle = IdleAnimator::new();
    boot_idle.set_theme(crate::settings::saved_theme());
    boot_idle.render(&mut led);

    let mut serial = UsbSerialJtag::new(peripherals.USB_DEVICE);
    // Never use blocking write/flush_tx here: with a wall adapter (5V only, no USB host)
    // those spin forever and BLE never starts — LEDs still work, which looks "weird".
    usb_tx::write_boot_banner(&mut serial);
    let (mut usb_rx, mut usb_tx) = serial.split();

    ble_trace::stage("main: USB ready, starting BLE");
    let bluetooth = peripherals.BT;
    let connector = match BleConnector::new(bluetooth, Default::default()) {
        Ok(c) => {
            ble_trace::ok("main: BleConnector::new succeeded");
            c
        }
        Err(e) => {
            ble_trace::fail("main: BleConnector::new FAILED — BLE will not work");
            println!("[ble][fail] BleConnector error: {:?}", e);
            loop {
                idle_render_usb_only(&mut led, &mut usb_rx, &mut usb_tx).await;
            }
        }
    };

    ble_trace::stage("main: join(device_loop, ble_nus::run) starting");
    join(device_loop(&mut led, &mut usb_rx, &mut usb_tx), ble_nus::run(connector)).await;
}

/// Quick R/G/B/off so a bad RMT config shows up in serial before BLE starts.
async fn boot_led_sanity<W>(led: &mut W)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let full = [RGB8::new(40, 0, 0); LED_COUNT];
    write_frame(led, &full, 255);
    Timer::after_millis(350).await;
    let full = [RGB8::new(0, 40, 0); LED_COUNT];
    write_frame(led, &full, 255);
    Timer::after_millis(350).await;
    let full = [RGB8::new(0, 0, 40); LED_COUNT];
    write_frame(led, &full, 255);
    Timer::after_millis(350).await;
    clear_leds(led);
    Timer::after_millis(100).await;
    println!("[neopixel] boot LED test done (red->green->blue->off)");
}

/// Blocking `embedded_io::Read::read` on USB-JTAG spins forever when the FIFO is empty.
fn read_usb_nonblocking(usb_rx: &mut UsbSerialJtagRx<'_, Blocking>, chunk: &mut [u8]) -> usize {
    let mut n = 0;
    while n < chunk.len() {
        match usb_rx.read_byte() {
            Ok(b) => {
                chunk[n] = b;
                n += 1;
            }
            Err(nb::Error::WouldBlock) => break,
            Err(_) => break,
        }
    }
    n
}

async fn idle_render_usb_only<W>(
    led: &mut W,
    usb_rx: &mut UsbSerialJtagRx<'_, Blocking>,
    usb_tx: &mut UsbSerialJtagTx<'_, Blocking>,
)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let mut line = [0u8; LINE_CAP];
    let mut line_len: usize = 0;
    let mut acc = LineAccumulator::new();
    let mut idle = IdleAnimator::new();
    let delay = Delay::new();
    loop {
        let mut chunk = [0u8; 64];
        let n = read_usb_nonblocking(usb_rx, &mut chunk);
        for &byte in chunk.iter().take(n) {
            let _ = process_host_byte(
                byte, &mut line, &mut line_len, led, &delay, usb_rx, usb_tx, &mut acc, &mut idle,
            );
        }
        idle.render(led);
        Timer::after_millis(IDLE_TICK_MS as u64).await;
    }
}

async fn device_loop<W>(
    led: &mut W,
    usb_rx: &mut UsbSerialJtagRx<'_, Blocking>,
    usb_tx: &mut UsbSerialJtagTx<'_, Blocking>,
)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let mut line = [0u8; LINE_CAP];
    let mut line_len: usize = 0;
    let mut acc = LineAccumulator::new();
    let mut idle = IdleAnimator::new();
    let delay = Delay::new();
    idle.render(led);
    ble_trace::ok("main: device_loop started (USB + BLE RX)");

    loop {
        while let Ok(byte) = ble_nus::BLE_RX.try_receive() {
            let _ = process_host_byte(
                byte,
                &mut line,
                &mut line_len,
                led,
                &delay,
                usb_rx,
                usb_tx,
                &mut acc,
                &mut idle,
            );
        }

        let mut chunk = [0u8; 64];
        let n = read_usb_nonblocking(usb_rx, &mut chunk);
        for &byte in chunk.iter().take(n) {
            let _ = process_host_byte(
                byte,
                &mut line,
                &mut line_len,
                led,
                &delay,
                usb_rx,
                usb_tx,
                &mut acc,
                &mut idle,
            );
        }

        // Always paint idle/overlay and yield — skipping this left LEDs stuck on
        // garbage/white when BLE runner starved the loop or RMT writes failed silently.
        idle.render(led);
        Timer::after_millis(IDLE_TICK_MS as u64).await;
    }
}

fn process_host_byte<W>(
    byte: u8,
    line: &mut [u8; LINE_CAP],
    line_len: &mut usize,
    led: &mut W,
    delay: &Delay,
    usb_rx: &mut UsbSerialJtagRx<'_, Blocking>,
    usb_tx: &mut UsbSerialJtagTx<'_, Blocking>,
    acc: &mut LineAccumulator,
    idle: &mut IdleAnimator,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    // ── Binary music frame state (0x02 0x4D + 6 packed nibbles) ──────────
    // Static state kept across calls; reset on any text path.
    static mut BIN_POS: u8 = 0;
    static mut BIN_BUF: [u8; 6] = [0; 6];

    unsafe {
        if BIN_POS == 0 {
            if byte == 0x02 {
                BIN_POS = 1;
                return false;
            }
        } else if BIN_POS == 1 {
            if byte == 0x4D {
                BIN_POS = 2;
                return false;
            } else {
                BIN_POS = 0; // false start
            }
        } else {
            // collecting 6 payload bytes
            let idx = (BIN_POS - 2) as usize;
            BIN_BUF[idx] = byte;
            BIN_POS += 1;
            if BIN_POS >= 8 {
                // complete frame → unpack 12 × 4-bit
                let mut bands = [0u8; crate::constants::LED_COUNT];
                for i in 0..6 {
                    let b = BIN_BUF[i];
                    bands[i * 2] = (b >> 4) * 17;     // 0..15 → 0..255
                    bands[i * 2 + 1] = (b & 0x0F) * 17;
                }
                idle.set_music_spectrum(&bands);
                BIN_POS = 0;
                return true;
            }
            return false;
        }
    }

    if byte == b'\r' {
        return false;
    }
    if byte == b'\n' {
        if *line_len > 0 {
            let trimmed = trim_ascii_ws(&line[..*line_len]);
            let mut mux = MuxTx::new(usb_tx);
            let mut rx_drain = |buf: &mut [u8]| {
                let mut n = 0;
                while n < buf.len() {
                    match ble_nus::BLE_RX.try_receive() {
                        Ok(b) => {
                            buf[n] = b;
                            n += 1;
                        }
                        Err(_) => break,
                    }
                }
                if n < buf.len() {
                    n += read_usb_nonblocking(usb_rx, &mut buf[n..]);
                }
                n
            };
            dispatch_line(trimmed, led, delay, &mut rx_drain, acc, &mut mux, idle);
            *line_len = 0;
            return true;
        }
        *line_len = 0;
        return false;
    }
    if *line_len < LINE_CAP {
        line[*line_len] = byte;
        *line_len += 1;
    } else {
        *line_len = 0;
    }
    false
}

