use smart_leds::RGB8;

pub struct XorShift(pub u32);

impl XorShift {
    pub fn next_u32(&mut self) -> u32 {
        let x = self.0;
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        x.wrapping_add(self.0)
    }
}

#[inline]
pub fn warm_bullet(rng: &mut XorShift) -> RGB8 {
    let t = rng.next_u32() % 100;
    if t < 50 {
        RGB8::new(255, 230, 100)
    } else if t < 82 {
        RGB8::new(255, 150, 45)
    } else {
        RGB8::new(255, 70, 25)
    }
}

#[inline]
pub fn mf_e_rain_drop(rng: &mut XorShift) -> RGB8 {
    let t = rng.next_u32() % 100;
    if t < 36 {
        RGB8::new(255, 85, 28)
    } else if t < 64 {
        RGB8::new(220, 55, 22)
    } else if t < 84 {
        RGB8::new(255, 130, 48)
    } else {
        RGB8::new(190, 55, 38)
    }
}

#[inline]
pub fn mf_e_rain_fire_mix_drop(rng: &mut XorShift) -> RGB8 {
    let t = rng.next_u32() % 100;
    if t < 24 {
        RGB8::new(30, 110, 255)
    } else if t < 42 {
        RGB8::new(70, 170, 255)
    } else if t < 58 {
        RGB8::new(255, 200, 55)
    } else if t < 74 {
        RGB8::new(255, 110, 25)
    } else if t < 88 {
        RGB8::new(255, 55, 12)
    } else {
        RGB8::new(180, 210, 255)
    }
}

#[inline]
pub fn mfult_fire_bullet(rng: &mut XorShift) -> RGB8 {
    let t = rng.next_u32() % 100;
    if t < 40 {
        RGB8::new(255, 72, 8)
    } else if t < 68 {
        RGB8::new(255, 105, 14)
    } else if t < 88 {
        RGB8::new(255, 155, 28)
    } else {
        RGB8::new(255, 195, 55)
    }
}

#[inline]
pub fn rain_drop_rgb(palette: u8, mfult_fire: bool, rng: &mut XorShift) -> RGB8 {
    if mfult_fire {
        return mfult_fire_bullet(rng);
    }
    match palette {
        3 => mf_e_rain_drop(rng),
        4 => mf_e_rain_fire_mix_drop(rng),
        _ => warm_bullet(rng),
    }
}

#[inline]
pub fn rain_mist_rgb(palette: u8, mfult_fire: bool) -> RGB8 {
    if mfult_fire {
        return RGB8::new(72, 28, 6);
    }
    match palette {
        3 => RGB8::new(52, 22, 12),
        4 => RGB8::new(42, 26, 48),
        _ => RGB8::new(38, 20, 8),
    }
}

#[inline]
pub fn decay_px(c: RGB8) -> RGB8 {
    RGB8::new(
        (c.r as u16 * 58 / 100).min(255) as u8,
        (c.g as u16 * 58 / 100).min(255) as u8,
        (c.b as u16 * 58 / 100).min(255) as u8,
    )
}

#[inline]
pub fn add_px(a: RGB8, b: RGB8) -> RGB8 {
    RGB8::new(
        a.r.saturating_add(b.r).min(255),
        a.g.saturating_add(b.g).min(255),
        a.b.saturating_add(b.b).min(255),
    )
}
