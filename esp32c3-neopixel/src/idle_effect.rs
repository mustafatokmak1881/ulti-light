//! Idle ambient + independent music spectrum visualizer.
//!
//! Themes (`i0`…`i9`) only choose the color palette.
//! Music: host sends `M` + 24 hex chars (12 band levels 00–FF). Each LED gets
//! a different color from the palette and intensity from its band (Discord-style).

use crate::constants::LED_COUNT;
use crate::led_brightness::{self, music_level};
use crate::led_io::{write_frame, write_idle_frame};
use embassy_time::{Duration, Instant};
use smart_leds::{RGB8, SmartLedsWrite};

pub const IDLE_THEME_COUNT: u8 = 10;
pub const IDLE_TICK_MS: u32 = 70;
const PULSE_PERIOD: u32 = 50;
const MUSIC_HOLD_MS: u64 = 350;

pub struct IdleAnimator {
    color_phase: u32,
    pulse_tick: u32,
    theme: u8,
    music_bands: [u8; LED_COUNT],
    music_until: Instant,
    music_active: bool,
}

impl IdleAnimator {
    pub fn new() -> Self {
        Self {
            color_phase: 0,
            pulse_tick: 0,
            theme: 0,
            music_bands: [0; LED_COUNT],
            music_until: Instant::from_ticks(0),
            music_active: false,
        }
    }

    pub fn set_theme(&mut self, id: u8) {
        self.theme = id.min(IDLE_THEME_COUNT - 1);
        self.color_phase = 0;
        self.pulse_tick = 0;
    }

    /// Single level (legacy `m0`…`m255`) — fan out across bands with phase offsets.
    pub fn set_music_level(&mut self, level: u8) {
        for (i, b) in self.music_bands.iter_mut().enumerate() {
            let wave = ((i as u16 * 37 + level as u16) % 64) as u8;
            let v = level.saturating_sub(wave / 4).max(level / 3);
            *b = if level == 0 { 0 } else { v };
        }
        self.music_until = Instant::now() + Duration::from_millis(MUSIC_HOLD_MS);
        self.music_active = level > 0;
    }

    /// Full spectrum: 12 intensities 0–255.
    pub fn set_music_spectrum(&mut self, bands: &[u8; LED_COUNT]) {
        self.music_bands = *bands;
        self.music_until = Instant::now() + Duration::from_millis(MUSIC_HOLD_MS);
        self.music_active = bands.iter().any(|&b| b > 0);
    }

    pub fn apply_theme_now<W>(&mut self, id: u8, led: &mut W)
    where
        W: SmartLedsWrite,
        W::Color: From<RGB8>,
    {
        self.set_theme(id);
        self.render(led);
    }

    fn lerp(a: u8, b: u8, t: u16, span: u16) -> u8 {
        let t = t.min(span);
        (a as u16 + (b as u16 - a as u16) * t / span.max(1)) as u8
    }

    fn palette_stops(theme: u8) -> ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8)) {
        match theme {
            0 => ((18, 32, 72), (58, 118, 130), (40, 95, 115)),
            1 => ((42, 20, 4), (130, 62, 14), (105, 50, 12)),
            2 => ((52, 12, 8), (145, 48, 20), (115, 35, 14)),
            3 => ((48, 36, 8), (155, 120, 28), (120, 92, 20)),
            4 => ((14, 32, 12), (48, 105, 40), (36, 82, 30)),
            5 => ((38, 14, 48), (100, 48, 120), (78, 38, 95)),
            6 => ((48, 14, 24), (125, 48, 70), (98, 38, 55)),
            7 => ((20, 38, 52), (78, 118, 138), (62, 98, 118)),
            8 => ((30, 24, 58), (92, 75, 130), (72, 58, 102)),
            9 => ((52, 20, 16), (140, 72, 52), (110, 55, 40)),
            _ => ((18, 32, 72), (58, 118, 130), (40, 95, 115)),
        }
    }

    /// Vibrant palette color for LED index (each LED a different hue stop).
    fn band_color(theme: u8, led_i: usize, level: u8) -> RGB8 {
        let (d, m, h) = Self::palette_stops(theme);
        // Spread LEDs across dark→mid→highlight, then boost with level.
        let t = ((led_i * 255) / LED_COUNT.max(1)) as u16;
        let base = if t < 128 {
            (
                Self::lerp(d.0, m.0, t, 127),
                Self::lerp(d.1, m.1, t, 127),
                Self::lerp(d.2, m.2, t, 127),
            )
        } else {
            let k = t - 128;
            (
                Self::lerp(m.0, h.0, k, 127),
                Self::lerp(m.1, h.1, k, 127),
                Self::lerp(m.2, h.2, k, 127),
            )
        };
        // Per-LED phase shift so neighbors never look identical
        let shift = ((led_i * 47) % 40) as i16;
        let br = (level as u16 * level as u16 / 255).max(level as u16 / 2);
        let scale = |c: u8| {
            let boosted = (c as i16 + shift).clamp(0, 255) as u16;
            ((boosted * br) / 255).min(255) as u8
        };
        RGB8::new(scale(base.0), scale(base.1), scale(base.2))
    }

    fn palette_rgb(theme: u8, t: u8) -> RGB8 {
        let (d, m, h) = Self::palette_stops(theme);
        let t = t as u16;
        let (r, g, b) = if t < 128 {
            (
                Self::lerp(d.0, m.0, t, 127),
                Self::lerp(d.1, m.1, t, 127),
                Self::lerp(d.2, m.2, t, 127),
            )
        } else {
            let k = t - 128;
            (
                Self::lerp(m.0, h.0, k, 127),
                Self::lerp(m.1, h.1, k, 127),
                Self::lerp(m.2, h.2, k, 127),
            )
        };
        RGB8::new(r, g, b)
    }

    fn smoothstep(t: u16) -> u8 {
        let t = t.min(255) as u32;
        let v = t * t * (768 - 2 * t) / 255 / 255;
        v.min(255) as u8
    }

    fn heartbeat_pulse(tick: u32) -> u8 {
        let p = tick % PULSE_PERIOD;
        let mid = PULSE_PERIOD / 2;
        let linear = if p <= mid {
            (p * 255 / mid.max(1)) as u16
        } else {
            let q = p - mid;
            let fall = PULSE_PERIOD - mid;
            (255 - q * 255 / fall.max(1)) as u16
        };
        Self::smoothstep(linear)
    }

    fn music_still_active(&mut self) -> bool {
        if Instant::now() >= self.music_until {
            if self.music_active {
                self.music_bands = [0; LED_COUNT];
                self.music_active = false;
            }
            return false;
        }
        self.music_active
    }

    pub fn render<W>(&mut self, led: &mut W)
    where
        W: SmartLedsWrite,
        W::Color: From<RGB8>,
    {
        if crate::games::cs2::flash_overlay::active() {
            crate::games::cs2::flash_overlay::render(led, Self::heartbeat_pulse(self.pulse_tick));
            self.pulse_tick = self.pulse_tick.wrapping_add(1);
            return;
        }
        if crate::games::cs2::bomb_ticker::active() {
            crate::games::cs2::bomb_ticker::render(led);
            self.pulse_tick = self.pulse_tick.wrapping_add(1);
            return;
        }
        if crate::games::cs2::smoke_overlay::active() {
            crate::games::cs2::smoke_overlay::render(led, Self::heartbeat_pulse(self.pulse_tick));
            self.pulse_tick = self.pulse_tick.wrapping_add(1);
            return;
        }

        // Independent music visualizer — not the idle pulse path.
        if self.music_still_active() {
            let pct = music_level();
            let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];
            for (i, px) in frame.iter_mut().enumerate() {
                let raw = self.music_bands[i];
                // Apply user music brightness 0–100
                let scaled = ((raw as u16 * pct as u16) / 100).min(255) as u8;
                *px = Self::band_color(self.theme, i, scaled);
            }
            // Full frame write (not idle breath) so peaks can be bright
            let peak = self.music_bands.iter().copied().max().unwrap_or(0);
            let level = ((peak as u16 * pct as u16) / 100).min(255) as u8;
            write_frame(led, &frame, level.max(40).min(255));
            self.pulse_tick = self.pulse_tick.wrapping_add(1);
            return;
        }

        let theme = self.theme;
        let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];
        for (i, px) in frame.iter_mut().enumerate() {
            let offset = (i as u32).wrapping_mul(19);
            let color_t = ((self.color_phase.wrapping_add(offset)) >> 8) as u8;
            *px = Self::palette_rgb(theme, color_t);
        }
        let breath = Self::heartbeat_pulse(self.pulse_tick);
        write_idle_frame(led, &frame, breath);
        self.color_phase = self.color_phase.wrapping_add(1);
        self.pulse_tick = self.pulse_tick.wrapping_add(1);
    }
}
