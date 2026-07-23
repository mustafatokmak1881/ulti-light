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
mod imu;
mod fire_button;
mod lcu_effect;
mod led_brightness;
mod led_io;
mod primitives;
mod rain_effect;
mod rng_rain;
mod timing;
mod usb_tx;
mod ws2812_rmt;

use dispatch::dispatch_line;
use embassy_executor::Spawner;
use embassy_futures::join::join;
use embassy_time::Timer;
use embedded_hal::i2c::I2c as I2cBus;
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::delay::Delay;
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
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
use imu::{Imu, SAMPLE_MS};
use fire_button::FireButton;
use led_io::{clear_leds, write_frame};
use smart_leds::{SmartLedsWrite, RGB8};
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

    // 100 kHz is more tolerant of breadboard wiring / weak pull-ups than 400 kHz.
    let i2c = I2c::new(
        peripherals.I2C0,
        I2cConfig::default().with_frequency(Rate::from_khz(100)),
    )
    .expect("i2c config")
    .with_sda(peripherals.GPIO8)
    .with_scl(peripherals.GPIO9);
    let boot_delay = Delay::new();
    let mut imu = Imu::new(i2c, &boot_delay);
    // Trigger: GPIO0 → GND when pressed (internal pull-up). Wire button to GPIO0 and GND.
    let mut fire = FireButton::new(peripherals.GPIO0);

    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).expect("rmt");
    let mut led = Ws2812Strip::<{ buffer_size(LED_COUNT) }>::new(rmt.channel0, peripherals.GPIO21)
        .expect("led");

    clear_leds(&mut led);
    Timer::after_millis(2).await;
    clear_leds(&mut led);
    boot_led_sanity(&mut led).await;

    // v1-publish: idle.render() runs here, before USB/BLE — keeps strip off twilight, not garbage.
    let mut boot_idle = IdleAnimator::new();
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
                idle_render_usb_only(&mut led, &mut usb_rx, &mut usb_tx, &mut imu, &mut fire).await;
            }
        }
    };

    ble_trace::stage("main: join(device_loop, ble_nus::run) starting");
    join(
        device_loop(&mut led, &mut usb_rx, &mut usb_tx, &mut imu, &mut fire),
        ble_nus::run(connector),
    )
    .await;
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

async fn idle_render_usb_only<W, I2C>(
    led: &mut W,
    usb_rx: &mut UsbSerialJtagRx<'_, Blocking>,
    usb_tx: &mut UsbSerialJtagTx<'_, Blocking>,
    imu: &mut Imu<I2C>,
    fire: &mut FireButton<'_>,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    I2C: I2cBus,
{
    let mut line = [0u8; LINE_CAP];
    let mut line_len: usize = 0;
    let mut acc = LineAccumulator::new();
    let mut idle = IdleAnimator::new();
    let delay = Delay::new();
    let mut idle_elapsed_ms = IDLE_TICK_MS;
    loop {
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
        publish_imu(imu, usb_tx);
        publish_fire(fire, usb_tx);
        if idle_elapsed_ms >= IDLE_TICK_MS {
            idle.render(led);
            idle_elapsed_ms = 0;
        }
        Timer::after_millis(SAMPLE_MS).await;
        idle_elapsed_ms = idle_elapsed_ms.saturating_add(SAMPLE_MS as u32);
    }
}

async fn device_loop<W, I2C>(
    led: &mut W,
    usb_rx: &mut UsbSerialJtagRx<'_, Blocking>,
    usb_tx: &mut UsbSerialJtagTx<'_, Blocking>,
    imu: &mut Imu<I2C>,
    fire: &mut FireButton<'_>,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    I2C: I2cBus,
{
    let mut line = [0u8; LINE_CAP];
    let mut line_len: usize = 0;
    let mut acc = LineAccumulator::new();
    let mut idle = IdleAnimator::new();
    let delay = Delay::new();
    idle.render(led);
    let mut idle_elapsed_ms = 0u32;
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

        publish_imu(imu, usb_tx);
        publish_fire(fire, usb_tx);

        // Keep the established LED cadence while polling motion at 50 Hz.
        if idle_elapsed_ms >= IDLE_TICK_MS {
            idle.render(led);
            idle_elapsed_ms = 0;
        }
        Timer::after_millis(SAMPLE_MS).await;
        idle_elapsed_ms = idle_elapsed_ms.saturating_add(SAMPLE_MS as u32);
    }
}

fn publish_imu<I2C>(imu: &mut Imu<I2C>, usb_tx: &mut UsbSerialJtagTx<'_, Blocking>)
where
    I2C: I2cBus,
{
    if let Some(telemetry) = imu.sample() {
        // USB stays human-readable for serial monitoring. BLE uses a compact
        // binary packet so every sample fits in one 20-byte ATT notification.
        let _ = usb_tx::write_nb(usb_tx, telemetry.usb_line.as_bytes());
        ble_nus::queue_tx(&telemetry.ble_packet);
    }
}

fn publish_fire(fire: &mut FireButton<'_>, usb_tx: &mut UsbSerialJtagTx<'_, Blocking>) {
    if let Some(pressed) = fire.poll() {
        // Same ASCII line on USB + BLE; short enough for the 20-byte NUS TX frame.
        let line: &[u8] = if pressed { b"UFIR:1\r\n" } else { b"UFIR:0\r\n" };
        let _ = usb_tx::write_nb(usb_tx, line);
        ble_nus::queue_tx(line);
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
    if byte == b'\r' {
        return false;
    }
    if byte == b'\n' {
        if *line_len > 0 {
            let trimmed = trim_ascii_ws(&line[..*line_len]);
            let mut mux = MuxTx::new(usb_tx);
            // Drain both USB and BLE so spray `F`s queue during effects over either link.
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
