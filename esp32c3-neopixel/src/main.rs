#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_println::println;
use esp_hal::{
    delay::Delay,
    main,
    rmt::Rmt,
    time::Rate,
};

use esp_hal_smartled::{smart_led_buffer, SmartLedsAdapter};

mod yasuo_moves;
use yasuo_moves::{
    e_sweeping_blade, q_steel_tempest, r_last_breath, w_wind_wall, E_DURATION_MS, LED_COUNT,
    Q_DURATION_MS, R_DURATION_MS, W_DURATION_MS,
};

esp_bootloader_esp_idf::esp_app_desc!();
const SKILL_CADENCE_MS: u32 = 5000;

#[main]
fn main() -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default());
    let delay = Delay::new();

    println!("HASAGI! Yasuo Ulti Efekti Basliyor...");

    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).unwrap();
    let mut rmt_buffer = smart_led_buffer!(LED_COUNT);
    let mut led = SmartLedsAdapter::new(rmt.channel0, peripherals.GPIO8, &mut rmt_buffer);

    loop {
        println!("Q - Steel Tempest");
        q_steel_tempest(&mut led, &delay);
        delay.delay_millis(SKILL_CADENCE_MS.saturating_sub(Q_DURATION_MS));

        println!("W - Wind Wall");
        w_wind_wall(&mut led, &delay);
        delay.delay_millis(SKILL_CADENCE_MS.saturating_sub(W_DURATION_MS));

        println!("E - Sweeping Blade");
        e_sweeping_blade(&mut led, &delay);
        delay.delay_millis(SKILL_CADENCE_MS.saturating_sub(E_DURATION_MS));

        println!("R - Last Breath");
        r_last_breath(&mut led, &delay);
        delay.delay_millis(SKILL_CADENCE_MS.saturating_sub(R_DURATION_MS));
    }
}