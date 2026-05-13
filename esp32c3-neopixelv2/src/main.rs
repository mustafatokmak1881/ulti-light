#![no_std]
#![no_main]

mod effect_log;
mod host_protocol;
use effect_log::{tag_for_npx_rest, EffectTrace};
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
use host_protocol::{trim_ascii_ws, LineAccumulator, LINE_CAP};

esp_bootloader_esp_idf::esp_app_desc!();

#[main]
fn main() -> ! {
    let delay = Delay::new();
    loop{
        println!("Test {}", "test");
        delay.delay_millis(1000);
    }
}