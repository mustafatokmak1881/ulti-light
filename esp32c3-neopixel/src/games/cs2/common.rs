//! Shared helpers for CS2 LED effects.

use crate::host_protocol::LineAccumulator;

pub fn drain_rx<F>(rx_drain: &mut F, acc: &mut LineAccumulator)
where
    F: FnMut(&mut [u8]) -> usize,
{
    let mut buf = [0u8; 128];
    loop {
        let n = rx_drain(&mut buf);
        if n == 0 {
            break;
        }
        acc.push_bytes(&buf[..n]);
    }
}
