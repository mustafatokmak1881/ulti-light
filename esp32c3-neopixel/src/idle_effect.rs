//! Bardak altı / gece ambient: çok düşük parlaklıkta yavaş gökyüzü geçişi.
//!
//! Gündüz neredeyse görünmez; karanlıkta hafif turkuaz–lacivert–mor nefes alır.

use crate::constants::LED_COUNT;
use crate::led_io::write_idle_frame;
use smart_leds::{RGB8, SmartLedsWrite};

/// Tek idle karesi arası (seri okuma + animasyon).
pub const IDLE_TICK_MS: u32 = 85;

pub struct IdleAnimator {
    phase: u32,
}

impl IdleAnimator {
    pub fn new() -> Self {
        Self { phase: 0 }
    }

    /// 0..255 arası yavaş gökyüzü tonu (twilight paleti).
    fn twilight_rgb(t: u8) -> RGB8 {
        let t = t as u16;
        let (r, g, b) = if t < 86 {
            let k = t;
            (12 + k * 10 / 86, 22 + k * 45 / 86, 55 + k * 35 / 86)
        } else if t < 171 {
            let k = t - 86;
            (22 + k * 20 / 85, 67 + k * 28 / 85, 90 + k * 18 / 85)
        } else {
            let k = t - 171;
            (42 - k * 22 / 84, 95 - k * 45 / 84, 108 - k * 38 / 84)
        };
        RGB8::new(r as u8, g as u8, b as u8)
    }

    /// Yavaş nefes: 0..255 (write_idle_frame 8..22 parlaklığa map eder).
    fn breath_wave(phase: u32) -> u8 {
        let w = ((phase >> 5) & 0xFF) as u16;
        if w < 128 {
            (w * 2) as u8
        } else {
            ((255 - w) * 2) as u8
        }
    }

    pub fn render<W>(&mut self, led: &mut W)
    where
        W: SmartLedsWrite,
        W::Color: From<RGB8>,
    {
        let breath = Self::breath_wave(self.phase);
        let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];
        for (i, px) in frame.iter_mut().enumerate() {
            let offset = (i as u32).wrapping_mul(19);
            let color_t = ((self.phase.wrapping_add(offset)) >> 7) as u8;
            *px = Self::twilight_rgb(color_t);
        }
        write_idle_frame(led, &frame, breath);
        self.phase = self.phase.wrapping_add(1);
    }
}
