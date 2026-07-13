#![no_std]
#![no_main]

mod champion_registry;
mod constants;
mod death_effect;
mod dispatch;
mod effect_log;
mod games;
mod host_events;
mod host_protocol;
mod idle_effect;
mod led_brightness;
mod lcu_effect;
mod led_io;
mod primitives;
mod rain_effect;
mod rng_rain;
mod timing;
mod web;
mod wifi_cred;
mod wifi_sta;

use dispatch::dispatch_line;
use embassy_executor::Spawner;
use embassy_time::{Duration, Timer};
use esp_backtrace as _;
use esp_hal::{
    clock::CpuClock,
    delay::Delay,
    interrupt::software::SoftwareInterruptControl,
    ram,
    rmt::Rmt,
    rng::Rng,
    time::Rate,
    timer::timg::TimerGroup,
    usb_serial_jtag::UsbSerialJtag,
};
use esp_hal_smartled::{smart_led_buffer, SmartLedsAdapter};
use esp_println::println;
use esp_radio::Controller;
use host_protocol::{trim_ascii_ws, LineAccumulator, LINE_CAP};
use idle_effect::{IdleAnimator, IDLE_TICK_MS};
use led_io::clear_leds;
use static_cell::StaticCell;

esp_bootloader_esp_idf::esp_app_desc!();

macro_rules! mk_static {
    ($t:ty, $val:expr) => {{
        static STATIC_CELL: StaticCell<$t> = StaticCell::new();
        STATIC_CELL.uninit().write(($val))
    }};
}

#[esp_rtos::main]
async fn main(spawner: Spawner) {
    esp_println::logger::init_logger(log::LevelFilter::Info);
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    // WiFi needs a large heap; reclaim unused DRAM2 + extra block (avoids OOM on reconnect).
    esp_alloc::heap_allocator!(#[ram(reclaimed)] size: 64 * 1024);
    esp_alloc::heap_allocator!(size: 48 * 1024);

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    let sw_int = SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);
    esp_rtos::start(timg0.timer0, sw_int.software_interrupt0);

    println!("[neopixel] ULTI-LIGHT | USB + WiFi | tag=v3-wifi");

    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).unwrap();
    let mut rmt_buffer = smart_led_buffer!(12);
    let mut led = SmartLedsAdapter::new(rmt.channel0, peripherals.GPIO21, &mut rmt_buffer);

    clear_leds(&mut led);
    let delay = Delay::new();
    delay.delay_millis(2);
    clear_leds(&mut led);

    let mut serial = UsbSerialJtag::new(peripherals.USB_DEVICE);
    let _ = serial.write(b"\r\n[neopixel] ready\r\n");
    let _ = serial.flush_tx();
    let (mut usb_rx, mut usb_tx) = serial.split();

    // WiFi: embedded home credentials → auto connect + HTTP panel.
    let radio_ctrl = &*mk_static!(Controller<'static>, esp_radio::init().expect("radio init"));
    let rng = Rng::new();
    let (wifi_ctrl, stack, runner) = wifi_sta::init_stack(radio_ctrl, peripherals.WIFI, rng);
    spawner.spawn(wifi_sta::net_task(runner)).ok();
    spawner.spawn(wifi_sta::wifi_connection_task(wifi_ctrl)).ok();
    // IP watch + HTTP only after radio init — web buffers are heavy; spawn web later via same stack.
    spawner.spawn(wifi_sta::wifi_ip_watch_task(stack)).ok();
    spawner.spawn(web::web_task(stack)).ok();
    wifi_sta::boot_provision_embedded();

    println!(
        "[wifi] USB override hala var: WS:/WP:/WC | panel http://{}.{}.{}.{}:{}",
        constants::WIFI_STATIC_IP[0],
        constants::WIFI_STATIC_IP[1],
        constants::WIFI_STATIC_IP[2],
        constants::WIFI_STATIC_IP[3],
        constants::WIFI_HTTP_PORT
    );

    let mut line = [0u8; LINE_CAP];
    let mut line_len: usize = 0;
    let mut acc = LineAccumulator::new();
    let mut idle = IdleAnimator::new();
    idle.render(&mut led);

    loop {
        if let Some(theme) = wifi_cred::take_pending_theme() {
            idle.apply_theme_now(theme, &mut led);
            println!("[wifi] tema uygulandi i{theme}");
        }

        let mut chunk = [0u8; 64];
        let n = usb_rx.drain_rx_fifo(&mut chunk);
        let mut handled_line = false;

        for &byte in chunk.iter().take(n) {
            if byte == b'\r' {
                continue;
            }
            if byte == b'\n' {
                if line_len > 0 {
                    let trimmed = trim_ascii_ws(&line[..line_len]);
                    let mut rx_drain = |buf: &mut [u8]| usb_rx.drain_rx_fifo(buf);
                    dispatch_line(
                        trimmed,
                        &mut led,
                        &delay,
                        &mut rx_drain,
                        &mut acc,
                        &mut usb_tx,
                        &mut idle,
                    );
                    handled_line = true;
                }
                line_len = 0;
                continue;
            }
            if line_len < LINE_CAP {
                line[line_len] = byte;
                line_len += 1;
            } else {
                line_len = 0;
            }
        }

        if handled_line {
            continue;
        }

        idle.render(&mut led);
        Timer::after(Duration::from_millis(IDLE_TICK_MS as u64)).await;
    }
}
