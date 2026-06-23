//! Bardak altı / gece ambient: düşük parlaklıkta yavaş gökyüzü geçişi.
//!
//! Alacakaranlık turkuaz–lacivert–mor; bardak altından hafif ışık süzülsün diye
//! ton aynı, parlaklık bir kademe yukarı.

use crate::constants::LED_COUNT;
use crate::led_io::write_idle_frame;
use smart_leds::{RGB8, SmartLedsWrite};

/// Tek idle karesi arası (seri okuma + animasyon).
pub const IDLE_TICK_MS: u32 = 70;

/// Tam nabız döngüsü (~3,5 sn @ 70 ms tick).
const PULSE_PERIOD: u32 = 50;

pub struct IdleAnimator {
    color_phase: u32,
    pulse_tick: u32,
}

impl IdleAnimator {
    pub fn new() -> Self {
        Self {
            color_phase: 0,
            pulse_tick: 0,
        }
    }

    /// 0..255 arası yavaş gökyüzü tonu (twilight paleti — bir kademe daha açık).
    fn twilight_rgb(t: u8) -> RGB8 {
        let t = t as u16;
        let (r, g, b) = if t < 86 {
            let k = t;
            (18 + k * 14 / 86, 32 + k * 52 / 86, 72 + k * 40 / 86)
        } else if t < 171 {
            let k = t - 86;
            (32 + k * 26 / 85, 84 + k * 34 / 85, 108 + k * 22 / 85)
        } else {
            let k = t - 171;
            (58 - k * 26 / 84, 118 - k * 48 / 84, 130 - k * 42 / 84)
        };
        RGB8::new(r as u8, g as u8, b as u8)
    }

    /// S-eğrisi: ani sıçrama yok, yumuşak yükseliş / iniş.
    fn smoothstep(t: u16) -> u8 {
        let t = t.min(255) as u32;
        let v = t * t * (768 - 2 * t) / 255 / 255;
        v.min(255) as u8
    }

    /// Hafif kalp atışı: yavaş parlaklaş → yavaş sönüm (0..255).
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

    pub fn render<W>(&mut self, led: &mut W)
    where
        W: SmartLedsWrite,
        W::Color: From<RGB8>,
    {
        let breath = Self::heartbeat_pulse(self.pulse_tick);
        let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];
        for (i, px) in frame.iter_mut().enumerate() {
            let offset = (i as u32).wrapping_mul(19);
            let color_t = ((self.color_phase.wrapping_add(offset)) >> 8) as u8;
            *px = Self::twilight_rgb(color_t);
        }
        write_idle_frame(led, &frame, breath);
        self.color_phase = self.color_phase.wrapping_add(1);
        self.pulse_tick = self.pulse_tick.wrapping_add(1);
    }
}
