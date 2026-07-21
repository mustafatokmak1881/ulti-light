//! Optional MPU6050 input and compact device-to-host telemetry.

use core::fmt::Write as _;

use embedded_hal::i2c::I2c;
use heapless::String;
use mpu6050_driver::{AccelRange, Address, Dlpf, GyroRange, Mpu6050};

/// Telemetry period while the normal device loop is idle (50 Hz).
pub const SAMPLE_MS: u64 = 20;

pub struct Imu<I2C> {
    sensor: Mpu6050<I2C>,
    active: bool,
    sequence: u32,
}

impl<I2C> Imu<I2C>
where
    I2C: I2c,
{
    pub fn new(i2c: I2C) -> Self {
        let mut sensor = Mpu6050::new(i2c, Address::Ad0Low);
        let active = sensor.wake().is_ok()
            && sensor.set_accel_range(AccelRange::G2).is_ok()
            && sensor.set_gyro_range(GyroRange::Dps250).is_ok()
            && sensor.set_dlpf(Dlpf::Cfg2).is_ok()
            && sensor.who_am_i().is_ok_and(|id| id == 0x68);

        if active {
            esp_println::println!("[imu] MPU6050 ready on GPIO8/GPIO9, addr=0x68");
        } else {
            // MPU is optional: LED, USB and BLE operation must continue when it is absent.
            esp_println::println!("[imu] MPU6050 not found; continuing without motion input");
        }

        Self {
            sensor,
            active,
            sequence: 0,
        }
    }

    /// Wire format:
    /// `UMPU:seq,ax,ay,az,gx,gy,gz\r\n`
    ///
    /// Values are raw signed MPU6050 readings. With the configured ranges:
    /// accel g = raw / 16384, gyro degrees/sec = raw / 131.
    pub fn sample_line(&mut self) -> Option<String<80>> {
        if !self.active {
            return None;
        }

        let raw = match self.sensor.read_raw_accel_gyro_temp() {
            Ok(raw) => raw,
            Err(_) => {
                // A transient I2C failure must not stop lighting or communication.
                return None;
            }
        };

        self.sequence = self.sequence.wrapping_add(1);
        let mut line = String::<80>::new();
        write!(
            line,
            "UMPU:{},{},{},{},{},{},{}\r\n",
            self.sequence,
            raw.accel[0],
            raw.accel[1],
            raw.accel[2],
            raw.gyro[0],
            raw.gyro[1],
            raw.gyro[2]
        )
        .ok()?;
        Some(line)
    }
}
