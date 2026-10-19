//! Idle ambient + circular volume-arc visualizer on a 12-LED ring.
//!
//! Sound level decides how many LEDs light around the circle:
//!   Sessiz = 0 LED; ses yükseldikçe 1…12 (klasik VU, sabit yön).
//! Each LED has a fixed vivid color (no white). Theme-independent.
//!

use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use crate::constants::LED_COUNT;
use crate::led_brightness::music_level;
use crate::led_io::{write_idle_frame, write_music_frame};
use embassy_time::{Duration, Instant};
use smart_leds::{RGB8, SmartLedsWrite};

pub const IDLE_THEME_COUNT: u8 = 16;
/// Main loop tick when music is quiet — slow for power/heat.
pub const IDLE_TICK_MS: u32 = 70;
/// Main loop tick when music is active — near real-time VU (~50 fps).
pub const MUSIC_ACTIVE_TICK_MS: u32 = 18;
const PULSE_PERIOD: u32 = 50;
/// Hold after last spectrum packet. Desktop bursts 3× silence on end,
/// so this only bridges brief BLE gaps without creating a "lag tail".
const MUSIC_HOLD_MS: u64 = 22;

static SUPPRESS_IDLE: AtomicBool = AtomicBool::new(false);
/// Last host traffic (ms since boot). Used to release stale Ls1 when the PC
/// disconnects without sending Ls0 — otherwise the ring stays pure black.
static LAST_HOST_MS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// If suppress is on and no host packet for this long → auto-clear (safety net).
/// Host gone (WiFi drop / wrong password) — release black ring quickly.
const STALE_SUPPRESS_MS: u32 = 4_000;

pub fn set_suppress_idle(on: bool) {
    let prev = SUPPRESS_IDLE.load(Ordering::Relaxed);
    SUPPRESS_IDLE.store(on, Ordering::Relaxed);
    if prev != on {
        esp_println::println!("[idle] suppress_idle {} → {}", prev, on);
    }
    if on {
        // Fresh Ls1 counts as host activity.
        note_host_activity();
    }
}

pub fn suppress_idle() -> bool {
    SUPPRESS_IDLE.load(Ordering::Relaxed)
}

/// Call whenever a host command / music frame arrives (USB, BLE, or WiFi).
pub fn note_host_activity() {
    LAST_HOST_MS.store(Instant::now().as_millis() as u32, Ordering::Relaxed);
}

/// If Game/Music mode left Ls1 on and the host vanished, clear suppress so
/// ambient idle returns instead of a permanent black ring.
pub fn maybe_release_stale_suppress() {
    if !SUPPRESS_IDLE.load(Ordering::Relaxed) {
        return;
    }
    let last = LAST_HOST_MS.load(Ordering::Relaxed);
    if last == 0 {
        return;
    }
    let now = Instant::now().as_millis() as u32;
    let elapsed = now.wrapping_sub(last);
    if elapsed >= STALE_SUPPRESS_MS {
        esp_println::println!(
            "[idle] stale suppress ({} ms no host) → release, resume ambient",
            elapsed
        );
        set_suppress_idle(false);
    }
}

pub struct IdleAnimator {
    color_phase: u32,
    pulse_tick: u32,
    theme: u8,
    music_bands: [u8; LED_COUNT],
    display: [u8; LED_COUNT],
    music_until: Instant,
    music_active: bool,
    rng: u32,
    prev_bass: u8,
    beat_flash: u8,
    spark: [u8; LED_COUNT],
    spark_rgb: [[u8; 3]; LED_COUNT],
    bass_bloom: u8,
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
        if bands.iter().any(|&b| b > 0) {
            self.music_until = Instant::now() + Duration::from_millis(MUSIC_HOLD_MS);
            self.music_active = true;
            self.detect_onset_and_fx();
        } else {
            // Explicit silence → drop music mode immediately. Desktop sends
            // a burst of silence frames so we exit promptly over lossy BLE.
            self.music_bands = [0; LED_COUNT];
            self.display = [0; LED_COUNT];
            self.music_active = false;
            self.beat_flash = 0;
            self.bass_bloom = 0;
            self.spark = [0; LED_COUNT];
            self.music_until = Instant::from_ticks(0);
        }
    }

    /// Fast path used by the main loop to pick a tick interval (music active → fast).
    #[inline]
    pub fn is_music_active(&self) -> bool {
        self.music_active && Instant::now() < self.music_until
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

    fn detect_onset_and_fx(&mut self) {
        let bass = Self::bass_peak(&self.music_bands);
        let mid = Self::mid_peak(&self.music_bands);
        let treble = Self::treble_peak(&self.music_bands);
        let rise = bass.saturating_sub(self.prev_bass);

        if rise > 18 && bass > 50 {
            let strength = (rise as u16)
                .saturating_add(bass as u16 / 2)
                .min(255) as u8;
            self.beat_flash = self.beat_flash.max(strength);
            self.bass_bloom = self.bass_bloom.max((strength / 2 + 80).min(255));
        } else if bass > 140 && rise > 8 {
            self.bass_bloom = self.bass_bloom.max(180);
            self.beat_flash = self.beat_flash.max(140);
        }

        if treble > 90 && treble > mid.saturating_add(10) {
            let n_sparks = if treble > 200 { 3 } else { 1 };
            for _ in 0..n_sparks {
                let led = 8 + (self.next_rng() as usize % (LED_COUNT - 8).max(1));
                let led = led.min(LED_COUNT - 1);
                self.spark[led] = if treble > 200 { 255 } else { 200 };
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
            0 => ((8, 16, 48), (20, 60, 90), (30, 90, 110)),
            1 => ((40, 12, 0), (100, 40, 4), (140, 55, 8)),
            2 => ((48, 6, 4), (110, 28, 10), (150, 35, 12)),
            3 => ((40, 28, 4), (110, 80, 10), (140, 100, 14)),
            4 => ((6, 28, 8), (20, 80, 28), (30, 110, 40)),
            5 => ((32, 6, 40), (70, 20, 90), (100, 30, 120)),
            6 => ((40, 6, 16), (100, 24, 45), (130, 30, 55)),
            7 => ((8, 24, 40), (30, 70, 100), (40, 90, 120)),
            8 => ((20, 12, 48), (55, 35, 100), (70, 45, 120)),
            9 => ((48, 10, 8), (110, 40, 28), (140, 50, 30)),
            10 => ((180, 20, 60), (40, 80, 200), (0, 200, 160)),
            11 => ((80, 0, 50), (255, 0, 160), (0, 255, 120)),
            12 => ((4, 20, 48), (10, 70, 100), (20, 140, 130)),
            13 => ((40, 4, 0), (160, 20, 8), (220, 60, 10)),
            14 => ((10, 40, 30), (40, 100, 80), (80, 60, 120)),
            15 => ((0, 40, 80), (0, 180, 220), (200, 0, 255)),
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
        let mut raw = peak;
        if mean > raw / 2 {
            raw = raw.max(mean);
        }
        if bass > raw {
            raw = ((raw as u16 + bass as u16) / 2) as u8;
        }

        let energy = raw;
        self.avg_energy_x16 = (energy as u16) * 16;

        let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];
        if energy >= 6 {
            let e = energy as u32;
            let level_x256 = (e * e * (LED_COUNT as u32) * 256) / (255 * 255);
            let lit_full = (level_x256 / 256).min(LED_COUNT as u32) as usize;
            let frac = (level_x256 % 256) as u16;

            let pct = music_level().max(1) as u16;
            let body = (80u16 + (energy as u16 * 175) / 255).min(255);
            let body = (body * pct / 100).min(255);

            for i in 0..LED_COUNT {
                let slot: u16 = if i < lit_full {
                    255
                } else if i == lit_full && lit_full < LED_COUNT && frac > 0 {
                    frac.max(32)
                } else {
                    0
                };
                if slot == 0 {
                    continue;
                }
                let br = (body * slot / 255).min(255) as u8;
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
        // 0=flash 1=bomb 2=smoke 3=music 4=suppress-clear 5=idle-theme
        let path: u8;
        if crate::games::cs2::flash_overlay::active() {
            path = 0;
            Self::log_path(path);
            crate::games::cs2::flash_overlay::render(led, Self::heartbeat_pulse(self.pulse_tick));
            self.pulse_tick = self.pulse_tick.wrapping_add(1);
            return;
        }
        if crate::games::cs2::bomb_ticker::active() {
            path = 1;
            Self::log_path(path);
            crate::games::cs2::bomb_ticker::render(led);
            self.pulse_tick = self.pulse_tick.wrapping_add(1);
            return;
        }
        if crate::games::cs2::smoke_overlay::active() {
            path = 2;
            Self::log_path(path);
            crate::games::cs2::smoke_overlay::render(led, Self::heartbeat_pulse(self.pulse_tick));
            self.pulse_tick = self.pulse_tick.wrapping_add(1);
            return;
        }

        if self.music_still_active() {
            path = 3;
            Self::log_path(path);
            self.render_music(led);
            return;
        }

        if suppress_idle() {
            path = 4;
            Self::log_path(path);
            crate::led_io::clear_leds(led);
            self.pulse_tick = self.pulse_tick.wrapping_add(1);
            return;
        }

        path = 5;
        Self::log_path(path);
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

    fn log_path(path: u8) {
        static LAST: AtomicU8 = AtomicU8::new(255);
        let prev = LAST.load(Ordering::Relaxed);
        if prev != path {
            LAST.store(path, Ordering::Relaxed);
            let name = match path {
                0 => "cs2_flash",
                1 => "cs2_bomb",
                2 => "cs2_smoke",
                3 => "music",
                4 => "suppress_idle→CLEAR",
                5 => "idle_theme",
                _ => "?",
            };
            esp_println::println!("[idle] render path → {name}");
        }
    }
}
