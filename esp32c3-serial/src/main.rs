#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_println::println;
use esp_hal::{
    delay::Delay,
    main,
    rmt::Rmt,
    // v1.0.0'da hızı esp_hal'in kendi Rate tipiyle vermeliyiz
    time::Rate,
};

// BU SATIRI EKLE (Hatanın çözümü burada):
esp_bootloader_esp_idf::esp_app_desc!();


use esp_hal_smartled::{smart_led_buffer, SmartLedsAdapter};
use smart_leds::{brightness, RGB8, SmartLedsWrite};



#[main]
fn main() -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default());
    let delay = Delay::new();

    println!("NeoPixel Baslatiliyor...");

    // DÜZELTME: fugit::Rate yerine esp_hal::time::Rate::from_mhz kullanıyoruz
    // Bu sayede tip uyuşmazlığı (mismatched types) hatası çözülür
    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).unwrap();
    
    // Buffer tanımı
    let mut rmt_buffer = smart_led_buffer!(1); 
    
    // Adaptör kurulumu (&mut referans ile)
    let mut led = SmartLedsAdapter::new(rmt.channel0, peripherals.GPIO8, &mut rmt_buffer);

    loop {
        println!("Renk: Kirmizi");
        led.write(brightness([RGB8::new(255, 0, 0)].iter().cloned(), 30)).unwrap();
        delay.delay_millis(1000);

        println!("Renk: Yesil");
        led.write(brightness([RGB8::new(0, 255, 0)].iter().cloned(), 30)).unwrap();
        delay.delay_millis(1000);

        println!("Renk: Mavi");
        led.write(brightness([RGB8::new(0, 0, 255)].iter().cloned(), 30)).unwrap();
        delay.delay_millis(1000);
    }
}