#![no_std]
#![no_main]

mod legends;

use esp_backtrace as _;
use esp_hal::{clock::CpuClock, delay::Delay, main, rmt::Rmt, time::Rate};
use esp_hal_smartled::{smart_led_buffer, SmartLedsAdapter};
use esp_println::println;
use smart_leds::{brightness, SmartLedsWrite, RGB8};

esp_bootloader_esp_idf::esp_app_desc!();

#[main]
fn main() -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    let delay = Delay::new();

    // 1. RMT ve Buffer hazırlığı (Sadece 1 LED için)
    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).unwrap();
    let mut rmt_buffer = smart_led_buffer!(12);

    // Parlaklık seviyesi (0-255 arası)
    let led_parlakligi = 100;

    // 2. LED'i GPIO8'e bağla
    let mut led = SmartLedsAdapter::new(rmt.channel0, peripherals.GPIO8, &mut rmt_buffer);
    // Miss Fortune Ulti Efekti 1 (Parlayan barut ve ateş tonları)
    // Miss Fortune Ulti Efekti 1 (Mermi grupları ve siyah boşluklar)
    let led_effect1 = [
        RGB8::new(255, 40, 0),   // Koyu Turuncu (Mermi kuyruğu)
        RGB8::new(255, 200, 0),  // Parlak Sarı (Mermi çekirdeği)
        RGB8::new(0, 0, 0),      // Siyah Boşluk
        RGB8::new(255, 100, 0),  // Ateş rengi
        RGB8::new(0, 0, 0),      // Siyah Boşluk
        RGB8::new(255, 230, 50), // Parlama efekti
        RGB8::new(0, 0, 0),      // Siyah Boşluk
        RGB8::new(180, 20, 0),   // Koyu Kırmızı köz
        RGB8::new(0, 0, 0),      // Siyah Boşluk
        RGB8::new(255, 150, 0),  // Turuncu mermi
        RGB8::new(0, 0, 0),      // Siyah Boşluk
        RGB8::new(0, 0, 0),      // Çift Siyah Boşluk (Daha belirgin takip)
    ];

    // Miss Fortune Ulti Efekti 2 (Mermilerin ilerlemiş hali)
    let led_effect2 = [
        RGB8::new(0, 0, 0), // Boşlukla başla
        RGB8::new(255, 40, 0),
        RGB8::new(255, 200, 0),
        RGB8::new(0, 0, 0),
        RGB8::new(255, 100, 0),
        RGB8::new(0, 0, 0),
        RGB8::new(255, 230, 50),
        RGB8::new(0, 0, 0),
        RGB8::new(180, 20, 0),
        RGB8::new(0, 0, 0),
        RGB8::new(255, 150, 0),
        RGB8::new(0, 0, 0),
    ];

    loop {
        // arr zaten bir dizi olduğu için direkt içindeki
        // tüm renkleri tek seferde basabiliriz.
        // Bu komut: "arr içindeki her şeyi sırayla LED'lere gönder" demek.
        led.write(brightness(led_effect1.iter().cloned(), led_parlakligi))
            .unwrap();
        delay.delay_millis(200);
        led.write(brightness(led_effect2.iter().cloned(), led_parlakligi))
            .unwrap();
        delay.delay_millis(200);

        let test = &legends::missfortune::test();
        println!("Result: {}", test);
        delay.delay_millis(1000);
    }
}
