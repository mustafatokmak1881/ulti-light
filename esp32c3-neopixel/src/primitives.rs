use crate::host_protocol::LineAccumulator;
use crate::led_io::{clear_leds, write_frame};
use crate::rng_rain::XorShift;
use crate::timing::{blocking_ms, blocking_ms_drain_rx, interruptible_ms};
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

/// Alpha Strike her çağrısında farklı dizilim verebilsin diye sayaç.
/// `riscv32imc` atomik RMW desteklemediği için `AtomicU32::fetch_add` yok;
/// firmware tek thread (ana döngü) olduğundan plain `static mut` güvenli.
static mut ALPHA_STRIKE_SEED: u32 = 0xA1F4_C3D7;

#[inline]
fn next_alpha_strike_seed() -> u32 {
    // SAFETY: Tek thread (main loop). LED efektleri ana döngüden çağrılır,
    // kesme bağlamında çağrılmaz.
    unsafe {
        let cur = ALPHA_STRIKE_SEED;
        ALPHA_STRIKE_SEED = cur.wrapping_add(0x9E37_79B9); // golden ratio adımı
        cur
    }
}

pub fn run_solid<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    hold_ms: u16,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
    write_frame(led, &frame, brightness_level);
    interruptible_ms(delay, rx_drain, acc, hold_ms as u32)
}

pub fn run_flash<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    on_ms: u16,
    off_ms: u16,
    count: u8,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let on = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
    let off = [RGB8::new(0, 0, 0); crate::constants::LED_COUNT];
    let total = on_ms as u32 + off_ms as u32;
    let short_nonpreempt = count == 1 && total > 0 && total <= 120;
    if short_nonpreempt {
        // `clear_pending_build` kısa milestone’da tüm RX FIFO’sunu siliyordu (E sonrası bekleyen `R` vb.).
        acc.reset_line_buffer_only();
    }
    for _ in 0..count {
        write_frame(led, &on, brightness_level);
        if short_nonpreempt {
            blocking_ms(delay, on_ms as u32);
        } else if interruptible_ms(delay, rx_drain, acc, on_ms as u32) {
            return true;
        }
        write_frame(led, &off, 255);
        if short_nonpreempt {
            blocking_ms(delay, off_ms as u32);
        } else if interruptible_ms(delay, rx_drain, acc, off_ms as u32) {
            return true;
        }
    }
    if short_nonpreempt {
        let mut buf = [0u8; 128];
        loop {
            let n = rx_drain(&mut buf);
            if n == 0 {
                break;
            }
            acc.push_bytes(&buf[..n]);
        }
    }
    false
}

/// Tek satır: tüm halka renk + kısa blok + sönük. Kesinti → `true`, `acc`’de son komut kalır.
pub fn run_blip<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    br: u8,
    on_ms: u16,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // Yarım satırı temizle; tam satır FIFO’sunu silme — yağmur sonrası kuyrukta `R`/`c`/milestone varken
    // bir `A` blip’i tüm bekleyen komutları yok ediyordu.
    acc.reset_line_buffer_only();
    let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
    write_frame(led, &frame, br);
    let ms = (on_ms as u32).clamp(3, 14);
    if interruptible_ms(delay, rx_drain, acc, ms) {
        clear_leds(led);
        return true;
    }
    clear_leds(led);
    let mut buf = [0u8; 128];
    loop {
        let n = rx_drain(&mut buf);
        if n == 0 {
            break;
        }
        acc.push_bytes(&buf[..n]);
    }
    false
}

/// Canlı, doygun, birbirinden ayırt edilebilir 9 renk (Yi Q + MF Q paylaşır).
const STRIKE_PALETTE: [(u8, u8, u8); 9] = [
    (255,  35,  35), // kırmızı
    (255, 140,  20), // turuncu
    (255, 240,  35), // sarı
    ( 45, 255,  70), // yeşil
    ( 30, 230, 255), // turkuaz
    ( 45,  90, 255), // mavi
    (175,  35, 255), // mor
    (255,  70, 180), // pembe
    (255, 255, 255), // beyaz
];

/// Birbirinden farklı rastgele renkli `strikes` adet hızlı flaş çalar.
/// Yi Q (4 darbe) ve MF Q (2 darbe) tarafından paylaşılır.
fn run_random_color_strikes<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    strikes: u8,
    on_ms: u16,
    off_ms: u16,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let seed = next_alpha_strike_seed() | 1;
    let mut rng = XorShift(seed);
    let palette_len = STRIKE_PALETTE.len();
    let mut last_idx: usize = palette_len; // ilk turda eşleşemez

    for _ in 0..strikes {
        let mut idx = (rng.next_u32() as usize) % palette_len;
        if idx == last_idx {
            idx = (idx + 1) % palette_len;
        }
        last_idx = idx;
        let (r, g, b) = STRIKE_PALETTE[idx];
        if run_flash(led, delay, rx_drain, acc, r, g, b, 255, on_ms, off_ms, 1) {
            clear_leds(led);
            return true;
        }
    }

    clear_leds(led);
    let mut buf = [0u8; 128];
    loop {
        let n = rx_drain(&mut buf);
        if n == 0 {
            break;
        }
        acc.push_bytes(&buf[..n]);
    }
    false
}

/// Master Yi **Alpha Strike (Q)** — 4 hızlı darbe ("dın dın dın dın"); her darbe
/// canlı paletteden rastgele, bir öncekinden farklı bir renk. Toplam ~500 ms.
pub fn run_yi_alpha_strike<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // Darbe başına 35 + 90 = 125 ms → 4 × 125 ms = 500 ms. Eskinin yarısı; LED gecikmesi minimize.
    run_random_color_strikes(led, delay, rx_drain, acc, 4, 35, 90)
}

/// Miss Fortune **Double Up (Q)** — 2 hızlı rastgele renkli darbe (sıçrayan mermi: ilk hedef → ricochet).
/// Toplam ~170 ms.
pub fn run_mf_double_up<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // 2 darbe × (30 + 55) ≈ 170 ms.
    run_random_color_strikes(led, delay, rx_drain, acc, 2, 30, 55)
}

/// Basit gökkuşağı: hue (0..=255) → RGB (6 dilim).
#[inline]
fn hue_to_rgb(h: u8) -> (u8, u8, u8) {
    let region = (h / 43).min(5);
    let h_local = h - region * 43; // 0..=42
    let pos = (h_local as u16 * 6).min(255) as u8;
    let inv = 255 - pos;
    match region {
        0 => (255, pos, 0),
        1 => (inv, 255, 0),
        2 => (0, 255, pos),
        3 => (0, inv, 255),
        4 => (pos, 0, 255),
        _ => (255, 0, inv),
    }
}

/// Master Yi **Wuju Style (E)** — kırmızı↔altın saldırgan nabız; tüm halka aynı anda
/// pulslar (kılıcın "ısınması" hissi). Süre = buff süresi (~5 sn).
pub fn run_yi_wuju_style<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(1);
    let period: u32 = 480;
    let half = period / 2;
    let mut spent: u32 = 0;
    const TICK: u32 = 30;

    while spent < total_ms {
        let cycle_t = spent % period;
        let phase: u32 = if cycle_t < half {
            cycle_t * 256 / half
        } else {
            (period - cycle_t) * 256 / half
        };
        let phase = phase.min(255);
        // Kırmızı zemin → altın doruğa.
        let r = (200 + phase * 55 / 256).min(255) as u8;
        let g = (15 + phase * 175 / 256).min(255) as u8;
        let b = 0u8;
        let br = (130 + phase * (255 - 130) / 256).min(255) as u8;
        let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
        write_frame(led, &frame, br);

        let chunk = TICK.min(total_ms - spent);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led);
            return true;
        }
        spent += chunk;
    }
    clear_leds(led);
    false
}

/// Master Yi **Highlander (R)** — halka boyunca dönen gökkuşağı (epik buff hissi).
/// Süre = buff süresi (~7 sn). Her LED farklı hue offset alır, faz zamanla kayar.
pub fn run_yi_highlander<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(1);
    let mut spent: u32 = 0;
    const TICK: u32 = 28;
    /// Küçük değer → hızlı dönüş. ~256 hue / (TICK/SPEED) → tam dönüş süresi.
    const SPEED_DIV: u32 = 6;
    let led_count = crate::constants::LED_COUNT as u16;
    let hue_step = (256u16 / led_count) as u16;

    while spent < total_ms {
        let mut frame = [RGB8::new(0, 0, 0); crate::constants::LED_COUNT];
        let base = (spent / SPEED_DIV) as u16;
        for i in 0..crate::constants::LED_COUNT {
            let hue = ((base + (i as u16) * hue_step) & 0xFF) as u8;
            let (r, g, b) = hue_to_rgb(hue);
            frame[i] = RGB8::new(r, g, b);
        }
        write_frame(led, &frame, 235);

        let chunk = TICK.min(total_ms - spent);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led);
            return true;
        }
        spent += chunk;
    }
    clear_leds(led);
    false
}

/// Master Yi **Meditate**. Kesinti kullanmaz — `interruptible_ms` sıradaki **`YW`** satırına ilk efekti bölerek “çift basış” hissini yaratıyordu.
pub fn run_yi_w_meditate<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(1);
    let period = 760u32.max(2);
    let half = period / 2;
    let mut spent: u32 = 0;
    const TICK: u32 = 44;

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
        let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
        write_frame(led, &frame, br);

        let chunk = TICK.min(total_ms - spent);
        blocking_ms_drain_rx(delay, rx_drain, acc, chunk);
        spent += chunk;
    }
    clear_leds(led);
}

// ============================================================================
// Shaco efektleri
// ============================================================================

/// Shaco **Deceive (Q)** — kademeli kayboluş → sönük mor "hayalet" ambient → tekrar belirme.
/// Süre = görünmezlik süresi (~3.5 sn).
pub fn run_shaco_deceive<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(800);

    // 1) Vanish: parlak mor patlama → kademeli sönüm (gözden kayboluş hissi).
    if run_flash(led, delay, rx_drain, acc, 210, 70, 240, 255, 85, 25, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 145, 40, 175, 200, 60, 22, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 90, 25, 115, 130, 55, 22, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 45, 12, 60, 70, 50, 25, 1) {
        clear_leds(led);
        return true;
    }

    let vanish_ms: u32 = 350;
    let reappear_ms: u32 = 280;
    let invisible_ms = total_ms.saturating_sub(vanish_ms + reappear_ms);

    // 2) Görünmez ambient: çok sönük mor (hayalet hissi). Tek frame + uzun bekleme.
    if invisible_ms > 0 {
        let dim_frame = [RGB8::new(20, 6, 28); crate::constants::LED_COUNT];
        write_frame(led, &dim_frame, 30);
        if interruptible_ms(delay, rx_drain, acc, invisible_ms) {
            clear_leds(led);
            return true;
        }
    }

    // 3) Reappear: kademeli geri parlamayla "buradayım" hissi.
    if run_flash(led, delay, rx_drain, acc, 55, 15, 75, 85, 50, 25, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 115, 35, 145, 165, 55, 25, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 200, 70, 240, 245, 70, 30, 1) {
        clear_leds(led);
        return true;
    }

    clear_leds(led);
    false
}

/// Shaco **Jack In The Box (W)** — palyaço renkleri wind-up → büyük "POP!" → sahte gülüş.
/// Toplam ~1.1 sn (kutu deploy animasyonu).
pub fn run_shaco_jack_in_box<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();

    // 1) Wind-up: 5 palyaço rengi hızlı seri (~500 ms).
    const WIND_UP: [(u8, u8, u8); 5] = [
        (255, 220, 50),  // sarı
        (240, 50, 60),   // kırmızı
        (50, 230, 100),  // yeşil
        (200, 100, 240), // mor
        (255, 150, 40),  // turuncu
    ];
    for &(r, g, b) in WIND_UP.iter() {
        if run_flash(led, delay, rx_drain, acc, r, g, b, 245, 65, 35, 1) {
            clear_leds(led);
            return true;
        }
    }

    // 2) POP! Büyük beyaz patlama (~210 ms).
    if run_flash(led, delay, rx_drain, acc, 255, 255, 255, 255, 130, 80, 1) {
        clear_leds(led);
        return true;
    }

    // 3) Sahte palyaço gülüşü: kırmızı ↔ yeşil hızlı dönüşüm (~250 ms).
    if run_flash(led, delay, rx_drain, acc, 250, 40, 50, 245, 70, 50, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 45, 240, 90, 245, 70, 55, 1) {
        clear_leds(led);
        return true;
    }

    clear_leds(led);
    false
}

/// Shaco **Two-Shiv Poison (E)** — hızlı yeşil hançer flaşı + sürdürülen zehir nabzı.
/// Süre = zehir slow süresi (~2.5 sn).
pub fn run_shaco_two_shiv<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(500);

    // 1) Hançer fırlatma: hızlı parlak yeşil-sarı flaş (~220 ms).
    if run_flash(led, delay, rx_drain, acc, 140, 255, 60, 250, 70, 45, 1) {
        clear_leds(led);
        return true;
    }
    if run_flash(led, delay, rx_drain, acc, 200, 255, 80, 240, 55, 50, 1) {
        clear_leds(led);
        return true;
    }

    let dagger_ms: u32 = 220;
    let poison_ms = total_ms.saturating_sub(dagger_ms);

    // 2) Toxic glow: zehir nabzı (parlak ↔ koyu yeşil arası dalgalanma).
    const HALF_PERIOD: u32 = 220;
    let mut spent: u32 = 0;
    let mut toggle = false;
    while spent < poison_ms {
        let chunk = HALF_PERIOD.min(poison_ms - spent);
        let (r, g, b, br) = if toggle {
            (60, 175, 40, 145)
        } else {
            (110, 235, 70, 195)
        };
        let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
        write_frame(led, &frame, br);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led);
            return true;
        }
        spent += chunk;
        toggle = !toggle;
    }

    clear_leds(led);
    false
}

/// Shaco **Hallucinate (R)** — büyük split flaş → Shaco ↔ klon alternasyonu → sönüm.
/// Süre = klon ömrü (~18 sn). Gerçek Shaco (kırmızı-mor) ile sahte klon (gri-mavi) sırayla yanar.
pub fn run_shaco_hallucinate<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(1000);

    // 1) Cast: parlak split mor (klon doğuyor, ~220 ms).
    let cast_frame = [RGB8::new(180, 60, 220); crate::constants::LED_COUNT];
    write_frame(led, &cast_frame, 250);
    if interruptible_ms(delay, rx_drain, acc, 220) {
        clear_leds(led);
        return true;
    }

    let cast_ms: u32 = 220;
    let end_fade_ms: u32 = 250;
    let sustain_ms = total_ms.saturating_sub(cast_ms + end_fade_ms);

    // 2) Sustain: Shaco ↔ klon alternasyonu (gerçek vs hayalet, ~700 ms periyot).
    let shaco_frame = [RGB8::new(160, 35, 110); crate::constants::LED_COUNT];
    let clone_frame = [RGB8::new(55, 80, 150); crate::constants::LED_COUNT];
    const HALF_PERIOD: u32 = 340;
    let mut spent: u32 = 0;
    let mut toggle = false;
    while spent < sustain_ms {
        let chunk = HALF_PERIOD.min(sustain_ms - spent);
        let (frame, br) = if toggle {
            (&clone_frame, 145)
        } else {
            (&shaco_frame, 180)
        };
        write_frame(led, frame, br);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led);
            return true;
        }
        spent += chunk;
        toggle = !toggle;
    }

    // 3) End fade: soluk mor sönüm.
    let fade_frame = [RGB8::new(30, 10, 40); crate::constants::LED_COUNT];
    write_frame(led, &fade_frame, 50);
    if interruptible_ms(delay, rx_drain, acc, end_fade_ms) {
        clear_leds(led);
        return true;
    }

    clear_leds(led);
    false
}

// ============================================================================
// Ortak yardımcı: nefes alan / pulslayan renk efekti
// ============================================================================

#[inline]
fn lerp_u8(a: u8, b: u8, t: u32) -> u8 {
    let a = a as u32;
    let b = b as u32;
    let t = t.min(255);
    ((a * (255 - t) + b * t) / 255).min(255) as u8
}

/// Düşük↔yüksek renk+parlaklık arasında salınan halka — birçok şampiyonun sürdürülen efekti
/// (Lux W shield, Lux E singularity, Ahri W foxfire, Jinx E chompers, Thresh W lantern, vb.) için.
fn run_breathing<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
    color_low: (u8, u8, u8),
    br_low: u8,
    color_high: (u8, u8, u8),
    br_high: u8,
    period_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let total_ms = total_ms.max(1);
    let period = period_ms.max(40);
    let half = period / 2;
    let mut spent: u32 = 0;
    const TICK: u32 = 35;

    while spent < total_ms {
        let cycle_t = spent % period;
        let phase: u32 = if cycle_t < half {
            cycle_t * 256 / half
        } else {
            (period - cycle_t) * 256 / half
        };
        let phase = phase.min(255);
        let r = lerp_u8(color_low.0, color_high.0, phase);
        let g = lerp_u8(color_low.1, color_high.1, phase);
        let b = lerp_u8(color_low.2, color_high.2, phase);
        let br = lerp_u8(br_low, br_high, phase);
        let frame = [RGB8::new(r, g, b); crate::constants::LED_COUNT];
        write_frame(led, &frame, br);

        let chunk = TICK.min(total_ms - spent);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led);
            return true;
        }
        spent += chunk;
    }
    clear_leds(led);
    false
}

// ============================================================================
// Lux efektleri (ışık mage'i — sarı/altın/cyan/beyaz)
// ============================================================================

/// Lux **Light Binding (Q)** — 2 keskin altın flaş + parlak root hold + sönüm. ~1.5 sn.
pub fn run_lux_light_binding<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 255, 240, 90, 255, 80, 50, 1) { clear_leds(led); return true; }
    if run_flash(led, delay, rx_drain, acc, 255, 220, 70, 250, 70, 45, 1) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 255, 200, 50, 230, 800) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 130, 95, 25, 110, 300) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Lux **Prismatic Barrier (W)** — cast flaşı + nefes alan altın kalkan. ~3 sn.
pub fn run_lux_prismatic_barrier<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 255, 250, 200, 255, 100, 50, 1) { clear_leds(led); return true; }
    let sustain = total_ms.saturating_sub(150);
    run_breathing(led, delay, rx_drain, acc, sustain, (180, 130, 30), 130, (255, 220, 80), 240, 600)
}

/// Lux **Lucent Singularity (E)** — cast flaşı + nefes alan cyan-teal tekillik. ~5 sn.
pub fn run_lux_singularity<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 120, 220, 255, 245, 80, 50, 1) { clear_leds(led); return true; }
    let sustain = total_ms.saturating_sub(130);
    run_breathing(led, delay, rx_drain, acc, sustain, (20, 80, 130), 90, (90, 200, 255), 220, 800)
}

/// Lux **Final Spark (R)** — beyaz patlama → altın peak → sönüm. ~1 sn.
pub fn run_lux_final_spark<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_solid(led, delay, rx_drain, acc, 255, 255, 220, 255, 180) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 255, 230, 90, 250, 350) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 200, 160, 50, 180, 250) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 80, 60, 20, 80, 200) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

// ============================================================================
// Jinx efektleri (delikanlı ADC — pembe/turuncu/patlama)
// ============================================================================

/// Jinx **Switcheroo (Q)** — hızlı pembe-turuncu rafale (minigun). ~0.8 sn.
pub fn run_jinx_switcheroo<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // 3 pembe + 3 turuncu rafale.
    if run_flash(led, delay, rx_drain, acc, 255, 70, 180, 250, 45, 30, 3) { clear_leds(led); return true; }
    if run_flash(led, delay, rx_drain, acc, 255, 130, 50, 250, 45, 30, 3) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 180, 60, 130, 160, 180) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Jinx **Zap! (W)** — uzun menzilli mavi-mor şok. ~0.6 sn.
pub fn run_jinx_zap<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 200, 150, 255, 255, 80, 40, 1) { clear_leds(led); return true; }
    if run_flash(led, delay, rx_drain, acc, 130, 90, 220, 220, 60, 40, 1) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 60, 40, 130, 110, 200) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 20, 15, 60, 50, 150) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Jinx **Flame Chompers (E)** — pembe-turuncu ısıran dişler. ~1.5 sn.
pub fn run_jinx_chompers<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 255, 80, 60, 250, 90, 60, 1) { clear_leds(led); return true; }
    let sustain = total_ms.saturating_sub(150);
    run_breathing(led, delay, rx_drain, acc, sustain, (180, 50, 30), 130, (255, 100, 40), 230, 400)
}

/// Jinx **Super Mega Death Rocket (R)** — uçuş, peak, patlama, duman. ~2 sn.
pub fn run_jinx_rocket<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // Roket havalanıyor: morumsu mor → turuncu peak.
    if run_solid(led, delay, rx_drain, acc, 80, 30, 150, 130, 200) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 200, 100, 50, 220, 350) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 255, 200, 80, 250, 200) { clear_leds(led); return true; }
    // Patlama!
    if run_flash(led, delay, rx_drain, acc, 255, 255, 220, 255, 80, 50, 1) { clear_leds(led); return true; }
    if run_flash(led, delay, rx_drain, acc, 255, 150, 50, 250, 60, 50, 3) { clear_leds(led); return true; }
    // Duman.
    if run_solid(led, delay, rx_drain, acc, 180, 80, 30, 180, 250) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 80, 40, 15, 90, 250) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

// ============================================================================
// Ahri efektleri (charm mage'i — pembe/magenta/beyaz)
// ============================================================================

/// Ahri **Orb of Deception (Q)** — pembe orb gidiş + dönüş + iz. ~1.2 sn.
pub fn run_ahri_orb<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // Orb fırlatma (parlak pembe).
    if run_flash(led, delay, rx_drain, acc, 255, 80, 200, 255, 90, 50, 1) { clear_leds(led); return true; }
    // Orb gidişi.
    if run_solid(led, delay, rx_drain, acc, 200, 60, 160, 180, 300) { clear_leds(led); return true; }
    // Orb dönüşü (mavimsi).
    if run_solid(led, delay, rx_drain, acc, 180, 100, 200, 170, 300) { clear_leds(led); return true; }
    // Dönüş hit.
    if run_flash(led, delay, rx_drain, acc, 255, 80, 200, 250, 70, 50, 1) { clear_leds(led); return true; }
    // Sönüm.
    if run_solid(led, delay, rx_drain, acc, 80, 30, 80, 80, 250) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Ahri **Fox-Fire (W)** — 3 yörünge alevi (nefes alan beyaz-mavi). ~3 sn.
pub fn run_ahri_foxfire<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 180, 200, 255, 240, 80, 50, 1) { clear_leds(led); return true; }
    let sustain = total_ms.saturating_sub(130);
    run_breathing(led, delay, rx_drain, acc, sustain, (60, 100, 180), 110, (200, 230, 255), 235, 600)
}

/// Ahri **Charm (E)** — pembe kalp çekim. ~1.5 sn.
pub fn run_ahri_charm<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 255, 100, 200, 255, 110, 60, 1) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 255, 80, 180, 230, 400) { clear_leds(led); return true; }
    if run_flash(led, delay, rx_drain, acc, 255, 130, 220, 250, 80, 60, 2) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 80, 30, 80, 90, 250) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Ahri **Spirit Rush (R)** — 3 dash penceresi (uzun nefes alan pembe-beyaz). ~7 sn.
pub fn run_ahri_spirit_rush<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    run_breathing(led, delay, rx_drain, acc, total_ms, (80, 50, 100), 100, (255, 150, 220), 245, 700)
}

// ============================================================================
// Ezreal efektleri (arcane archer — mavi/cyan/altın)
// ============================================================================

/// Ezreal **Mystic Shot (Q)** — hızlı mavi ok. ~0.5 sn.
pub fn run_ezreal_mystic_shot<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 80, 200, 255, 255, 75, 45, 1) { clear_leds(led); return true; }
    if run_flash(led, delay, rx_drain, acc, 180, 230, 255, 245, 55, 40, 1) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 30, 100, 180, 140, 150) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Ezreal **Essence Flux (W)** — altın işaret + nefes alan altın hold. ~3.5 sn.
pub fn run_ezreal_essence_flux<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 255, 220, 80, 250, 100, 60, 1) { clear_leds(led); return true; }
    let sustain = total_ms.saturating_sub(160);
    run_breathing(led, delay, rx_drain, acc, sustain, (130, 100, 30), 100, (255, 220, 80), 220, 800)
}

/// Ezreal **Arcane Shift (E)** — hızlı cyan blink. ~0.4 sn.
pub fn run_ezreal_arcane_shift<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 120, 240, 255, 255, 60, 35, 1) { clear_leds(led); return true; }
    if run_flash(led, delay, rx_drain, acc, 200, 250, 255, 245, 50, 35, 1) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 30, 100, 180, 130, 130) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Ezreal **Trueshot Barrage (R)** — dev beyaz patlama + mavi peak + sönüm. ~1.5 sn.
pub fn run_ezreal_trueshot<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_solid(led, delay, rx_drain, acc, 255, 255, 255, 255, 150) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 80, 200, 255, 250, 300) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 40, 130, 220, 200, 400) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 150, 220, 255, 240, 200) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 20, 80, 150, 120, 300) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 8, 30, 60, 50, 150) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

// ============================================================================
// Thresh efektleri (ruh savaşçısı — yeşil alev)
// ============================================================================

/// Thresh **Death Sentence (Q)** — yeşil kanca fırlatma + dönüş. ~1.75 sn.
pub fn run_thresh_hook<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 80, 255, 130, 250, 120, 70, 1) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 60, 200, 100, 180, 500) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 40, 150, 80, 130, 500) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 20, 80, 50, 80, 300) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 8, 30, 20, 40, 250) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Thresh **Dark Passage (W)** — yeşil fener sürdürülen ışık. ~6 sn.
pub fn run_thresh_lantern<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 180, 255, 180, 255, 130, 70, 1) { clear_leds(led); return true; }
    let sustain = total_ms.saturating_sub(200);
    run_breathing(led, delay, rx_drain, acc, sustain, (30, 130, 60), 100, (100, 220, 130), 220, 1000)
}

/// Thresh **Flay (E)** — yeşil süpürme darbesi. ~1 sn.
pub fn run_thresh_flay<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    if run_flash(led, delay, rx_drain, acc, 80, 230, 100, 250, 100, 60, 1) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 60, 180, 80, 200, 400) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 30, 120, 50, 130, 250) { clear_leds(led); return true; }
    if run_solid(led, delay, rx_drain, acc, 15, 60, 25, 70, 200) { clear_leds(led); return true; }
    clear_leds(led);
    false
}

/// Thresh **The Box (R)** — yeşil ruh hapishanesi (parlak nefes alan duvar). ~4 sn.
pub fn run_thresh_box<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, total_ms: u32,
) -> bool
where
    W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, 180, 255, 180, 255, 130, 70, 1) { clear_leds(led); return true; }
    let sustain = total_ms.saturating_sub(200);
    run_breathing(led, delay, rx_drain, acc, sustain, (20, 110, 60), 110, (80, 220, 120), 240, 700)
}

// ============================================================================
// Themed palette + 4 farklı motion tipi:
//   Q = anlık sharp strike (tüm halka aynı, kısa flaş)
//   W = yavaş smooth nefes (gentle pulse, sürdürülen)
//   E = halka boyunca koşan comet (yörünge motion)
//   R = dim build → climax → sert square-wave nabız
// Her motion farklı **hareket karakteri**ne sahip → Q vs E, W vs R net ayrı hissediyor.
// ============================================================================

#[derive(Clone, Copy)]
pub struct ThemePalette {
    pub primary: (u8, u8, u8),
    pub secondary: (u8, u8, u8),
    pub accent: (u8, u8, u8),
    pub dark: (u8, u8, u8),
    pub bright: (u8, u8, u8),
}

// ── Karakter-spesifik paletler (her şampiyona benzersiz kimlik) ──

/// Annie — sıcak fire mage (kırmızı-turuncu, kozalı ateş).
pub const PALETTE_ANNIE: ThemePalette = ThemePalette {
    primary: (255, 70, 20),
    secondary: (255, 130, 30),
    accent: (255, 200, 60),
    dark: (90, 25, 5),
    bright: (255, 220, 130),
};

/// Brand — raging inferno (parlak sarı-turuncu).
pub const PALETTE_BRAND: ThemePalette = ThemePalette {
    primary: (255, 110, 0),
    secondary: (255, 200, 30),
    accent: (255, 240, 120),
    dark: (140, 50, 0),
    bright: (255, 240, 180),
};

/// Veigar — Tiny Master of Evil (derin mor).
pub const PALETTE_VEIGAR: ThemePalette = ThemePalette {
    primary: (140, 40, 200),
    secondary: (90, 20, 150),
    accent: (180, 80, 220),
    dark: (30, 5, 60),
    bright: (200, 130, 240),
};

/// Ashe — Frost Archer (buzul mavi).
pub const PALETTE_ASHE: ThemePalette = ThemePalette {
    primary: (120, 200, 255),
    secondary: (70, 150, 220),
    accent: (220, 240, 255),
    dark: (15, 50, 110),
    bright: (240, 250, 255),
};

/// Caitlyn — Sheriff sniper (amber/altın hassasiyet).
pub const PALETTE_CAITLYN: ThemePalette = ThemePalette {
    primary: (255, 200, 70),
    secondary: (255, 230, 100),
    accent: (255, 245, 180),
    dark: (130, 90, 20),
    bright: (255, 250, 230),
};

/// Vayne — Night Hunter (gümüş-eflatun).
pub const PALETTE_VAYNE: ThemePalette = ThemePalette {
    primary: (130, 90, 200),
    secondary: (180, 180, 200),
    accent: (210, 210, 230),
    dark: (40, 30, 70),
    bright: (220, 220, 245),
};

/// Diana — Scorn of the Moon (gümüş-mavi ay).
pub const PALETTE_DIANA: ThemePalette = ThemePalette {
    primary: (130, 180, 255),
    secondary: (180, 200, 240),
    accent: (240, 240, 255),
    dark: (30, 50, 100),
    bright: (245, 250, 255),
};

/// Morgana — Fallen Angel (karanlık magenta).
pub const PALETTE_MORGANA: ThemePalette = ThemePalette {
    primary: (170, 30, 90),
    secondary: (100, 20, 60),
    accent: (220, 80, 130),
    dark: (50, 10, 30),
    bright: (240, 130, 170),
};

/// Sona — Maven of Strings (altın-beyaz harmonik).
pub const PALETTE_SONA: ThemePalette = ThemePalette {
    primary: (255, 220, 100),
    secondary: (255, 240, 180),
    accent: (200, 230, 255),
    dark: (140, 110, 40),
    bright: (255, 250, 240),
};

/// Janna — Storm's Fury (gökyüzü cyan-beyaz).
pub const PALETTE_JANNA: ThemePalette = ThemePalette {
    primary: (140, 230, 255),
    secondary: (200, 245, 255),
    accent: (240, 250, 255),
    dark: (40, 100, 160),
    bright: (220, 250, 255),
};

/// Lulu — Fae Sorceress (whimsy pembe-mor-cyan).
pub const PALETTE_LULU: ThemePalette = ThemePalette {
    primary: (220, 100, 240),
    secondary: (120, 180, 250),
    accent: (255, 180, 230),
    dark: (60, 30, 90),
    bright: (250, 200, 250),
};

/// Q (anlık sharp strike) — TEK keskin flaş + kısa sönük afterglow. ~230 ms.
/// Diğer slotlardan farkı: SADECE flash, motion yok, hold yok.
pub fn run_themed_q<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, p: ThemePalette,
) -> bool
where W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // Tek büyük flaş.
    if run_flash(led, delay, rx_drain, acc, p.bright.0, p.bright.1, p.bright.2, 255, 90, 40, 1) {
        clear_leds(led); return true;
    }
    // Hızlı kısa afterglow.
    if run_flash(led, delay, rx_drain, acc, p.primary.0, p.primary.1, p.primary.2, 200, 50, 30, 1) {
        clear_leds(led); return true;
    }
    clear_leds(led);
    false
}

/// W (yavaş smooth nefes) — cast flaşı + uzun yumuşak sinüs nefes. Gentle, kalkan/buff hissi.
/// Diğer slotlardan farkı: YAVAŞ (900 ms periyot), smooth lerp, hep aynı halka.
pub fn run_themed_w<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, p: ThemePalette, total_ms: u32,
) -> bool
where W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    if run_flash(led, delay, rx_drain, acc, p.accent.0, p.accent.1, p.accent.2, 250, 100, 50, 1) {
        clear_leds(led); return true;
    }
    let sustain = total_ms.saturating_sub(150);
    // Yavaş (900 ms), yumuşak, dark↔primary geçişi.
    run_breathing(led, delay, rx_drain, acc, sustain, p.dark, 95, p.primary, 225, 900)
}

/// E (halka boyunca koşan comet) — bright nokta + 3-LED fading trail, ~1.4 tur.
/// Diğer slotlardan farkı: GERÇEK MOTION — ışık halkada koşuyor.
pub fn run_themed_e<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, p: ThemePalette,
) -> bool
where W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    let led_count = crate::constants::LED_COUNT;
    let total_ms: u32 = 420;
    const STEP_MS: u32 = 30;
    let mut spent: u32 = 0;

    while spent < total_ms {
        // Comet head pozisyonu (her STEP_MS'de bir LED ileri).
        let pos = ((spent / STEP_MS) as usize) % led_count;
        let mut frame = [RGB8::new(0, 0, 0); crate::constants::LED_COUNT];
        for i in 0..led_count {
            // Comet head'in arkasındaki mesafe (CW yönde iz).
            let dist = (i + led_count - pos) % led_count;
            frame[i] = match dist {
                0 => RGB8::new(p.bright.0, p.bright.1, p.bright.2),       // head
                1 => RGB8::new(p.primary.0, p.primary.1, p.primary.2),    // trail-1
                2 => RGB8::new(p.secondary.0, p.secondary.1, p.secondary.2), // trail-2
                3 => RGB8::new(p.dark.0, p.dark.1, p.dark.2),             // trail-3
                _ => RGB8::new(0, 0, 0),
            };
        }
        write_frame(led, &frame, 240);
        let chunk = STEP_MS.min(total_ms - spent);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led); return true;
        }
        spent += chunk;
    }
    clear_leds(led);
    false
}

/// R (dramatik patlama + sert kare-dalga nabız) — pre-burst dim → climax → sharp rhythmic pulse.
/// Diğer slotlardan farkı: KARE DALGA (smooth değil), sert on/off, kalp atışı gibi.
pub fn run_themed_r<W, F>(
    led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, p: ThemePalette, total_ms: u32,
) -> bool
where W: SmartLedsWrite, W::Color: From<RGB8>, F: FnMut(&mut [u8]) -> usize,
{
    acc.reset_line_buffer_only();
    // 1) Pre-burst: dim build-up (gerilim).
    if run_solid(led, delay, rx_drain, acc, p.dark.0, p.dark.1, p.dark.2, 110, 140) {
        clear_leds(led); return true;
    }
    if run_solid(led, delay, rx_drain, acc, p.secondary.0, p.secondary.1, p.secondary.2, 170, 90) {
        clear_leds(led); return true;
    }
    // 2) Climax: parlak patlama (ultimate impact).
    if run_solid(led, delay, rx_drain, acc, p.bright.0, p.bright.1, p.bright.2, 255, 180) {
        clear_leds(led); return true;
    }
    if run_solid(led, delay, rx_drain, acc, p.accent.0, p.accent.1, p.accent.2, 240, 90) {
        clear_leds(led); return true;
    }

    let consumed: u32 = 500;
    let sustain_ms = total_ms.saturating_sub(consumed);

    // 3) Sustained sharp pulse — kare dalga: 200ms parlak bright, 280ms sönük secondary.
    // W'nun smooth sinüs nefesinin tam tersi: dramatik kalp atışı.
    const PULSE_ON: u32 = 200;
    const PULSE_OFF: u32 = 280;
    let mut spent: u32 = 0;
    let mut on_phase = true;
    while spent < sustain_ms {
        let (rgb, br) = if on_phase {
            (p.bright, 245u8)
        } else {
            (p.secondary, 125u8)
        };
        let frame = [RGB8::new(rgb.0, rgb.1, rgb.2); crate::constants::LED_COUNT];
        write_frame(led, &frame, br);
        let want = if on_phase { PULSE_ON } else { PULSE_OFF };
        let chunk = want.min(sustain_ms - spent);
        if interruptible_ms(delay, rx_drain, acc, chunk) {
            clear_leds(led); return true;
        }
        spent += chunk;
        on_phase = !on_phase;
    }
    clear_leds(led);
    false
}
