#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::main;
use esp_hal::time::{Duration, Instant, Rate};
use log::info;
use mpu6050_driver::{
    AccelRange, Address, Dlpf, GyroRange, Mpu6050, raw_to_imu_sample,
};

extern crate alloc;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

/// ESP32-C3 SuperMini ↔ MPU6050 wiring (I2C):
/// - SDA → GPIO8
/// - SCL → GPIO9
/// - VCC → 3V3
/// - GND → GND
/// - AD0 → GND (address 0x68). Tie AD0 to 3V3 for 0x69.
const MPU_SDA_PIN: u8 = 8;
const MPU_SCL_PIN: u8 = 9;

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[main]
fn main() -> ! {
    esp_println::logger::init_logger_from_env();

    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 66320);

    let i2c_config = I2cConfig::default().with_frequency(Rate::from_khz(400));
    let i2c = match I2c::new(peripherals.I2C0, i2c_config) {
        Ok(i2c) => i2c
            .with_sda(peripherals.GPIO8)
            .with_scl(peripherals.GPIO9),
        Err(e) => {
            info!("I2C init failed: {e:?}");
            loop {}
        }
    };

    info!(
        "MPU6050 on I2C SDA=GPIO{MPU_SDA_PIN} SCL=GPIO{MPU_SCL_PIN} addr=0x68"
    );

    let mut mpu = Mpu6050::new(i2c, Address::Ad0Low);

    if let Err(e) = mpu.wake() {
        info!("MPU6050 wake failed: {e:?} (check wiring / address)");
        loop {}
    }

    if let Err(e) = mpu.set_accel_range(AccelRange::G2) {
        info!("set_accel_range failed: {e:?}");
        loop {}
    }
    if let Err(e) = mpu.set_gyro_range(GyroRange::Dps250) {
        info!("set_gyro_range failed: {e:?}");
        loop {}
    }
    if let Err(e) = mpu.set_dlpf(Dlpf::Cfg2) {
        info!("set_dlpf failed: {e:?}");
        loop {}
    }

    match mpu.who_am_i() {
        Ok(id) => info!("MPU6050 WHO_AM_I = 0x{id:02X} (expect 0x68)"),
        Err(e) => {
            info!("WHO_AM_I failed: {e:?}");
            loop {}
        }
    }

    loop {
        match mpu.read_raw_accel_gyro_temp() {
            Ok(raw) => {
                let sample = raw_to_imu_sample(raw);
                let [ax, ay, az] = sample.accel_g;
                let [gx, gy, gz] = sample.gyro_dps;
                let temp_c = raw.temp_degrees_c();

                info!(
                    "accel g: x={ax:.3} y={ay:.3} z={az:.3} | gyro dps: x={gx:.2} y={gy:.2} z={gz:.2} | temp={temp_c:.1}C | raw a=[{},{},{}] g=[{},{},{}]",
                    raw.accel[0],
                    raw.accel[1],
                    raw.accel[2],
                    raw.gyro[0],
                    raw.gyro[1],
                    raw.gyro[2],
                );
            }
            Err(e) => info!("MPU6050 read failed: {e:?}"),
        }

        let delay_start = Instant::now();
        while delay_start.elapsed() < Duration::from_millis(200) {}
    }
}
