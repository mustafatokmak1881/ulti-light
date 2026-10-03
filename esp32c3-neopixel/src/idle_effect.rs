//! Coaster ambient: slow color crossfade at low brightness + soft pulse.
//!
//! Themes are selected via serial lines `i0`…`i9` (default 0 = twilight).
//! Music reactivity: host sends `m0`…`m255` (intensity). While recent, the
//! pulse follows the audio level instead of the slow heartbeat.

use crate::constants::LED_COUNT;
use crate::led_io::write_idle_frame;
use embassy_time::{Duration, Instant};
use smart_leds::{RGB8, SmartLedsWrite};

pub const IDLE_THEME_COUNT: u8 = 10;

/// Between idle frames (serial read + animation).
pub const IDLE_TICK_MS: u32 = 70;

/// Full pulse cycle (~3.5 s @ 70 ms tick).
const PULSE_PERIOD: u32 = 50;

/// How long a music level stays "fresh" without a new `m` packet.
const MUSIC_HOLD_MS: u64 = 280;

pub struct IdleAnimator {
    color_phase: u32,
    pulse_tick: u32,
    theme: u8,
    /// Last music intensity (0 = silent / inactive).
    music_level: u8,
    /// When the last music packet was received.
    music_until: Instant,
}

impl IdleAnimator {
    pub fn new() -> Self {
        Self {
            color_phase: 0,
            pulse_tick: 0,
            theme: 0,
            music_level: 0,
            music_until: Instant::from_ticks(0),
        }
    }

    pub fn set_theme(&mut self, id: u8) {
        self.theme = id.min(IDLE_THEME_COUNT - 1);
        // Snap animation so a theme change is visible immediately, not mid-cycle.
        self.color_phase = 0;
        self.pulse_tick = 0;
    }

    /// Host sent `mXXX` — drive the ambient with audio level for a short window.
    pub fn set_music_level(&mut self, level: u8) {
        self.music_level = level;
        self.music_until = Instant::now() + Duration::from_millis(MUSIC_HOLD_MS);
    }

    /// Apply theme and push one idle frame to the LEDs (serial `iN` handler).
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

    /// Three-stop slow gradient (dark → mid → light).
    fn palette_rgb(theme: u8, t: u8) -> RGB8 {
        let (d, m, h) = match theme {
            0 => ((18u8, 32, 72), (58, 118, 130), (40, 95, 115)), // twilight
            1 => ((42, 20, 4), (130, 62, 14), (105, 50, 12)),     // amber
            2 => ((52, 12, 8), (145, 48, 20), (115, 35, 14)),    // sunset
            3 => ((48, 36, 8), (155, 120, 28), (120, 92, 20)),   // honey
            4 => ((14, 32, 12), (48, 105, 40), (36, 82, 30)),    // moss
            5 => ((38, 14, 48), (100, 48, 120), (78, 38, 95)),   // orchid
            6 => ((48, 14, 24), (125, 48, 70), (98, 38, 55)),    // rose
            7 => ((20, 38, 52), (78, 118, 138), (62, 98, 118)),  // ice
            8 => ((30, 24, 58), (92, 75, 130), (72, 58, 102)),   // lavender
            9 => ((52, 20, 16), (140, 72, 52), (110, 55, 40)),   // coral
            _ => ((18, 32, 72), (58, 118, 130), (40, 95, 115)),
        };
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

    /// Returns true while a recent music packet is still driving the ambient.
    #[inline]
    fn music_active(&self) -> bool {
        Instant::now() < self.music_until && self.music_level > 0
    }

    pub fn render<W>(&mut self, led: &mut W)
    where
        W: SmartLedsWrite,
        W::Color: From<RGB8>,
    {
        // Game overlays still win over both idle and music.
        if crate::games::cs2::flash_overlay::active() {
            let breath = if self.music_active() {
                self.music_level
            } else {
                Self::heartbeat_pulse(self.pulse_tick)
            };
            crate::games::cs2::flash_overlay::render(led, breath);
            self.pulse_tick = self.pulse_tick.wrapping_add(1);
            return;
        }
        if crate::games::cs2::bomb_ticker::active() {
            crate::games::cs2::bomb_ticker::render(led);
            self.pulse_tick = self.pulse_tick.wrapping_add(1);
            return;
        }
        if crate::games::cs2::smoke_overlay::active() {
            let breath = if self.music_active() {
                self.music_level
            } else {
                Self::heartbeat_pulse(self.pulse_tick)
            };
            crate::games::cs2::smoke_overlay::render(led, breath);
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

        let breath = if self.music_active() {
            // Audio drives the pulse directly (already 0–255).
            // Slight gamma so quiet parts stay dimmer and peaks punch.
            let l = self.music_level as u16;
            let boosted = (l * l / 255).min(255) as u8;
            boosted.max(self.music_level / 2) // keep some floor when music is present
        } else {
            Self::heartbeat_pulse(self.pulse_tick)
        };

        write_idle_frame(led, &frame, breath);
        self.color_phase = self.color_phase.wrapping_add(1);
        self.pulse_tick = self.pulse_tick.wrapping_add(1);
    }
}
