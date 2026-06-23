use crate::host_events::handle_host_event;
use crate::host_protocol::{LineAccumulator, LINE_CAP};
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

fn peel_identical_consecutive_hosts(acc: &mut LineAccumulator, head: &[u8], peel: &mut [u8; LINE_CAP]) {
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

fn process_queued_host_lines<W, F, Tx>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    tx: &mut Tx,
    max_lines: u8,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
    Tx: embedded_io::Write,
{
    let mut peel = [0u8; LINE_CAP];
    let mut tmp = [0u8; LINE_CAP];
    let mut guard = 0u8;
    loop {
        drain_serial_into_accumulator(rx_drain, acc);
        let Some(n) = acc.pop_front_line(&mut tmp) else {
            break;
        };
        guard = guard.saturating_add(1);
        if guard > max_lines {
            break;
        }
        if tmp[..n].eq_ignore_ascii_case(b"ULTI-LIGHT:PROBE") {
            let _ = embedded_io::Write::write_all(tx, b"ULTI-LIGHT:OK\r\n");
            let _ = embedded_io::Write::flush(tx);
            continue;
        }
        peel_identical_consecutive_hosts(acc, &tmp[..n], &mut peel);
        handle_host_event(&tmp[..n], led, delay, rx_drain, acc, tx);
    }
}

/// FIFO’da biriken tam satırlar `LineAccumulator` kuyruğunda sırayla işlenir.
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

    let mut peel = [0u8; LINE_CAP];
    // Önce bu satırı (`trimmed`) işle. Eskiden `pending` öncelikliydi: host `E\r\n` sonra hemen
    // `c\r\n` / `A\r\n` gönderince UART’ta ikinci satır birikir; drain `pending` doldurur ve `E`
    // atlanıp yağmur hiç / anında kesilmiş gibi görünürdü.
    if !trimmed.is_empty() {
        peel_identical_consecutive_hosts(acc, trimmed, &mut peel);
        handle_host_event(trimmed, led, delay, rx_drain, acc, tx);
    }

    // Kill (`c`+`K`) ve diğer preempt satırları: mevcut efekt kesildikten hemen sonra kuyruğu boşalt.
    process_queued_host_lines(led, delay, rx_drain, acc, tx, 64);
}
