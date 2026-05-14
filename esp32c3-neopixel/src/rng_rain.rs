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
    if t < 22 {
        RGB8::new(235, 10, 35)
    } else if t < 40 {
        RGB8::new(255, 25, 70)
    } else if t < 55 {
        RGB8::new(200, 15, 140)
    } else if t < 70 {
        RGB8::new(130, 25, 220)
    } else if t < 85 {
        RGB8::new(45, 55, 255)
    } else {
        RGB8::new(25, 20, 200)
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

/// Master Yi **E** — çimen / wuju yeşili.
#[inline]
pub fn yi_e_grass_drop(rng: &mut XorShift) -> RGB8 {
    let t = rng.next_u32() % 100;
    if t < 38 {
        RGB8::new(40, 255, 95)
    } else if t < 68 {
        RGB8::new(25, 210, 88)
    } else if t < 88 {
        RGB8::new(70, 235, 120)
    } else {
        RGB8::new(15, 165, 72)
    }
}

/// Master Yi **R** — altın‑yeşil Highlander izi.
#[inline]
pub fn yi_r_gold_green_drop(rng: &mut XorShift) -> RGB8 {
    let t = rng.next_u32() % 100;
    if t < 32 {
        RGB8::new(255, 215, 55)
    } else if t < 58 {
        RGB8::new(200, 255, 70)
    } else if t < 78 {
        RGB8::new(120, 255, 90)
    } else if t < 92 {
        RGB8::new(255, 190, 40)
    } else {
        RGB8::new(90, 220, 100)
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
        30 => yi_e_grass_drop(rng),
        31 => yi_r_gold_green_drop(rng),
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
        4 => RGB8::new(38, 8, 52),
        30 => RGB8::new(6, 42, 18),
        31 => RGB8::new(48, 62, 10),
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
