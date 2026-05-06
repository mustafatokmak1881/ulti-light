#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_println::println;

use esp_hal::{
    delay::Delay,
    gpio::{Level, Output, OutputConfig},
    main,
};

esp_bootloader_esp_idf::esp_app_desc!();

#[main]
fn main() -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default());
    let delay = Delay::new();
    let mut led = Output::new(peripherals.GPIO8, Level::High, OutputConfig::default());

    loop {
        println!("LED: {}", "LOW");
        led.set_low();
        delay.delay_millis(1000);
        println!("LED: {}", "HIGH");
        led.set_high();
        delay.delay_millis(1000);
    }
}
