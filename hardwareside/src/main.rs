//! LoL masaüstü uygulamasından USB-serial ile komut alır:
//! - `ULTI-LIGHT:PROBE` → masaüstü doğrulaması için `ULTI-LIGHT:OK` döner.
//! - **Yetenek (tercihen):** tek ASCII harf satırı `Q` / `W` / `E` / `R` (+ LF) — uzun yanıp sönme; onay **`0x80|wire_bit`** + LF.
//! - **İkili (0x01–0x0F):** bit0=R, bit1=E, bit2=Q, bit3=W — aynı efekt; **0x02** bazı host sürücülerinde sorun çıkarabildiği için masaüstü ASCII gönderir.
//! - Eski metin **`ULTI`** → R biti gibi davranır.
//! - `STAT:…` → özet satır USB TX ile `[LOL] …` olarak yazılır.
//!
//! LED çoğu C3 kartında **aktif-düşük**; `LED_ACTIVE_LOW` ile hizala.
//!
//! Satır sonu: `\n` veya `\r\n`

#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_hal::{
    clock::CpuClock,
    gpio::{Level, Output, OutputConfig},
    main,
    time::{Duration, Instant},
    usb_serial_jtag::UsbSerialJtag,
};

esp_bootloader_esp_idf::esp_app_desc!();

fn trim_ascii_ws(mut s: &[u8]) -> &[u8] {
    while let Some((&first, rest)) = s.split_first() {
        if first == b' ' || first == b'\t' {
            s = rest;
        } else {
            break;
        }
    }
    while let Some((&last, rest)) = s.split_last() {
        if last == b' ' || last == b'\t' {
            s = rest;
        } else {
            break;
        }
    }
    s
}

const LINE_CAP: usize = 192;

const WIRE_BIT_R: u8 = 1 << 0;
const WIRE_ACK_BASE: u8 = 0x80;

/// Yetenek (Q/W/E/R) efektinin toplam süresi.
const ULTI_EFFECT_MS: u64 = 3000;
/// Yanıp sönme periyodu (her kenarda toggle).
const ULTI_BLINK_MS: u64 = 70;

const WIRE_MASK_ABILITIES: u8 = 0x0F;

#[inline]
fn ascii_upper_byte(b: u8) -> u8 {
    if b >= b'a' && b <= b'z' {
        b - (b'a' - b'A')
    } else {
        b
    }
}

/// `Q`/`W`/`E`/`R` → kablo bayrağı (bit0=R … bit3=W).
fn wire_flag_from_skill_letter(b: u8) -> Option<u8> {
    match ascii_upper_byte(b) {
        b'R' => Some(WIRE_BIT_R),
        b'E' => Some(1 << 1),
        b'Q' => Some(1 << 2),
        b'W' => Some(1 << 3),
        _ => None,
    }
}

fn start_skill_led_fx(now: Instant) -> LedFx {
    LedFx::Ulti {
        end_at: now + Duration::from_millis(ULTI_EFFECT_MS),
        last_toggle: now,
    }
}

#[derive(Clone, Copy)]
enum LedFx {
    Ulti {
        end_at: Instant,
        last_toggle: Instant,
    },
}

/// Çoğu ESP32-C3 kartında dahili LED **aktif-düşük** (GPIO LOW = yanar).
/// Açılışta LED yanıyorsa `false`, ulti hiç görünmüyorsa `true` yapıp dene.
const LED_ACTIVE_LOW: bool = true;

#[inline]
fn led_visual_off(led: &mut Output<'_>) {
    if LED_ACTIVE_LOW {
        led.set_high();
    } else {
        led.set_low();
    }
}

#[inline]
fn led_visual_on(led: &mut Output<'_>) {
    if LED_ACTIVE_LOW {
        led.set_low();
    } else {
        led.set_high();
    }
}

#[inline]
fn delay_ms(ms: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {}
}

#[main]
fn main() -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    let led_idle_level = if LED_ACTIVE_LOW {
        Level::High
    } else {
        Level::Low
    };
    let mut led = Output::new(peripherals.GPIO8, led_idle_level, OutputConfig::default());

    let mut serial = UsbSerialJtag::new(peripherals.USB_DEVICE);
    let _ = serial.write(b"\r\n[hardwareside] PROBE | flags<0x80 | STAT\r\n");
    let _ = serial.flush_tx();

    for _ in 0..10 {
        led_visual_on(&mut led);
        delay_ms(200);
        led_visual_off(&mut led);
        delay_ms(200);

    }

    let (mut rx, mut tx) = serial.split();

    let mut line = [0u8; LINE_CAP];
    let mut line_len: usize = 0;
    let mut led_fx: Option<LedFx> = None;

    loop {
        if let Some(fx) = led_fx.take() {
            let now = Instant::now();
            match fx {
                LedFx::Ulti {
                    end_at,
                    last_toggle,
                } => {
                    if now >= end_at {
                        led_visual_off(&mut led);
                        led_fx = None;
                    } else if now - last_toggle >= Duration::from_millis(ULTI_BLINK_MS) {
                        led.toggle();
                        led_fx = Some(LedFx::Ulti {
                            end_at,
                            last_toggle: now,
                        });
                    } else {
                        led_fx = Some(LedFx::Ulti {
                            end_at,
                            last_toggle,
                        });
                    }
                }
            }
        }

        let mut chunk = [0u8; 64];
        let n = rx.drain_rx_fifo(&mut chunk);
        for &b in chunk.iter().take(n) {
            if b == b'\r' {
                continue;
            }
            if b == b'\n' {
                if line_len > 0 {
                    let l = &line[..line_len];
                    let t = trim_ascii_ws(l);
                    if t.eq_ignore_ascii_case(b"ULTI-LIGHT:PROBE") {
                        let _ = tx.write(b"ULTI-LIGHT:OK\r\n");
                        let _ = tx.flush_tx();
                    } else if line_len == 1 {
                        let b = l[0];
                        let now = Instant::now();
                        if let Some(wf) = wire_flag_from_skill_letter(b) {
                            led_visual_on(&mut led);
                            led_fx = Some(start_skill_led_fx(now));
                            let ack = WIRE_ACK_BASE | wf;
                            let _ = tx.write(&[ack, b'\n']);
                            let _ = tx.flush_tx();
                        } else if b != 0 && (b & 0x80) == 0 && (b & 0xF0) == 0 {
                            let flags = b & WIRE_MASK_ABILITIES;
                            if flags != 0 {
                                led_visual_on(&mut led);
                                led_fx = Some(start_skill_led_fx(now));
                            } else {
                                led_visual_off(&mut led);
                                led_fx = None;
                            }
                            let ack = WIRE_ACK_BASE | b;
                            let _ = tx.write(&[ack, b'\n']);
                            let _ = tx.flush_tx();
                        }
                    } else if t.eq_ignore_ascii_case(b"ULTI") {
                        let now = Instant::now();
                        led_visual_on(&mut led);
                        led_fx = Some(start_skill_led_fx(now));
                        let ack = WIRE_ACK_BASE | WIRE_BIT_R;
                        let _ = tx.write(&[ack, b'\n']);
                        let _ = tx.flush_tx();
                    } else if t.starts_with(b"STAT:") {
                        let _ = tx.write(b"[LOL] ");
                        let _ = tx.write(&t[b"STAT:".len()..]);
                        let _ = tx.write(b"\r\n");
                        let _ = tx.flush_tx();
                    }
                }
                line_len = 0;
                continue;
            }
            if line_len < LINE_CAP {
                line[line_len] = b;
                line_len += 1;
            } else {
                line_len = 0;
            }
        }

        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(10) {}
    }
}
