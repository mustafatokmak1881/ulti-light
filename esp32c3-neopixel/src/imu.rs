//! Optional MPU6050 input and compact device-to-host telemetry.

use core::fmt::Write as _;

use embedded_hal::i2c::I2c;
use esp_hal::delay::Delay;
use heapless::String;
use mpu6050_driver::{AccelRange, Address, Dlpf, GyroRange, Mpu6050};

/// Telemetry period while the normal device loop is idle (50 Hz).
pub const SAMPLE_MS: u64 = 20;

/// Log one telemetry line roughly every this many samples (~2 s at 50 Hz)
/// so the serial monitor stays readable while still proving data flows.
const LOG_EVERY: u32 = 100;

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
    read_errors: u32,
}

impl<I2C> Imu<I2C>
where
    I2C: I2c,
{
    pub fn new(i2c: I2C, delay: &Delay) -> Self {
        // MPU6050 needs a short settle after power / ESP reset before I2C ACKs.
        delay.delay_millis(100);

        let mut sensor = Mpu6050::new(i2c, Address::Ad0Low);
        let mut active = false;

        esp_println::println!("[imu] probing addr=0x68 (AD0=GND) then 0x69 (AD0=3V3)");

        // Prefer who_am_i first: proves wiring without depending on wake order.
        match try_bring_up(&mut sensor, Address::Ad0Low, delay) {
            Ok(id) => {
                esp_println::println!("[imu] MPU6050 ready addr=0x68 WHO_AM_I=0x{id:02X}");
                active = true;
            }
            Err(step) => {
                esp_println::println!("[imu] addr=0x68 failed at {step}");
                // Rebuild handle with the alternate address (AD0 pulled high).
                let i2c = sensor.release();
                sensor = Mpu6050::new(i2c, Address::Ad0High);
                match try_bring_up(&mut sensor, Address::Ad0High, delay) {
                    Ok(id) => {
                        esp_println::println!("[imu] MPU6050 ready addr=0x69 WHO_AM_I=0x{id:02X}");
                        active = true;
                    }
                    Err(step) => {
                        esp_println::println!(
                            "[imu] addr=0x69 failed at {step}; continuing without motion input"
                        );
                        esp_println::println!(
                            "[imu] check: SDA=GPIO8 SCL=GPIO9 VCC=3V3 GND, AD0, pull-ups"
                        );
                    }
                }
            }
        }

        Self {
            sensor,
            active,
            sequence: 0,
            read_errors: 0,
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
                self.read_errors = self.read_errors.wrapping_add(1);
                if self.read_errors % LOG_EVERY == 1 {
                    esp_println::println!(
                        "[imu] I2C read error (count={}) — check MPU wiring",
                        self.read_errors
                    );
                }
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

        if self.sequence % LOG_EVERY == 1 {
            // Trim the trailing CRLF for a clean single log line.
            esp_println::println!("[imu] tx -> {}", line.trim_end());
        }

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
    address: Address,
    delay: &Delay,
) -> Result<u8, &'static str>
where
    I2C: I2c,
{
    let _ = address;
    // A few retries: first ACK after reset is often flaky.
    let mut last_err = "who_am_i";
    for attempt in 1..=5u8 {
        match sensor.who_am_i() {
            Ok(id) => {
                esp_println::println!(
                    "[imu] who_am_i ok on attempt {attempt}: 0x{id:02X}"
                );
                if let Err(_) = sensor.wake() {
                    return Err("wake");
                }
                delay.delay_millis(50);
                // Range / filter config is best-effort — some clones NACK individual regs.
                if sensor.set_accel_range(AccelRange::G2).is_err() {
                    esp_println::println!("[imu] warn: set_accel_range failed (continuing)");
                }
                if sensor.set_gyro_range(GyroRange::Dps250).is_err() {
                    esp_println::println!("[imu] warn: set_gyro_range failed (continuing)");
                }
                if sensor.set_dlpf(Dlpf::Cfg2).is_err() {
                    esp_println::println!("[imu] warn: set_dlpf failed (continuing)");
                }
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
