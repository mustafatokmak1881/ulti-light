//! Düşman öldürme (kill) — kısa altın/beyaz kutlama patlaması.

use crate::effect_log::EffectTrace;
use crate::host_protocol::LineAccumulator;
use crate::primitives::{run_flash, run_solid};
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

pub fn run_kill_spark<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let _trace = EffectTrace::start("kill");
    if run_flash(led, delay, rx_drain, acc, 255, 255, 245, 255, 55, 28, 1) {
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 255, 225, 65, 255, 95, 40, 1) {
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 255, 195, 40, 230, 70, 38, 1) {
        return true;
    }
    run_solid(led, delay, rx_drain, acc, 180, 140, 35, 160, 90)
}
