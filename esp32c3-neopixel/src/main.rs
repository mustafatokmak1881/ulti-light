#![no_std]
#![no_main]

mod effect_log;
mod host_protocol;
use effect_log::EffectTrace;
use esp_backtrace as _;
use esp_println::println;
use esp_hal::{
    clock::CpuClock,
    delay::Delay,
    main,
    rmt::Rmt,
    time::{Rate},
    usb_serial_jtag::UsbSerialJtag,
};
use esp_hal_smartled::{smart_led_buffer, SmartLedsAdapter};
use smart_leds::{brightness, RGB8, SmartLedsWrite};
use host_protocol::{trim_ascii_ws, LineAccumulator, LINE_CAP};

esp_bootloader_esp_idf::esp_app_desc!();
const LED_COUNT: usize = 12;
const USB_SAFE_MAX_BRIGHTNESS: u8 = 100;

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

/// RX okumadan bekle — uzun yağmur / tam süre efektleri.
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

/// Tek satır: tüm halka renk + kısa blok + sönük + RX çöp (Q/W “tek vuruş”, dönüş yok).
fn run_blip<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    r: u8,
    g: u8,
    b: u8,
    br: u8,
    on_ms: u16,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.clear_pending_build();
    let frame = [RGB8::new(r, g, b); LED_COUNT];
    write_frame(led, &frame, br);
    let ms = (on_ms as u32).clamp(3, 14);
    blocking_ms(delay, ms);
    clear_leds(led);
    let mut buf = [0u8; 128];
    loop {
        let n = rx_drain(&mut buf);
        if n == 0 {
            break;
        }
    }
}

#[inline]
fn ascii_upper_byte(b: u8) -> u8 {
    if b >= b'a' && b <= b'z' {
        b - (b'a' - b'A')
    } else {
        b
    }
}

/// Masaüstü `lcu_led_effects`: `0`…`6` tek satır.
fn run_lcu_milestone<W, F>(
    digit: u8,
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    match digit {
        b'0' => {
            let _ = run_flash(led, delay, rx_drain, acc, 40, 160, 255, 220, 70, 70, 2);
            let _ = run_flash(led, delay, rx_drain, acc, 20, 100, 200, 200, 50, 50, 2);
        }
        b'1' => {
            let _ = run_flash(led, delay, rx_drain, acc, 255, 160, 40, 230, 32, 28, 2);
            let _ = run_flash(led, delay, rx_drain, acc, 255, 160, 40, 230, 32, 28, 2);
        }
        b'2' => {
            let _ = run_flash(led, delay, rx_drain, acc, 160, 100, 255, 210, 38, 32, 2);
        }
        b'3' => {
            let _ = run_flash(led, delay, rx_drain, acc, 255, 200, 90, 245, 55, 55, 3);
            let _ = run_flash(led, delay, rx_drain, acc, 255, 200, 90, 235, 40, 36, 2);
        }
        b'4' => {
            let _ = run_flash(led, delay, rx_drain, acc, 50, 190, 215, 215, 36, 32, 2);
            let _ = run_flash(led, delay, rx_drain, acc, 210, 235, 255, 195, 45, 50, 2);
            let _ = run_solid(led, delay, rx_drain, acc, 30, 120, 150, 120, 180);
        }
        b'5' => {
            let _ = run_solid(led, delay, rx_drain, acc, 30, 255, 95, 255, 180);
            let _ = run_flash(led, delay, rx_drain, acc, 255, 245, 80, 245, 38, 34, 4);
            let _ = run_flash(led, delay, rx_drain, acc, 70, 255, 130, 240, 32, 28, 2);
            let _ = run_flash(led, delay, rx_drain, acc, 240, 255, 255, 230, 48, 40, 3);
            let _ = run_solid(led, delay, rx_drain, acc, 40, 200, 100, 200, 420);
        }
        b'6' => {
            let _ = run_solid(led, delay, rx_drain, acc, 90, 40, 120, 245, 220);
            let _ = run_flash(led, delay, rx_drain, acc, 140, 80, 200, 200, 95, 95, 2);
            let _ = run_flash(led, delay, rx_drain, acc, 60, 55, 110, 175, 40, 36, 2);
            let _ = run_flash(led, delay, rx_drain, acc, 40, 50, 95, 150, 120, 130, 2);
            let _ = run_solid(led, delay, rx_drain, acc, 15, 25, 55, 95, 650);
        }
        _ => {}
    }
    clear_leds(led);
}

/// Masaüstü ölüm nabzı (`D` tek satır).
fn run_death_heartbeat<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    acc.clear_pending_build();
    if run_solid(led, delay, rx_drain, acc, 255, 0, 0, 255, 820) {
        clear_leds(led);
        return;
    }
    if run_solid(led, delay, rx_drain, acc, 0, 0, 0, 255, 95) {
        clear_leds(led);
        return;
    }
    let cycles: [((u8, u8, u8), u8, u16, u16, u16, u16, u16); 7] = [
        ((248, 0, 0), 248, 105, 108, 78, 118, 360),
        ((228, 0, 0), 230, 118, 128, 84, 138, 440),
        ((195, 0, 0), 205, 138, 158, 94, 172, 540),
        ((155, 0, 0), 170, 158, 185, 104, 200, 630),
        ((118, 0, 0), 130, 172, 225, 118, 248, 740),
        ((72, 0, 0), 88, 205, 270, 138, 310, 980),
        ((38, 0, 0), 58, 238, 310, 158, 368, 1180),
    ];
    for (rgb, br, lub_on, lub_off, dub_on, dub_off, rest_dark) in cycles {
        let (r, g, b) = rgb;
        let dr = (r as u16 * 85 / 100).min(255) as u8;
        let dg = (g as u16 * 85 / 100).min(255) as u8;
        let db = (b as u16 * 85 / 100).min(255) as u8;
        let dub_br = (br as u16 * 78 / 100).min(255) as u8;
        if run_flash(led, delay, rx_drain, acc, r, g, b, br, lub_on, lub_off, 1) {
            clear_leds(led);
            return;
        }
        if run_flash(
            led,
            delay,
            rx_drain,
            acc,
            dr,
            dg,
            db,
            dub_br,
            dub_on,
            dub_off,
            1,
        ) {
            clear_leds(led);
            return;
        }
        if run_solid(led, delay, rx_drain, acc, 0, 0, 0, 255, rest_dark) {
            clear_leds(led);
            return;
        }
        blocking_ms(delay, 40);
    }
    clear_leds(led);
}

/// Miss Fortune Q/W/E/R — eski `RAINNP` sabitleri (E süresi kısaltıldı).
const MF_E_RAIN_MS: u32 = 3000;
const MF_R_RAIN_MS: u32 = 4800;

fn handle_host_event<W, F, Tx>(
    trimmed: &[u8],
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    _tx: &mut Tx,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
    Tx: embedded_io::Write,
{
    if trimmed.is_empty() || trimmed.len() != 1 {
        return;
    }
    let raw = trimmed[0];
    let _trace = EffectTrace::start("host");

    if raw == b'c' {
        clear_leds(led);
        return;
    }

    if let b'0'..=b'6' = raw {
        run_lcu_milestone(raw, led, delay, rx_drain, acc);
        return;
    }

    match ascii_upper_byte(raw) {
        b'Q' => run_blip(led, delay, rx_drain, acc, 0, 255, 40, 255, 8),
        b'W' => run_blip(led, delay, rx_drain, acc, 0, 90, 255, 255, 8),
        b'E' => {
            let _ = run_rain(
                led,
                delay,
                rx_drain,
                acc,
                MF_E_RAIN_MS,
                218,
                14,
                32,
                false,
                4,
                false,
            );
        }
        b'R' => {
            let _ = run_rain(
                led,
                delay,
                rx_drain,
                acc,
                MF_R_RAIN_MS,
                242,
                11,
                26,
                true,
                0,
                false,
            );
        }
        b'A' => run_blip(led, delay, rx_drain, acc, 255, 220, 100, 255, 6),
        b'B' => run_blip(led, delay, rx_drain, acc, 80, 200, 255, 255, 12),
        b'D' => run_death_heartbeat(led, delay, rx_drain, acc),
        _ => {}
    }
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

/// Miss Fortune E (Make It Rain): pas / koyu turuncu — yavaşlatma alanı.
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

/// E (Make It Rain): soğuk yağmur damlaları + turuncu–kırmızı alev kıvılcımları.
#[inline]
fn mf_e_rain_fire_mix_drop(rng: &mut XorShift) -> RGB8 {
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
fn rain_drop_rgb(palette: u8, mfult_fire: bool, rng: &mut XorShift) -> RGB8 {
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
fn rain_mist_rgb(palette: u8, mfult_fire: bool) -> RGB8 {
    if mfult_fire {
        return RGB8::new(72, 28, 6);
    }
    match palette {
        3 => RGB8::new(52, 22, 12),
        4 => RGB8::new(42, 26, 48),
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

/// Make It Rain: önceki kareyi sürükleyerek sönüm + rastgele LED’lerde damlacıklar + ince sis (üst/alt süpürme yok).
/// Süre **`delay` biriktirerek** ölçülür (`Instant` sapması yok); son %8’de hafif parlaklık düşüşü.
/// `rain_palette`: 0 = sıcak; 3 = turuncu-kırmızı sis; 4 = E yağmur+alev (`RAINNP` / `RAIN` 5. alan, max 4).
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

        let drops = 2 + (rng.next_u32() % 4);
        for _ in 0..drops {
            let i = (rng.next_u32() as usize) % LED_COUNT;
            let c = rain_drop_rgb(rain_palette, mfult_fire_colors, &mut rng);
            frame[i] = add_px(frame[i], c);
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
    clear_leds(led);
    false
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
    handle_host_event(trimmed, led, delay, rx_drain, acc, tx);
    let mut guard = 0u8;
    while acc.has_pending && guard < 16 {
        guard = guard.saturating_add(1);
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
        handle_host_event(&tmp[..n], led, delay, rx_drain, acc, tx);
    }
}

#[main]
fn main() -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);
    let delay = Delay::new();

    println!("[neopixel] ULTI-LIGHT | host tek bayt (c,0-6,QWER,A,B,D) + PROBE");

    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).unwrap();
    let mut rmt_buffer = smart_led_buffer!(LED_COUNT);
    let mut led = SmartLedsAdapter::new(rmt.channel0, peripherals.GPIO8, &mut rmt_buffer);
    //clear_leds(&mut led);
    //run_usb_startup_effect(&mut led, &delay);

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

        delay.delay_millis(10);
    }
}
