//! Framing and parsing for ESP32 device-to-host messages.

use std::sync::mpsc::SyncSender;

const LINE_CAP: usize = 128;

#[derive(Clone, Copy, Debug)]
pub(crate) struct MpuRawSample {
    pub sequence: u32,
    pub accel: [i16; 3],
    pub gyro: [i16; 3],
}

pub(crate) struct DeviceLineDecoder {
    line: Vec<u8>,
}

impl DeviceLineDecoder {
    pub(crate) fn new() -> Self {
        Self {
            line: Vec::with_capacity(LINE_CAP),
        }
    }

    pub(crate) fn push_bytes(&mut self, bytes: &[u8], tx: &SyncSender<MpuRawSample>) {
        for &byte in bytes {
            match byte {
                b'\r' => {}
                b'\n' => {
                    if let Some(sample) = parse_mpu_line(&self.line) {
                        // Motion must never block USB/BLE transport threads.
                        let _ = tx.try_send(sample);
                    }
                    self.line.clear();
                }
                _ if self.line.len() < LINE_CAP => self.line.push(byte),
                _ => self.line.clear(),
            }
        }
    }
}

fn parse_mpu_line(line: &[u8]) -> Option<MpuRawSample> {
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
        let mut decoder = DeviceLineDecoder::new();
        decoder.push_bytes(b"noise\r\nUMPU:7,1,2", &tx);
        decoder.push_bytes(b",3,-4,5,-6\r\n", &tx);

        let sample = rx.try_recv().expect("sample");
        assert_eq!(sample.sequence, 7);
        assert_eq!(sample.accel, [1, 2, 3]);
        assert_eq!(sample.gyro, [-4, 5, -6]);
    }
}
