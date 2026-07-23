//! Framing and parsing for ESP32 device-to-host messages.

use std::sync::mpsc::SyncSender;

const LINE_CAP: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Usb,
    Ble,
}

impl Source {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Source::Usb => "usb",
            Source::Ble => "ble",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct MpuRawSample {
    pub source: Source,
    pub sequence: u32,
    pub accel: [i16; 3],
    pub gyro: [i16; 3],
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum DeviceEvent {
    Mpu(MpuRawSample),
    /// Trigger button on ESP GPIO0 (`UFIR:1` / `UFIR:0`).
    Fire { source: Source, pressed: bool },
}

/// Log one parsed MPU sample per this many, per transport (~2 s at 50 Hz).
const LOG_EVERY: u64 = 100;

pub(crate) struct DeviceLineDecoder {
    line: Vec<u8>,
    source: Source,
    parsed: u64,
    dropped: u64,
}

impl DeviceLineDecoder {
    pub(crate) fn new(source: Source) -> Self {
        Self {
            line: Vec::with_capacity(LINE_CAP),
            source,
            parsed: 0,
            dropped: 0,
        }
    }

    pub(crate) fn push_bytes(&mut self, bytes: &[u8], tx: &SyncSender<DeviceEvent>) {
        for &byte in bytes {
            match byte {
                // `\0`: BLE NUS notifications are fixed-size and zero-padded.
                b'\r' | b'\0' => {}
                b'\n' => {
                    self.finish_line(tx);
                    self.line.clear();
                }
                _ if self.line.len() < LINE_CAP => self.line.push(byte),
                _ => self.line.clear(),
            }
        }
    }

    pub(crate) fn push_ble_notification(&mut self, bytes: &[u8], tx: &SyncSender<DeviceEvent>) {
        if let Some(sample) = parse_ble_mpu_packet(bytes) {
            self.deliver_event(DeviceEvent::Mpu(sample), tx);
        } else {
            // Handshake, UFIR, and older ASCII telemetry.
            self.push_bytes(bytes, tx);
        }
    }

    fn finish_line(&mut self, tx: &SyncSender<DeviceEvent>) {
        if self.line.is_empty() {
            return;
        }
        if let Some(pressed) = parse_fire_line(&self.line) {
            self.deliver_event(
                DeviceEvent::Fire {
                    source: self.source,
                    pressed,
                },
                tx,
            );
            return;
        }
        let Some(sample) = parse_mpu_line(self.source, &self.line) else {
            if self.line.starts_with(b"UMPU:") || self.line.starts_with(b"UFIR:") {
                eprintln!(
                    "[imu][{}] malformed telemetry line: {:?}",
                    self.source.label(),
                    String::from_utf8_lossy(&self.line)
                );
            }
            return;
        };

        self.deliver_event(DeviceEvent::Mpu(sample), tx);
    }

    fn deliver_event(&mut self, event: DeviceEvent, tx: &SyncSender<DeviceEvent>) {
        if let DeviceEvent::Mpu(sample) = event {
            self.parsed += 1;
            if self.parsed == 1 {
                eprintln!(
                    "[imu][{}] first telemetry sample received",
                    self.source.label()
                );
            }
            if self.parsed % LOG_EVERY == 0 {
                eprintln!(
                    "[imu][{}] rx #{} seq={} accel={:?} gyro={:?} (dropped={})",
                    self.source.label(),
                    self.parsed,
                    sample.sequence,
                    sample.accel,
                    sample.gyro,
                    self.dropped
                );
            }
        } else if let DeviceEvent::Fire { source, pressed } = event {
            eprintln!(
                "[imu][{}] fire {}",
                source.label(),
                if pressed { "PRESS" } else { "RELEASE" }
            );
        }

        if tx.try_send(event).is_err() {
            self.dropped += 1;
            if self.dropped % LOG_EVERY == 1 {
                eprintln!(
                    "[imu][{}] mouse channel full, dropping (count={})",
                    self.source.label(),
                    self.dropped
                );
            }
        }
    }
}

fn parse_fire_line(line: &[u8]) -> Option<bool> {
    let payload = std::str::from_utf8(line).ok()?.strip_prefix("UFIR:")?;
    match payload {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

fn parse_ble_mpu_packet(bytes: &[u8]) -> Option<MpuRawSample> {
    if bytes.len() < 16 || &bytes[..2] != b"UM" {
        return None;
    }

    let sequence = u16::from_le_bytes([bytes[2], bytes[3]]) as u32;
    let mut values = [0i16; 6];
    for (index, value) in values.iter_mut().enumerate() {
        let offset = 4 + index * 2;
        *value = i16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
    }

    Some(MpuRawSample {
        source: Source::Ble,
        sequence,
        accel: [values[0], values[1], values[2]],
        gyro: [values[3], values[4], values[5]],
    })
}

fn parse_mpu_line(source: Source, line: &[u8]) -> Option<MpuRawSample> {
    let payload = std::str::from_utf8(line).ok()?.strip_prefix("UMPU:")?;
    let mut values = payload.split(',');

    let sequence = values.next()?.parse().ok()?;
    let ax = values.next()?.parse().ok()?;
    let ay = values.next()?.parse().ok()?;
    let az = values.next()?.parse().ok()?;
    let gx = values.next()?.parse().ok()?;
    let gy = values.next()?.parse().ok()?;
    let gz = values.next()?.parse().ok()?;
    if values.next().is_some() {
        return None;
    }

    Some(MpuRawSample {
        source,
        sequence,
        accel: [ax, ay, az],
        gyro: [gx, gy, gz],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn parses_fragmented_mpu_line() {
        let (tx, rx) = mpsc::sync_channel(2);
        let mut decoder = DeviceLineDecoder::new(Source::Usb);
        decoder.push_bytes(b"noise\r\nUMPU:7,1,2", &tx);
        decoder.push_bytes(b",3,-4,5,-6\r\n", &tx);

        match rx.try_recv().expect("sample") {
            DeviceEvent::Mpu(sample) => {
                assert_eq!(sample.sequence, 7);
                assert_eq!(sample.accel, [1, 2, 3]);
                assert_eq!(sample.gyro, [-4, 5, -6]);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_fire_press_and_release() {
        let (tx, rx) = mpsc::sync_channel(4);
        let mut decoder = DeviceLineDecoder::new(Source::Usb);
        decoder.push_bytes(b"UFIR:1\r\nUFIR:0\r\n", &tx);
        match rx.try_recv().unwrap() {
            DeviceEvent::Fire { pressed: true, .. } => {}
            other => panic!("expected press, got {other:?}"),
        }
        match rx.try_recv().unwrap() {
            DeviceEvent::Fire { pressed: false, .. } => {}
            other => panic!("expected release, got {other:?}"),
        }
    }

    #[test]
    fn ignores_ble_zero_padding_between_lines() {
        let (tx, rx) = mpsc::sync_channel(4);
        let mut decoder = DeviceLineDecoder::new(Source::Ble);
        decoder.push_bytes(b"UMPU:1,1,2,3,4,5,6\r\n\0\0\0\0", &tx);
        decoder.push_bytes(b"UMPU:2,7,8,9,10,11,12\r\n\0\0\0", &tx);

        match rx.try_recv().expect("first") {
            DeviceEvent::Mpu(sample) => assert_eq!(sample.sequence, 1),
            other => panic!("{other:?}"),
        }
        match rx.try_recv().expect("second") {
            DeviceEvent::Mpu(sample) => {
                assert_eq!(sample.sequence, 2);
                assert_eq!(sample.accel, [7, 8, 9]);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parses_compact_ble_packet() {
        let (tx, rx) = mpsc::sync_channel(2);
        let mut decoder = DeviceLineDecoder::new(Source::Ble);
        let mut packet = [0u8; 20];
        packet[..4].copy_from_slice(&[b'U', b'M', 42, 0]);
        for (index, value) in [-100i16, 200, -300, 400, -500, 600]
            .iter()
            .enumerate()
        {
            let offset = 4 + index * 2;
            packet[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }

        decoder.push_ble_notification(&packet, &tx);
        match rx.try_recv().expect("binary sample") {
            DeviceEvent::Mpu(sample) => {
                assert_eq!(sample.source, Source::Ble);
                assert_eq!(sample.sequence, 42);
                assert_eq!(sample.accel, [-100, 200, -300]);
                assert_eq!(sample.gyro, [400, -500, 600]);
            }
            other => panic!("{other:?}"),
        }
    }
}
