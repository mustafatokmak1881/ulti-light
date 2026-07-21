use crate::host_protocol::LineAccumulator;
use crate::led_io::{clear_leds, write_frame};
use crate::rng_rain::XorShift;
use crate::timing::{blocking_ms, blocking_ms_drain_rx, interruptible_ms};
use esp_hal::delay::Delay;
use smart_leds::{SmartLedsWrite, RGB8};

/// Counter so Alpha Strike can pick a different layout on each call.
/// `riscv32imc` lacks atomic RMW, so no `AtomicU32::fetch_add`;
/// plain `static mut` is safe because firmware is single-threaded (main loop).
static mut ALPHA_STRIKE_SEED: u32 = 0xA1F4_C3D7;

#[inline]
fn next_alpha_strike_seed() -> u32 {
    // SAFETY: Single thread (main loop). LED effects are called from the main loop,
    // not from interrupt context.
    unsafe {
        let cur = ALPHA_STRIKE_SEED;
        ALPHA_STRIKE_SEED = cur.wrapping_add(0x9E37_79B9); // golden-ratio step
        cur
    }
}

pub fn run_solid<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    hold_ms: u16,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
    write_frame(led, &frame, brightness_level);
    interruptible_ms(delay, rx_drain, acc, hold_ms as u32)
}

pub fn run_flash<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    on_ms: u16,
    off_ms: u16,
    count: u8,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let on = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
    let off = [RGB8::new(0, 0, 0); crate::constants::LED_COUNT];
    let total = on_ms as u32 + off_ms as u32;
    let short_nonpreempt = count == 1 && total > 0 && total <= 120;
    if short_nonpreempt {
        // `reset_line_buffer_only` clears partial lines; full queue is kept (pending `R` after `E`, etc.).
        acc.reset_line_buffer_only();
    }
    for _ in 0..count {
        write_frame(led, &on, brightness_level);
        if short_nonpreempt {
            blocking_ms(delay, on_ms as u32);
        } else if interruptible_ms(delay, rx_drain, acc, on_ms as u32) {
            return true;
        }
        write_frame(led, &off, 255);
        if short_nonpreempt {
            blocking_ms(delay, off_ms as u32);
        } else if interruptible_ms(delay, rx_drain, acc, off_ms as u32) {
            return true;
        }
    }
    if short_nonpreempt {
        let mut buf = [0u8; 128];
        loop {
            let n = rx_drain(&mut buf);
            if n == 0 {
                break;
            }
            acc.push_bytes(&buf[..n]);
        }
    }
    false
}

/// Single line: full ring color + short block + dim. Interrupt → `true`, last command stays in `acc`.
pub fn run_blip<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    br: u8,
    on_ms: u16,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // Clear partial line only; don't wipe the complete-line FIFO — after rain, when `R`/`c`/milestone were queued,
    // an `A` blip was wiping all pending commands.
    acc.reset_line_buffer_only();
    let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
    write_frame(led, &frame, br);
    let ms = (on_ms as u32).clamp(3, 14);
    if interruptible_ms(delay, rx_drain, acc, ms) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    let mut buf = [0u8; 128];
    loop {
        let n = rx_drain(&mut buf);
        if n == 0 {
            break;
        }
        acc.push_bytes(&buf[..n]);
    }
    false
}

/// Vivid, saturated, 9 distinguishable colors (shared by Yi Q + MF Q).
const STRIKE_PALETTE: [(u8, u8, u8); 9] = [
    (255, 35, 35),   // red
    (255, 140, 20),  // orange
    (255, 240, 35),  // yellow
    (45, 255, 70),   // green
    (30, 230, 255),  // turquoise
    (45, 90, 255),   // blue
    (175, 35, 255),  // purple
    (255, 70, 180),  // pink
    (255, 255, 255), // white
];

/// Plays `strikes` fast flashes in distinct random colors.
/// Shared by Yi Q (4 strikes) and MF Q (2 strikes).
fn run_random_color_strikes<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    strikes: u8,
    on_ms: u16,
    off_ms: u16,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let seed = next_alpha_strike_seed() | 1;
    let mut rng = XorShift(seed);
    let palette_len = STRIKE_PALETTE.len();
    let mut last_idx: usize = palette_len; // cannot match on first round

    for _ in 0..strikes {
        let mut idx = (rng.next_u32() as usize) % palette_len;
        if idx == last_idx {
            idx = (idx + 1) % palette_len;
        }
        last_idx = idx;
        let (r, g, b) = STRIKE_PALETTE[idx];
        if run_flash(led, delay, rx_drain, acc, r, g, b, 255, on_ms, off_ms, 1) {
            clear_leds(led);
            return true;
        }
    }

    clear_leds(led);
    let mut buf = [0u8; 128];
    loop {
        let n = rx_drain(&mut buf);
        if n == 0 {
            break;
        }
        acc.push_bytes(&buf[..n]);
    }
    false
}

/// Master Yi **Alpha Strike (Q)** — 4 fast strikes ("ding ding ding ding"); each strike
/// is a random color from the vivid palette, different from the previous. Total ~500 ms.
pub fn run_yi_alpha_strike<W, F>(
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
    // 35 + 90 = 125 ms per strike → 4 × 125 ms = 500 ms. Half the old duration; minimizes LED lag.
    run_random_color_strikes(led, delay, rx_drain, acc, 4, 35, 90)
}

/// Miss Fortune **Double Up (Q)** — 2 fast random-color strikes (bouncing bullet: first target → ricochet).
/// Total duration: ~170 ms.
pub fn run_mf_double_up<W, F>(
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
    // 2 strikes × (30 + 55) ≈ 170 ms.
    run_random_color_strikes(led, delay, rx_drain, acc, 2, 30, 55)
}

/// Simple rainbow: hue (0..=255) → RGB (6 segments).
#[inline]
fn hue_to_rgb(h: u8) -> (u8, u8, u8) {
    let region = (h / 43).min(5);
    let h_local = h - region * 43; // 0..=42
    let pos = (h_local as u16 * 6).min(255) as u8;
    let inv = 255 - pos;
    match region {
        0 => (255, pos, 0),
        1 => (inv, 255, 0),
        2 => (0, 255, pos),
        3 => (0, inv, 255),
        4 => (pos, 0, 255),
        _ => (255, 0, inv),
    }
}

/// Master Yi **Wuju Style (E)** — red↔gold aggressive pulse; entire ring pulses
/// together (sword "heating up" feel). Duration = buff duration (~5 s).
pub fn run_yi_wuju_style<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(1);
    let period: u32 = 480;
    let half = period / 2;
    let mut spent: u32 = 0;
    const TICK: u32 = 30;

    while spent < total_ms {
        let cycle_t = spent % period;
        let phase: u32 = if cycle_t < half {
            cycle_t * 256 / half
        } else {
            (period - cycle_t) * 256 / half
        };
        let phase = phase.min(255);
        // Red base → gold peak.
        let r = (200 + phase * 55 / 256).min(255) as u8;
        let g = (15 + phase * 175 / 256).min(255) as u8;
        let b = 0u8;
        let br = (130 + phase * (255 - 130) / 256).min(255) as u8;
        let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
        write_frame(led, &frame, br);

        let chunk = TICK.min(total_ms - spent);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led);
            return true;
        }
        spent += chunk;
    }
    clear_leds(led);
    false
}

/// Master Yi **Highlander (R)** — rainbow rotating around the ring (epic buff feel).
/// Duration = buff duration (~7 s). Each LED gets a different hue offset; phase shifts over time.
pub fn run_yi_highlander<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(1);
    let mut spent: u32 = 0;
    const TICK: u32 = 28;
    /// Smaller value → faster rotation. ~256 hue / (TICK/SPEED) → full rotation time.
    const SPEED_DIV: u32 = 6;
    let led_count = crate::constants::LED_COUNT as u16;
    let hue_step = (256u16 / led_count) as u16;

    while spent < total_ms {
        let mut frame = [RGB8::new(0, 0, 0); crate::constants::LED_COUNT];
        let base = (spent / SPEED_DIV) as u16;
        for i in 0..crate::constants::LED_COUNT {
            let hue = ((base + (i as u16) * hue_step) & 0xFF) as u8;
            let (r, g, b) = hue_to_rgb(hue);
            frame[i] = RGB8::new(r, g, b);
        }
        write_frame(led, &frame, 235);

        let chunk = TICK.min(total_ms - spent);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led);
            return true;
        }
        spent += chunk;
    }
    clear_leds(led);
    false
}

/// Master Yi **Meditate** — in-game green heal aura: dark forest → vivid jade, soft breath.
pub fn run_yi_w_meditate<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(1);
    // Slow meditation breath (~1 s full cycle).
    let period = 960u32.max(2);
    let half = period / 2;
    let mut spent: u32 = 0;
    const TICK: u32 = 44;

    while spent < total_ms {
        let cycle_t = spent % period;
        let phase_u16: u16 = if cycle_t < half {
            ((cycle_t as u32 * 256 / half) as u16).min(256)
        } else {
            (((period - cycle_t) as u32 * 256 / half) as u16).min(256)
        };
        let p = phase_u16 as u32;
        let br = (78u32 + p * 132 / 256).min(210) as u8;

        let mut frame = [RGB8::new(0, 0, 0); crate::constants::LED_COUNT];
        for (i, px) in frame.iter_mut().enumerate() {
            // Slight wave around the ring — in-game green energy ring feel.
            let wave = ((i as u32).wrapping_mul(28).wrapping_add(spent / 18)) % 256;
            let blend = (p.saturating_add(wave) / 2).min(255);
            let r = (6u32 + blend as u32 * 22 / 256).min(255) as u8;
            let g = (32u32 + blend as u32 * 188 / 256).min(255) as u8;
            let b = (10u32 + blend as u32 * 38 / 256).min(255) as u8;
            *px = RGB8::new(r, g, b);
        }
        write_frame(led, &frame, br);

        let chunk = TICK.min(total_ms - spent);
        blocking_ms_drain_rx(delay, rx_drain, acc, chunk);
        spent += chunk;
    }
    clear_leds(led);
}

// ============================================================================
// Shaco effects
// ============================================================================

/// Shaco **Deceive (Q)** — gradual vanish → dim purple "ghost" ambient → reappear.
/// Duration = invisibility duration (~3.5 s).
pub fn run_shaco_deceive<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(800);

    // 1) Vanish: bright purple burst → gradual fade (slipping out of sight).
    if run_flash(led, delay, rx_drain, acc, 210, 70, 240, 255, 85, 25, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 145, 40, 175, 200, 60, 22, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 90, 25, 115, 130, 55, 22, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 45, 12, 60, 70, 50, 25, 1) {
        clear_leds(led);
        return true;
    }

    let vanish_ms: u32 = 350;
    let reappear_ms: u32 = 280;
    let invisible_ms = total_ms.saturating_sub(vanish_ms + reappear_ms);

    // 2) Invisible ambient: very dim purple (ghost feel). Single frame + long wait.
    if invisible_ms > 0 {
        let dim_frame = [RGB8::new(20, 6, 28); crate::constants::LED_COUNT];
        write_frame(led, &dim_frame, 30);
        if interruptible_ms(delay, rx_drain, acc, invisible_ms) {
            clear_leds(led);
            return true;
        }
    }

    // 3) Reappear: gradual glow-back "I'm here" feel.
    if run_flash(led, delay, rx_drain, acc, 55, 15, 75, 85, 50, 25, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 115, 35, 145, 165, 55, 25, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 200, 70, 240, 245, 70, 30, 1) {
        clear_leds(led);
        return true;
    }

    clear_leds(led);
    false
}

/// Shaco **Jack In The Box (W)** — clown colors wind-up → big "POP!" → fake laugh.
/// Total ~1.1 s (box deploy animation).
pub fn run_shaco_jack_in_box<W, F>(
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
    acc.reset_line_buffer_only();

    // 1) Wind-up: 5 clown colors in a fast sequence (~500 ms).
    const WIND_UP: [(u8, u8, u8); 5] = [
        (255, 220, 50),  // yellow
        (240, 50, 60),   // red
        (50, 230, 100),  // green
        (200, 100, 240), // purple
        (255, 150, 40),  // orange
    ];
    for &(r, g, b) in WIND_UP.iter() {
        if run_flash(led, delay, rx_drain, acc, r, g, b, 245, 65, 35, 1) {
            clear_leds(led);
            return true;
        }
    }

    // 2) POP! Big white burst (~210 ms).
    if run_flash(led, delay, rx_drain, acc, 255, 255, 255, 255, 130, 80, 1) {
        clear_leds(led);
        return true;
    }

    // 3) Fake clown laugh: red ↔ green fast alternation (~250 ms).
    if run_flash(led, delay, rx_drain, acc, 250, 40, 50, 245, 70, 50, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 45, 240, 90, 245, 70, 55, 1) {
        clear_leds(led);
        return true;
    }

    clear_leds(led);
    false
}

/// Shaco **Two-Shiv Poison (E)** — fast green dagger flash + sustained poison pulse.
/// Duration = poison slow duration (~2.5 s).
pub fn run_shaco_two_shiv<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(500);

    // 1) Dagger throw: fast bright green-yellow flash (~220 ms).
    if run_flash(led, delay, rx_drain, acc, 140, 255, 60, 250, 70, 45, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 200, 255, 80, 240, 55, 50, 1) {
        clear_leds(led);
        return true;
    }

    let dagger_ms: u32 = 220;
    let poison_ms = total_ms.saturating_sub(dagger_ms);

    // 2) Toxic glow: poison pulse (oscillation between bright ↔ dark green).
    const HALF_PERIOD: u32 = 220;
    let mut spent: u32 = 0;
    let mut toggle = false;
    while spent < poison_ms {
        let chunk = HALF_PERIOD.min(poison_ms - spent);
        let (r, g, b, br) = if toggle {
            (60, 175, 40, 145)
        } else {
            (110, 235, 70, 195)
        };
        let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
        write_frame(led, &frame, br);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led);
            return true;
        }
        spent += chunk;
        toggle = !toggle;
    }

    clear_leds(led);
    false
}

/// Shaco **Hallucinate (R)** — big split flash → Shaco ↔ clone alternation → fade.
/// Duration = clone lifetime (~18 s). Real Shaco (red-purple) and fake clone (gray-blue) alternate.
pub fn run_shaco_hallucinate<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(1000);

    // 1) Cast: bright split purple (clone spawning, ~220 ms).
    let cast_frame = [RGB8::new(180, 60, 220); crate::constants::LED_COUNT];
    write_frame(led, &cast_frame, 250);
    if interruptible_ms(delay, rx_drain, acc, 220) {
        clear_leds(led);
        return true;
    }

    let cast_ms: u32 = 220;
    let end_fade_ms: u32 = 250;
    let sustain_ms = total_ms.saturating_sub(cast_ms + end_fade_ms);

    // 2) Sustain: Shaco ↔ clone alternation (real vs phantom, ~700 ms period).
    let shaco_frame = [RGB8::new(160, 35, 110); crate::constants::LED_COUNT];
    let clone_frame = [RGB8::new(55, 80, 150); crate::constants::LED_COUNT];
    const HALF_PERIOD: u32 = 340;
    let mut spent: u32 = 0;
    let mut toggle = false;
    while spent < sustain_ms {
        let chunk = HALF_PERIOD.min(sustain_ms - spent);
        let (frame, br) = if toggle {
            (&clone_frame, 145)
        } else {
            (&shaco_frame, 180)
        };
        write_frame(led, frame, br);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led);
            return true;
        }
        spent += chunk;
        toggle = !toggle;
    }

    // 3) End fade: pale purple fade-out.
    let fade_frame = [RGB8::new(30, 10, 40); crate::constants::LED_COUNT];
    write_frame(led, &fade_frame, 50);
    if interruptible_ms(delay, rx_drain, acc, end_fade_ms) {
        clear_leds(led);
        return true;
    }

    clear_leds(led);
    false
}

// ============================================================================
// Shared helper: breathing / pulsing color effect
// ============================================================================

#[inline]
fn lerp_u8(a: u8, b: u8, t: u32) -> u8 {
    let a = a as u32;
    let b = b as u32;
    let t = t.min(255);
    ((a * (255 - t) + b * t) / 255).min(255) as u8
}

/// Ring oscillating between low↔high color+brightness — for many champions' sustained effects
/// (Lux W shield, Lux E singularity, Ahri W foxfire, Jinx E chompers, Thresh W lantern, etc.).
fn run_breathing<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
    color_low: (u8, u8, u8),
    br_low: u8,
    color_high: (u8, u8, u8),
    br_high: u8,
    period_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(1);
    let period = period_ms.max(40);
    let half = period / 2;
    let mut spent: u32 = 0;
    const TICK: u32 = 35;

    while spent < total_ms {
        let cycle_t = spent % period;
        let phase: u32 = if cycle_t < half {
            cycle_t * 256 / half
        } else {
            (period - cycle_t) * 256 / half
        };
        let phase = phase.min(255);
        let r = lerp_u8(color_low.0, color_high.0, phase);
        let g = lerp_u8(color_low.1, color_high.1, phase);
        let b = lerp_u8(color_low.2, color_high.2, phase);
        let br = lerp_u8(br_low, br_high, phase);
        let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
        write_frame(led, &frame, br);

        let chunk = TICK.min(total_ms - spent);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led);
            return true;
        }
        spent += chunk;
    }
    clear_leds(led);
    false
}

/// Yasuo **Steel Tempest (Q)** — 3 rising cyan-white slash flashes (stack cadence).
pub fn run_yasuo_steel_tempest<W, F>(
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
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 160, 210, 255, 240, 70, 40, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 200, 235, 255, 255, 90, 45, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 240, 250, 255, 255, 110, 50, 1) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Yasuo **Wind Wall (W)** — teal translucent barrier hold.
pub fn run_yasuo_wind_wall<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 60, 200, 210, 250, 100, 50, 1) {
        clear_leds(led);
        return true;
    }
    let sustain = total_ms.saturating_sub(140);
    run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        sustain,
        (15, 90, 110),
        120,
        (90, 210, 220),
        220,
        750,
    )
}

/// Yasuo **Sweeping Blade (E)** — fast steel dash with cyan aftertrail.
pub fn run_yasuo_sweeping_blade<W, F>(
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
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 200, 210, 220, 255, 100, 45, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 120, 200, 230, 220, 70, 35, 1) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Yasuo **Last Breath (R)** — grey lift → white cyclone peak → cyan fade.
pub fn run_yasuo_last_breath<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_solid(led, delay, rx_drain, acc, 80, 90, 100, 140, 120) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 200, 220, 230, 220, 100) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 255, 255, 255, 255, 120, 55, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 180, 230, 255, 240, 90, 45, 1) {
        clear_leds(led);
        return true;
    }
    let sustain = total_ms.saturating_sub(400);
    run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        sustain,
        (40, 120, 150),
        100,
        (160, 220, 255),
        200,
        500,
    )
}

// ============================================================================
// Zed effects (shadow assassin — crimson shuriken / void shadow / death mark)
// ============================================================================

/// Zed **Razor Shuriken (Q)** — three crimson blade flashes (fan of shurikens).
pub fn run_zed_shuriken<W, F>(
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
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 255, 45, 55, 255, 55, 35, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 220, 25, 40, 245, 50, 30, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 255, 70, 80, 240, 65, 40, 1) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Zed **Living Shadow (W)** — void purple shadow pulse + cyan swap blink.
pub fn run_zed_living_shadow<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 70, 20, 90, 250, 90, 45, 1) {
        clear_leds(led);
        return true;
    }
    let sustain = total_ms.saturating_sub(200);
    if run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        sustain,
        (25, 8, 45),
        90,
        (120, 40, 170),
        210,
        700,
    ) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 60, 210, 220, 255, 80, 40, 1) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Zed **Shadow Slash (E)** — fast crimson ring slash.
pub fn run_zed_shadow_slash<W, F>(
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
    acc.reset_line_buffer_only();
    if run_solid(led, delay, rx_drain, acc, 255, 35, 50, 255, 90) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 200, 20, 35, 220, 70) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 120, 10, 20, 140, 50) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Zed **Death Mark (R)** — dark void → blood-red pop.
pub fn run_zed_death_mark<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_solid(led, delay, rx_drain, acc, 40, 10, 25, 150, 200) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 80, 15, 35, 180, 180) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 255, 20, 45, 255, 130, 60, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 200, 10, 30, 240, 100, 50, 1) {
        clear_leds(led);
        return true;
    }
    let sustain = total_ms.saturating_sub(700);
    run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        sustain,
        (60, 8, 20),
        100,
        (180, 25, 40),
        200,
        450,
    )
}

// ============================================================================
// Teemo effects — each slot has a distinct color identity:
//   Q white/lavender blind | W dark-blue stealth | E acid poison | R brown/red mushroom
// ============================================================================

/// Teemo **Blinding Dart (Q)** — harsh white blind → lavender afterimage (no green).
pub fn run_teemo_blinding_dart<W, F>(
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
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 255, 255, 255, 255, 120, 60, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 230, 210, 255, 245, 85, 50, 1) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 170, 120, 230, 200, 250) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 90, 50, 140, 110, 180) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Teemo **Move Quick (W)** — brief sprint flash → fade into **dark-blue stealth** ambient.
pub fn run_teemo_move_quick<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(1500);

    // Scout burst — then slip into brush.
    if run_flash(led, delay, rx_drain, acc, 160, 210, 255, 240, 70, 35, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 70, 120, 200, 190, 55, 30, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 35, 65, 150, 150, 50, 28, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 18, 35, 95, 110, 48, 28, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 8, 14, 50, 70, 45, 30, 1) {
        clear_leds(led);
        return true;
    }

    const VANISH_MS: u32 = 420;
    const REAPPEAR_MS: u32 = 260;
    let stealth_ms = total_ms.saturating_sub(VANISH_MS + REAPPEAR_MS);

    // **Stealth active** — deep navy pulse (clearly "you are hidden", not off).
    if stealth_ms > 0 {
        if run_breathing(
            led,
            delay,
            rx_drain,
            acc,
            stealth_ms,
            (6, 10, 42),
            28,
            (22, 38, 105),
            58,
            950,
        ) {
            clear_leds(led);
            return true;
        }
    }

    // Step out of stealth — soft blue glint.
    if run_flash(led, delay, rx_drain, acc, 14, 28, 75, 80, 50, 30, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 40, 70, 150, 150, 55, 30, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 90, 140, 210, 180, 50, 35, 1) {
        clear_leds(led);
        return true;
    }

    clear_leds(led);
    false
}

/// Teemo **Toxic Shot (E)** — acid chartreuse ↔ deep violet poison drips.
pub fn run_teemo_toxic_shot<W, F>(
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
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 200, 255, 40, 255, 75, 40, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 110, 60, 180, 240, 70, 45, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 180, 255, 30, 250, 70, 45, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 90, 40, 150, 220, 65, 50, 1) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 140, 230, 25, 160, 200) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Teemo **Noxious Trap (R)** — earthy brown stem → cherry-red cap → amber spore haze.
pub fn run_teemo_noxious_trap<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    use crate::constants::LED_COUNT;
    use crate::timing::{blocking_ms, blocking_ms_drain_rx};

    acc.reset_line_buffer_only();
    // Opening plant burst is non-preemptible — AA `A` blips were cutting R before any visible flash.
    let brown = [RGB8::new(110, 70, 35); LED_COUNT];
    write_frame(led, &brown, 240);
    blocking_ms(delay, 95);
    let red = [RGB8::new(255, 40, 55); LED_COUNT];
    write_frame(led, &red, 255);
    blocking_ms(delay, 110);
    let stem = [RGB8::new(220, 30, 45); LED_COUNT];
    write_frame(led, &stem, 245);
    blocking_ms_drain_rx(delay, rx_drain, acc, 280);
    let spore = [RGB8::new(255, 140, 50); LED_COUNT];
    write_frame(led, &spore, 240);
    blocking_ms(delay, 80);

    let sustain = total_ms.saturating_sub(750);
    if sustain == 0 {
        clear_leds(led);
        return false;
    }
    if run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        sustain,
        (70, 35, 12),
        90,
        (200, 100, 35),
        175,
        700,
    ) {
        return true;
    }
    false
}

// ============================================================================
// Anivia effects — distinct ice identity per slot:
//   Q pale frost burst | W silver crystal wall | E electric blue spike | R blizzard storm
// ============================================================================

/// Anivia **Flash Frost (Q)** — pale ice orb → white-cyan shatter.
pub fn run_anivia_flash_frost<W, F>(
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
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 160, 220, 255, 230, 55, 35, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 210, 240, 255, 245, 65, 38, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 255, 255, 255, 255, 90, 45, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 140, 210, 255, 240, 70, 40, 1) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 90, 170, 230, 160, 200) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Anivia **Crystallize (W)** — silver ice-wall barrier pulse.
pub fn run_anivia_crystallize<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 230, 240, 250, 250, 100, 50, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 200, 215, 230, 230, 85, 45, 1) {
        clear_leds(led);
        return true;
    }
    let sustain = total_ms.saturating_sub(200);
    run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        sustain,
        (120, 135, 155),
        100,
        (215, 228, 245),
        220,
        780,
    )
}

/// Anivia **Frostbite (E)** — sharp electric-blue ice spike (not white like Q).
pub fn run_anivia_frostbite<W, F>(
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
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 40, 140, 255, 255, 75, 40, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 25, 100, 230, 245, 70, 38, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 60, 170, 255, 240, 65, 40, 1) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 20, 70, 180, 150, 180) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Anivia **Glacial Storm (R)** — deep blizzard swirl (navy ↔ snow white).
pub fn run_anivia_glacial_storm<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 255, 255, 255, 240, 80, 45, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 180, 220, 255, 230, 70, 40, 1) {
        clear_leds(led);
        return true;
    }
    let sustain = total_ms.saturating_sub(180);
    run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        sustain,
        (18, 45, 100),
        95,
        (195, 225, 255),
        210,
        520,
    )
}

// ============================================================================
// Lux effects (light mage — yellow/gold/cyan/white)
// ============================================================================

/// Lux **Light Binding (Q)** — 2 sharp gold flashes + bright root hold + fade. ~1.5 s.
pub fn run_lux_light_binding<W, F>(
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
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 255, 240, 90, 255, 80, 50, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 255, 220, 70, 250, 70, 45, 1) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 255, 200, 50, 230, 800) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 130, 95, 25, 110, 300) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Lux **Prismatic Barrier (W)** — cast flash + breathing gold shield. ~3 s.
pub fn run_lux_prismatic_barrier<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 255, 250, 200, 255, 100, 50, 1) {
        clear_leds(led);
        return true;
    }
    let sustain = total_ms.saturating_sub(150);
    run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        sustain,
        (180, 130, 30),
        130,
        (255, 220, 80),
        240,
        600,
    )
}

/// Lux **Lucent Singularity (E)** — cast flash + breathing cyan-teal singularity. ~5 s.
pub fn run_lux_singularity<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 120, 220, 255, 245, 80, 50, 1) {
        clear_leds(led);
        return true;
    }
    let sustain = total_ms.saturating_sub(130);
    run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        sustain,
        (20, 80, 130),
        90,
        (90, 200, 255),
        220,
        800,
    )
}

/// Lux **Final Spark (R)** — white burst → gold peak → fade. ~1 s.
pub fn run_lux_final_spark<W, F>(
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
    acc.reset_line_buffer_only();
    if run_solid(led, delay, rx_drain, acc, 255, 255, 220, 255, 180) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 255, 230, 90, 250, 350) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 200, 160, 50, 180, 250) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 80, 60, 20, 80, 200) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

// ============================================================================
// Jinx effects (chaotic ADC — pink/orange/explosion)
// ============================================================================

/// Jinx **Switcheroo (Q)** — fast pink-orange burst (minigun). ~0.8 s.
pub fn run_jinx_switcheroo<W, F>(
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
    acc.reset_line_buffer_only();
    // 3 pink + 3 orange bursts.
    if run_flash(led, delay, rx_drain, acc, 255, 70, 180, 250, 45, 30, 3) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 255, 130, 50, 250, 45, 30, 3) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 180, 60, 130, 160, 180) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Jinx **Zap! (W)** — long-range blue-purple shock. ~0.6 s.
pub fn run_jinx_zap<W, F>(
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
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 200, 150, 255, 255, 80, 40, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 130, 90, 220, 220, 60, 40, 1) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 60, 40, 130, 110, 200) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 20, 15, 60, 50, 150) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Jinx **Flame Chompers (E)** — pink-orange biting teeth. ~1.5 s.
pub fn run_jinx_chompers<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 255, 80, 60, 250, 90, 60, 1) {
        clear_leds(led);
        return true;
    }
    let sustain = total_ms.saturating_sub(150);
    run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        sustain,
        (180, 50, 30),
        130,
        (255, 100, 40),
        230,
        400,
    )
}

/// Jinx **Super Mega Death Rocket (R)** — flight, peak, explosion, smoke. ~2 s.
pub fn run_jinx_rocket<W, F>(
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
    acc.reset_line_buffer_only();
    // Rocket lifting off: purplish purple → orange peak.
    if run_solid(led, delay, rx_drain, acc, 80, 30, 150, 130, 200) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 200, 100, 50, 220, 350) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 255, 200, 80, 250, 200) {
        clear_leds(led);
        return true;
    }
    // Explosion!
    if run_flash(led, delay, rx_drain, acc, 255, 255, 220, 255, 80, 50, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 255, 150, 50, 250, 60, 50, 3) {
        clear_leds(led);
        return true;
    }
    // Smoke.
    if run_solid(led, delay, rx_drain, acc, 180, 80, 30, 180, 250) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 80, 40, 15, 90, 250) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

// ============================================================================
// Ahri effects (charm mage — pink/magenta/white)
// ============================================================================

/// Ahri **Orb of Deception (Q)** — pink orb out + back + trail. ~1.2 s.
pub fn run_ahri_orb<W, F>(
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
    acc.reset_line_buffer_only();
    // Orb launch (bright pink).
    if run_flash(led, delay, rx_drain, acc, 255, 80, 200, 255, 90, 50, 1) {
        clear_leds(led);
        return true;
    }
    // Orb outbound.
    if run_solid(led, delay, rx_drain, acc, 200, 60, 160, 180, 300) {
        clear_leds(led);
        return true;
    }
    // Orb return (bluish).
    if run_solid(led, delay, rx_drain, acc, 180, 100, 200, 170, 300) {
        clear_leds(led);
        return true;
    }
    // Return hit.
    if run_flash(led, delay, rx_drain, acc, 255, 80, 200, 250, 70, 50, 1) {
        clear_leds(led);
        return true;
    }
    // Fade.
    if run_solid(led, delay, rx_drain, acc, 80, 30, 80, 80, 250) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Ahri **Fox-Fire (W)** — 3 orbiting flames (breathing white-blue). ~3 s.
pub fn run_ahri_foxfire<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 180, 200, 255, 240, 80, 50, 1) {
        clear_leds(led);
        return true;
    }
    let sustain = total_ms.saturating_sub(130);
    run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        sustain,
        (60, 100, 180),
        110,
        (200, 230, 255),
        235,
        600,
    )
}

/// Ahri **Charm (E)** — pink heart pull. ~1.5 s.
pub fn run_ahri_charm<W, F>(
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
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 255, 100, 200, 255, 110, 60, 1) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 255, 80, 180, 230, 400) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 255, 130, 220, 250, 80, 60, 2) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 80, 30, 80, 90, 250) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Ahri **Spirit Rush (R)** — 3 dash windows (long breathing pink-white). ~7 s.
pub fn run_ahri_spirit_rush<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        total_ms,
        (80, 50, 100),
        100,
        (255, 150, 220),
        245,
        700,
    )
}

// ============================================================================
// Ezreal effects (arcane archer — blue/cyan/gold)
// ============================================================================

/// Ezreal **Mystic Shot (Q)** — fast blue bolt. ~0.5 s.
pub fn run_ezreal_mystic_shot<W, F>(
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
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 80, 200, 255, 255, 75, 45, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 180, 230, 255, 245, 55, 40, 1) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 30, 100, 180, 140, 150) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Ezreal **Essence Flux (W)** — gold mark + breathing gold hold. ~3.5 s.
pub fn run_ezreal_essence_flux<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 255, 220, 80, 250, 100, 60, 1) {
        clear_leds(led);
        return true;
    }
    let sustain = total_ms.saturating_sub(160);
    run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        sustain,
        (130, 100, 30),
        100,
        (255, 220, 80),
        220,
        800,
    )
}

/// Ezreal **Arcane Shift (E)** — fast cyan blink. ~0.4 s.
pub fn run_ezreal_arcane_shift<W, F>(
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
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 120, 240, 255, 255, 60, 35, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 200, 250, 255, 245, 50, 35, 1) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 30, 100, 180, 130, 130) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Ezreal **Trueshot Barrage (R)** — giant white burst + blue peak + fade. ~1.5 s.
pub fn run_ezreal_trueshot<W, F>(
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
    acc.reset_line_buffer_only();
    if run_solid(led, delay, rx_drain, acc, 255, 255, 255, 255, 150) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 80, 200, 255, 250, 300) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 40, 130, 220, 200, 400) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 150, 220, 255, 240, 200) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 20, 80, 150, 120, 300) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 8, 30, 60, 50, 150) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

// ============================================================================
// Thresh effects (soul warden — green flame)
// ============================================================================

/// Thresh **Death Sentence (Q)** — green hook throw + return. ~1.75 s.
pub fn run_thresh_hook<W, F>(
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
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 80, 255, 130, 250, 120, 70, 1) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 60, 200, 100, 180, 500) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 40, 150, 80, 130, 500) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 20, 80, 50, 80, 300) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 8, 30, 20, 40, 250) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Thresh **Dark Passage (W)** — green lantern sustained light. ~6 s.
pub fn run_thresh_lantern<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 180, 255, 180, 255, 130, 70, 1) {
        clear_leds(led);
        return true;
    }
    let sustain = total_ms.saturating_sub(200);
    run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        sustain,
        (30, 130, 60),
        100,
        (100, 220, 130),
        220,
        1000,
    )
}

/// Thresh **Flay (E)** — green sweep strike. ~1 s.
pub fn run_thresh_flay<W, F>(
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
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 80, 230, 100, 250, 100, 60, 1) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 60, 180, 80, 200, 400) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 30, 120, 50, 130, 250) {
        clear_leds(led);
        return true;
    }
    if run_solid(led, delay, rx_drain, acc, 15, 60, 25, 70, 200) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// Thresh **The Box (R)** — green soul prison (bright breathing walls). ~4 s.
pub fn run_thresh_box<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 180, 255, 180, 255, 130, 70, 1) {
        clear_leds(led);
        return true;
    }
    let sustain = total_ms.saturating_sub(200);
    run_breathing(
        led,
        delay,
        rx_drain,
        acc,
        sustain,
        (20, 110, 60),
        110,
        (80, 220, 120),
        240,
        700,
    )
}

// ============================================================================
// Themed palette + 4 motion types:
//   Q = instant sharp strike (entire ring same, short flash)
//   W = slow smooth breath (gentle pulse, sustained)
//   E = comet running around the ring (orbit motion)
//   R = dim build → climax → hard square-wave pulse
//
// Each slot has its OWN color pair (q_a/q_b, w_a/w_b, …) → Annie Q red,
// W gold, E orange, R burgundy — distinct per-slot color identity.
// ============================================================================

#[derive(Clone, Copy)]
pub struct ThemePalette {
    /// Q (instant strike) — peak flash + afterglow.
    pub q_a: (u8, u8, u8),
    pub q_b: (u8, u8, u8),
    /// W (slow breath) — high peak + low color at trough.
    pub w_a: (u8, u8, u8),
    pub w_b: (u8, u8, u8),
    /// E (running comet) — head + trail color.
    pub e_a: (u8, u8, u8),
    pub e_b: (u8, u8, u8),
    /// R (climax + hard pulse) — climax peak + pulse off-phase.
    pub r_a: (u8, u8, u8),
    pub r_b: (u8, u8, u8),
}

// ── Character-specific palettes: each champion's Q/W/E/R uses lore-appropriate
// ── 4 separate color groups.

/// Annie — Q pure fireball (red), W cone flame (gold), E Molten Shield (orange), R Tibbers (burgundy).
pub const PALETTE_ANNIE: ThemePalette = ThemePalette {
    q_a: (255, 50, 20),
    q_b: (130, 30, 10), // Disintegrate red
    w_a: (255, 200, 50),
    w_b: (170, 110, 20), // Incinerate gold
    e_a: (255, 140, 30),
    e_b: (110, 50, 10), // Molten Shield orange
    r_a: (200, 50, 80),
    r_b: (80, 20, 40), // Tibbers burgundy
};

/// Brand — Q single-target orange, W AOE burst yellow, E spread amber, R chain hellfire red.
pub const PALETTE_BRAND: ThemePalette = ThemePalette {
    q_a: (255, 90, 0),
    q_b: (140, 50, 0), // Sear orange
    w_a: (255, 230, 60),
    w_b: (160, 130, 20), // Pillar of Flame yellow
    e_a: (255, 160, 40),
    e_b: (130, 70, 15), // Conflagration amber
    r_a: (255, 30, 30),
    r_b: (110, 10, 20), // Pyroclasm red
};

/// Veigar — Q purple projectile, W dark blue-purple meteor, E pink-purple cage, R violet nuke.
pub const PALETTE_VEIGAR: ThemePalette = ThemePalette {
    q_a: (170, 40, 230),
    q_b: (60, 15, 100), // Baleful Strike purple
    w_a: (100, 30, 200),
    w_b: (30, 5, 70), // Dark Matter blue-purple
    e_a: (210, 100, 240),
    e_b: (90, 30, 130), // Event Horizon pink-purple
    r_a: (220, 60, 250),
    r_b: (80, 20, 130), // Primordial Burst violet
};

/// Ashe — Q steroid light blue, W cone pinkish-blue, E scout silver, R big arrow deep blue.
pub const PALETTE_ASHE: ThemePalette = ThemePalette {
    q_a: (150, 220, 255),
    q_b: (50, 100, 170), // Ranger's Focus light blue
    w_a: (200, 230, 255),
    w_b: (90, 130, 180), // Volley pinkish-blue
    e_a: (220, 230, 240),
    e_b: (90, 100, 130), // Hawkshot silver
    r_a: (60, 130, 255),
    r_b: (15, 40, 110), // Crystal Arrow deep blue
};

/// Caitlyn — Q charged shot gold, W trap brown, E net cream, R pure white laser.
pub const PALETTE_CAITLYN: ThemePalette = ThemePalette {
    q_a: (255, 220, 80),
    q_b: (140, 100, 20), // Piltover Peacemaker gold
    w_a: (190, 130, 50),
    w_b: (90, 50, 15), // Yordle Snap Trap brown
    e_a: (255, 240, 200),
    e_b: (140, 110, 60), // 90 Caliber Net cream
    r_a: (255, 255, 255),
    r_b: (130, 130, 110), // Ace in the Hole white
};

/// Vayne — Q dash silver-pink, W silver bolts silver, E condemn dark purple, R Final Hour pink-violet.
pub const PALETTE_VAYNE: ThemePalette = ThemePalette {
    q_a: (220, 180, 230),
    q_b: (90, 60, 110), // Tumble silver-pink
    w_a: (200, 200, 220),
    w_b: (80, 80, 100), // Silver Bolts silver
    e_a: (130, 50, 180),
    e_b: (40, 15, 70), // Condemn purple
    r_a: (200, 40, 150),
    r_b: (90, 15, 70), // Final Hour pink-violet
};

/// Diana — Q crescent silver-blue, W shield orb white, E lunar rush pure blue, R Moonfall moon-silver.
pub const PALETTE_DIANA: ThemePalette = ThemePalette {
    q_a: (180, 220, 255),
    q_b: (60, 100, 170), // Crescent Strike silver-blue
    w_a: (240, 240, 255),
    w_b: (110, 110, 180), // Pale Cascade white orb
    e_a: (80, 150, 255),
    e_b: (20, 50, 130), // Lunar Rush pure blue
    r_a: (200, 220, 255),
    r_b: (80, 110, 200), // Moonfall moon-silver
};

/// Morgana — Q root dark purple, W shadow DOT purple-red, E Black Shield violet, R Soul Shackles bloody magenta.
pub const PALETTE_MORGANA: ThemePalette = ThemePalette {
    q_a: (150, 30, 130),
    q_b: (60, 10, 50), // Dark Binding dark purple
    w_a: (180, 50, 80),
    w_b: (70, 15, 30), // Tormented Shadow purple-red
    e_a: (110, 30, 90),
    e_b: (30, 5, 25), // Black Shield blackish violet
    r_a: (220, 60, 130),
    r_b: (90, 15, 50), // Soul Shackles magenta
};

/// Sona — Q attack hymn gold, W heal white-green, E speed blue, R Crescendo purple-gold.
pub const PALETTE_SONA: ThemePalette = ThemePalette {
    q_a: (255, 220, 80),
    q_b: (140, 110, 30), // Hymn of Valor gold
    w_a: (220, 255, 220),
    w_b: (90, 140, 90), // Aria heal white-green
    e_a: (130, 200, 255),
    e_b: (40, 90, 170), // Celerity blue
    r_a: (200, 130, 255),
    r_b: (80, 30, 130), // Crescendo purple-gold
};

/// Janna — Q tornado dark blue, W Zephyr cyan-green, E Eye of Storm gold-green, R Monsoon pure white.
pub const PALETTE_JANNA: ThemePalette = ThemePalette {
    q_a: (100, 180, 255),
    q_b: (30, 70, 150), // Howling Gale dark blue
    w_a: (180, 240, 230),
    w_b: (50, 130, 130), // Zephyr cyan-green
    e_a: (220, 255, 180),
    e_b: (90, 130, 70), // Eye of Storm gold-green
    r_a: (240, 250, 255),
    r_b: (110, 150, 180), // Monsoon white
};

/// Lulu — Q twin beam pink-purple, W polymorph green-pink, E Pix turquoise, R Wild Growth magenta.
pub const PALETTE_LULU: ThemePalette = ThemePalette {
    q_a: (240, 130, 230),
    q_b: (110, 40, 130), // Glitterlance pink-purple
    w_a: (180, 240, 130),
    w_b: (70, 130, 50), // Whimsy green-pink
    e_a: (130, 230, 230),
    e_b: (40, 110, 130), // Help Pix turquoise
    r_a: (240, 100, 200),
    r_b: (110, 30, 90), // Wild Growth magenta
};

/// Garen — Q golden strike, W armor steel, E spinning steel, R Demacian justice gold-green.
pub const PALETTE_GAREN: ThemePalette = ThemePalette {
    q_a: (255, 210, 70),
    q_b: (140, 100, 20),
    w_a: (170, 180, 190),
    w_b: (60, 70, 80),
    e_a: (210, 215, 225),
    e_b: (80, 85, 100),
    r_a: (255, 230, 90),
    r_b: (50, 140, 40),
};

/// Darius — Q axe crimson, W cripple rust, E pull grey-red, R Noxian guillotine deep red.
pub const PALETTE_DARIUS: ThemePalette = ThemePalette {
    q_a: (220, 40, 50),
    q_b: (90, 15, 20),
    w_a: (160, 80, 50),
    w_b: (60, 30, 15),
    e_a: (140, 50, 55),
    e_b: (50, 15, 20),
    r_a: (255, 25, 35),
    r_b: (100, 8, 12),
};

/// Jhin — Q bounce crimson, W long shot magenta, E lotus trap purple, R curtain call white-red.
pub const PALETTE_JHIN: ThemePalette = ThemePalette {
    q_a: (255, 80, 90),
    q_b: (130, 30, 40),
    w_a: (240, 120, 180),
    w_b: (100, 40, 80),
    e_a: (180, 60, 200),
    e_b: (70, 20, 90),
    r_a: (255, 240, 240),
    r_b: (200, 50, 60),
};

/// Warwick — Q blood hunt red-purple, W howl amber, E lunge crimson, R suppress dark blood.
pub const PALETTE_WARWICK: ThemePalette = ThemePalette {
    q_a: (220, 50, 90),
    q_b: (90, 15, 40),
    w_a: (255, 170, 60),
    w_b: (140, 80, 20),
    e_a: (255, 60, 70),
    e_b: (110, 20, 25),
    r_a: (160, 20, 80),
    r_b: (50, 5, 30),
};

/// Karma — Q spirit bolt green-gold, W focus bond white-green, E shield teal, R mantra radiant white.
pub const PALETTE_KARMA: ThemePalette = ThemePalette {
    q_a: (180, 255, 120),
    q_b: (60, 140, 40),
    w_a: (240, 255, 230),
    w_b: (90, 150, 100),
    e_a: (120, 230, 210),
    e_b: (40, 110, 90),
    r_a: (255, 255, 240),
    r_b: (160, 200, 140),
};

/// Q (instant sharp strike) — ONE sharp flash + short dim afterglow. ~230 ms.
/// Uses only **q_a/q_b** (separate color group per slot).
pub fn run_themed_q<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    p: ThemePalette,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(
        led, delay, rx_drain, acc, p.q_a.0, p.q_a.1, p.q_a.2, 255, 90, 40, 1,
    ) {
        clear_leds(led);
        return true;
    }
    if run_flash(
        led, delay, rx_drain, acc, p.q_b.0, p.q_b.1, p.q_b.2, 200, 50, 30, 1,
    ) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    false
}

/// W (slow smooth breath) — cast flash + long soft sine. Gentle shield/buff feel.
/// Uses only **w_a/w_b**.
pub fn run_themed_w<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    p: ThemePalette,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(
        led, delay, rx_drain, acc, p.w_a.0, p.w_a.1, p.w_a.2, 250, 100, 50, 1,
    ) {
        clear_leds(led);
        return true;
    }
    let sustain = total_ms.saturating_sub(150);
    // Slow (900 ms), soft w_b (low) ↔ w_a (high) transition.
    run_breathing(
        led, delay, rx_drain, acc, sustain, p.w_b, 95, p.w_a, 225, 900,
    )
}

/// E (comet running around ring) — head + 3-LED fading trail, ~1.4 laps.
/// Uses only **e_a/e_b** (head a, trail gradient from b toward black).
pub fn run_themed_e<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    p: ThemePalette,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let led_count = crate::constants::LED_COUNT;
    let total_ms: u32 = 420;
    const STEP_MS: u32 = 30;
    let mut spent: u32 = 0;

    // Trail color gradient from b to black (3 steps): full-b, half-b, quarter-b.
    let half_b = (p.e_b.0 / 2, p.e_b.1 / 2, p.e_b.2 / 2);
    let quarter_b = (p.e_b.0 / 4, p.e_b.1 / 4, p.e_b.2 / 4);

    while spent < total_ms {
        let pos = ((spent / STEP_MS) as usize) % led_count;
        let mut frame = [RGB8::new(0, 0, 0); crate::constants::LED_COUNT];
        for i in 0..led_count {
            let dist = (i + led_count - pos) % led_count;
            frame[i] = match dist {
                0 => RGB8::new(p.e_a.0, p.e_a.1, p.e_a.2), // head: bright
                1 => RGB8::new(p.e_b.0, p.e_b.1, p.e_b.2), // trail-1: dark tone
                2 => RGB8::new(half_b.0, half_b.1, half_b.2), // trail-2: half dim
                3 => RGB8::new(quarter_b.0, quarter_b.1, quarter_b.2), // trail-3: very dim
                _ => RGB8::new(0, 0, 0),
            };
        }
        write_frame(led, &frame, 240);
        let chunk = STEP_MS.min(total_ms - spent);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led);
            return true;
        }
        spent += chunk;
    }
    clear_leds(led);
    false
}

/// R (dramatic burst + hard square-wave pulse) — pre-burst dim → climax → sharp pulse.
/// Uses only **r_a/r_b**.
pub fn run_themed_r<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    p: ThemePalette,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // Pre-burst: dim build with a dimmer half of r_b.
    let r_b_dim = (p.r_b.0 / 2, p.r_b.1 / 2, p.r_b.2 / 2);
    if run_solid(
        led, delay, rx_drain, acc, r_b_dim.0, r_b_dim.1, r_b_dim.2, 110, 140,
    ) {
        clear_leds(led);
        return true;
    }
    if run_solid(
        led, delay, rx_drain, acc, p.r_b.0, p.r_b.1, p.r_b.2, 170, 90,
    ) {
        clear_leds(led);
        return true;
    }
    // Climax: r_a peak flash.
    if run_solid(
        led, delay, rx_drain, acc, p.r_a.0, p.r_a.1, p.r_a.2, 255, 180,
    ) {
        clear_leds(led);
        return true;
    }
    if run_solid(
        led, delay, rx_drain, acc, p.r_a.0, p.r_a.1, p.r_a.2, 240, 90,
    ) {
        clear_leds(led);
        return true;
    }

    let consumed: u32 = 500;
    let sustain_ms = total_ms.saturating_sub(consumed);

    // Sustained sharp pulse: r_a (on, bright) ↔ r_b (off, dim), square wave.
    const PULSE_ON: u32 = 200;
    const PULSE_OFF: u32 = 280;
    let mut spent: u32 = 0;
    let mut on_phase = true;
    while spent < sustain_ms {
        let (rgb, br) = if on_phase {
            (p.r_a, 245u8)
        } else {
            (p.r_b, 125u8)
        };
        let frame = [RGB8::new(rgb.0, rgb.1, rgb.2); crate::constants::LED_COUNT];
        write_frame(led, &frame, br);
        let want = if on_phase { PULSE_ON } else { PULSE_OFF };
        let chunk = want.min(sustain_ms - spent);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led);
            return true;
        }
        spent += chunk;
        on_phase = !on_phase;
    }
    clear_leds(led);
    false
}
