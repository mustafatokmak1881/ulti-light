use crate::host_protocol::LineAccumulator;
use crate::led_io::clear_leds;
use crate::wire_host::{try_wire_host_frame, try_wire_host_wait};
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

pub fn handle_host_event<W, F, Tx>(
    trimmed: &[u8],
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    _tx: &mut Tx,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
    Tx: embedded_io::Write,
{
    if trimmed.is_empty() {
        return;
    }

    if try_wire_host_frame(trimmed, led) {
        return;
    }

    if try_wire_host_wait(trimmed, led, delay, rx_drain, acc) {
        return;
    }

    if trimmed.len() == 1 && trimmed[0] == b'c' {
        clear_leds(led);
    }
}
