#![no_std]
#![no_main]

//! UltiLight LED slave — **pure ESP-NOW** (+ optional local USB debug).
//!
//! WiFi STA join and BLE NUS are not started. Game, idle, and music traffic
//! arrives from the master dongle over ESP-NOW. USB remains for bench tests.
//!
//! Legacy modules (wifi_creds / wifi_status) stay compiled so existing host
//! command parsers still accept (and ignore) provision lines if ever sent.

extern crate alloc;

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
mod device_activity;
mod ulti_log;
mod ws2812_rmt;
mod esp_now_music;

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
    last_ms: u32,
}

const BIN_STALE_MS: u32 = 40;

struct SyncBinState(UnsafeCell<BinState>);
// SAFETY: accessed only from the single main device_loop task on this MCU.
unsafe impl Sync for SyncBinState {}

static BIN_STATE: SyncBinState = SyncBinState(UnsafeCell::new(BinState {
    pos: 0,
    buf: [0; 8],
    last_seq: 0xFFFF,
    last_ms: 0,
}));

esp_bootloader_esp_idf::esp_app_desc!();

#[esp_rtos::main]
async fn main(_spawner: Spawner) {
    esp_println::logger::init_logger(log::LevelFilter::Info);
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    esp_alloc::heap_allocator!(size: 96 * 1024);
    crate::ulti_log::stage("boot", "heap 96 KiB reserved");

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    #[cfg(target_arch = "riscv32")]
    let software_interrupt =
        esp_hal::interrupt::software::SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);

    esp_rtos::start(
        timg0.timer0,
        #[cfg(target_arch = "riscv32")]
        software_interrupt.software_interrupt0,
    );

    crate::ulti_log::stage("boot", "ULTI-LIGHT start (USB debug + pure ESP-NOW)");
    println!("[neopixel] ULTI-LIGHT | pure ESP-NOW | tag=2026-11-06-espnow-only");

    crate::ulti_log::stage("boot", "init RMT + GPIO21 NeoPixel");
    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).expect("rmt");
    let mut led = Ws2812Strip::<{ buffer_size(LED_COUNT) }>::new(rmt.channel0, peripherals.GPIO21)
        .expect("led");
    crate::ulti_log::ok("boot", "LED strip ready");

    clear_leds(&mut led);
    Timer::after_millis(2).await;
    clear_leds(&mut led);
    crate::ulti_log::stage("boot", "LED sanity (R→G→B)");
    boot_led_sanity(&mut led).await;
    crate::ulti_log::ok("boot", "LED sanity done");

    crate::ulti_log::stage("boot", "load settings + wifi_creds from flash");
    crate::settings::load_at_boot();
    crate::wifi_creds::load_at_boot();
    // Pure ESP-NOW: no STA. Mark "link up" so residual wifi_status gates never block idle/music.
    crate::wifi_status::set_link_up(true);
    crate::ulti_log::ok("boot", "flash load done");
    {
        let bi = crate::led_brightness::idle_level();
        let bf = crate::led_brightness::fx_level();
        let bm = crate::led_brightness::music_level();
        let th = crate::settings::saved_theme();
        esp_println::println!(
            "[boot] runtime after flash: theme={} Bi={} Bf={} Bm={} suppress={}",
            th, bi, bf, bm, crate::idle_effect::suppress_idle()
        );
    }

    let mut boot_idle = IdleAnimator::new();
    boot_idle.set_theme(crate::settings::saved_theme());
    crate::ulti_log::stage("boot", "painting first idle frame");
    boot_idle.render(&mut led);
    crate::ulti_log::stage("boot", "idle theme painted");

    crate::ulti_log::stage("boot", "open USB Serial-JTAG");
    let mut serial = UsbSerialJtag::new(peripherals.USB_DEVICE);
    usb_tx::write_boot_banner(&mut serial);
    let (mut usb_rx, mut usb_tx) = serial.split();
    crate::ulti_log::ok("boot", "USB open");

    // Radio for ESP-NOW only — no STA association, no BLE.
    crate::ulti_log::stage("espnow", "wifi::new for ESP-NOW radio");
    let (mut controller, interfaces) = match esp_radio::wifi::new(peripherals.WIFI, Default::default())
    {
        Ok(w) => {
            crate::ulti_log::ok("espnow", "wifi::new ok");
            w
        }
        Err(e) => {
            crate::ulti_log::fail("espnow", "wifi::new failed — USB-only");
            println!("[espnow] wifi::new error: {:?}", e);
            loop {
                device_loop(&mut led, &mut usb_rx, &mut usb_tx).await;
            }
        }
    };

    // Max TX (also helps RX AGC / link budget on some C3 boards). 84 → 20 dBm.
    match controller.set_max_tx_power(84) {
        Ok(()) => {
            println!("[espnow] max_tx_power=20 dBm");
            crate::ulti_log::ok("espnow", "TX 20 dBm");
        }
        Err(e) => println!("[espnow] set_max_tx_power failed: {:?}", e),
    }
    let _controller = controller;

    crate::ulti_log::stage("run", "join(device_loop + ESP-NOW RX)");
    join(
        device_loop(&mut led, &mut usb_rx, &mut usb_tx),
        crate::esp_now_music::run(interfaces.esp_now),
    )
    .await;
    crate::ulti_log::warn("run", "join returned (unexpected)");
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
    crate::ulti_log::ok("loop", "device_loop entered (ESP-NOW + USB)");
    let mut hb: u32 = 0;

    loop {
        while let Ok(cmd) = crate::esp_now_music::CMD_RX.try_receive() {
            let trimmed = trim_ascii_ws(&cmd);
            if trimmed.is_empty() {
                continue;
            }
            let mut mux = MuxTx::new(usb_tx);
            let mut rx_drain = |buf: &mut [u8]| read_usb_nonblocking(usb_rx, buf);
            crate::idle_effect::note_host_activity();
            dispatch_line(trimmed, led, &delay, &mut rx_drain, &mut acc, &mut mux, &mut idle);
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

        if let Some(bands) = crate::esp_now_music::try_take_spectrum() {
            idle.set_music_spectrum(&bands);
            crate::idle_effect::note_host_activity();
        } else if let Some((bass, mid, treb)) = crate::esp_now_music::try_take_music() {
            let bands = crate::esp_now_music::bands_from_bmt(bass, mid, treb);
            idle.set_music_spectrum(&bands);
            crate::idle_effect::note_host_activity();
        }

        if idle.is_music_active() {
            crate::device_activity::set(crate::device_activity::Activity::Music);
        } else if crate::idle_effect::suppress_idle() {
            crate::device_activity::set(crate::device_activity::Activity::Game);
        } else {
            crate::device_activity::set(crate::device_activity::Activity::Idle);
        }

        crate::idle_effect::maybe_release_stale_suppress();

        // No WiFi overlay in pure ESP-NOW mode.
        idle.render(led);

        let tick_ms = if idle.is_music_active() {
            MUSIC_ACTIVE_TICK_MS
        } else {
            IDLE_TICK_MS
        };
        Timer::after_millis(tick_ms as u64).await;
        hb = hb.wrapping_add(1);
        if hb % 50 == 0 {
            let bi = crate::led_brightness::idle_level();
            let bf = crate::led_brightness::fx_level();
            let bm = crate::led_brightness::music_level();
            let act = match crate::device_activity::get() {
                crate::device_activity::Activity::Music => "music",
                crate::device_activity::Activity::Game => "game",
                crate::device_activity::Activity::Idle => "idle",
            };
            let sup = crate::idle_effect::suppress_idle();
            esp_println::println!(
                "[ulti][hb] act={} Bi={} Bf={} Bm={} suppress={} transport=espnow theme={}",
                act,
                bi,
                bf,
                bm,
                sup,
                crate::settings::saved_theme()
            );
        }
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
    let state = unsafe { &mut *BIN_STATE.0.get() };
    let now_ms = embassy_time::Instant::now().as_millis() as u32;

    if state.pos > 0 {
        let age = now_ms.wrapping_sub(state.last_ms);
        if age > BIN_STALE_MS {
            state.pos = 0;
        }
    }

    if state.pos == 0 {
        if byte == 0x02 {
            state.pos = 1;
            state.last_ms = now_ms;
            return false;
        }
    } else if state.pos == 1 {
        if byte == 0x4D {
            state.pos = 2;
            state.last_ms = now_ms;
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
        state.last_ms = now_ms;
        if state.pos >= 10 {
            let seq = ((state.buf[0] as u16) << 8) | (state.buf[1] as u16);
            let mut bands = [0u8; crate::constants::LED_COUNT];
            for i in 0..6 {
                let b = state.buf[i + 2];
                bands[i * 2] = (b >> 4) * 17;
                bands[i * 2 + 1] = (b & 0x0F) * 17;
            }
            let diff = seq.wrapping_sub(state.last_seq);
            if state.last_seq == 0xFFFF || (diff > 0 && diff < 0x8000) {
                state.last_seq = seq;
                idle.set_music_spectrum(&bands);
                crate::idle_effect::note_host_activity();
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
            let mut rx_drain = |buf: &mut [u8]| read_usb_nonblocking(usb_rx, buf);
            crate::idle_effect::note_host_activity();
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
