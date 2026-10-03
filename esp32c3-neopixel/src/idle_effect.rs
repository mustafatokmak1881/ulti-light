//! Idle ambient + punchy music visualizer.
//!
//! Themes (`i0`…`i9`) only pick a dark saturated palette.
//! Music spectrum: deep colors, hard bass hits, random LED strobes on the beat
//! so the room notices — not a soft pastel wash.

use crate::constants::LED_COUNT;
use crate::led_brightness::music_level;
use crate::led_io::{write_idle_frame, write_music_frame};
use embassy_time::{Duration, Instant};
use smart_leds::{RGB8, SmartLedsWrite};

pub const IDLE_THEME_COUNT: u8 = 10;
pub const IDLE_TICK_MS: u32 = 70;
const PULSE_PERIOD: u32 = 50;
const MUSIC_HOLD_MS: u64 = 400;

/// Dark, saturated hits — never pale pastels.
const VIVID: [[u8; 3]; 12] = [
    [180, 0, 20],    // blood red
    [140, 0, 160],   // violet
    [0, 40, 180],    // deep blue
    [0, 130, 90],    // emerald
    [160, 40, 0],    // burnt orange
    [100, 0, 80],    // magenta dark
    [0, 90, 140],    // teal
    [150, 20, 60],   // crimson
    [60, 0, 140],    // indigo
    [120, 80, 0],    // amber dark
    [20, 100, 40],   // forest
    [160, 0, 100],   // hot pink dark
];

pub struct IdleAnimator {
    color_phase: u32,
    pulse_tick: u32,
    theme: u8,
    music_bands: [u8; LED_COUNT],
    music_until: Instant,
    music_active: bool,
    /// PRNG for random LED / color picks on beats.
    rng: u32,
    last_strobe_led: u8,
    last_strobe_color: u8,
    /// Decaying strobe overlay intensity per LED.
    strobe: [u8; LED_COUNT],
    strobe_rgb: [[u8; 3]; LED_COUNT],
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
            rng: 0xA5_C3_19_77,
            last_strobe_led: 255,
            last_strobe_color: 255,
            strobe: [0; LED_COUNT],
            strobe_rgb: [[0; 3]; LED_COUNT],
        }
    }

    fn next_rng(&mut self) -> u32 {
        // xorshift32
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }

    pub fn set_theme(&mut self, id: u8) {
        self.theme = id.min(IDLE_THEME_COUNT - 1);
        self.color_phase = 0;
        self.pulse_tick = 0;
    }

    pub fn set_music_level(&mut self, level: u8) {
        for (i, b) in self.music_bands.iter_mut().enumerate() {
            let wave = ((i as u16 * 37 + level as u16) % 64) as u8;
            *b = if level == 0 {
                0
            } else {
                level.saturating_sub(wave / 4).max(level / 2)
            };
        }
        self.music_until = Instant::now() + Duration::from_millis(MUSIC_HOLD_MS);
        self.music_active = level > 0;
        self.maybe_beat_strobe();
    }

    pub fn set_music_spectrum(&mut self, bands: &[u8; LED_COUNT]) {
        self.music_bands = *bands;
        self.music_until = Instant::now() + Duration::from_millis(MUSIC_HOLD_MS);
        self.music_active = bands.iter().any(|&b| b > 0);
        self.maybe_beat_strobe();
    }

    /// On strong bass / peak: light a random LED with a color never used last time.
    fn maybe_beat_strobe(&mut self) {
        let bass = self.music_bands[0]
            .max(self.music_bands[1])
            .max(self.music_bands.get(2).copied().unwrap_or(0));
        let peak = self.music_bands.iter().copied().max().unwrap_or(0);
        // Hard threshold so only real hits flash
        if bass < 155 && peak < 185 {
            return;
        }

        // Pick a LED different from last
        let mut led = (self.next_rng() as usize) % LED_COUNT;
        if LED_COUNT > 1 {
            let mut guard = 0;
            while led as u8 == self.last_strobe_led && guard < 6 {
                led = (self.next_rng() as usize) % LED_COUNT;
                guard += 1;
            }
        }
        // Pick vivid color different from last
        let mut ci = (self.next_rng() as usize) % VIVID.len();
        let mut guard = 0;
        while ci as u8 == self.last_strobe_color && guard < 8 {
            ci = (self.next_rng() as usize) % VIVID.len();
            guard += 1;
        }

        self.last_strobe_led = led as u8;
        self.last_strobe_color = ci as u8;
        let strength = if bass > 200 || peak > 220 { 255 } else { 220 };
        self.strobe[led] = strength;
        self.strobe_rgb[led] = VIVID[ci];

        // Occasional second hit LED on very hard bass
        if bass > 200 {
            let mut led2 = (self.next_rng() as usize) % LED_COUNT;
            if led2 == led {
                led2 = (led + 1 + (self.next_rng() as usize % (LED_COUNT - 1))) % LED_COUNT;
            }
            let ci2 = (self.next_rng() as usize) % VIVID.len();
            self.strobe[led2] = 200;
            self.strobe_rgb[led2] = VIVID[ci2];
        }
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

    /// Dark theme stops (low luminance, high chroma).
    fn palette_stops(theme: u8) -> ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8)) {
        match theme {
            0 => ((8, 16, 48), (20, 60, 90), (30, 90, 110)),      // twilight deep
            1 => ((40, 12, 0), (100, 40, 4), (140, 55, 8)),       // amber dark
            2 => ((48, 6, 4), (110, 28, 10), (150, 35, 12)),     // sunset dark
            3 => ((40, 28, 4), (110, 80, 10), (140, 100, 14)),   // honey dark
            4 => ((6, 28, 8), (20, 80, 28), (30, 110, 40)),      // moss dark
            5 => ((32, 6, 40), (70, 20, 90), (100, 30, 120)),    // orchid dark
            6 => ((40, 6, 16), (100, 24, 45), (130, 30, 55)),    // rose dark
            7 => ((8, 24, 40), (30, 70, 100), (40, 90, 120)),    // ice dark
            8 => ((20, 12, 48), (55, 35, 100), (70, 45, 120)),   // lavender dark
            9 => ((48, 10, 8), (110, 40, 28), (140, 50, 30)),    // coral dark
            _ => ((8, 16, 48), (20, 60, 90), (30, 90, 110)),
        }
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

    /// Base spectrum color: dark palette; quiet stays dim, peaks open up.
    fn band_color(theme: u8, led_i: usize, level: u8) -> RGB8 {
        if level < 14 {
            return RGB8::new(0, 0, 0);
        }
        let (d, m, h) = Self::palette_stops(theme);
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
        // Quadratic brightness: mid levels stay restrained
        let br = (level as u16 * level as u16 / 255).min(255);
        // Cap mid so "hafif" never floods the room; hits still climb
        let br = if br < 90 {
            br * 55 / 90
        } else {
            55 + (br - 90) * 200 / 165
        };
        let scale = |c: u8| ((c as u16 * br) / 255).min(255) as u8;
        RGB8::new(scale(base.0), scale(base.1), scale(base.2))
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
                self.strobe = [0; LED_COUNT];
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

        if self.music_still_active() {
            let pct = music_level();
            let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];

            for i in 0..LED_COUNT {
                // Decay random strobes
                if self.strobe[i] > 0 {
                    self.strobe[i] = self.strobe[i].saturating_sub(28);
                }

                let raw = self.music_bands[i];
                // Boost low bands (bass) harder
                let bass_boost = if i < 3 {
                    raw.saturating_add(raw / 3)
                } else {
                    raw
                };
                let scaled = ((bass_boost as u16 * pct as u16) / 100).min(255) as u8;
                let mut col = Self::band_color(self.theme, i, scaled);

                // Overlay random beat strobe — pure vivid, not washed
                let st = self.strobe[i];
                if st > 12 {
                    let [sr, sg, sb] = self.strobe_rgb[i];
                    let k = st as u16;
                    col = RGB8::new(
                        ((sr as u16 * k) / 255).min(255) as u8,
                        ((sg as u16 * k) / 255).min(255) as u8,
                        ((sb as u16 * k) / 255).min(255) as u8,
                    );
                }
                frame[i] = col;
            }

            // Global cap follows peak: soft music stays dim overall
            let peak = self.music_bands.iter().copied().max().unwrap_or(0);
            let global = ((peak as u16 * pct as u16) / 100).min(255) as u8;
            let global = if global < 40 {
                global / 2
            } else {
                20 + ((global as u16 - 40) * 235 / 215) as u8
            };
            write_music_frame(led, &frame, global.max(if peak > 0 { 8 } else { 0 }));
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
