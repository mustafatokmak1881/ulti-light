#![no_std]
#![no_main]

mod effect_log;
mod host_protocol;
use effect_log::{tag_for_npx_rest, EffectTrace};
use esp_backtrace as _;
use esp_println::println;
use esp_hal::{
    clock::CpuClock,
    delay::Delay,
    main,
    rmt::Rmt,
    time::{Duration, Instant, Rate},
    usb_serial_jtag::UsbSerialJtag,
};
use esp_hal_smartled::{smart_led_buffer, SmartLedsAdapter};
use smart_leds::{brightness, RGB8, SmartLedsWrite};
use host_protocol::{trim_ascii_ws, LineAccumulator, LINE_CAP};

esp_bootloader_esp_idf::esp_app_desc!();
const LED_COUNT: usize = 12;
const USB_SAFE_MAX_BRIGHTNESS: u8 = 48;

#[inline]
fn usb_safe(level: u8) -> u8 {
    ((level as u16 * USB_SAFE_MAX_BRIGHTNESS as u16) / 255) as u8
}

fn write_frame<W>(led: &mut W, frame: &[RGB8; LED_COUNT], level: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let _ = led.write(brightness(frame.iter().cloned(), usb_safe(level)));
}

fn clear_leds<W>(led: &mut W)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let off = [RGB8::new(0, 0, 0); LED_COUNT];
    let _ = led.write(off.iter().cloned());
}

/// Animasyon sırasında gelen yeni satır → `true` (hemen çık, `acc` içinde bekleyen satır var).
fn interruptible_ms<F>(
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
) -> bool
where
    F: FnMut(&mut [u8]) -> usize,
{
    let mut left = total_ms;
    while left > 0 {
        let slice = left.min(10);
        delay.delay_millis(slice);
        left -= slice;
        let mut ch = [0u8; 64];
        let n = rx_drain(&mut ch);
        acc.push_bytes(&ch[..n]);
        if acc.has_pending {
            return true;
        }
    }
    false
}

/// RX okumadan bekle — MFULT gibi **tam süre** kanalı (host ara komut gönderse bile kesilmez).
fn blocking_ms(delay: &Delay, total_ms: u32) {
    let mut left = total_ms;
    while left > 0 {
        let slice = left.min(10);
        delay.delay_millis(slice);
        left -= slice;
    }
}

fn run_solid<W, F>(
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
    let frame = [RGB8::new(r, g, b); LED_COUNT];
    write_frame(led, &frame, brightness_level);
    interruptible_ms(delay, rx_drain, acc, hold_ms as u32)
}

fn run_flash<W, F>(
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
    let on = [RGB8::new(r, g, b); LED_COUNT];
    let off = [RGB8::new(0, 0, 0); LED_COUNT];
    // Kısa tek flaş: RX okumadan blokla — aksi halde `interruptible_ms` sırasında gelen satırlar
    // (ör. CHASESNPD) `pending`’e düşüp flaş “iptal” hissi veya ardından uzun dönüş gibi görünür.
    let total = on_ms as u32 + off_ms as u32;
    let short_nonpreempt = count == 1 && total > 0 && total <= 120;
    if short_nonpreempt {
        // Flashtan hemen sonra oynanan uzun CHASESNPD / yağmur: bu karede bekleyen satırı düşür.
        acc.clear_pending_build();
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
        // Flashtan sonra USB’de biriken satırları **pending’e yazma** — yoksa `dispatch_line` döngüsü
        // hemen ardından CHASESNPD çalıştırıyor (uzun dönüş).
        let mut buf = [0u8; 128];
        loop {
            let n = rx_drain(&mut buf);
            if n == 0 {
                break;
            }
        }
    }
    false
}

/// USB açılış testi (RX yok): bloklayıcı.
fn run_chase_boot<W>(
    led: &mut W,
    delay: &Delay,
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    step_ms: u16,
    loops: u8,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let off = RGB8::new(0, 0, 0);
    let head = RGB8::new(r, g, b);
    let mut frame = [off; LED_COUNT];
    for _ in 0..loops {
        for i in 0..LED_COUNT {
            frame.fill(off);
            frame[i] = head;
            frame[(i + LED_COUNT - 1) % LED_COUNT] = RGB8::new(r / 2, g / 2, b / 2);
            frame[(i + LED_COUNT - 2) % LED_COUNT] = RGB8::new(r / 4, g / 4, b / 4);
            write_frame(led, &frame, brightness_level);
            delay.delay_millis(step_ms as u32);
        }
    }
}

fn run_chase<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    step_ms: u16,
    loops: u8,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let off = RGB8::new(0, 0, 0);
    let head = RGB8::new(r, g, b);
    let mut frame = [off; LED_COUNT];
    for _ in 0..loops {
        for i in 0..LED_COUNT {
            frame.fill(off);
            frame[i] = head;
            frame[(i + LED_COUNT - 1) % LED_COUNT] = RGB8::new(r / 2, g / 2, b / 2);
            frame[(i + LED_COUNT - 2) % LED_COUNT] = RGB8::new(r / 4, g / 4, b / 4);
            write_frame(led, &frame, brightness_level);
            if interruptible_ms(delay, rx_drain, acc, step_ms as u32) {
                return true;
            }
        }
    }
    false
}

#[inline]
fn chase_soft_tail_weight(tail_idx: usize) -> u16 {
    match tail_idx {
        0 => 255,
        1 => 168,
        2 => 98,
        3 => 44,
        4 => 18,
        _ => 0,
    }
}

/// Geniş kuyruklu dönüş — tek piksel yerine yumuşak komet; `CHASE`’e göre daha “profesyonel”.
fn run_chase_soft<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    step_ms: u16,
    loops: u16,
    allow_preempt: bool,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let off = RGB8::new(0, 0, 0);
    let step_ms = step_ms.max(12).min(220);
    let loops = loops.max(1).min(400);
    const TAIL: usize = 5;
    for _ in 0..loops {
        for i in 0..LED_COUNT {
            let mut frame = [off; LED_COUNT];
            for t in 0..TAIL {
                let idx = (i + LED_COUNT - t) % LED_COUNT;
                let w = chase_soft_tail_weight(t);
                if w > 0 {
                    frame[idx] = scale_rgb(r, g, b, w, 255);
                }
            }
            write_frame(led, &frame, brightness_level);
            let slice = step_ms as u32;
            if allow_preempt {
                if interruptible_ms(delay, rx_drain, acc, slice) {
                    return true;
                }
            } else {
                blocking_ms(delay, slice);
            }
        }
    }
    false
}

/// `CHASESNP` ile aynı komet; **duvar saati** `total_ms` dolana kadar adım adım döner (tur sayısı tahmini yok).
fn run_chase_soft_duration<W, F>(
    led: &mut W,
    delay: &Delay,
    _rx_drain: &mut F,
    _acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    step_ms: u16,
    total_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let step_ms_u32 = step_ms.max(12).min(220) as u32;
    let total_ms = total_ms.clamp(80, 12_000);
    let off = RGB8::new(0, 0, 0);
    const TAIL: usize = 5;
    let mut elapsed = 0u32;
    let mut pos: usize = 0;

    while elapsed < total_ms {
        let i = pos % LED_COUNT;
        let mut frame = [off; LED_COUNT];
        for t in 0..TAIL {
            let idx = (i + LED_COUNT - t) % LED_COUNT;
            let w = chase_soft_tail_weight(t);
            if w > 0 {
                frame[idx] = scale_rgb(r, g, b, w, 255);
            }
        }
        write_frame(led, &frame, brightness_level);
        let wait = step_ms_u32.min(total_ms.saturating_sub(elapsed)).max(1);
        blocking_ms(delay, wait);
        elapsed += wait;
        pos += 1;
    }
    false
}

/// Tek renk üzerinde üçgen parlaklık (nefes); süre ve periyot ms.
fn run_breathe<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    period_ms: u32,
    total_ms: u32,
    allow_preempt: bool,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let period_ms = period_ms.max(200).min(8000);
    let total_ms = total_ms.max(80).min(12_000);
    const SLICE: u32 = 18;
    let mut elapsed = 0u32;
    while elapsed < total_ms {
        let pos = elapsed % period_ms;
        let half = period_ms / 2;
        let level: u8 = if half == 0 {
            255
        } else if pos < half {
            ((pos as u64 * 255 / half as u64).min(255)) as u8
        } else {
            let down = pos - half;
            let span = period_ms.saturating_sub(half).max(1);
            (255u32.saturating_sub((down as u32 * 255 / span).min(255))) as u8
        };
        let c = scale_rgb(r, g, b, level as u16, 255);
        let frame = [c; LED_COUNT];
        write_frame(led, &frame, brightness_level);
        let wait = SLICE.min(total_ms.saturating_sub(elapsed)).max(1);
        if allow_preempt {
            if interruptible_ms(delay, rx_drain, acc, wait) {
                return true;
            }
        } else {
            blocking_ms(delay, wait);
        }
        elapsed += wait;
    }
    false
}

#[inline]
fn scale_rgb(r: u8, g: u8, b: u8, num: u16, den: u16) -> RGB8 {
    if den == 0 {
        return RGB8::new(0, 0, 0);
    }
    RGB8::new(
        ((r as u16 * num) / den).min(255) as u8,
        ((g as u16 * num) / den).min(255) as u8,
        ((b as u16 * num) / den).min(255) as u8,
    )
}

fn run_vout_cone<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    brightness_level: u8,
    step_ms: u16,
    rounds: u8,
    allow_preempt: bool,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    if LED_COUNT < 4 {
        return false;
    }
    let mid_l = LED_COUNT / 2 - 1;
    let mid_r = LED_COUNT / 2;
    let max_w = mid_l.min(LED_COUNT - 1 - mid_r) as u8;
    let rounds = rounds.max(1).min(16);
    let step_ms = step_ms.max(8).min(120);

    for _ in 0..rounds {
        for w in 0..=max_w {
            let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];
            let tip_l = mid_l - w as usize;
            let tip_r = mid_r + w as usize;
            let span_l = (mid_l - tip_l).max(1) as u16;
            let span_r = (tip_r - mid_r).max(1) as u16;

            for i in tip_l..=mid_l {
                let num = (i - tip_l + 1) as u16;
                let c = scale_rgb(r, g, b, num, span_l);
                frame[i] = c;
            }
            for j in mid_r..=tip_r {
                let num = (tip_r - j + 1) as u16;
                let c = scale_rgb(r, g, b, num, span_r);
                frame[j] = c;
            }
            write_frame(led, &frame, brightness_level);
            if allow_preempt {
                if interruptible_ms(delay, rx_drain, acc, step_ms as u32) {
                    return true;
                }
            } else {
                blocking_ms(delay, step_ms as u32);
            }
        }
    }
    false
}

struct XorShift(u32);

impl XorShift {
    fn next_u32(&mut self) -> u32 {
        let x = self.0;
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        x.wrapping_add(self.0)
    }
}

#[inline]
fn warm_bullet(rng: &mut XorShift) -> RGB8 {
    let t = rng.next_u32() % 100;
    if t < 50 {
        RGB8::new(255, 230, 100)
    } else if t < 82 {
        RGB8::new(255, 150, 45)
    } else {
        RGB8::new(255, 70, 25)
    }
}

/// Miss Fortune Q (Double Up): parlak altın / limon — ikon ve zıplama vurgusu.
#[inline]
fn mf_q_rain_drop(rng: &mut XorShift) -> RGB8 {
    let t = rng.next_u32() % 100;
    if t < 42 {
        RGB8::new(255, 245, 140)
    } else if t < 72 {
        RGB8::new(255, 210, 70)
    } else if t < 90 {
        RGB8::new(255, 165, 45)
    } else {
        RGB8::new(255, 255, 220)
    }
}

/// Miss Fortune W (Strut): magenta / gül — saldırı hızı buff’ına yakın; turuncu yağmurdan net ayrılır.
#[inline]
fn mf_w_rain_drop(rng: &mut XorShift) -> RGB8 {
    let t = rng.next_u32() % 100;
    if t < 38 {
        RGB8::new(255, 45, 130)
    } else if t < 68 {
        RGB8::new(255, 95, 175)
    } else if t < 86 {
        RGB8::new(235, 30, 110)
    } else {
        RGB8::new(255, 185, 215)
    }
}

/// Miss Fortune E (Make It Rain): pas / koyu turuncu — yavaşlatma alanı (Q/W’den daha kırmızımsı).
#[inline]
fn mf_e_rain_drop(rng: &mut XorShift) -> RGB8 {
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
fn rain_drop_rgb(palette: u8, mfult_fire: bool, rng: &mut XorShift) -> RGB8 {
    if mfult_fire {
        return mfult_fire_bullet(rng);
    }
    match palette {
        1 => mf_q_rain_drop(rng),
        2 => mf_w_rain_drop(rng),
        3 => mf_e_rain_drop(rng),
        _ => warm_bullet(rng),
    }
}

#[inline]
fn rain_mist_rgb(palette: u8, mfult_fire: bool) -> RGB8 {
    if mfult_fire {
        return RGB8::new(72, 28, 6);
    }
    match palette {
        1 => RGB8::new(50, 42, 14),
        2 => RGB8::new(46, 14, 30),
        3 => RGB8::new(52, 22, 12),
        _ => RGB8::new(38, 20, 8),
    }
}

/// Bullet Time: yoğun **kırmızı-turuncu** koni ateşi — E’nin pas tonundan daha parlak ve keskin.
#[inline]
fn mfult_fire_bullet(rng: &mut XorShift) -> RGB8 {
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
fn decay_px(c: RGB8) -> RGB8 {
    RGB8::new(
        (c.r as u16 * 58 / 100).min(255) as u8,
        (c.g as u16 * 58 / 100).min(255) as u8,
        (c.b as u16 * 58 / 100).min(255) as u8,
    )
}

#[inline]
fn add_px(a: RGB8, b: RGB8) -> RGB8 {
    RGB8::new(
        a.r.saturating_add(b.r).min(255),
        a.g.saturating_add(b.g).min(255),
        a.b.saturating_add(b.b).min(255),
    )
}

/// Make It Rain: önceki kareyi sürükleyerek sönüm + “gökyüzü” ucundan düşen damlalar + ince sis.
/// Süre **`delay` biriktirerek** ölçülür (`Instant` sapması yok); son %8’de hafif parlaklık düşüşü.
/// `rain_palette`: 0 = `warm_bullet`; 1 = MF Q altın; 2 = MF W magenta; 3 = MF E pas-turuncu (`NPX:RAIN*` 5. alan).
fn run_rain<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    total_ms: u32,
    br: u8,
    tick_lo: u16,
    tick_hi: u16,
    mfult_fire_colors: bool,
    rain_palette: u8,
    allow_preempt: bool,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let mut rng = XorShift(0xC0FFEEu32 | 1);
    let span = tick_hi.saturating_sub(tick_lo).saturating_add(1).max(1);
    let mut prev = [RGB8::new(0, 0, 0); LED_COUNT];
    let total_ms = total_ms.max(1);
    let mut spent: u32 = 0;
    acc.clear_pending_build();

    while spent < total_ms {
        let phase = spent.saturating_mul(100) / total_ms;
        let br_scale: u16 = if phase > 92 {
            ((100u32.saturating_sub(phase as u32)) * 255 / 8).max(55) as u16
        } else {
            255
        };
        let eff_br = ((br as u16 * br_scale) / 255).max(10) as u8;

        let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];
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

        let zone_top = (spent / 120) % 2 == 0;
        let spawn_pool: &[usize] = if zone_top {
            &[0, 1, 2]
        } else {
            &[LED_COUNT - 3, LED_COUNT - 2, LED_COUNT - 1]
        };

        let drops = 2 + (rng.next_u32() % 4);
        for _ in 0..drops {
            let i = if rng.next_u32() % 100 < 68 {
                spawn_pool[(rng.next_u32() as usize) % spawn_pool.len()]
            } else {
                (rng.next_u32() as usize) % LED_COUNT
            };
            let c = rain_drop_rgb(rain_palette, mfult_fire_colors, &mut rng);
            frame[i] = add_px(frame[i], c);
            let tail = RGB8::new(c.r * 3 / 10, c.g * 3 / 10, c.b * 3 / 10);
            let j = (i + 1) % LED_COUNT;
            frame[j] = add_px(frame[j], tail);
        }

        prev = frame;
        write_frame(led, &frame, eff_br);

        let tick_raw = tick_lo + (rng.next_u32() as u16 % span);
        let remaining = total_ms - spent;
        let tick_this = (tick_raw as u32).max(1).min(remaining);
        if allow_preempt {
            if interruptible_ms(delay, rx_drain, acc, tick_this) {
                return true;
            }
        } else {
            blocking_ms(delay, tick_this);
        }
        spent += tick_this;
    }
    false
}

#[inline]
fn mfult_stream_color(phase: u32, slot: u32) -> RGB8 {
    let x = phase.wrapping_add(slot).wrapping_mul(19);
    match (x % 6) as u8 {
        0 => RGB8::new(255, 68, 8),
        1 => RGB8::new(255, 98, 14),
        2 => RGB8::new(255, 132, 24),
        3 => RGB8::new(255, 162, 36),
        4 => RGB8::new(255, 84, 12),
        _ => RGB8::new(255, 52, 6),
    }
}

/// Bullet Time gövdesi: RNG’siz, sabit ritimli ateş — yağmurdan farklı okunur.
fn run_mfult_stream<W, F>(
    led: &mut W,
    delay: &Delay,
    _rx_drain: &mut F,
    _acc: &mut LineAccumulator,
    channel_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let mut prev = [RGB8::new(0, 0, 0); LED_COUNT];
    let mut spent = 0u32;
    let mut phase = 0u32;
    const TICK: u32 = 40;
    let channel_ms = channel_ms.max(1);

    while spent < channel_ms {
        let pct = spent.saturating_mul(100) / channel_ms;
        let br_scale: u16 = if pct > 92 {
            ((100u32.saturating_sub(pct as u32)) * 255 / 8).max(55) as u16
        } else {
            255
        };
        let eff_br = ((255u16 * br_scale) / 255).max(10) as u8;

        let mut frame = [RGB8::new(0, 0, 0); LED_COUNT];
        for i in 0..LED_COUNT {
            frame[i] = decay_px(prev[i]);
        }

        for slot in 0..3u32 {
            let idx =
                ((phase.wrapping_mul(5)).wrapping_add(slot.wrapping_mul(11)) % LED_COUNT as u32)
                    as usize;
            let c = mfult_stream_color(phase, slot);
            frame[idx] = add_px(frame[idx], c);
            let tail = RGB8::new(c.r * 2 / 5, c.g * 2 / 5, c.b * 2 / 5);
            let j = (idx + 1) % LED_COUNT;
            frame[j] = add_px(frame[j], tail);
        }

        prev = frame;
        write_frame(led, &frame, eff_br);
        let step = TICK.min(channel_ms.saturating_sub(spent)).max(1);
        blocking_ms(delay, step);
        spent += step;
        phase = phase.wrapping_add(1);
    }
    false
}

/// Miss Fortune R: yumuşak VOUT + **deterministik** ateş akışı — **tek NPX satırı** (`MFULT`).
fn run_mfult_channel<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    channel_ms: u32,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.clear_pending_build();
    // RX ile kesme yok: host’un gönderdiği SOLID/CLEAR/Q satırları akışı kısaltamaz.
    let _ = run_vout_cone(
        led,
        delay,
        rx_drain,
        acc,
        255,
        92,
        18,
        238,
        13,
        2,
        false,
    );
    run_mfult_stream(led, delay, rx_drain, acc, channel_ms)
}

fn run_usb_startup_effect<W>(led: &mut W, delay: &Delay)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let _trace = EffectTrace::start("boot_usb_power_on_demo");
    run_chase_boot(led, delay, 140, 10, 255, 230, 38, 1);
    let off = [RGB8::new(0, 0, 0); LED_COUNT];
    let on = [RGB8::new(155, 155, 25); LED_COUNT];
    for _ in 0..2 {
        let _ = led.write(brightness(on.iter().cloned(), usb_safe(20)));
        delay.delay_millis(45);
        let _ = led.write(off.iter().cloned());
        delay.delay_millis(70);
    }
    run_solid_boot(led, delay, 40, 220, 80, 30, 120);
    clear_leds(led);
}

fn run_solid_boot<W>(led: &mut W, delay: &Delay, r: u8, g: u8, b: u8, br: u8, hold_ms: u16)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let frame = [RGB8::new(r, g, b); LED_COUNT];
    write_frame(led, &frame, br);
    delay.delay_millis(hold_ms as u32);
}

fn parse_u8(s: &str) -> Option<u8> {
    s.parse::<u8>().ok()
}

fn parse_u16(s: &str) -> Option<u16> {
    s.parse::<u16>().ok()
}

fn parse_u32(s: &str) -> Option<u32> {
    s.parse::<u32>().ok()
}

fn handle_npx_line<W, F, Tx>(line: &str, led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator, tx: &mut Tx)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
    Tx: embedded_io::Write,
{
    let Some(rest) = line.strip_prefix("NPX:") else {
        return;
    };
    let tag = tag_for_npx_rest(rest);
    let _trace = EffectTrace::start(tag);
    if rest.eq_ignore_ascii_case("CLEAR") {
        clear_leds(led);
        return;
    }
    if let Some(args) = rest.strip_prefix("SOLID:") {
        let mut it = args.split(',');
        let (r, g, b, br, hold) = (
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
        );
        if let (Some(r), Some(g), Some(b), Some(br), Some(hold)) = (r, g, b, br, hold) {
            let _ = run_solid(led, delay, rx_drain, acc, r, g, b, br, hold);
        }
        return;
    }
    if let Some(args) = rest.strip_prefix("FLASH:") {
        let mut it = args.split(',');
        let (r, g, b, br, on_ms, off_ms, count) = (
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
        );
        if let (Some(r), Some(g), Some(b), Some(br), Some(on_ms), Some(off_ms), Some(count)) =
            (r, g, b, br, on_ms, off_ms, count)
        {
            let _ = run_flash(
                led, delay, rx_drain, acc, r, g, b, br, on_ms, off_ms, count,
            );
        }
        return;
    }
    // Yumuşak kuyruklu dönüş — süre tabanlı (`CHASESNPD`) veya tur sayılı (`CHASESNP`); RX kesmesin.
    if let Some(args) = rest.strip_prefix("CHASESNPD:") {
        let mut it = args.split(',');
        let (r, g, b, br, step_ms, total_ms) = (
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
            parse_u32(it.next().unwrap_or("")),
        );
        if let (Some(r), Some(g), Some(b), Some(br), Some(step_ms), Some(total_ms)) =
            (r, g, b, br, step_ms, total_ms)
        {
            let _ = run_chase_soft_duration(
                led,
                delay,
                rx_drain,
                acc,
                r,
                g,
                b,
                br,
                step_ms,
                total_ms,
            );
        }
        return;
    }
    if let Some(args) = rest.strip_prefix("CHASESNP:") {
        let mut it = args.split(',');
        let (r, g, b, br, step_ms, loops) = (
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
        );
        if let (Some(r), Some(g), Some(b), Some(br), Some(step_ms), Some(loops)) =
            (r, g, b, br, step_ms, loops)
        {
            let _ = run_chase_soft(
                led,
                delay,
                rx_drain,
                acc,
                r,
                g,
                b,
                br,
                step_ms,
                loops.max(1),
                false,
            );
        }
        return;
    }
    if let Some(args) = rest.strip_prefix("BREATHENP:") {
        let mut it = args.split(',');
        let (r, g, b, br, period_ms, total_ms) = (
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u32(it.next().unwrap_or("")),
            parse_u32(it.next().unwrap_or("")),
        );
        if let (Some(r), Some(g), Some(b), Some(br), Some(period_ms), Some(total_ms)) =
            (r, g, b, br, period_ms, total_ms)
        {
            let _ = run_breathe(
                led,
                delay,
                rx_drain,
                acc,
                r,
                g,
                b,
                br,
                period_ms,
                total_ms,
                false,
            );
        }
        return;
    }
    if let Some(args) = rest.strip_prefix("CHASE:") {
        let mut it = args.split(',');
        let (r, g, b, br, step_ms, loops) = (
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
        );
        if let (Some(r), Some(g), Some(b), Some(br), Some(step_ms), Some(loops)) =
            (r, g, b, br, step_ms, loops)
        {
            let _ = run_chase(led, delay, rx_drain, acc, r, g, b, br, step_ms, loops);
        }
        return;
    }
    if let Some(args) = rest.strip_prefix("VOUT:") {
        let mut it = args.split(',');
        let (r, g, b, br, step_ms, rounds) = (
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
        );
        if let (Some(r), Some(g), Some(b), Some(br), Some(step_ms), Some(rounds)) =
            (r, g, b, br, step_ms, rounds)
        {
            let _ = run_vout_cone(
                led,
                delay,
                rx_drain,
                acc,
                r,
                g,
                b,
                br,
                step_ms,
                rounds,
                true,
            );
        }
        return;
    }
    // Uzun MF yağmuru: RX satırı yağmuru erken kesmesin (`allow_preempt = false`).
    if let Some(args) = rest.strip_prefix("RAINNP:") {
        let mut it = args.split(',');
        let (total, br, lo, hi) = (
            parse_u32(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
        );
        let palette = parse_u8(it.next().unwrap_or("")).unwrap_or(0).min(3);
        if let (Some(total), Some(br), Some(lo), Some(hi)) = (total, br, lo, hi) {
            let total = total.clamp(80, 12_000);
            let lo = lo.clamp(12, 200);
            let hi = hi.max(lo).min(220);
            let _ = run_rain(
                led,
                delay,
                rx_drain,
                acc,
                total,
                br,
                lo,
                hi,
                false,
                palette,
                false,
            );
        }
        return;
    }
    if let Some(args) = rest.strip_prefix("RAIN:") {
        let mut it = args.split(',');
        let (total, br, lo, hi) = (
            parse_u32(it.next().unwrap_or("")),
            parse_u8(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
            parse_u16(it.next().unwrap_or("")),
        );
        let palette = parse_u8(it.next().unwrap_or("")).unwrap_or(0).min(3);
        if let (Some(total), Some(br), Some(lo), Some(hi)) = (total, br, lo, hi) {
            let total = total.clamp(80, 12_000);
            let lo = lo.clamp(12, 200);
            let hi = hi.max(lo).min(220);
            let _ = run_rain(
                led,
                delay,
                rx_drain,
                acc,
                total,
                br,
                lo,
                hi,
                false,
                palette,
                true,
            );
        }
        return;
    }
    if let Some(args) = rest.strip_prefix("MFULT:") {
        let ms = args
            .trim()
            .split(',')
            .next()
            .and_then(parse_u32)
            .unwrap_or(3_000)
            .clamp(3_000, 12_000);
        let _ = run_mfult_channel(led, delay, rx_drain, acc, ms);
        return;
    }
    let _ = tx;
}

fn dispatch_line<W, F, Tx>(
    trimmed: &[u8],
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    tx: &mut Tx,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
    Tx: embedded_io::Write,
{
    if trimmed.eq_ignore_ascii_case(b"ULTI-LIGHT:PROBE") {
        let _ = embedded_io::Write::write_all(tx, b"ULTI-LIGHT:OK\r\n");
        let _ = embedded_io::Write::flush(tx);
        return;
    }
    let Ok(s) = core::str::from_utf8(trimmed) else {
        return;
    };
    println!("[EFFECT] esp route host_primary_line");
    handle_npx_line(s, led, delay, rx_drain, acc, tx);
    let mut guard = 0u8;
    while acc.has_pending && guard < 16 {
        guard = guard.saturating_add(1);
        println!("[EFFECT] esp route deferred_pending_line idx={guard}");
        let n = acc.pending_len;
        let mut tmp = [0u8; LINE_CAP];
        if n == 0 || n > LINE_CAP {
            acc.has_pending = false;
            break;
        }
        tmp[..n].copy_from_slice(&acc.pending[..n]);
        acc.has_pending = false;
        if tmp[..n].eq_ignore_ascii_case(b"ULTI-LIGHT:PROBE") {
            let _ = embedded_io::Write::write_all(tx, b"ULTI-LIGHT:OK\r\n");
            let _ = embedded_io::Write::flush(tx);
            continue;
        }
        let Ok(p) = core::str::from_utf8(&tmp[..n]) else {
            continue;
        };
        handle_npx_line(p, led, delay, rx_drain, acc, tx);
    }
}

#[main]
fn main() -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    let delay = Delay::new();

    println!("[neopixel] ULTI-LIGHT | desktop-driven NPX commands");

    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).unwrap();
    let mut rmt_buffer = smart_led_buffer!(LED_COUNT);
    let mut led = SmartLedsAdapter::new(rmt.channel0, peripherals.GPIO8, &mut rmt_buffer);
    clear_leds(&mut led);
    run_usb_startup_effect(&mut led, &delay);

    let mut serial = UsbSerialJtag::new(peripherals.USB_DEVICE);
    let _ = serial.write(b"\r\n[neopixel] ready\r\n");
    let _ = serial.flush_tx();
    let (mut rx, mut tx) = serial.split();

    let mut line = [0u8; LINE_CAP];
    let mut line_len: usize = 0;
    let mut acc = LineAccumulator::new();

    loop {
        let mut chunk = [0u8; 64];
        let n = rx.drain_rx_fifo(&mut chunk);
        for &byte in chunk.iter().take(n) {
            if byte == b'\r' {
                continue;
            }
            if byte == b'\n' {
                if line_len > 0 {
                    let trimmed = trim_ascii_ws(&line[..line_len]);
                    let mut rx_drain = |buf: &mut [u8]| rx.drain_rx_fifo(buf);
                    dispatch_line(
                        trimmed,
                        &mut led,
                        &delay,
                        &mut rx_drain,
                        &mut acc,
                        &mut tx,
                    );
                }
                line_len = 0;
                continue;
            }

            if line_len < LINE_CAP {
                line[line_len] = byte;
                line_len += 1;
            } else {
                line_len = 0;
            }
        }

        let spin = Instant::now();
        while spin.elapsed() < Duration::from_millis(10) {}
    }
}
