#![no_std]
#![no_main]

mod host_protocol;
mod miss_fortune_moves;

use esp_backtrace as _;
use esp_println::println;
use esp_hal::{
    clock::CpuClock,
    delay::Delay,
    main,
    rmt::Rmt,
    time::{Duration, Instant, Rate},
    usb_serial_jtag::UsbSerialJtag,
};
use esp_hal_smartled::{smart_led_buffer, SmartLedsAdapter};
use smart_leds::{RGB8, SmartLedsWrite};
use host_protocol::{is_attack_command_letter, trim_ascii_ws, wire_from_skill_letter, LINE_CAP};
use miss_fortune_moves::{death_fade, e_make_it_rain, q_double_up, r_bullet_time, w_strut};

esp_bootloader_esp_idf::esp_app_desc!();
const LED_COUNT: usize = 12;

#[main]
fn main() -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    let delay = Delay::new();

    println!("[neopixel] ULTI-LIGHT | Miss Fortune Q/W/E/R");

    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).unwrap();
    let mut rmt_buffer = smart_led_buffer!(LED_COUNT);
    let mut led = SmartLedsAdapter::new(rmt.channel0, peripherals.GPIO8, &mut rmt_buffer);
    let off = [RGB8::new(0, 0, 0); LED_COUNT];
    let _ = led.write(off.iter().cloned());

    let mut serial = UsbSerialJtag::new(peripherals.USB_DEVICE);
    let _ = serial.write(b"\r\n[neopixel] ready\r\n");
    let _ = serial.flush_tx();
    let (mut rx, mut tx) = serial.split();

    let mut line = [0u8; LINE_CAP];
    let mut line_len: usize = 0;

    loop {
        let mut chunk = [0u8; 64];
        let n = rx.drain_rx_fifo(&mut chunk);
        for &byte in chunk.iter().take(n) {
            if byte == b'\r' {
                continue;
            }
            if byte == b'\n' {
                if line_len > 0 {
                    let trimmed = trim_ascii_ws(&line[..line_len]);
                    if trimmed.eq_ignore_ascii_case(b"ULTI-LIGHT:PROBE") {
                        let _ = tx.write(b"ULTI-LIGHT:OK\r\n");
                        let _ = tx.flush_tx();
                    } else if trimmed.eq_ignore_ascii_case(b"DEATH") {
                        death_fade(&mut led, &delay);
                    } else if trimmed.len() == 1 {
                        let b = trimmed[0];
                        if let Some(skill) = wire_from_skill_letter(b) {
                            match skill {
                                b'Q' => q_double_up(&mut led, &delay),
                                b'W' => w_strut(&mut led, &delay),
                                b'E' => e_make_it_rain(&mut led, &delay),
                                b'R' => r_bullet_time(&mut led, &delay),
                                _ => {}
                            }
                        } else if is_attack_command_letter(b) {
                            // A (basic attack) su an icin islenmiyor.
                        }
                    }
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

        let spin = Instant::now();
        while spin.elapsed() < Duration::from_millis(10) {}
    }
}