//! Desktop `lcu_led_effects`: single lines `0`…`6`.
//!
//! Each stage has a distinct character matching the in-game moment:
//! - `0` League opened  → soft blue rising glow (booting)
//! - `1` lobby/queue    → slow amber pulse (waiting)
//! - `2` champ select   → 3 fast purple flashes (decision time)
//! - `3` champion lock  → strong gold "lock-in" + sustained gold hold
//! - `4` exit match     → short turquoise fade (return to lobby)
//! - `5` VICTORY        → burst: white → gold → green → pearl + sustained gold
//! - `6` DEFEAT         → heavy red hit + slow purple-blue fade

use crate::host_protocol::LineAccumulator;
use crate::primitives::{run_flash, run_solid};
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

pub fn run_lcu_milestone<W, F>(
    digit: u8,
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    match digit {
        b'0' => run_league_ready(led, delay, rx_drain, acc),
        b'1' => run_queue_waiting(led, delay, rx_drain, acc),
        b'2' => run_champ_select(led, delay, rx_drain, acc),
        b'3' => run_champion_locked(led, delay, rx_drain, acc),
        b'4' => run_exit_match(led, delay, rx_drain, acc),
        b'5' => run_victory(led, delay, rx_drain, acc),
        b'6' => run_defeat(led, delay, rx_drain, acc),
        _ => {}
    }
}

/// 0 — League client ready: soft blue boot-up glow.
fn run_league_ready<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // Gradual blue rise from darkness to light (boot up).
    let _ = run_solid(led, delay, rx_drain, acc, 20, 60, 150, 100, 180);
    let _ = run_solid(led, delay, rx_drain, acc, 40, 110, 200, 180, 200);
    let _ = run_solid(led, delay, rx_drain, acc, 70, 170, 240, 240, 220);
    let _ = run_solid(led, delay, rx_drain, acc, 90, 200, 255, 250, 280);
    // Soft fade-out.
    let _ = run_solid(led, delay, rx_drain, acc, 40, 110, 180, 150, 240);
    let _ = run_solid(led, delay, rx_drain, acc, 15, 50, 100, 80, 220);
}

/// 1 — Lobby / queue wait: slow amber pulse (anticipation).
fn run_queue_waiting<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // 2 heavy pulses: bright amber → dark → bright → dark.
    let _ = run_solid(led, delay, rx_drain, acc, 255, 140, 30, 220, 280);
    let _ = run_solid(led, delay, rx_drain, acc, 90, 50, 12, 110, 260);
    let _ = run_solid(led, delay, rx_drain, acc, 255, 140, 30, 220, 280);
    let _ = run_solid(led, delay, rx_drain, acc, 60, 30, 8, 80, 320);
}

/// 2 — Champion select: 3 fast purple flashes + short hold.
fn run_champ_select<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // Purple burst: energy of decision time.
    let _ = run_flash(led, delay, rx_drain, acc, 175, 70, 230, 240, 70, 55, 3);
    let _ = run_solid(led, delay, rx_drain, acc, 110, 50, 190, 170, 280);
    let _ = run_solid(led, delay, rx_drain, acc, 50, 25, 95, 90, 220);
}

/// 3 — Champion locked: strong gold flash + sustained gold hold.
fn run_champion_locked<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // One big lock-in flash.
    let _ = run_flash(led, delay, rx_drain, acc, 255, 235, 80, 255, 130, 70, 1);
    // 2 small confirmation flashes.
    let _ = run_flash(led, delay, rx_drain, acc, 255, 210, 60, 240, 75, 50, 2);
    // Long gold hold (this is your champion).
    let _ = run_solid(led, delay, rx_drain, acc, 255, 195, 50, 235, 520);
    // Soft fade-out.
    let _ = run_solid(led, delay, rx_drain, acc, 130, 95, 25, 130, 260);
    let _ = run_solid(led, delay, rx_drain, acc, 55, 40, 10, 70, 220);
}

/// 4 — Return from match to client: short turquoise fade.
fn run_exit_match<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // 3-step turquoise fade: bright → mid → dim.
    let _ = run_solid(led, delay, rx_drain, acc, 80, 220, 230, 220, 220);
    let _ = run_solid(led, delay, rx_drain, acc, 40, 140, 160, 140, 220);
    let _ = run_solid(led, delay, rx_drain, acc, 15, 70, 85, 70, 220);
}

/// 5 — Victory: burst + colorful celebration + sustained gold + fade.
fn run_victory<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // 1) White burst (moment of joy).
    let _ = run_flash(led, delay, rx_drain, acc, 255, 255, 255, 255, 85, 35, 2);
    // 2) Gold burst (3 big flashes).
    let _ = run_flash(led, delay, rx_drain, acc, 255, 225, 65, 255, 95, 55, 3);
    // 3) Colorful celebration sequence: green → cyan → pink → pearl.
    let _ = run_flash(led, delay, rx_drain, acc,  60, 255, 110, 240, 75, 45, 2);
    let _ = run_flash(led, delay, rx_drain, acc,  90, 220, 255, 240, 70, 45, 1);
    let _ = run_flash(led, delay, rx_drain, acc, 255,  90, 200, 245, 70, 45, 1);
    let _ = run_flash(led, delay, rx_drain, acc, 255, 255, 220, 250, 80, 55, 2);
    // 4) Long gold victory hold.
    let _ = run_solid(led, delay, rx_drain, acc, 255, 200, 55, 235, 500);
    // 5) Soft fade-out.
    let _ = run_solid(led, delay, rx_drain, acc, 130, 100, 25, 130, 280);
    let _ = run_solid(led, delay, rx_drain, acc,  50,  40, 10,  60, 240);
}

/// 6 — Defeat: heavy red hit + long purple-blue fade.
fn run_defeat<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // 1) Heavy red hit (heart sinking).
    let _ = run_solid(led, delay, rx_drain, acc, 200, 30, 35, 235, 260);
    // 2) Brief darkness (swallowing hard).
    let _ = run_solid(led, delay, rx_drain, acc,   8,  3,  4,  20, 140);
    // 3) Slow gradual purple-blue fade (descent into despair).
    let _ = run_solid(led, delay, rx_drain, acc, 110, 30, 90, 180, 340);
    let _ = run_solid(led, delay, rx_drain, acc,  75, 25, 85, 140, 360);
    let _ = run_solid(led, delay, rx_drain, acc,  50, 20, 70, 100, 380);
    let _ = run_solid(led, delay, rx_drain, acc,  30, 15, 50,  70, 400);
    let _ = run_solid(led, delay, rx_drain, acc,  15, 10, 30,  40, 420);
    let _ = run_solid(led, delay, rx_drain, acc,   6,  4, 14,  18, 460);
}
