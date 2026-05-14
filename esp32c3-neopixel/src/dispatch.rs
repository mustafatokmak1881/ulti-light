use crate::host_events::handle_host_event;
use crate::host_protocol::{LineAccumulator, LINE_CAP};
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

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

/// FIFO’da biriken tam satırlar tek `pending` ile tutulur; **son tam satır** geçerlidir (öncekini ezer).
pub fn dispatch_line<W, F, Tx>(
    trimmed: &[u8],
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    tx: &mut Tx,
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
    let mut cmd_store = [0u8; LINE_CAP];
    let cmd: &[u8] = if acc.has_pending {
        let n = acc.pending_len.min(LINE_CAP);
        cmd_store[..n].copy_from_slice(&acc.pending[..n]);
        acc.has_pending = false;
        &cmd_store[..n]
    } else {
        trimmed
    };

    handle_host_event(cmd, led, delay, rx_drain, acc, tx);

    let mut guard = 0u8;
    while acc.has_pending && guard < 16 {
        guard = guard.saturating_add(1);
        drain_serial_into_accumulator(rx_drain, acc);
        let n = acc.pending_len;
        let mut tmp = [0u8; LINE_CAP];
        if n == 0 || n > LINE_CAP {
            acc.has_pending = false;
            break;
        }
        tmp[..n].copy_from_slice(&acc.pending[..n]);
        acc.has_pending = false;
        if tmp[..n].eq_ignore_ascii_case(b"ULTI-LIGHT:PROBE") {
            let _ = embedded_io::Write::write_all(tx, b"ULTI-LIGHT:OK\r\n");
            let _ = embedded_io::Write::flush(tx);
            continue;
        }
        handle_host_event(&tmp[..n], led, delay, rx_drain, acc, tx);
    }
}
