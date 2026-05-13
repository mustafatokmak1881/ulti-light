#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_hal::{
    clock::CpuClock,
    delay::Delay,
    main,
    rmt::Rmt,
    time::Rate
};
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
    let mut rmt_buffer = smart_led_buffer!(1);

    // 2. LED'i GPIO8'e bağla
    let mut led = SmartLedsAdapter::new(rmt.channel0, peripherals.GPIO8, &mut rmt_buffer);

    println!("Tek LED yakiliyor...");

    loop {
        // Sadece Kırmızı yak
        led.write([RGB8::new(255, 0, 0)].iter().cloned()).unwrap();
        delay.delay_millis(500);

        // Sadece Yeşil yak
        led.write([RGB8::new(0, 255, 0)].iter().cloned()).unwrap();
        delay.delay_millis(500);

        // Sadece Mavi yak
        led.write([RGB8::new(0, 0, 255)].iter().cloned()).unwrap();
        delay.delay_millis(500);
    }
}
