#![no_std]
#![no_main]

mod host_protocol;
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
use smart_leds::{brightness, RGB8, SmartLedsWrite};
use host_protocol::{is_attack_command_letter, trim_ascii_ws, wire_from_skill_letter, LINE_CAP};

esp_bootloader_esp_idf::esp_app_desc!();
const LED_COUNT: usize = 12;
const USB_SAFE_MAX_BRIGHTNESS: u8 = 48;

#[inline]
fn usb_safe(level: u8) -> u8 {
    ((level as u16 * USB_SAFE_MAX_BRIGHTNESS as u16) / 255) as u8
}

fn write_frame<W>(led: &mut W, frame: &[RGB8; LED_COUNT], level: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let _ = led.write(brightness(frame.iter().cloned(), usb_safe(level)));
}

fn clear_leds<W>(led: &mut W)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let off = [RGB8::new(0, 0, 0); LED_COUNT];
    let _ = led.write(off.iter().cloned());
}

fn run_solid<W>(led: &mut W, delay: &Delay, r: u8, g: u8, b: u8, brightness_level: u8, hold_ms: u16)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let frame = [RGB8::new(r, g, b); LED_COUNT];
    write_frame(led, &frame, brightness_level);
    delay.delay_millis(hold_ms as u32);
}

fn run_flash<W>(
    led: &mut W,
    delay: &Delay,
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    on_ms: u16,
    off_ms: u16,
    count: u8,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let on = [RGB8::new(r, g, b); LED_COUNT];
    let off = [RGB8::new(0, 0, 0); LED_COUNT];
    for _ in 0..count {
        write_frame(led, &on, brightness_level);
        delay.delay_millis(on_ms as u32);
        write_frame(led, &off, 255);
        delay.delay_millis(off_ms as u32);
    }
}

fn run_chase<W>(
    led: &mut W,
    delay: &Delay,
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    step_ms: u16,
    loops: u8,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let off = RGB8::new(0, 0, 0);
    let head = RGB8::new(r, g, b);
    let mut frame = [off; LED_COUNT];
    for _ in 0..loops {
        for i in 0..LED_COUNT {
            frame.fill(off);
            frame[i] = head;
            frame[(i + LED_COUNT - 1) % LED_COUNT] = RGB8::new(r / 2, g / 2, b / 2);
            frame[(i + LED_COUNT - 2) % LED_COUNT] = RGB8::new(r / 4, g / 4, b / 4);
            write_frame(led, &frame, brightness_level);
            delay.delay_millis(step_ms as u32);
        }
    }
}

fn parse_u8(s: &str) -> Option<u8> {
    s.parse::<u8>().ok()
}

fn parse_u16(s: &str) -> Option<u16> {
    s.parse::<u16>().ok()
}

fn handle_npx_command<W>(line: &str, led: &mut W, delay: &Delay) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let Some(rest) = line.strip_prefix("NPX:") else {
        return false;
    };
    if rest.eq_ignore_ascii_case("CLEAR") {
        clear_leds(led);
        return true;
    }
    if let Some(args) = rest.strip_prefix("SOLID:") {
        let mut it = args.split(',');
        let (r, g, b, br, hold) = (
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
        );
        if let (Some(r), Some(g), Some(b), Some(br), Some(hold)) = (r, g, b, br, hold) {
            run_solid(led, delay, r, g, b, br, hold);
            return true;
        }
    }
    if let Some(args) = rest.strip_prefix("FLASH:") {
        let mut it = args.split(',');
        let (r, g, b, br, on_ms, off_ms, count) = (
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
        );
        if let (Some(r), Some(g), Some(b), Some(br), Some(on_ms), Some(off_ms), Some(count)) =
            (r, g, b, br, on_ms, off_ms, count)
        {
            run_flash(led, delay, r, g, b, br, on_ms, off_ms, count);
            return true;
        }
    }
    if let Some(args) = rest.strip_prefix("CHASE:") {
        let mut it = args.split(',');
        let (r, g, b, br, step_ms, loops) = (
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
        );
        if let (Some(r), Some(g), Some(b), Some(br), Some(step_ms), Some(loops)) =
            (r, g, b, br, step_ms, loops)
        {
            run_chase(led, delay, r, g, b, br, step_ms, loops);
            return true;
        }
    }
    false
}

#[main]
fn main() -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    let delay = Delay::new();

    println!("[neopixel] ULTI-LIGHT | desktop-driven NPX commands");

    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).unwrap();
    let mut rmt_buffer = smart_led_buffer!(LED_COUNT);
    let mut led = SmartLedsAdapter::new(rmt.channel0, peripherals.GPIO8, &mut rmt_buffer);
    clear_leds(&mut led);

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
                        // Backward compatibility: old DEATH command.
                        run_flash(&mut led, &delay, 120, 40, 60, 220, 140, 140, 4);
                        clear_leds(&mut led);
                    } else if trimmed.len() == 1 {
                        let b = trimmed[0];
                        if let Some(skill) = wire_from_skill_letter(b) {
                            // Backward compatibility: old Q/W/E/R single-letter commands.
                            match skill {
                                b'Q' => run_chase(&mut led, &delay, 80, 200, 255, 230, 20, 2),
                                b'W' => run_flash(&mut led, &delay, 60, 180, 255, 200, 120, 90, 4),
                                b'E' => run_chase(&mut led, &delay, 255, 210, 120, 230, 10, 2),
                                b'R' => run_flash(&mut led, &delay, 255, 255, 255, 255, 40, 40, 6),
                                _ => {}
                            }
                        } else if is_attack_command_letter(b) {
                            // A (basic attack) su an icin islenmiyor.
                        }
                    } else if let Ok(line) = core::str::from_utf8(trimmed) {
                        let _ = handle_npx_command(line, &mut led, &delay);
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