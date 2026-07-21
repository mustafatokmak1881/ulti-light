//! Optional MPU6050 input and compact device-to-host telemetry.

use core::fmt::Write as _;

use embedded_hal::i2c::I2c;
use esp_hal::delay::Delay;
use heapless::String;
use mpu6050_driver::{AccelRange, Address, Dlpf, GyroRange, Mpu6050};

/// Telemetry period while the normal device loop is idle (50 Hz).
pub const SAMPLE_MS: u64 = 20;

pub struct ImuTelemetry {
    /// Human-readable USB serial packet, retained for diagnostics.
    pub usb_line: String<80>,
    /// BLE packet: "UM" magic + u16 sequence + six little-endian i16 values.
    pub ble_packet: [u8; 16],
}

pub struct Imu<I2C> {
    sensor: Mpu6050<I2C>,
    active: bool,
    sequence: u32,
}

impl<I2C> Imu<I2C>
where
    I2C: I2c,
{
    pub fn new(i2c: I2C, delay: &Delay) -> Self {
        // MPU6050 needs a short settle after power / ESP reset before I2C ACKs.
        delay.delay_millis(100);

        let mut sensor = Mpu6050::new(i2c, Address::Ad0Low);

        // Prefer who_am_i first: proves wiring without depending on wake order.
        let active = match try_bring_up(&mut sensor, delay) {
            Ok(_) => true,
            Err(_) => {
                // Rebuild handle with the alternate address (AD0 pulled high).
                let i2c = sensor.release();
                sensor = Mpu6050::new(i2c, Address::Ad0High);
                try_bring_up(&mut sensor, delay).is_ok()
            }
        };

        Self {
            sensor,
            active,
            sequence: 0,
        }
    }

    /// USB wire format: `UMPU:seq,ax,ay,az,gx,gy,gz\r\n`
    /// BLE wire format: 16-byte binary packet (one ATT notification).
    ///
    /// Values are raw signed MPU6050 readings. With the configured ranges:
    /// accel g = raw / 16384, gyro degrees/sec = raw / 131.
    pub fn sample(&mut self) -> Option<ImuTelemetry> {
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

        let mut ble_packet = [0u8; 16];
        ble_packet[0..2].copy_from_slice(b"UM");
        ble_packet[2..4].copy_from_slice(&(self.sequence as u16).to_le_bytes());
        let values = [
            raw.accel[0],
            raw.accel[1],
            raw.accel[2],
            raw.gyro[0],
            raw.gyro[1],
            raw.gyro[2],
        ];
        for (index, value) in values.iter().enumerate() {
            let offset = 4 + index * 2;
            ble_packet[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }

        Some(ImuTelemetry {
            usb_line: line,
            ble_packet,
        })
    }
}

fn try_bring_up<I2C>(
    sensor: &mut Mpu6050<I2C>,
    delay: &Delay,
) -> Result<u8, &'static str>
where
    I2C: I2c,
{
    // A few retries: first ACK after reset is often flaky.
    let mut last_err = "who_am_i";
    for _ in 1..=5u8 {
        match sensor.who_am_i() {
            Ok(id) => {
                if sensor.wake().is_err() {
                    return Err("wake");
                }
                delay.delay_millis(50);
                // Range / filter config is best-effort — some clones NACK individual regs.
                let _ = sensor.set_accel_range(AccelRange::G2);
                let _ = sensor.set_gyro_range(GyroRange::Dps250);
                let _ = sensor.set_dlpf(Dlpf::Cfg2);
                return Ok(id);
            }
            Err(_) => {
                last_err = "who_am_i (NACK / no device)";
                delay.delay_millis(20);
            }
        }
    }
    Err(last_err)
}
