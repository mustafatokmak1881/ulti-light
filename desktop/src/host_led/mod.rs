//! Tüm görsel efektler masaüstünde üretilir; ortak yardımcılar + `extras` (ölüm, LCU, A/B).

mod extras;
mod rng_rain;

pub use extras::{
    basic_attack_wire, death_wire, lcu_milestone_wire, recall_wire,
};

use std::time::Duration;

pub const LED_COUNT: usize = 12;

/// 12 LED için renk + parlaklık seviyesi satırı (`esp32c3-neopixel` `wire_host` ile uyumlu).
#[must_use]
pub fn f_line(pixels: &[[u8; 3]; LED_COUNT], level: u8) -> String {
    let mut s = String::with_capacity(90);
    s.push_str("F:");
    for px in pixels {
        s.push_str(&format!("{:02x}{:02x}{:02x}", px[0], px[1], px[2]));
    }
    s.push_str(&format!(":{level}"));
    s
}

/// ESP `run_rain` ile aynı üretim (desktop’ta adımlar halinde `F` + zaman uyuması).
#[must_use]
pub fn rain_timeline(
    total_ms: u32,
    br: u8,
    tick_lo: u16,
    tick_hi: u16,
    mfult_fire_colors: bool,
    rain_palette: u8,
) -> Vec<(String, u64)> {
    use rng_rain::{add_px, decay_px, rain_drop_rgb, rain_mist_rgb, XorShift};

    let mut rng = XorShift(0xC0FFEEu32 | 1);
    let span = tick_hi.saturating_sub(tick_lo).saturating_add(1).max(1);
    let mut prev = [[0u8; 3]; LED_COUNT];
    let total_ms = total_ms.max(1);
    let mut spent: u32 = 0;
    let mut out: Vec<(String, u64)> = Vec::with_capacity(128);

    while spent < total_ms {
        let phase = spent.saturating_mul(100) / total_ms;
        let br_scale: u16 = if phase > 92 {
            ((100u32.saturating_sub(phase as u32)) * 255 / 8).max(55) as u16
        } else {
            255
        };
        let eff_br = (((br as u16) * br_scale) / 255).max(10) as u8;

        let mut frame = [[0u8; 3]; LED_COUNT];
        for i in 0..LED_COUNT {
            frame[i] = decay_px(prev[i]);
        }

        if rng.next_u32() % 5 == 0 {
            for _ in 0..4 {
                let j = (rng.next_u32() as usize) % LED_COUNT;
                let mist = rain_mist_rgb(rain_palette, mfult_fire_colors);
                frame[j] = add_px(frame[j], mist);
            }
        }

        let drops = 2 + (rng.next_u32() % 4);
        for _ in 0..drops {
            let i = (rng.next_u32() as usize) % LED_COUNT;
            let c = rain_drop_rgb(rain_palette, mfult_fire_colors, &mut rng);
            frame[i] = add_px(frame[i], c);
        }

        prev = frame;
        out.push((f_line(&frame, eff_br), 0));

        let tick_raw = tick_lo + (rng.next_u32() as u16 % span);
        let remaining = total_ms - spent;
        let tick_this = (tick_raw as u32).max(1).min(remaining);
        if let Some(last) = out.last_mut() {
            last.1 = u64::from(tick_this);
        }
        spent += tick_this;
    }

    out.push(("c".to_string(), 0));
    out
}

fn solid(rgb: [u8; 3]) -> [[u8; 3]; LED_COUNT] {
    [rgb; LED_COUNT]
}

/// `run_blip` ile aynı: tek renk kısa flaş, sonra `c`.
#[must_use]
pub(crate) fn blip_timeline(r: u8, g: u8, b: u8, br: u8, on_ms: u16) -> Vec<(String, u64)> {
    let ms = (on_ms as u32).clamp(3, 14);
    vec![
        (f_line(&solid([r, g, b]), br), ms as u64),
        ("c".to_string(), 0),
    ]
}

/// `run_flash` ile aynı: on/off (sönük = `c`).
#[must_use]
pub(crate) fn flash_steps(
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    on_ms: u16,
    off_ms: u16,
    count: u8,
) -> Vec<(String, u64)> {
    let mut v = Vec::with_capacity((count as usize) * 2);
    for _ in 0..count {
        v.push((f_line(&solid([r, g, b]), brightness_level), u64::from(on_ms)));
        v.push(("c".to_string(), u64::from(off_ms)));
    }
    v
}

/// `run_yi_alpha_strike` ile aynı zaman çizelgesi.
#[must_use]
pub fn yi_alpha_timeline() -> Vec<(String, u64)> {
    let mut out = flash_steps(40, 255, 112, 255, 48, 22, 4);
    out.push((String::new(), 22));
    out.extend(flash_steps(55, 235, 95, 255, 38, 20, 3));
    out.push(("c".to_string(), 0));
    out
}

/// `run_yi_w_meditate` ile aynı akış.
#[must_use]
pub fn yi_meditate_timeline(total_ms: u32) -> Vec<(String, u64)> {
    let total_ms = total_ms.max(1);
    let period = 760u32.max(2);
    let half = period / 2;
    let mut spent: u32 = 0;
    const TICK: u32 = 44;
    let mut out = Vec::with_capacity((total_ms / TICK) as usize + 4);

    while spent < total_ms {
        let cycle_t = spent % period;
        let phase_u16: u16 = if cycle_t < half {
            ((cycle_t as u32 * 256 / half) as u16).min(256)
        } else {
            (((period - cycle_t) as u32 * 256 / half) as u16).min(256)
        };
        let p = phase_u16 as u32;
        let r = (16u32 + p * 95 / 256).min(255) as u8;
        let g = (48u32 + p * 130 / 256).min(255) as u8;
        let b = (130u32 + p * 110 / 256).min(255) as u8;
        let br = (88u32 + p * (255 - 88) / 256).min(255) as u8;
        let chunk = TICK.min(total_ms - spent);
        out.push((f_line(&solid([r, g, b]), br), u64::from(chunk)));
        spent += chunk;
    }
    out.push(("c".to_string(), 0));
    out
}

/// `(satır, bu adımdan sonra gecikme ms)` → seri: `F…`, `W:ms`, …
#[must_use]
pub fn wire_script_flat(steps: &[(String, u64)]) -> Vec<String> {
    let mut v = Vec::with_capacity(steps.len() * 2);
    for (line, ms) in steps {
        if !line.is_empty() {
            v.push(line.clone());
        }
        if *ms > 0 {
            v.push(format!("W:{ms}"));
        }
    }
    v
}

/// Tüm `W:` sürelerinin toplamı + küçük pay (poll beklemesi için).
#[must_use]
pub fn timeline_poll_hold(steps: &[(String, u64)]) -> Duration {
    let ms: u64 = steps.iter().map(|(_, slp)| slp).sum();
    Duration::from_millis(ms.saturating_add(160))
}
