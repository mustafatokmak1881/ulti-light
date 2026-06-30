//! CS2 event LED effects — short, non-intrusive bursts.

use crate::constants::LED_COUNT;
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
    // Headshot — sharp white crack, cyan ring sweep, magenta crown (distinct from green CK).
    headshot_strobe(led, delay, rx_drain, acc, 4);
    headshot_ring_sweep(led, delay, rx_drain, acc, 40, 220, 255, 2);
    solid_ms(led, delay, rx_drain, acc, 255, 0, 220, 255, 50);
    solid_ms(led, delay, rx_drain, acc, 200, 0, 255, 230, 40);
    headshot_strobe(led, delay, rx_drain, acc, 1);
    solid_ms(led, delay, rx_drain, acc, 0, 140, 200, 150, 60);
}

fn headshot_strobe<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    count: u8,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let white = [RGB8::new(255, 255, 255); LED_COUNT];
    let off = [RGB8::new(0, 0, 0); LED_COUNT];
    for _ in 0..count {
        write_frame(led, &white, 255);
        blocking_ms_drain_rx(delay, rx_drain, acc, 14);
        write_frame(led, &off, 255);
        blocking_ms_drain_rx(delay, rx_drain, acc, 10);
    }
    drain_rx(rx_drain, acc);
}

fn headshot_ring_sweep<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    laps: u8,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let off_px = RGB8::new(0, 0, 0);
    for _ in 0..laps {
        for pos in 0..LED_COUNT {
            let mut frame = [off_px; LED_COUNT];
            for (span, scale) in [(0u8, 255u8), (1, 190), (2, 110)] {
                let i = (pos + span as usize) % LED_COUNT;
                frame[i] = RGB8::new(
                    (r as u16 * scale as u16 / 255) as u8,
                    (g as u16 * scale as u16 / 255) as u8,
                    (b as u16 * scale as u16 / 255) as u8,
                );
            }
            write_frame(led, &frame, 255);
            blocking_ms_drain_rx(delay, rx_drain, acc, 15);
        }
    }
    clear_leds(led);
    drain_rx(rx_drain, acc);
}

pub fn run_death<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let off = [RGB8::new(0, 0, 0); crate::constants::LED_COUNT];

    // Killing blow — then ~1 s of fast pure-red lub-dub (non-interruptible).
    death_pulse(led, delay, rx_drain, acc, 255, 0, 0, 255, 50);

    // 6 quick beats, weakening; ~155 ms each → ~990 ms total with opening pulse.
    const CYCLES: [((u8, u8, u8), u8, u16, u16, u16, u16, u16); 6] = [
        ((255, 0, 0), 250, 42, 18, 36, 20, 39),
        ((255, 0, 0), 230, 40, 19, 34, 21, 41),
        ((255, 0, 0), 210, 38, 20, 32, 22, 43),
        ((255, 0, 0), 185, 36, 21, 30, 23, 45),
        ((255, 0, 0), 150, 34, 22, 28, 24, 47),
        ((255, 0, 0), 100, 32, 23, 26, 25, 49),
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
    acc.reset_line_buffer_only();
    // Pain sting — warm crimson pulses (short, not death-length).
    let _ = run_blip(led, delay, rx_drain, acc, 255, 35, 25, 230, 14);
    blocking_ms(delay, 30);
    let _ = run_blip(led, delay, rx_drain, acc, 255, 20, 15, 200, 14);
    blocking_ms(delay, 40);
    solid_ms(led, delay, rx_drain, acc, 200, 12, 8, 130, 55);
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
    acc.reset_line_buffer_only();
    // C4 planted — urgent amber beeps then hot orange hold.
    let _ = run_blip(led, delay, rx_drain, acc, 255, 90, 0, 255, 12);
    blocking_ms(delay, 55);
    let _ = run_blip(led, delay, rx_drain, acc, 255, 140, 20, 255, 12);
    blocking_ms(delay, 55);
    let _ = run_blip(led, delay, rx_drain, acc, 255, 90, 0, 240, 10);
    solid_ms(led, delay, rx_drain, acc, 255, 60, 0, 200, 90);
    solid_ms(led, delay, rx_drain, acc, 180, 40, 0, 120, 50);
}

pub fn run_bomb_defused<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // Defuse — calm green / cyan relief pulse.
    solid_ms(led, delay, rx_drain, acc, 40, 255, 120, 230, 55);
    let _ = run_blip(led, delay, rx_drain, acc, 80, 255, 180, 255, 14);
    let _ = run_blip(led, delay, rx_drain, acc, 60, 220, 255, 240, 12);
    solid_ms(led, delay, rx_drain, acc, 30, 160, 90, 160, 70);
}

pub fn run_smoke_thrown<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // Smoke — soft gray / lavender haze swell.
    solid_ms(led, delay, rx_drain, acc, 140, 140, 160, 140, 45);
    solid_ms(led, delay, rx_drain, acc, 100, 105, 130, 180, 70);
    solid_ms(led, delay, rx_drain, acc, 70, 75, 95, 120, 90);
    solid_ms(led, delay, rx_drain, acc, 50, 52, 70, 80, 60);
}

pub fn run_flash_thrown<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // Flashbang — sharp white pop.
    solid_ms(led, delay, rx_drain, acc, 255, 255, 255, 255, 22);
    solid_ms(led, delay, rx_drain, acc, 0, 0, 0, 255, 18);
    solid_ms(led, delay, rx_drain, acc, 255, 255, 240, 255, 28);
    solid_ms(led, delay, rx_drain, acc, 200, 210, 220, 140, 55);
}

pub fn run_he_thrown<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // HE grenade — orange throw arc then red-orange burst.
    solid_ms(led, delay, rx_drain, acc, 255, 160, 40, 220, 35);
    let _ = run_blip(led, delay, rx_drain, acc, 255, 80, 20, 255, 10);
    blocking_ms(delay, 30);
    solid_ms(led, delay, rx_drain, acc, 255, 50, 10, 255, 40);
    let _ = run_blip(led, delay, rx_drain, acc, 255, 120, 30, 200, 12);
    solid_ms(led, delay, rx_drain, acc, 120, 30, 5, 100, 50);
}
