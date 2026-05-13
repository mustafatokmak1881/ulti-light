#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_hal::{clock::CpuClock, delay::Delay, main, rmt::Rmt, time::Rate};
use esp_hal_smartled::{smart_led_buffer, SmartLedsAdapter};
use esp_println::println;
use smart_leds::{SmartLedsWrite, RGB8};

esp_bootloader_esp_idf::esp_app_desc!();

#[main]
fn main() -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    let delay = Delay::new();

    // 1. RMT ve Buffer hazırlığı (Sadece 1 LED için)
    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).unwrap();
    let mut rmt_buffer = smart_led_buffer!(12);

    // 2. LED'i GPIO8'e bağla
    let mut led = SmartLedsAdapter::new(rmt.channel0, peripherals.GPIO8, &mut rmt_buffer);

    let led_effect1 = [
        RGB8::new(122, 12, 0),
        RGB8::new(0, 0, 0),
        RGB8::new(10, 200, 0),
        RGB8::new(0, 0, 0),
        RGB8::new(100, 100, 30),
        RGB8::new(0, 0, 0),
        RGB8::new(10, 200, 0),
        RGB8::new(0, 0, 0),
        RGB8::new(100, 100, 30),
        RGB8::new(0, 0, 0),
        RGB8::new(100, 100, 30),
        RGB8::new(0, 0, 0),
    ];

    let led_effect2 = [
        RGB8::new(0, 0, 0),
        RGB8::new(10, 200, 0),
        RGB8::new(0, 0, 0),
        RGB8::new(100, 100, 30),
        RGB8::new(0, 0, 0),
        RGB8::new(10, 200, 0),
        RGB8::new(0, 0, 0),
        RGB8::new(100, 100, 30),
        RGB8::new(0, 0, 0),
        RGB8::new(100, 100, 30),
        RGB8::new(0, 0, 0),
        RGB8::new(122, 12, 0),
    ];

    loop {
        // arr zaten bir dizi olduğu için direkt içindeki
        // tüm renkleri tek seferde basabiliriz.
        // Bu komut: "arr içindeki her şeyi sırayla LED'lere gönder" demek.
        led.write(led_effect1.iter().cloned()).unwrap();
        delay.delay_millis(500);
        led.write(led_effect2.iter().cloned()).unwrap();
        delay.delay_millis(500);
    }
}
