#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_hal::{
    clock::ClockControl,
    gpio::{Io, Level, Output},
    peripherals::Peripherals,
    prelude::*,
    delay::Delay,
};

#[entry]
fn main() -> ! {
    let peripherals = Peripherals::take();
    let system = peripherals.SYSTEM.split();
    let clocks = ClockControl::boot_defaults(system.clock_control).freeze();

    // Gecikme (delay) yöneticisini başlat
    let delay = Delay::new(&clocks);

    // IO pinlerini yapılandır
    let io = Io::new(peripherals.GPIO, peripherals.IO_MUX);
    
    // Super Mini'de dahili LED genelde GPIO 8'dedir.
    let mut led = Output::new(io.pins.gpio8, Level::Low);

    loop {
        led.toggle();
        delay.delay_ms(500u32);
    }
}