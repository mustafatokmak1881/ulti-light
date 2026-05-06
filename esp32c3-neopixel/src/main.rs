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
use smart_leds::RGB8;

mod idle_ambience;
mod critical_states;
mod yasuo_moves;
mod master_yi_moves;
mod miss_fortune_moves;

use critical_states::{
    death_fade, low_hp_heartbeat, low_mana_wave, DEATH_DURATION_MS, LOW_HP_DURATION_MS,
    LOW_MANA_DURATION_MS,
};
use idle_ambience::idle_breeze;
use master_yi_moves::{
    e_wuju_style, q_alpha_strike, r_highlander, w_meditate, E_DURATION_MS as YI_E_DURATION_MS,
    Q_DURATION_MS as YI_Q_DURATION_MS, R_DURATION_MS as YI_R_DURATION_MS,
    W_DURATION_MS as YI_W_DURATION_MS,
};
use miss_fortune_moves::{
    e_make_it_rain, q_double_up, r_bullet_time, w_strut, E_DURATION_MS as MF_E_DURATION_MS,
    Q_DURATION_MS as MF_Q_DURATION_MS, R_DURATION_MS as MF_R_DURATION_MS,
    W_DURATION_MS as MF_W_DURATION_MS,
};
use yasuo_moves::{
    e_sweeping_blade, q_steel_tempest, r_last_breath, w_wind_wall, E_DURATION_MS, LED_COUNT,
    Q_DURATION_MS, R_DURATION_MS, W_DURATION_MS,
};

esp_bootloader_esp_idf::esp_app_desc!();
const SKILL_CADENCE_MS: u32 = 5000;
const STATE_CADENCE_MS: u32 = 3000;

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
        idle_breeze(&mut led, &delay, SKILL_CADENCE_MS.saturating_sub(Q_DURATION_MS), RGB8::new(8, 28, 42), RGB8::new(60, 180, 255));

        println!("W - Wind Wall");
        w_wind_wall(&mut led, &delay);
        idle_breeze(&mut led, &delay, SKILL_CADENCE_MS.saturating_sub(W_DURATION_MS), RGB8::new(8, 28, 42), RGB8::new(60, 180, 255));

        println!("E - Sweeping Blade");
        e_sweeping_blade(&mut led, &delay);
        idle_breeze(&mut led, &delay, SKILL_CADENCE_MS.saturating_sub(E_DURATION_MS), RGB8::new(8, 28, 42), RGB8::new(60, 180, 255));

        println!("R - Last Breath");
        r_last_breath(&mut led, &delay);
        idle_breeze(&mut led, &delay, SKILL_CADENCE_MS.saturating_sub(R_DURATION_MS), RGB8::new(8, 28, 42), RGB8::new(60, 180, 255));

        println!("Master Yi Q - Alpha Strike");
        q_alpha_strike(&mut led, &delay);
        idle_breeze(&mut led, &delay, SKILL_CADENCE_MS.saturating_sub(YI_Q_DURATION_MS), RGB8::new(14, 30, 8), RGB8::new(140, 255, 120));

        println!("Master Yi W - Meditate");
        w_meditate(&mut led, &delay);
        idle_breeze(&mut led, &delay, SKILL_CADENCE_MS.saturating_sub(YI_W_DURATION_MS), RGB8::new(14, 30, 8), RGB8::new(140, 255, 120));

        println!("Master Yi E - Wuju Style");
        e_wuju_style(&mut led, &delay);
        idle_breeze(&mut led, &delay, SKILL_CADENCE_MS.saturating_sub(YI_E_DURATION_MS), RGB8::new(14, 30, 8), RGB8::new(140, 255, 120));

        println!("Master Yi R - Highlander");
        r_highlander(&mut led, &delay);
        idle_breeze(&mut led, &delay, SKILL_CADENCE_MS.saturating_sub(YI_R_DURATION_MS), RGB8::new(14, 30, 8), RGB8::new(140, 255, 120));

        println!("Miss Fortune Q - Double Up");
        q_double_up(&mut led, &delay);
        idle_breeze(&mut led, &delay, SKILL_CADENCE_MS.saturating_sub(MF_Q_DURATION_MS), RGB8::new(36, 8, 18), RGB8::new(255, 100, 150));

        println!("Miss Fortune W - Strut");
        w_strut(&mut led, &delay);
        idle_breeze(&mut led, &delay, SKILL_CADENCE_MS.saturating_sub(MF_W_DURATION_MS), RGB8::new(36, 8, 18), RGB8::new(255, 100, 150));

        println!("Miss Fortune E - Make It Rain");
        e_make_it_rain(&mut led, &delay);
        idle_breeze(&mut led, &delay, SKILL_CADENCE_MS.saturating_sub(MF_E_DURATION_MS), RGB8::new(36, 8, 18), RGB8::new(255, 100, 150));

        println!("Miss Fortune R - Bullet Time");
        r_bullet_time(&mut led, &delay);
        idle_breeze(&mut led, &delay, SKILL_CADENCE_MS.saturating_sub(MF_R_DURATION_MS), RGB8::new(36, 8, 18), RGB8::new(255, 100, 150));

        println!("Yasuo - Low HP");
        low_hp_heartbeat(&mut led, &delay, RGB8::new(255, 40, 60));
        idle_breeze(&mut led, &delay, STATE_CADENCE_MS.saturating_sub(LOW_HP_DURATION_MS), RGB8::new(8, 28, 42), RGB8::new(60, 180, 255));

        println!("Yasuo - Low Mana");
        low_mana_wave(&mut led, &delay, RGB8::new(70, 170, 255));
        idle_breeze(&mut led, &delay, STATE_CADENCE_MS.saturating_sub(LOW_MANA_DURATION_MS), RGB8::new(8, 28, 42), RGB8::new(60, 180, 255));

        println!("Yasuo - Death");
        death_fade(&mut led, &delay, RGB8::new(120, 140, 180));
        idle_breeze(&mut led, &delay, STATE_CADENCE_MS.saturating_sub(DEATH_DURATION_MS), RGB8::new(8, 28, 42), RGB8::new(60, 180, 255));

        println!("Master Yi - Low HP");
        low_hp_heartbeat(&mut led, &delay, RGB8::new(255, 50, 65));
        idle_breeze(&mut led, &delay, STATE_CADENCE_MS.saturating_sub(LOW_HP_DURATION_MS), RGB8::new(14, 30, 8), RGB8::new(140, 255, 120));

        println!("Master Yi - Low Mana");
        low_mana_wave(&mut led, &delay, RGB8::new(90, 180, 255));
        idle_breeze(&mut led, &delay, STATE_CADENCE_MS.saturating_sub(LOW_MANA_DURATION_MS), RGB8::new(14, 30, 8), RGB8::new(140, 255, 120));

        println!("Master Yi - Death");
        death_fade(&mut led, &delay, RGB8::new(130, 160, 120));
        idle_breeze(&mut led, &delay, STATE_CADENCE_MS.saturating_sub(DEATH_DURATION_MS), RGB8::new(14, 30, 8), RGB8::new(140, 255, 120));

        println!("Miss Fortune - Low HP");
        low_hp_heartbeat(&mut led, &delay, RGB8::new(255, 45, 70));
        idle_breeze(&mut led, &delay, STATE_CADENCE_MS.saturating_sub(LOW_HP_DURATION_MS), RGB8::new(36, 8, 18), RGB8::new(255, 100, 150));

        println!("Miss Fortune - Low Mana");
        low_mana_wave(&mut led, &delay, RGB8::new(90, 160, 255));
        idle_breeze(&mut led, &delay, STATE_CADENCE_MS.saturating_sub(LOW_MANA_DURATION_MS), RGB8::new(36, 8, 18), RGB8::new(255, 100, 150));

        println!("Miss Fortune - Death");
        death_fade(&mut led, &delay, RGB8::new(150, 110, 120));
        idle_breeze(&mut led, &delay, STATE_CADENCE_MS.saturating_sub(DEATH_DURATION_MS), RGB8::new(36, 8, 18), RGB8::new(255, 100, 150));
    }
}