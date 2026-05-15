//! ESP `rng_rain.rs` ile aynı renk dağılımı; piksel tipi `[u8; 3]`.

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
fn rgb(r: u8, g: u8, b: u8) -> [u8; 3] {
    [r, g, b]
}

#[inline]
pub fn decay_px(c: [u8; 3]) -> [u8; 3] {
    [
        (c[0] as u16 * 58 / 100).min(255) as u8,
        (c[1] as u16 * 58 / 100).min(255) as u8,
        (c[2] as u16 * 58 / 100).min(255) as u8,
    ]
}

#[inline]
pub fn add_px(a: [u8; 3], b: [u8; 3]) -> [u8; 3] {
    [
        a[0].saturating_add(b[0]).min(255),
        a[1].saturating_add(b[1]).min(255),
        a[2].saturating_add(b[2]).min(255),
    ]
}

#[inline]
fn mf_e_rain_drop(rng: &mut XorShift) -> [u8; 3] {
    let t = rng.next_u32() % 100;
    if t < 36 {
        rgb(255, 85, 28)
    } else if t < 64 {
        rgb(220, 55, 22)
    } else if t < 84 {
        rgb(255, 130, 48)
    } else {
        rgb(190, 55, 38)
    }
}

#[inline]
fn mf_e_rain_fire_mix_drop(rng: &mut XorShift) -> [u8; 3] {
    let t = rng.next_u32() % 100;
    if t < 22 {
        rgb(235, 10, 35)
    } else if t < 40 {
        rgb(255, 25, 70)
    } else if t < 55 {
        rgb(200, 15, 140)
    } else if t < 70 {
        rgb(130, 25, 220)
    } else if t < 85 {
        rgb(45, 55, 255)
    } else {
        rgb(25, 20, 200)
    }
}

#[inline]
fn mfult_fire_bullet(rng: &mut XorShift) -> [u8; 3] {
    let t = rng.next_u32() % 100;
    if t < 40 {
        rgb(255, 72, 8)
    } else if t < 68 {
        rgb(255, 105, 14)
    } else if t < 88 {
        rgb(255, 155, 28)
    } else {
        rgb(255, 195, 55)
    }
}

#[inline]
fn yi_e_grass_drop(rng: &mut XorShift) -> [u8; 3] {
    let t = rng.next_u32() % 100;
    if t < 38 {
        rgb(40, 255, 95)
    } else if t < 68 {
        rgb(25, 210, 88)
    } else if t < 88 {
        rgb(70, 235, 120)
    } else {
        rgb(15, 165, 72)
    }
}

#[inline]
fn yi_r_gold_green_drop(rng: &mut XorShift) -> [u8; 3] {
    let t = rng.next_u32() % 100;
    if t < 32 {
        rgb(255, 215, 55)
    } else if t < 58 {
        rgb(200, 255, 70)
    } else if t < 78 {
        rgb(120, 255, 90)
    } else if t < 92 {
        rgb(255, 190, 40)
    } else {
        rgb(90, 220, 100)
    }
}

#[inline]
fn warm_bullet(rng: &mut XorShift) -> [u8; 3] {
    let t = rng.next_u32() % 100;
    if t < 50 {
        rgb(255, 230, 100)
    } else if t < 82 {
        rgb(255, 150, 45)
    } else {
        rgb(255, 70, 25)
    }
}

#[inline]
pub fn rain_drop_rgb(palette: u8, mfult_fire: bool, rng: &mut XorShift) -> [u8; 3] {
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
pub fn rain_mist_rgb(palette: u8, mfult_fire: bool) -> [u8; 3] {
    if mfult_fire {
        return rgb(72, 28, 6);
    }
    match palette {
        3 => rgb(52, 22, 12),
        4 => rgb(38, 8, 52),
        30 => rgb(6, 42, 18),
        31 => rgb(48, 62, 10),
        _ => rgb(38, 20, 8),
    }
}
