#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_hal::{
    delay::Delay,
    gpio::{Level, Output, OutputConfig},
    main,
};
use esp_println::println;

// Eğer bu makro hata veriyorsa, Cargo.toml dosmanda
// esp-bootloader-esp-idf bağımlılığının olduğundan emin ol.
esp_bootloader_esp_idf::esp_app_desc!();

#[main]
fn main() -> ! {
    // 1. Donanımı ilklendir
    let peripherals = esp_hal::init(esp_hal::Config::default());
    let delay = Delay::new();

    // 2. Terminale bilgi yaz (bağlantıyı görmek için)
    println!("Sistem baslatildi. GPIO8 yakiliyor...");

    // 3. GPIO8'i doğrudan peripherals üzerinden alıyoruz (v1.1.0 yöntemi)
    // "mut" uyarısı almamak için şimdilik mut eklemiyoruz çünkü sadece yakıp bırakacağız.
    let mut led = Output::new(peripherals.GPIO8, Level::High, OutputConfig::default());

    loop {
        led.set_low();
        delay.delay_millis(1000);
        led.set_high();
        delay.delay_millis(1000);
        // İşlemcinin boşta kalıp reset atmaması için çok kısa bir delay iyi olur
        // Ama şimdilik sadece boş döngüde kalsın.
    }
}
