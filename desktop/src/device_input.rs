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

/// Log one parsed sample per this many, per transport (~2 s at 50 Hz).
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

    pub(crate) fn push_bytes(&mut self, bytes: &[u8], tx: &SyncSender<MpuRawSample>) {
        for &byte in bytes {
            match byte {
                // `\0`: BLE NUS notifications are fixed-size and zero-padded, so
                // ignore NUL padding that follows each line over Bluetooth.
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

    fn finish_line(&mut self, tx: &SyncSender<MpuRawSample>) {
        if self.line.is_empty() {
            return;
        }
        let Some(sample) = parse_mpu_line(self.source, &self.line) else {
            // Loudly report only lines that claim to be telemetry but do not parse.
            if self.line.starts_with(b"UMPU:") {
                eprintln!(
                    "[imu][{}] malformed telemetry line: {:?}",
                    self.source.label(),
                    String::from_utf8_lossy(&self.line)
                );
            }
            return;
        };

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

        // Motion must never block USB/BLE transport threads.
        if tx.try_send(sample).is_err() {
            self.dropped += 1;
            if self.dropped % LOG_EVERY == 1 {
                eprintln!(
                    "[imu][{}] mouse channel full, dropping samples (count={})",
                    self.source.label(),
                    self.dropped
                );
            }
        }
    }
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

        let sample = rx.try_recv().expect("sample");
        assert_eq!(sample.sequence, 7);
        assert_eq!(sample.accel, [1, 2, 3]);
        assert_eq!(sample.gyro, [-4, 5, -6]);
    }

    #[test]
    fn ignores_ble_zero_padding_between_lines() {
        let (tx, rx) = mpsc::sync_channel(4);
        let mut decoder = DeviceLineDecoder::new(Source::Ble);
        // Mimic fixed-size, zero-padded NUS notifications.
        decoder.push_bytes(b"UMPU:1,1,2,3,4,5,6\r\n\0\0\0\0", &tx);
        decoder.push_bytes(b"UMPU:2,7,8,9,10,11,12\r\n\0\0\0", &tx);

        let first = rx.try_recv().expect("first sample");
        assert_eq!(first.sequence, 1);
        let second = rx.try_recv().expect("second sample");
        assert_eq!(second.sequence, 2);
        assert_eq!(second.accel, [7, 8, 9]);
    }
}
