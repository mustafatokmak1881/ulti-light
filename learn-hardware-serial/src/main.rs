#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_hal::{delay::Delay, main}; // Gereksiz importları temizledik
use esp_println::println;

// Cancel app_desc
esp_bootloader_esp_idf::esp_app_desc!();

#[main]
fn main() -> ! {
    // 1. Yeni sürümde Peripherals::take() yerine esp_hal::init() kullanılır.
    // Bu işlem saatleri (clocks) ve temel sistem ayarlarını otomatik yapar.
    let _peripherals = esp_hal::init(esp_hal::Config::default());

    // 2. Yeni sürümde Delay::new() artık argüman (clocks) almıyor.
    // Direkt olarak oluşturulabiliyor.
    let delay = Delay::new();

    loop {
        println!("{}", "Hi");

        // 10000 ms = 10 saniye bekler.
        delay.delay_millis(1000);
    }
}