//! CS2 event LED effects — short, non-intrusive bursts.

use crate::games::cs2::common::drain_rx;
use crate::host_protocol::LineAccumulator;
use crate::led_io::{clear_leds, write_frame};
use crate::primitives::run_blip;
use crate::timing::blocking_ms;
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

fn solid_ms<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    br: u8,
    ms: u32,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
    write_frame(led, &frame, br);
    blocking_ms(delay, ms);
    clear_leds(led);
    drain_rx(rx_drain, acc);
}

pub fn run_kill<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let _ = run_blip(led, delay, rx_drain, acc, 60, 255, 120, 255, 10);
    let _ = run_blip(led, delay, rx_drain, acc, 40, 220, 255, 220, 8);
}

pub fn run_headshot<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    solid_ms(led, delay, rx_drain, acc, 255, 255, 255, 255, 12);
    let _ = run_blip(led, delay, rx_drain, acc, 255, 200, 60, 255, 14);
}

pub fn run_death<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    solid_ms(led, delay, rx_drain, acc, 220, 20, 20, 255, 90);
    solid_ms(led, delay, rx_drain, acc, 80, 0, 0, 120, 50);
    clear_leds(led);
    drain_rx(rx_drain, acc);
}

pub fn run_hurt<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let _ = run_blip(led, delay, rx_drain, acc, 255, 40, 40, 180, 6);
}

pub fn run_hit<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let _ = run_blip(led, delay, rx_drain, acc, 255, 230, 80, 220, 7);
}

pub fn run_assist<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let _ = run_blip(led, delay, rx_drain, acc, 80, 160, 255, 200, 10);
}

pub fn run_round_live<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let _ = run_blip(led, delay, rx_drain, acc, 220, 220, 255, 200, 8);
}

pub fn run_round_won<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    solid_ms(led, delay, rx_drain, acc, 40, 200, 90, 220, 70);
    let _ = run_blip(led, delay, rx_drain, acc, 80, 255, 140, 255, 12);
}

pub fn run_round_lost<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    solid_ms(led, delay, rx_drain, acc, 120, 20, 20, 160, 60);
}

pub fn run_bomb_planted<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let _ = run_blip(led, delay, rx_drain, acc, 255, 120, 20, 255, 10);
    blocking_ms(delay, 40);
    let _ = run_blip(led, delay, rx_drain, acc, 255, 60, 10, 220, 12);
}
