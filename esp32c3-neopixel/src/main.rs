#![no_std]
#![no_main]

mod champion_registry;
mod constants;
mod death_effect;
mod dispatch;
mod effect_log;
mod film_mode;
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

use dispatch::dispatch_line;
use idle_effect::{IdleAnimator, IDLE_TICK_MS};
use esp_backtrace as _;
use esp_hal::{
    clock::CpuClock,
    delay::Delay,
    main,
    rmt::Rmt,
    time::Rate,
    usb_serial_jtag::UsbSerialJtag,
};
use esp_hal_smartled::{smart_led_buffer, SmartLedsAdapter};
use esp_println::println;
use host_protocol::{trim_ascii_ws, LineAccumulator, LINE_CAP};
use led_io::clear_leds;

esp_bootloader_esp_idf::esp_app_desc!();

#[main]
fn main() -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    let delay = Delay::new();

    println!("[neopixel] ULTI-LIGHT | idle i0–i9 + host: c, 0–6, QWER, Y/L/J/H/X/T/A… + PROBE");

    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).unwrap();
    let mut rmt_buffer = smart_led_buffer!(12); // must match constants::LED_COUNT
    let mut led = SmartLedsAdapter::new(rmt.channel0, peripherals.GPIO21, &mut rmt_buffer);

    // On boot, force LEDs off with a zero frame: avoid leftover color from a prior run or
    // RMT/WS2812 uncertain startup state (faint turquoise, etc.).
    // On some boards we write twice with a short pause so the first frame fully settles.
    clear_leds(&mut led);
    delay.delay_millis(2);
    clear_leds(&mut led);

    let mut serial = UsbSerialJtag::new(peripherals.USB_DEVICE);
    let _ = serial.write(b"\r\n[neopixel] ready\r\n");
    let _ = serial.flush_tx();
    let (mut rx, mut tx) = serial.split();

    let mut line = [0u8; LINE_CAP];
    let mut line_len: usize = 0;
    let mut acc = LineAccumulator::new();
    let mut idle = IdleAnimator::new();
    // Idle immediately after boot (don't wait for first loop iteration).
    idle.render(&mut led);

    loop {
        let mut chunk = [0u8; 64];
        let n = rx.drain_rx_fifo(&mut chunk);
        let mut handled_line = false;

        for &byte in chunk.iter().take(n) {
            if byte == b'\r' {
                continue;
            }
            if byte == b'\n' {
                if line_len > 0 {
                    let trimmed = trim_ascii_ws(&line[..line_len]);
                    let mut rx_drain = |buf: &mut [u8]| rx.drain_rx_fifo(buf);
                    dispatch_line(
                        trimmed,
                        &mut led,
                        &delay,
                        &mut rx_drain,
                        &mut acc,
                        &mut tx,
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
        delay.delay_millis(IDLE_TICK_MS);
    }
}
