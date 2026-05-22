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
