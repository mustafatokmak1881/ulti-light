//! Idle ambient + circular volume-arc visualizer on a 12-LED ring.
//!
//! Sound level decides how many LEDs light around the circle:
//!   Sessiz = 0 LED; ses yükseldikçe 1…12 (klasik VU, sabit yön).
//! Each LED has a fixed vivid color (no white). Theme-independent.
//!

use core::sync::atomic::{AtomicBool, Ordering};
use crate::constants::LED_COUNT;
use crate::led_brightness::music_level;
use crate::led_io::{write_idle_frame, write_music_frame};
use embassy_time::{Duration, Instant};
use smart_leds::{RGB8, SmartLedsWrite};

pub const IDLE_THEME_COUNT: u8 = 16;
pub const IDLE_TICK_MS: u32 = 70;
const PULSE_PERIOD: u32 = 50;
/// Hold after last spectrum packet (desktop ~8–24 ms).
const MUSIC_HOLD_MS: u64 = 90; // short hold; silence packets clear mode immediately

/// When true (Game only / Music only), skip idle ambient — LEDs stay off between FX/music.
static SUPPRESS_IDLE: AtomicBool = AtomicBool::new(false);

pub fn set_suppress_idle(on: bool) {
    SUPPRESS_IDLE.store(on, Ordering::Relaxed);
}

pub fn suppress_idle() -> bool {
    SUPPRESS_IDLE.load(Ordering::Relaxed)
}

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
        if bands.iter().any(|&b| b > 8) {
            // Audible energy → refresh VU window.
            self.music_until = Instant::now() + Duration::from_millis(MUSIC_HOLD_MS);
            self.music_active = true;
            self.detect_onset_and_fx();
        } else {
            // Near-silence / explicit zero → drop music mode immediately (no lag tail).
            self.music_bands = [0; LED_COUNT];
            self.display = [0; LED_COUNT];
            self.music_active = false;
            self.beat_flash = 0;
            self.bass_bloom = 0;
            self.spark = [0; LED_COUNT];
            self.music_until = Instant::from_ticks(0);
        }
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
        if rise > 18 && bass > 50 {
            let strength = (rise as u16)
                .saturating_add(bass as u16 / 2)
                .min(255) as u8;
            self.beat_flash = self.beat_flash.max(strength);
            self.bass_bloom = self.bass_bloom.max((strength / 2 + 80).min(255));
        } else if bass > 140 && rise > 8 {
            // Sustained hard bass
            self.bass_bloom = self.bass_bloom.max(180);
            self.beat_flash = self.beat_flash.max(140);
        }

        // Hi-hat / sparkle on treble transients
        if treble > 90 && treble > mid.saturating_add(10) {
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

    fn render_music<W>(&mut self, led: &mut W)
    where
        W: SmartLedsWrite,
        W::Color: From<RGB8>,
    {
        // --- Classic 12-LED circular VU meter ---
        // Sound level → how many LEDs from index 0 are ON (0…12).
        // Vivid fixed colors per LED. Silence → all off.

        const COLORS: [(u8, u8, u8); 12] = [
            (255, 20, 40),
            (255, 90, 0),
            (255, 200, 0),
            (80, 255, 20),
            (0, 220, 90),
            (0, 230, 220),
            (20, 120, 255),
            (50, 40, 255),
            (140, 0, 255),
            (220, 0, 200),
            (255, 0, 120),
            (255, 60, 60),
        ];

        let mut peak = 0u8;
        let mut sum = 0u32;
        for &v in &self.music_bands {
            peak = peak.max(v);
            sum += v as u32;
        }
        let mean = (sum / LED_COUNT as u32) as u8;
        let bass = Self::bass_peak(&self.music_bands);
        // Single VU level: peak dominates, mean + bass help
        let mut raw = peak;
        if mean > raw / 2 {
            raw = raw.max(mean);
        }
        if bass > raw {
            raw = ((raw as u16 + bass as u16) / 2) as u8;
        }

        // Ballistics: instant rise, quick fall so the meter follows the music
        let cur = (self.avg_energy_x16 / 16) as u8;
        let energy = if raw >= cur {
            raw
        } else if raw == 0 {
            0 // hard zero when host says silence
        } else {
            cur.saturating_sub(((cur - raw) * 2 / 3).max(8))
        };
        self.avg_energy_x16 = (energy as u16) * 16;

        // Quadratic fill 0..12 (12 is hard). Use 8.8 fixed-point for smooth partial tip LED.
        let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];
        if energy >= 6 {
            let e = energy as u32;
            // level_x256: 0 .. 12*256 — fractional VU position
            let level_x256 = (e * e * (LED_COUNT as u32) * 256) / (255 * 255);
            let lit_full = (level_x256 / 256) as usize; // fully-on LEDs
            let frac = (level_x256 % 256) as u16; // 0..255 partial on next LED
            let lit_full = lit_full.min(LED_COUNT);

            let pct = music_level().max(1) as u16;
            // Global brightness tracks energy (dim when quiet, bright on peaks)
            let body = (40u16 + (energy as u16 * 200) / 255).min(255);
            let body = (body * pct / 100).min(255);

            for i in 0..LED_COUNT {
                // How "on" is this slot? 0 = off, 255 = full
                let slot: u16 = if i < lit_full {
                    255
                } else if i == lit_full && lit_full < LED_COUNT && frac > 0 {
                    frac.max(24) // partial tip — still visible
                } else {
                    0
                };
                if slot == 0 {
                    continue;
                }

                // Per-LED variation from spectrum band (adds shimmer / dynamics)
                let band = self.music_bands[i] as u16;
                let band_mod = 180 + band * 75 / 255; // 180..255

                // Base LEDs slightly softer than the tip region for depth
                let pos_mod = if i + 1 < lit_full {
                    200u16 + (i as u16 * 40 / LED_COUNT as u16)
                } else {
                    255
                };

                let br = (body * slot / 255 * band_mod / 255 * pos_mod / 255).min(255) as u8;
                let br = br.max(if slot > 0 { 20 } else { 0 });

                let (r, g, b) = COLORS[i];
                frame[i] = RGB8::new(
                    (r as u16 * br as u16 / 255) as u8,
                    (g as u16 * br as u16 / 255) as u8,
                    (b as u16 * br as u16 / 255) as u8,
                );
            }
        }

        write_music_frame(led, &frame, 255);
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

        // Game only / Music only: no idle ambient between effects
        if suppress_idle() {
            crate::led_io::clear_leds(led);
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
