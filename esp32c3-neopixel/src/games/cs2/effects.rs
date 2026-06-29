//! CS2 event LED effects — short, non-intrusive bursts.

use crate::games::cs2::common::drain_rx;
use crate::host_protocol::LineAccumulator;
use crate::led_io::{clear_leds, write_frame};
use crate::primitives::run_blip;
use crate::timing::{blocking_ms, blocking_ms_drain_rx};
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
    acc.reset_line_buffer_only();
    // Triumph burst — green / gold, ~550 ms.
    solid_ms(led, delay, rx_drain, acc, 40, 255, 80, 255, 70);
    solid_ms(led, delay, rx_drain, acc, 255, 220, 60, 255, 45);
    let _ = run_blip(led, delay, rx_drain, acc, 80, 255, 140, 255, 14);
    let _ = run_blip(led, delay, rx_drain, acc, 255, 200, 50, 220, 12);
    solid_ms(led, delay, rx_drain, acc, 20, 120, 40, 140, 80);
}

pub fn run_headshot<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // Headshot — white crack then gold/green (~650 ms).
    solid_ms(led, delay, rx_drain, acc, 255, 255, 255, 255, 35);
    solid_ms(led, delay, rx_drain, acc, 255, 180, 40, 255, 55);
    let _ = run_blip(led, delay, rx_drain, acc, 60, 255, 100, 255, 16);
    let _ = run_blip(led, delay, rx_drain, acc, 255, 220, 80, 240, 14);
    solid_ms(led, delay, rx_drain, acc, 30, 100, 30, 120, 70);
}

pub fn run_death<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let off = [RGB8::new(0, 0, 0); crate::constants::LED_COUNT];

    // Killing blow — then ~1 s of fast red lub-dub (non-interruptible).
    death_pulse(led, delay, rx_drain, acc, 255, 20, 20, 255, 50);

    // 6 quick beats, weakening; ~155 ms each → ~990 ms total with opening pulse.
    const CYCLES: [((u8, u8, u8), u8, u16, u16, u16, u16, u16); 6] = [
        ((255, 18, 18), 250, 42, 18, 36, 20, 39),
        ((240, 14, 14), 230, 40, 19, 34, 21, 41),
        ((220, 12, 12), 210, 38, 20, 32, 22, 43),
        ((190, 10, 10), 185, 36, 21, 30, 23, 45),
        ((150, 8, 8), 150, 34, 22, 28, 24, 47),
        ((100, 5, 5), 100, 32, 23, 26, 25, 49),
    ];

    for (rgb, br, lub_on, lub_off, dub_on, dub_off, rest) in CYCLES {
        let (r, g, b) = rgb;
        let dr = (r as u16 * 78 / 100).min(255) as u8;
        let dg = (g as u16 * 78 / 100).min(255) as u8;
        let db = (b as u16 * 78 / 100).min(255) as u8;
        let dub_br = (br as u16 * 72 / 100).min(255) as u8;
        death_pulse(led, delay, rx_drain, acc, r, g, b, br, lub_on);
        write_frame(led, &off, 255);
        blocking_ms_drain_rx(delay, rx_drain, acc, lub_off as u32);
        death_pulse(led, delay, rx_drain, acc, dr, dg, db, dub_br, dub_on);
        write_frame(led, &off, 255);
        blocking_ms_drain_rx(delay, rx_drain, acc, dub_off as u32);
        blocking_ms_drain_rx(delay, rx_drain, acc, rest as u32);
    }

    clear_leds(led);
    drain_rx(rx_drain, acc);
}

fn death_pulse<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    br: u8,
    hold_ms: u16,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
    write_frame(led, &frame, br);
    blocking_ms_drain_rx(delay, rx_drain, acc, hold_ms as u32);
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
