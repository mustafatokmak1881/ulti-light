//! Idle ambient + professional music visualizer.
//!
//! Music layout (12 NeoPixels):
//!   LED 0–2   → Bass / kick  (warm crimson–amber, hard attack)
//!   LED 3–7   → Mids         (violet–teal body)
//!   LED 8–11  → Treble       (ice sparks on transients)
//!
//! Onset detection drives a strip-wide “punch” so the room feels the beat.

use crate::constants::LED_COUNT;
use crate::led_brightness::music_level;
use crate::led_io::{write_idle_frame, write_music_frame};
use embassy_time::{Duration, Instant};
use smart_leds::{RGB8, SmartLedsWrite};

pub const IDLE_THEME_COUNT: u8 = 16;
pub const IDLE_TICK_MS: u32 = 70;
const PULSE_PERIOD: u32 = 50;
/// Hold after last spectrum packet (desktop ~8–24 ms).
const MUSIC_HOLD_MS: u64 = 90;

pub struct IdleAnimator {
    color_phase: u32,
    pulse_tick: u32,
    theme: u8,
    music_bands: [u8; LED_COUNT],
    /// Smoothed display levels (attack fast / release slow).
    display: [u8; LED_COUNT],
    music_until: Instant,
    music_active: bool,
    rng: u32,
    /// Previous bass peak for onset detection.
    prev_bass: u8,
    /// Beat flash residual 0–255 (whole-strip energy).
    beat_flash: u8,
    /// Per-LED spark residual (treble hits).
    spark: [u8; LED_COUNT],
    spark_rgb: [[u8; 3]; LED_COUNT],
    /// Bass “bloom” residual on LEDs 0–2 (+ mirror ends).
    bass_bloom: u8,
    /// Slow EMA of mean spectrum (0..255×16 fixed-point) — ambient floor.
    avg_energy_x16: u16,
}

impl IdleAnimator {
    pub fn new() -> Self {
        Self {
            color_phase: 0,
            pulse_tick: 0,
            theme: 0,
            music_bands: [0; LED_COUNT],
            display: [0; LED_COUNT],
            music_until: Instant::from_ticks(0),
            music_active: false,
            rng: 0xA5_C3_19_77,
            prev_bass: 0,
            beat_flash: 0,
            spark: [0; LED_COUNT],
            spark_rgb: [[0; 3]; LED_COUNT],
            bass_bloom: 0,
            avg_energy_x16: 0,
        }
    }

    fn next_rng(&mut self) -> u32 {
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
        self.detect_onset_and_fx();
    }

    pub fn set_music_spectrum(&mut self, bands: &[u8; LED_COUNT]) {
        self.music_bands = *bands;
        self.music_until = Instant::now() + Duration::from_millis(MUSIC_HOLD_MS);
        self.music_active = bands.iter().any(|&b| b > 0);
        self.detect_onset_and_fx();
    }

    #[inline]
    fn bass_peak(bands: &[u8; LED_COUNT]) -> u8 {
        bands[0]
            .max(bands.get(1).copied().unwrap_or(0))
            .max(bands.get(2).copied().unwrap_or(0))
    }

    #[inline]
    fn mid_peak(bands: &[u8; LED_COUNT]) -> u8 {
        let mut m = 0u8;
        for i in 3..8.min(LED_COUNT) {
            m = m.max(bands[i]);
        }
        m
    }

    #[inline]
    fn treble_peak(bands: &[u8; LED_COUNT]) -> u8 {
        let mut t = 0u8;
        for i in 8..LED_COUNT {
            t = t.max(bands[i]);
        }
        t
    }

    /// Onset = sudden bass rise → bloom + flash. Treble spikes → ice sparks.
    fn detect_onset_and_fx(&mut self) {
        let bass = Self::bass_peak(&self.music_bands);
        let mid = Self::mid_peak(&self.music_bands);
        let treble = Self::treble_peak(&self.music_bands);
        let rise = bass.saturating_sub(self.prev_bass);

        // Kick / sub onset
        if rise > 35 && bass > 90 {
            let strength = (rise as u16)
                .saturating_add(bass as u16 / 2)
                .min(255) as u8;
            self.beat_flash = self.beat_flash.max(strength);
            self.bass_bloom = self.bass_bloom.max((strength / 2 + 80).min(255));
        } else if bass > 200 && rise > 15 {
            // Sustained hard bass
            self.bass_bloom = self.bass_bloom.max(180);
            self.beat_flash = self.beat_flash.max(140);
        }

        // Hi-hat / sparkle on treble transients
        if treble > 140 && treble > mid.saturating_add(20) {
            let n_sparks = if treble > 200 { 3 } else { 1 };
            for _ in 0..n_sparks {
                let led = 8 + (self.next_rng() as usize % (LED_COUNT - 8).max(1));
                let led = led.min(LED_COUNT - 1);
                self.spark[led] = if treble > 200 { 255 } else { 200 };
                // Sparks from current idle theme high/mid stops (vivid)
                let (_d, m, h) = Self::palette_stops(self.theme);
                let palette = [
                    [h.0, h.1, h.2],
                    [m.0, m.1, m.2],
                    [h.0.max(m.0), h.1 / 2, h.2.max(m.2)],
                    [m.0.max(h.0 / 2), m.1.max(h.1), m.2 / 2],
                ];
                let ci = (self.next_rng() as usize) % palette.len();
                let (sr, sg, sb) = (
                    palette[ci][0],
                    palette[ci][1],
                    palette[ci][2],
                );
                // Normalize toward vivid without going white
                let mx = (sr as u16).max(sg as u16).max(sb as u16).max(1);
                self.spark_rgb[led] = [
                    ((sr as u16 * 220) / mx).min(255) as u8,
                    ((sg as u16 * 220) / mx).min(255) as u8,
                    ((sb as u16 * 220) / mx).min(255) as u8,
                ];
            }
        }

        self.prev_bass = bass;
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
            0 => ((8, 16, 48), (20, 60, 90), (30, 90, 110)),      // Twilight
            1 => ((40, 12, 0), (100, 40, 4), (140, 55, 8)),       // Amber
            2 => ((48, 6, 4), (110, 28, 10), (150, 35, 12)),      // Sunset
            3 => ((40, 28, 4), (110, 80, 10), (140, 100, 14)),    // Honey
            4 => ((6, 28, 8), (20, 80, 28), (30, 110, 40)),       // Moss
            5 => ((32, 6, 40), (70, 20, 90), (100, 30, 120)),     // Orchid
            6 => ((40, 6, 16), (100, 24, 45), (130, 30, 55)),     // Rose
            7 => ((8, 24, 40), (30, 70, 100), (40, 90, 120)),     // Ice
            8 => ((20, 12, 48), (55, 35, 100), (70, 45, 120)),    // Lavender
            9 => ((48, 10, 8), (110, 40, 28), (140, 50, 30)),     // Coral
            // Colorful — rainbow anchors for idle; music uses fixed per-LED set
            10 => ((180, 20, 60), (40, 80, 200), (0, 200, 160)),
            11 => ((80, 0, 50), (255, 0, 160), (0, 255, 120)),    // Neon Pulse
            12 => ((4, 20, 48), (10, 70, 100), (20, 140, 130)),   // Ocean Drift
            13 => ((40, 4, 0), (160, 20, 8), (220, 60, 10)),      // Ember Storm
            14 => ((10, 40, 30), (40, 100, 80), (80, 60, 120)),   // Aurora Soft
            15 => ((0, 40, 80), (0, 180, 220), (200, 0, 255)),    // Voltage
            _ => ((180, 20, 60), (40, 80, 200), (0, 200, 160)),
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
                self.display = [0; LED_COUNT];
                self.music_active = false;
                self.beat_flash = 0;
                self.bass_bloom = 0;
                self.spark = [0; LED_COUNT];
                self.prev_bass = 0;
                self.avg_energy_x16 = 0;
            }
            return false;
        }
        self.music_active
    }

    /// Smooth + contrast vs slow average: ambient floor stays quiet, rises pop.
    /// Think of the average as ~Music %17 ambient — only deviations light hard.
    fn smooth_display(&mut self) {
        let mean = {
            let s: u32 = self.music_bands.iter().map(|&x| x as u32).sum();
            (s / LED_COUNT as u32) as u16
        };

        // Slow EMA (≈1–2 s): avg_x16 = avg_x16*15/16 + mean*16/16
        if self.avg_energy_x16 == 0 {
            self.avg_energy_x16 = mean.saturating_mul(16);
        } else {
            self.avg_energy_x16 = ((self.avg_energy_x16 as u32 * 15 + mean as u32 * 16) / 16) as u16;
        }
        let avg = (self.avg_energy_x16 / 16) as u8;
        // Soft floor under the average (like dim ambient / ~17% feel)
        let floor = (avg as u16 * 40 / 100).min(40) as u8;

        for i in 0..LED_COUNT {
            let raw = self.music_bands[i];
            // Excess over average — bass/rises; near-average → near zero
            let excess = raw.saturating_sub(avg.saturating_add(8));
            // Map excess to full visual range (small jump above avg → clear LED)
            let contrasted = if excess == 0 {
                // Slightly above floor only if clearly above silence
                if raw > floor.saturating_add(12) {
                    ((raw as u16 * 35) / 100).min(50) as u8
                } else {
                    0
                }
            } else {
                // Expand excess: 1..120 → punchy 60..255
                let e = excess as u16;
                (50 + e * 205 / 120).min(255) as u8
            };

            let cur = self.display[i];
            if contrasted >= cur {
                self.display[i] = contrasted;
            } else {
                let drop = ((cur - contrasted) / 2).max(6);
                self.display[i] = cur.saturating_sub(drop);
            }
        }
    }

    /// Boost chroma — never pastel/white.
    fn vivid_rgb(r: u8, g: u8, b: u8, level: u8) -> RGB8 {
        if level < 8 {
            return RGB8::new(0, 0, 0);
        }
        let mut r = r as u16;
        let mut g = g as u16;
        let mut b = b as u16;
        let mx = r.max(g).max(b).max(1);
        let lift = 235u16;
        r = r * lift / mx;
        g = g * lift / mx;
        b = b * lift / mx;
        let mn = r.min(g).min(b);
        r = r.saturating_sub(mn / 2);
        g = g.saturating_sub(mn / 2);
        b = b.saturating_sub(mn / 2);
        let br = level as u16;
        RGB8::new(
            (r * br / 255).min(255) as u8,
            (g * br / 255).min(255) as u8,
            (b * br / 255).min(255) as u8,
        )
    }

    /// Sample theme path at t (0..255): d → m → h → m → d (rich loop).
    fn theme_sample(theme: u8, t: u16) -> (u8, u8, u8) {
        let (d, m, h) = Self::palette_stops(theme);
        let t = t & 255;
        if t < 64 {
            let k = t;
            (
                Self::lerp(d.0, m.0, k, 63),
                Self::lerp(d.1, m.1, k, 63),
                Self::lerp(d.2, m.2, k, 63),
            )
        } else if t < 128 {
            let k = t - 64;
            (
                Self::lerp(m.0, h.0, k, 63),
                Self::lerp(m.1, h.1, k, 63),
                Self::lerp(m.2, h.2, k, 63),
            )
        } else if t < 192 {
            let k = t - 128;
            (
                Self::lerp(h.0, m.0, k, 63),
                Self::lerp(h.1, m.1, k, 63),
                Self::lerp(h.2, m.2, k, 63),
            )
        } else {
            let k = t - 192;
            (
                Self::lerp(m.0, d.0, k, 63),
                Self::lerp(m.1, d.1, k, 63),
                Self::lerp(m.2, d.2, k, 63),
            )
        }
    }

    /// Colorful (theme 0): fixed vivid spectrum — the independent look you liked.
    fn colorful_led_color(led_i: usize, level: u8, anim: u32) -> RGB8 {
        // 12 hard-distinct saturated colors (no white)
        const RGB: [[u8; 3]; 12] = [
            [255, 24, 48],   // crimson
            [255, 90, 0],    // orange
            [255, 170, 0],   // gold-orange
            [220, 0, 160],   // magenta
            [140, 0, 255],   // violet
            [60, 40, 255],   // indigo
            [0, 90, 255],    // blue
            [0, 200, 210],   // teal
            [0, 220, 100],   // spring green
            [0, 180, 255],   // cyan
            [255, 0, 100],   // hot pink
            [180, 0, 255],   // electric purple
        ];
        let idx = (led_i + ((anim / 8) as usize % 12)) % 12;
        let [r, g, b] = RGB[idx];
        let lvl = if led_i < 3 {
            level.saturating_add(level / 4).min(255)
        } else {
            level
        };
        Self::vivid_rgb(r, g, b, lvl)
    }

    /// One distinct color per LED from the idle theme (Colorful = fixed rainbow set).
    fn led_theme_color(theme: u8, led_i: usize, level: u8, anim: u32) -> RGB8 {
        if theme == 10 {
            return Self::colorful_led_color(led_i, level, anim);
        }

        let spread = [0u16, 28, 55, 85, 110, 140, 165, 190, 210, 230, 245, 18];
        let base = spread[led_i % 12];
        let anim_shift = ((anim / 3) % 48) as u16;
        let t = (base + anim_shift + (led_i as u16 * 5)) & 255;
        let (mut r, mut g, mut b) = Self::theme_sample(theme, t);

        match led_i % 4 {
            0 => {
                r = r.saturating_add(r / 3).min(255);
                g = g / 2;
            }
            1 => {
                g = g.saturating_add(g / 3).min(255);
                b = b / 2;
            }
            2 => {
                b = b.saturating_add(b / 3).min(255);
                r = r / 2;
            }
            _ => {
                r = r.saturating_add(r / 5).min(255);
                b = b.saturating_add(b / 5).min(255);
                g = g / 2;
            }
        }

        let lvl = if led_i < 3 {
            level.saturating_add(level / 5).min(255)
        } else {
            level
        };
        Self::vivid_rgb(r, g, b, lvl)
    }

    fn theme_punch(theme: u8, led_i: usize) -> RGB8 {
        // Punch uses the same per-LED identity at peak level
        Self::led_theme_color(theme, led_i, 255, 0)
    }

    fn mix(a: RGB8, b: RGB8, b_w: u8) -> RGB8 {
        if b_w == 0 {
            return a;
        }
        if b_w >= 250 {
            return b;
        }
        let w = b_w as u16;
        let inv = 255 - w;
        RGB8::new(
            ((a.r as u16 * inv + b.r as u16 * w) / 255) as u8,
            ((a.g as u16 * inv + b.g as u16 * w) / 255) as u8,
            ((a.b as u16 * inv + b.b as u16 * w) / 255) as u8,
        )
    }

    fn render_music<W>(&mut self, led: &mut W)
    where
        W: SmartLedsWrite,
        W::Color: From<RGB8>,
    {
        self.smooth_display();

        // Decay effects
        self.beat_flash = self.beat_flash.saturating_sub(18);
        self.bass_bloom = self.bass_bloom.saturating_sub(14);
        for i in 0..LED_COUNT {
            self.spark[i] = self.spark[i].saturating_sub(32);
        }

        let pct = music_level();
        let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];

        let anim = self.pulse_tick;
        let peak = self.display.iter().copied().max().unwrap_or(0);
        let avg = {
            let s: u32 = self.display.iter().map(|&x| x as u32).sum();
            (s / LED_COUNT as u32) as u8
        };

        // Sparse mask: never fill all 12 — leave gaps so the strip "breathes" with the beat.
        // Density scales with energy; phase rotates so dark slots move (rhythmic, not static).
        let step = if peak > 200 || self.beat_flash > 100 {
            2u32 // every other LED lit (6 on / 6 off)
        } else if avg > 90 {
            2
        } else if avg > 40 {
            3 // every 3rd (4 on)
        } else {
            4 // sparse (3 on)
        };
        // On hard kick, briefly allow a second phase offset (two sparse sets) without solid fill
        let phase = (anim
            .wrapping_add((self.bass_bloom as u32) / 20)
            .wrapping_add(if self.beat_flash > 60 { 1 } else { 0 }))
            % step.max(1);

        for i in 0..LED_COUNT {
            let mut lvl = self.display[i];
            if i < 3 {
                let add = match i {
                    0 => self.bass_bloom / 2,
                    1 => self.bass_bloom / 3,
                    _ => self.bass_bloom / 4,
                };
                lvl = lvl.saturating_add(add);
            }

            let sp = self.spark[i];
            // Slot is "on" if it matches the rotating sparse grid, or has a spark, or strong solo peak
            let in_pattern = ((i as u32).wrapping_sub(phase) % step) == 0;
            let strong_solo = lvl > 200 && (i as u32 + anim) % 2 == 0;
            let active = in_pattern || sp > 20 || strong_solo;

            if !active || lvl < 10 {
                frame[i] = RGB8::new(0, 0, 0);
                continue;
            }

            let mut col = Self::led_theme_color(self.theme, i, lvl, anim);

            if sp > 8 {
                let [sr, sg, sb] = self.spark_rgb[i];
                let w = (sp as u16 * 160 / 255).min(160) as u8;
                col = Self::mix(col, RGB8::new(sr, sg, sb), w);
            }

            if self.beat_flash > 10 && in_pattern {
                let flash_w = if i < 3 {
                    (self.beat_flash as u16 * 180 / 255) as u8
                } else {
                    self.beat_flash / 3
                };
                let punch = Self::theme_punch(self.theme, i);
                col = Self::mix(col, punch, flash_w);
            }

            frame[i] = col;
        }

        // Global intensity from peak + user music slider
        let mut global = ((peak as u16 * pct as u16) / 100).min(255) as u8;
        // Keep quiet passages dim; open up on real energy
        if global < 35 {
            global = global / 2;
        } else {
            global = 18 + ((global as u16 - 35) * 237 / 220) as u8;
        }
        // Beat flash lifts global briefly
        if self.beat_flash > 40 {
            global = global.saturating_add(self.beat_flash / 5).min(255);
        }

        write_music_frame(
            led,
            &frame,
            global.max(if peak > 0 { 6 } else { 0 }),
        );
        self.pulse_tick = self.pulse_tick.wrapping_add(1);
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
            self.render_music(led);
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
