use crate::host_events::handle_host_event;
use crate::host_protocol::{LineAccumulator, LINE_CAP};
use crate::idle_effect::IdleAnimator;
use esp_hal::delay::Delay;
use smart_leds::{SmartLedsWrite, RGB8};

fn peel_identical_consecutive_hosts(
    acc: &mut LineAccumulator,
    head: &[u8],
    peel: &mut [u8; LINE_CAP],
) {
    // Each gunshot is a separate muzzle flash — never collapse stacked `F` / `CF`.
    if is_gunshot_line(head) {
        return;
    }
    loop {
        let Some(m) = acc.peek_front_line(peel) else {
            break;
        };
        if m == head.len() && peel[..m].eq_ignore_ascii_case(head) {
            let _ = acc.pop_front_line(peel);
        } else {
            break;
        }
    }
}

fn is_gunshot_line(line: &[u8]) -> bool {
    line.eq_ignore_ascii_case(b"F") || line.eq_ignore_ascii_case(b"CF")
}

fn drain_serial_into_accumulator<F>(rx_drain: &mut F, acc: &mut LineAccumulator)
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

/// Complete lines accumulated in the FIFO are processed in order in the `LineAccumulator` queue.
pub fn dispatch_line<W, F, Tx>(
    trimmed: &[u8],
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    tx: &mut Tx,
    idle: &mut IdleAnimator,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
    Tx: embedded_io::Write,
{
    if trimmed.eq_ignore_ascii_case(b"ULTI-LIGHT:PROBE") {
        let _ = embedded_io::Write::write_all(tx, b"ULTI-LIGHT:OK\r\n");
        let _ = embedded_io::Write::flush(tx);
        return;
    }

    drain_serial_into_accumulator(rx_drain, acc);

    let mut peel = [0u8; LINE_CAP];
    // Process this line (`trimmed`) first. Previously `pending` took priority: host sends `E\r\n` then
    // immediately `c\r\n` / `A\r\n`, the second line piles up on UART; drain fills `pending` and `E`
    // is skipped so rain never runs / looks instantly cut off.
    if !trimmed.is_empty() {
        peel_identical_consecutive_hosts(acc, trimmed, &mut peel);
        handle_host_event(trimmed, led, delay, rx_drain, acc, tx, idle);
    }

    let mut tmp = [0u8; LINE_CAP];
    let mut guard = 0u8;
    loop {
        drain_serial_into_accumulator(rx_drain, acc);
        let Some(n) = acc.pop_front_line(&mut tmp) else {
            break;
        };
        guard = guard.saturating_add(1);
        if guard > 32 {
            break;
        }
        if tmp[..n].eq_ignore_ascii_case(b"ULTI-LIGHT:PROBE") {
            let _ = embedded_io::Write::write_all(tx, b"ULTI-LIGHT:OK\r\n");
            let _ = embedded_io::Write::flush(tx);
            continue;
        }
        peel_identical_consecutive_hosts(acc, &tmp[..n], &mut peel);
        handle_host_event(&tmp[..n], led, delay, rx_drain, acc, tx, idle);
    }
}
