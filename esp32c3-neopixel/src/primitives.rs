use crate::host_protocol::LineAccumulator;
use crate::led_io::{clear_leds, write_frame};
use crate::rng_rain::XorShift;
use crate::timing::{blocking_ms, blocking_ms_drain_rx, interruptible_ms};
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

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
    (255,  35,  35), // red
    (255, 140,  20), // orange
    (255, 240,  35), // yellow
    ( 45, 255,  70), // green
    ( 30, 230, 255), // turquoise
    ( 45,  90, 255), // blue
    (175,  35, 255), // purple
    (255,  70, 180), // pink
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
/// Toplam ~170 ms.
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

// ============================================================================
// Lux efektleri (ışık mage'i — sarı/altın/cyan/beyaz)
// ============================================================================

/// Lux **Light Binding (Q)** — 2 keskin altın flaş + parlak root hold + sönüm. ~1.5 sn.
pub fn run_lux_light_binding<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 255, 240, 90, 255, 80, 50, 1) { clear_leds(led); return true; }
    if run_flash(led, delay, rx_drain, acc, 255, 220, 70, 250, 70, 45, 1) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 255, 200, 50, 230, 800) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 130, 95, 25, 110, 300) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Lux **Prismatic Barrier (W)** — cast flaşı + nefes alan altın kalkan. ~3 sn.
pub fn run_lux_prismatic_barrier<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 255, 250, 200, 255, 100, 50, 1) { clear_leds(led); return true; }
    let sustain = total_ms.saturating_sub(150);
    run_breathing(led, delay, rx_drain, acc, sustain, (180, 130, 30), 130, (255, 220, 80), 240, 600)
}

/// Lux **Lucent Singularity (E)** — cast flaşı + nefes alan cyan-teal tekillik. ~5 sn.
pub fn run_lux_singularity<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 120, 220, 255, 245, 80, 50, 1) { clear_leds(led); return true; }
    let sustain = total_ms.saturating_sub(130);
    run_breathing(led, delay, rx_drain, acc, sustain, (20, 80, 130), 90, (90, 200, 255), 220, 800)
}

/// Lux **Final Spark (R)** — beyaz patlama → altın peak → sönüm. ~1 sn.
pub fn run_lux_final_spark<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_solid(led, delay, rx_drain, acc, 255, 255, 220, 255, 180) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 255, 230, 90, 250, 350) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 200, 160, 50, 180, 250) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 80, 60, 20, 80, 200) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

// ============================================================================
// Jinx efektleri (delikanlı ADC — pembe/turuncu/patlama)
// ============================================================================

/// Jinx **Switcheroo (Q)** — hızlı pembe-turuncu rafale (minigun). ~0.8 sn.
pub fn run_jinx_switcheroo<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // 3 pembe + 3 turuncu rafale.
    if run_flash(led, delay, rx_drain, acc, 255, 70, 180, 250, 45, 30, 3) { clear_leds(led); return true; }
    if run_flash(led, delay, rx_drain, acc, 255, 130, 50, 250, 45, 30, 3) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 180, 60, 130, 160, 180) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Jinx **Zap! (W)** — uzun menzilli mavi-mor şok. ~0.6 sn.
pub fn run_jinx_zap<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 200, 150, 255, 255, 80, 40, 1) { clear_leds(led); return true; }
    if run_flash(led, delay, rx_drain, acc, 130, 90, 220, 220, 60, 40, 1) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 60, 40, 130, 110, 200) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 20, 15, 60, 50, 150) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Jinx **Flame Chompers (E)** — pembe-turuncu ısıran dişler. ~1.5 sn.
pub fn run_jinx_chompers<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 255, 80, 60, 250, 90, 60, 1) { clear_leds(led); return true; }
    let sustain = total_ms.saturating_sub(150);
    run_breathing(led, delay, rx_drain, acc, sustain, (180, 50, 30), 130, (255, 100, 40), 230, 400)
}

/// Jinx **Super Mega Death Rocket (R)** — uçuş, peak, patlama, duman. ~2 sn.
pub fn run_jinx_rocket<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // Roket havalanıyor: morumsu mor → turuncu peak.
    if run_solid(led, delay, rx_drain, acc, 80, 30, 150, 130, 200) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 200, 100, 50, 220, 350) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 255, 200, 80, 250, 200) { clear_leds(led); return true; }
    // Patlama!
    if run_flash(led, delay, rx_drain, acc, 255, 255, 220, 255, 80, 50, 1) { clear_leds(led); return true; }
    if run_flash(led, delay, rx_drain, acc, 255, 150, 50, 250, 60, 50, 3) { clear_leds(led); return true; }
    // Duman.
    if run_solid(led, delay, rx_drain, acc, 180, 80, 30, 180, 250) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 80, 40, 15, 90, 250) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

// ============================================================================
// Ahri efektleri (charm mage'i — pembe/magenta/beyaz)
// ============================================================================

/// Ahri **Orb of Deception (Q)** — pembe orb gidiş + dönüş + iz. ~1.2 sn.
pub fn run_ahri_orb<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // Orb fırlatma (parlak pembe).
    if run_flash(led, delay, rx_drain, acc, 255, 80, 200, 255, 90, 50, 1) { clear_leds(led); return true; }
    // Orb gidişi.
    if run_solid(led, delay, rx_drain, acc, 200, 60, 160, 180, 300) { clear_leds(led); return true; }
    // Orb dönüşü (mavimsi).
    if run_solid(led, delay, rx_drain, acc, 180, 100, 200, 170, 300) { clear_leds(led); return true; }
    // Dönüş hit.
    if run_flash(led, delay, rx_drain, acc, 255, 80, 200, 250, 70, 50, 1) { clear_leds(led); return true; }
    // Sönüm.
    if run_solid(led, delay, rx_drain, acc, 80, 30, 80, 80, 250) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Ahri **Fox-Fire (W)** — 3 yörünge alevi (nefes alan beyaz-mavi). ~3 sn.
pub fn run_ahri_foxfire<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 180, 200, 255, 240, 80, 50, 1) { clear_leds(led); return true; }
    let sustain = total_ms.saturating_sub(130);
    run_breathing(led, delay, rx_drain, acc, sustain, (60, 100, 180), 110, (200, 230, 255), 235, 600)
}

/// Ahri **Charm (E)** — pembe kalp çekim. ~1.5 sn.
pub fn run_ahri_charm<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 255, 100, 200, 255, 110, 60, 1) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 255, 80, 180, 230, 400) { clear_leds(led); return true; }
    if run_flash(led, delay, rx_drain, acc, 255, 130, 220, 250, 80, 60, 2) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 80, 30, 80, 90, 250) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Ahri **Spirit Rush (R)** — 3 dash penceresi (uzun nefes alan pembe-beyaz). ~7 sn.
pub fn run_ahri_spirit_rush<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    run_breathing(led, delay, rx_drain, acc, total_ms, (80, 50, 100), 100, (255, 150, 220), 245, 700)
}

// ============================================================================
// Ezreal efektleri (arcane archer — mavi/cyan/altın)
// ============================================================================

/// Ezreal **Mystic Shot (Q)** — hızlı mavi ok. ~0.5 sn.
pub fn run_ezreal_mystic_shot<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 80, 200, 255, 255, 75, 45, 1) { clear_leds(led); return true; }
    if run_flash(led, delay, rx_drain, acc, 180, 230, 255, 245, 55, 40, 1) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 30, 100, 180, 140, 150) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Ezreal **Essence Flux (W)** — altın işaret + nefes alan altın hold. ~3.5 sn.
pub fn run_ezreal_essence_flux<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 255, 220, 80, 250, 100, 60, 1) { clear_leds(led); return true; }
    let sustain = total_ms.saturating_sub(160);
    run_breathing(led, delay, rx_drain, acc, sustain, (130, 100, 30), 100, (255, 220, 80), 220, 800)
}

/// Ezreal **Arcane Shift (E)** — hızlı cyan blink. ~0.4 sn.
pub fn run_ezreal_arcane_shift<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 120, 240, 255, 255, 60, 35, 1) { clear_leds(led); return true; }
    if run_flash(led, delay, rx_drain, acc, 200, 250, 255, 245, 50, 35, 1) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 30, 100, 180, 130, 130) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Ezreal **Trueshot Barrage (R)** — dev beyaz patlama + mavi peak + sönüm. ~1.5 sn.
pub fn run_ezreal_trueshot<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_solid(led, delay, rx_drain, acc, 255, 255, 255, 255, 150) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 80, 200, 255, 250, 300) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 40, 130, 220, 200, 400) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 150, 220, 255, 240, 200) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 20, 80, 150, 120, 300) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 8, 30, 60, 50, 150) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

// ============================================================================
// Thresh efektleri (ruh savaşçısı — yeşil alev)
// ============================================================================

/// Thresh **Death Sentence (Q)** — yeşil kanca fırlatma + dönüş. ~1.75 sn.
pub fn run_thresh_hook<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 80, 255, 130, 250, 120, 70, 1) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 60, 200, 100, 180, 500) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 40, 150, 80, 130, 500) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 20, 80, 50, 80, 300) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 8, 30, 20, 40, 250) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Thresh **Dark Passage (W)** — yeşil fener sürdürülen ışık. ~6 sn.
pub fn run_thresh_lantern<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 180, 255, 180, 255, 130, 70, 1) { clear_leds(led); return true; }
    let sustain = total_ms.saturating_sub(200);
    run_breathing(led, delay, rx_drain, acc, sustain, (30, 130, 60), 100, (100, 220, 130), 220, 1000)
}

/// Thresh **Flay (E)** — yeşil süpürme darbesi. ~1 sn.
pub fn run_thresh_flay<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 80, 230, 100, 250, 100, 60, 1) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 60, 180, 80, 200, 400) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 30, 120, 50, 130, 250) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 15, 60, 25, 70, 200) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Thresh **The Box (R)** — yeşil ruh hapishanesi (parlak nefes alan duvar). ~4 sn.
pub fn run_thresh_box<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 180, 255, 180, 255, 130, 70, 1) { clear_leds(led); return true; }
    let sustain = total_ms.saturating_sub(200);
    run_breathing(led, delay, rx_drain, acc, sustain, (20, 110, 60), 110, (80, 220, 120), 240, 700)
}

// ============================================================================
// Themed palette + 4 farklı motion tipi:
//   Q = anlık sharp strike (tüm halka aynı, kısa flaş)
//   W = yavaş smooth nefes (gentle pulse, sürdürülen)
//   E = halka boyunca koşan comet (yörünge motion)
//   R = dim build → climax → sert square-wave nabız
//
// Her slot KENDİ renk çiftine sahip (q_a/q_b, w_a/w_b, …) → Annie Q kırmızı,
// W altın, E turuncu, R bordo gibi slot başına belirgin renk farkı.
// ============================================================================

#[derive(Clone, Copy)]
pub struct ThemePalette {
    /// Q (anlık strike) — peak flash + afterglow.
    pub q_a: (u8, u8, u8),
    pub q_b: (u8, u8, u8),
    /// W (yavaş nefes) — yüksek peak + dipte düşük renk.
    pub w_a: (u8, u8, u8),
    pub w_b: (u8, u8, u8),
    /// E (koşan comet) — head + trail rengi.
    pub e_a: (u8, u8, u8),
    pub e_b: (u8, u8, u8),
    /// R (climax + sert nabız) — climax peak + pulse off-phase.
    pub r_a: (u8, u8, u8),
    pub r_b: (u8, u8, u8),
}

// ── Karakter-spesifik paletler: her şampiyonun Q/W/E/R'si lore'una uygun
// ── 4 ayrı renk grubu kullanır.

/// Annie — Q saf ateş topu (kırmızı), W cone alev (altın), E Molten Shield (turuncu), R Tibbers (bordo).
pub const PALETTE_ANNIE: ThemePalette = ThemePalette {
    q_a: (255,  50,  20), q_b: (130,  30,  10), // Disintegrate kırmızı
    w_a: (255, 200,  50), w_b: (170, 110,  20), // Incinerate altın
    e_a: (255, 140,  30), e_b: (110,  50,  10), // Molten Shield turuncu
    r_a: (200,  50,  80), r_b: ( 80,  20,  40), // Tibbers bordo
};

/// Brand — Q tek hedef turuncu, W AOE patlama sarı, E yayılma amber, R zincir cehennem kırmızı.
pub const PALETTE_BRAND: ThemePalette = ThemePalette {
    q_a: (255,  90,   0), q_b: (140,  50,   0), // Sear turuncu
    w_a: (255, 230,  60), w_b: (160, 130,  20), // Pillar of Flame sarı
    e_a: (255, 160,  40), e_b: (130,  70,  15), // Conflagration amber
    r_a: (255,  30,  30), r_b: (110,  10,  20), // Pyroclasm kırmızı
};

/// Veigar — Q mor projektil, W koyu mavi-mor meteor, E pembe-mor kafes, R eflatun nuke.
pub const PALETTE_VEIGAR: ThemePalette = ThemePalette {
    q_a: (170,  40, 230), q_b: ( 60,  15, 100), // Baleful Strike mor
    w_a: (100,  30, 200), w_b: ( 30,   5,  70), // Dark Matter mavi-mor
    e_a: (210, 100, 240), e_b: ( 90,  30, 130), // Event Horizon pembe-mor
    r_a: (220,  60, 250), r_b: ( 80,  20, 130), // Primordial Burst eflatun
};

/// Ashe — Q steroid açık mavi, W cone pembemsi-mavi, E scout gümüş, R büyük ok derin mavi.
pub const PALETTE_ASHE: ThemePalette = ThemePalette {
    q_a: (150, 220, 255), q_b: ( 50, 100, 170), // Ranger's Focus açık mavi
    w_a: (200, 230, 255), w_b: ( 90, 130, 180), // Volley pembemsi-mavi
    e_a: (220, 230, 240), e_b: ( 90, 100, 130), // Hawkshot gümüş
    r_a: ( 60, 130, 255), r_b: ( 15,  40, 110), // Crystal Arrow derin mavi
};

/// Caitlyn — Q şarjlı atış altın, W tuzak kahverengi, E net krem, R saf beyaz lazer.
pub const PALETTE_CAITLYN: ThemePalette = ThemePalette {
    q_a: (255, 220,  80), q_b: (140, 100,  20), // Piltover Peacemaker altın
    w_a: (190, 130,  50), w_b: ( 90,  50,  15), // Yordle Snap Trap kahverengi
    e_a: (255, 240, 200), e_b: (140, 110,  60), // 90 Caliber Net krem
    r_a: (255, 255, 255), r_b: (130, 130, 110), // Ace in the Hole beyaz
};

/// Vayne — Q dash silver-pembe, W silver bolts gümüş, E condemn koyu mor, R Final Hour pembe-violet.
pub const PALETTE_VAYNE: ThemePalette = ThemePalette {
    q_a: (220, 180, 230), q_b: ( 90,  60, 110), // Tumble silver-pembe
    w_a: (200, 200, 220), w_b: ( 80,  80, 100), // Silver Bolts gümüş
    e_a: (130,  50, 180), e_b: ( 40,  15,  70), // Condemn mor
    r_a: (200,  40, 150), r_b: ( 90,  15,  70), // Final Hour pembe-violet
};

/// Diana — Q crescent gümüş-mavi, W kalkan orb beyaz, E lunar rush saf mavi, R Moonfall ay-gümüş.
pub const PALETTE_DIANA: ThemePalette = ThemePalette {
    q_a: (180, 220, 255), q_b: ( 60, 100, 170), // Crescent Strike gümüş-mavi
    w_a: (240, 240, 255), w_b: (110, 110, 180), // Pale Cascade beyaz orb
    e_a: ( 80, 150, 255), e_b: ( 20,  50, 130), // Lunar Rush saf mavi
    r_a: (200, 220, 255), r_b: ( 80, 110, 200), // Moonfall ay-gümüş
};

/// Morgana — Q root koyu mor, W gölge DOT mor-kırmızı, E Black Shield eflatun, R Soul Shackles kanlı magenta.
pub const PALETTE_MORGANA: ThemePalette = ThemePalette {
    q_a: (150,  30, 130), q_b: ( 60,  10,  50), // Dark Binding koyu mor
    w_a: (180,  50,  80), w_b: ( 70,  15,  30), // Tormented Shadow mor-kırmızı
    e_a: (110,  30,  90), e_b: ( 30,   5,  25), // Black Shield siyahımsı eflatun
    r_a: (220,  60, 130), r_b: ( 90,  15,  50), // Soul Shackles magenta
};

/// Sona — Q saldırı şarkısı altın, W heal beyaz-yeşil, E hız mavi, R Crescendo mor-altın.
pub const PALETTE_SONA: ThemePalette = ThemePalette {
    q_a: (255, 220,  80), q_b: (140, 110,  30), // Hymn of Valor altın
    w_a: (220, 255, 220), w_b: ( 90, 140,  90), // Aria heal beyaz-yeşil
    e_a: (130, 200, 255), e_b: ( 40,  90, 170), // Celerity mavi
    r_a: (200, 130, 255), r_b: ( 80,  30, 130), // Crescendo mor-altın
};

/// Janna — Q tornado koyu mavi, W Zephyr cyan-yeşil, E Eye of Storm altın-yeşil, R Monsoon saf beyaz.
pub const PALETTE_JANNA: ThemePalette = ThemePalette {
    q_a: (100, 180, 255), q_b: ( 30,  70, 150), // Howling Gale koyu mavi
    w_a: (180, 240, 230), w_b: ( 50, 130, 130), // Zephyr cyan-yeşil
    e_a: (220, 255, 180), e_b: ( 90, 130,  70), // Eye of Storm altın-yeşil
    r_a: (240, 250, 255), r_b: (110, 150, 180), // Monsoon beyaz
};

/// Lulu — Q ikili ışın pembe-mor, W polymorph yeşil-pembe, E Pix turkuaz, R Wild Growth magenta.
pub const PALETTE_LULU: ThemePalette = ThemePalette {
    q_a: (240, 130, 230), q_b: (110,  40, 130), // Glitterlance pembe-mor
    w_a: (180, 240, 130), w_b: ( 70, 130,  50), // Whimsy yeşil-pembe
    e_a: (130, 230, 230), e_b: ( 40, 110, 130), // Help Pix turkuaz
    r_a: (240, 100, 200), r_b: (110,  30,  90), // Wild Growth magenta
};

/// Q (anlık sharp strike) — TEK keskin flaş + kısa sönük afterglow. ~230 ms.
/// Sadece **q_a/q_b** kullanır (slot başına ayrı renk grubu).
pub fn run_themed_q<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, p: ThemePalette,
) -> bool
where W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, p.q_a.0, p.q_a.1, p.q_a.2, 255, 90, 40, 1) {
        clear_leds(led); return true;
    }
    if run_flash(led, delay, rx_drain, acc, p.q_b.0, p.q_b.1, p.q_b.2, 200, 50, 30, 1) {
        clear_leds(led); return true;
    }
    clear_leds(led);
    false
}

/// W (yavaş smooth nefes) — cast flaşı + uzun yumuşak sinüs. Gentle, kalkan/buff hissi.
/// Sadece **w_a/w_b** kullanır.
pub fn run_themed_w<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, p: ThemePalette, total_ms: u32,
) -> bool
where W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, p.w_a.0, p.w_a.1, p.w_a.2, 250, 100, 50, 1) {
        clear_leds(led); return true;
    }
    let sustain = total_ms.saturating_sub(150);
    // Yavaş (900 ms), yumuşak, w_b (low) ↔ w_a (high) geçişi.
    run_breathing(led, delay, rx_drain, acc, sustain, p.w_b, 95, p.w_a, 225, 900)
}

/// E (halka boyunca koşan comet) — head + 3-LED fading trail, ~1.4 tur.
/// Sadece **e_a/e_b** kullanır (head a, trail b'den siyaha doğru gradient).
pub fn run_themed_e<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, p: ThemePalette,
) -> bool
where W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let led_count = crate::constants::LED_COUNT;
    let total_ms: u32 = 420;
    const STEP_MS: u32 = 30;
    let mut spent: u32 = 0;

    // Trail rengi b'den siyaha gradient (3 adım): tam-b, yarı-b, çeyrek-b.
    let half_b = (p.e_b.0 / 2, p.e_b.1 / 2, p.e_b.2 / 2);
    let quarter_b = (p.e_b.0 / 4, p.e_b.1 / 4, p.e_b.2 / 4);

    while spent < total_ms {
        let pos = ((spent / STEP_MS) as usize) % led_count;
        let mut frame = [RGB8::new(0, 0, 0); crate::constants::LED_COUNT];
        for i in 0..led_count {
            let dist = (i + led_count - pos) % led_count;
            frame[i] = match dist {
                0 => RGB8::new(p.e_a.0, p.e_a.1, p.e_a.2),         // head: parlak
                1 => RGB8::new(p.e_b.0, p.e_b.1, p.e_b.2),         // trail-1: koyu ton
                2 => RGB8::new(half_b.0, half_b.1, half_b.2),       // trail-2: yarı sönük
                3 => RGB8::new(quarter_b.0, quarter_b.1, quarter_b.2), // trail-3: çok sönük
                _ => RGB8::new(0, 0, 0),
            };
        }
        write_frame(led, &frame, 240);
        let chunk = STEP_MS.min(total_ms - spent);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led); return true;
        }
        spent += chunk;
    }
    clear_leds(led);
    false
}

/// R (dramatik patlama + sert kare-dalga nabız) — pre-burst dim → climax → sharp pulse.
/// Sadece **r_a/r_b** kullanır.
pub fn run_themed_r<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, p: ThemePalette, total_ms: u32,
) -> bool
where W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // Pre-burst: r_b'nin daha sönüğü (yarısı) ile dim build.
    let r_b_dim = (p.r_b.0 / 2, p.r_b.1 / 2, p.r_b.2 / 2);
    if run_solid(led, delay, rx_drain, acc, r_b_dim.0, r_b_dim.1, r_b_dim.2, 110, 140) {
        clear_leds(led); return true;
    }
    if run_solid(led, delay, rx_drain, acc, p.r_b.0, p.r_b.1, p.r_b.2, 170, 90) {
        clear_leds(led); return true;
    }
    // Climax: r_a peak flash.
    if run_solid(led, delay, rx_drain, acc, p.r_a.0, p.r_a.1, p.r_a.2, 255, 180) {
        clear_leds(led); return true;
    }
    if run_solid(led, delay, rx_drain, acc, p.r_a.0, p.r_a.1, p.r_a.2, 240, 90) {
        clear_leds(led); return true;
    }

    let consumed: u32 = 500;
    let sustain_ms = total_ms.saturating_sub(consumed);

    // Sustained sharp pulse: r_a (on, parlak) ↔ r_b (off, sönük), kare dalga.
    const PULSE_ON: u32 = 200;
    const PULSE_OFF: u32 = 280;
    let mut spent: u32 = 0;
    let mut on_phase = true;
    while spent < sustain_ms {
        let (rgb, br) = if on_phase { (p.r_a, 245u8) } else { (p.r_b, 125u8) };
        let frame = [RGB8::new(rgb.0, rgb.1, rgb.2); crate::constants::LED_COUNT];
        write_frame(led, &frame, br);
        let want = if on_phase { PULSE_ON } else { PULSE_OFF };
        let chunk = want.min(sustain_ms - spent);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led); return true;
        }
        spent += chunk;
        on_phase = !on_phase;
    }
    clear_leds(led);
    false
}
