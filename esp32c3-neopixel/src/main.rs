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
mod wifi_creds;
mod wifi_status;
mod ws2812_rmt;
#[cfg(feature = "wifi")]
mod wifi_udp;

use core::cell::UnsafeCell;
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
use idle_effect::{IdleAnimator, IDLE_TICK_MS, MUSIC_ACTIVE_TICK_MS};
use led_io::{clear_leds, write_frame};
use smart_leds::{RGB8, SmartLedsWrite};
use ws2812_rmt::{buffer_size, Ws2812Strip};

use crate::constants::LED_COUNT;

struct BinState {
    pos: u8,
    buf: [u8; 8],
    last_seq: u16,
}

/// Single-task binary frame parser state. `Sync` is safe because only the
/// cooperative `device_loop` touches it (no real preemptive concurrent access).
struct SyncBinState(UnsafeCell<BinState>);
// SAFETY: accessed only from the single main device_loop task on this MCU.
unsafe impl Sync for SyncBinState {}

static BIN_STATE: SyncBinState = SyncBinState(UnsafeCell::new(BinState {
    pos: 0,
    buf: [0; 8],
    last_seq: 0xFFFF,
}));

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

    println!("[neopixel] ULTI-LIGHT | USB + BLE + WiFi-seq | ws2812 v1-timing | tag=2026-10-06-ble-hardened");

    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).expect("rmt");
    let mut led = Ws2812Strip::<{ buffer_size(LED_COUNT) }>::new(rmt.channel0, peripherals.GPIO21)
        .expect("led");

    clear_leds(&mut led);
    Timer::after_millis(2).await;
    clear_leds(&mut led);
    boot_led_sanity(&mut led).await;

    crate::settings::load_at_boot();

    let mut boot_idle = IdleAnimator::new();
    boot_idle.set_theme(crate::settings::saved_theme());
    boot_idle.render(&mut led);

    let mut serial = UsbSerialJtag::new(peripherals.USB_DEVICE);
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

    // WiFi STA + UDP (optional feature). Runs alongside BLE when the radio stack allows it.
    // Credentials: defaults in wifi_creds, or pushed over BLE/USB (WSSID/WPASS/WAPPLY).
    #[cfg(feature = "wifi")]
    {
        use esp_hal::rng::Rng;
        println!("[wifi] feature enabled — initializing STA");
        // TIMG0 is used by esp_rtos; TIMG1 drives esp-wifi.
        let timg1 = TimerGroup::new(peripherals.TIMG1);
        let rng = Rng::new(peripherals.RNG);
        let seed = (rng.random() as u64) << 32 | rng.random() as u64;

        match esp_wifi::init(timg1.timer0, rng, peripherals.RADIO_CLK) {
            Ok(init) => {
                match esp_wifi::wifi::new(&init, peripherals.WIFI) {
                    Ok((controller, interfaces)) => {
                        println!("[wifi] stack created — spawning UDP listener");
                        crate::wifi_status::signal_connecting();
                        join(
                            join(
                                device_loop(&mut led, &mut usb_rx, &mut usb_tx),
                                ble_nus::run(connector),
                            ),
                            crate::wifi_udp::run_wifi_udp(controller, interfaces.sta, seed),
                        )
                        .await;
                        return;
                    }
                    Err(e) => {
                        println!("[wifi] wifi::new failed: {:?}", e);
                        crate::wifi_status::signal_fail();
                    }
                }
            }
            Err(e) => {
                println!("[wifi] esp_wifi::init failed: {:?}", e);
                crate::wifi_status::signal_fail();
            }
        }
        println!("[wifi] falling back to USB+BLE only");
    }

    join(device_loop(&mut led, &mut usb_rx, &mut usb_tx), ble_nus::run(connector)).await;
}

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

        // WiFi / provision status overrides idle so the user can "read" the device.
        if !crate::wifi_status::render_overlay(led) {
            idle.render(led);
        }
        // Dynamic tick: faster when music is active (near-realtime VU), slower otherwise
        let tick_ms = if idle.is_music_active() {
            MUSIC_ACTIVE_TICK_MS
        } else {
            IDLE_TICK_MS
        };
        Timer::after_millis(tick_ms as u64).await;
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
    // Binary music frame: [0x02] [0x4D] [seq_hi] [seq_lo] [6 packed bytes] = 10 bytes
    let state = unsafe { &mut *BIN_STATE.0.get() };

    if state.pos == 0 {
        if byte == 0x02 {
            state.pos = 1;
            return false;
        }
    } else if state.pos == 1 {
        if byte == 0x4D {
            state.pos = 2;
            return false;
        } else {
            state.pos = 0;
        }
    } else {
        let idx = (state.pos - 2) as usize;
        if idx < 8 {
            state.buf[idx] = byte;
        }
        state.pos += 1;
        if state.pos >= 10 {
            let seq = ((state.buf[0] as u16) << 8) | (state.buf[1] as u16);
            let mut bands = [0u8; crate::constants::LED_COUNT];
            for i in 0..6 {
                let b = state.buf[i + 2];
                bands[i * 2] = (b >> 4) * 17;
                bands[i * 2 + 1] = (b & 0x0F) * 17;
            }

            // Sequence check: accept first frame or only if strictly newer (wrapping-aware)
            let diff = seq.wrapping_sub(state.last_seq);
            if state.last_seq == 0xFFFF || (diff > 0 && diff < 0x8000) {
                state.last_seq = seq;
                idle.set_music_spectrum(&bands);
            }
            state.pos = 0;
            return true;
        }
        return false;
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
