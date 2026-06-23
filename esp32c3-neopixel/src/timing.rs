use crate::host_protocol::LineAccumulator;
use esp_hal::delay::Delay;

/// Animasyon sırasında gelen yeni satır → `true` (hemen çık, `acc` içinde bekleyen satır var).
pub fn interruptible_ms<F>(
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    F: FnMut(&mut [u8]) -> usize,
{
    let mut left = total_ms;
    while left > 0 {
        let slice = left.min(5);
        delay.delay_millis(slice);
        left -= slice;
        let mut ch = [0u8; 64];
        let n = rx_drain(&mut ch);
        acc.push_bytes(&ch[..n]);
        if acc.has_pending_line() {
            return true;
        }
    }
    false
}

/// RX okumadan bekle — kısa bloklar veya preempt kapalı tick’ler.
pub fn blocking_ms(delay: &Delay, total_ms: u32) {
    let mut left = total_ms;
    while left > 0 {
        let slice = left.min(10);
        delay.delay_millis(slice);
        left -= slice;
    }
}

/// Beklerken UART’ı kuyruğa boşalt — tam satır gelince `true` (kill / preempt kesintisi).
pub fn blocking_ms_drain_rx<F>(
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    F: FnMut(&mut [u8]) -> usize,
{
    let mut left = total_ms;
    while left > 0 {
        let slice = left.min(5);
        delay.delay_millis(slice);
        left -= slice;
        let mut ch = [0u8; 64];
        let n = rx_drain(&mut ch);
        acc.push_bytes(&ch[..n]);
        if acc.has_pending_line() {
            return true;
        }
    }
    false
}
