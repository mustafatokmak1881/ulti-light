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

esp_bootloader_esp_idf::esp_app_desc!();

/// ESP32-C3 SuperMini ↔ MPU6050 wiring (I2C):
/// - SDA → GPIO8
/// - SCL → GPIO9
/// - VCC → 3V3
/// - GND → GND
/// - AD0 → GND (address 0x68). Tie AD0 to 3V3 for 0x69.
const MPU_SDA_PIN: u8 = 8;
const MPU_SCL_PIN: u8 = 9;

/// Degrees from level that still count as "upright / level".
const LEVEL_TOLERANCE_DEG: f64 = 15.0;

/// Convert accel (g) into pitch/roll in degrees.
///
/// - pitch: forward / backward tilt  (+ = nose up)
/// - roll:  left / right tilt         (+ = right side down)
fn accel_to_pitch_roll(ax: f64, ay: f64, az: f64) -> (f64, f64) {
    let pitch = libm::atan2(ax, libm::sqrt(ay * ay + az * az)).to_degrees();
    let roll = libm::atan2(ay, libm::sqrt(ax * ax + az * az)).to_degrees();
    (pitch, roll)
}

fn describe_orientation(pitch: f64, roll: f64) -> &'static str {
    let pitch_abs = libm::fabs(pitch);
    let roll_abs = libm::fabs(roll);

    if pitch_abs < LEVEL_TOLERANCE_DEG && roll_abs < LEVEL_TOLERANCE_DEG {
        return "dik / duz";
    }

    if pitch_abs > 60.0 && pitch_abs >= roll_abs {
        return if pitch > 0.0 {
            "one egik (neredeyse dik)"
        } else {
            "arkaya egik (neredeyse dik)"
        };
    }

    if roll_abs > 60.0 && roll_abs >= pitch_abs {
        return if roll > 0.0 {
            "saga yatik"
        } else {
            "sola yatik"
        };
    }

    // Mild / combined tilts.
    if pitch_abs >= roll_abs {
        if pitch > 0.0 {
            "one egik"
        } else {
            "arkaya egik"
        }
    } else if roll > 0.0 {
        "saga egik"
    } else {
        "sola egik"
    }
}

fn describe_motion(gx: f64, gy: f64, gz: f64) -> &'static str {
    let mag = libm::sqrt(gx * gx + gy * gy + gz * gz);
    if mag < 5.0 {
        "duruyor"
    } else if mag < 40.0 {
        "yavas donuyor"
    } else {
        "hizli donuyor"
    }
}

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

    info!("MPU6050 on I2C SDA=GPIO{MPU_SDA_PIN} SCL=GPIO{MPU_SCL_PIN} addr=0x68");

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

    info!("tilt: pitch=ileri/geri  roll=sag/sol | motion: gyro hizi");

    loop {
        match mpu.read_raw_accel_gyro_temp() {
            Ok(raw) => {
                let sample = raw_to_imu_sample(raw);
                let [ax, ay, az] = sample.accel_g;
                let [gx, gy, gz] = sample.gyro_dps;

                let (pitch, roll) = accel_to_pitch_roll(ax, ay, az);
                let pose = describe_orientation(pitch, roll);
                let motion = describe_motion(gx, gy, gz);

                info!(
                    "{pose} | pitch={pitch:+.0} deg  roll={roll:+.0} deg | {motion} (gyro {gx:+.0},{gy:+.0},{gz:+.0} dps)"
                );
            }
            Err(e) => info!("MPU6050 read failed: {e:?}"),
        }

        let delay_start = Instant::now();
        while delay_start.elapsed() < Duration::from_millis(200) {}
    }
}
