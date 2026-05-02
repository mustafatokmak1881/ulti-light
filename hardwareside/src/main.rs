//! LoL masaüstü uygulamasından USB-serial ile komut alır; dahili LED (varsayılan **GPIO8**) efektleri.
//!
//! Komut özeti (`host_protocol`):
//! - `ULTI-LIGHT:PROBE` → `ULTI-LIGHT:OK`
//! - `Q` / `W` / `E` / `R` veya ikili bayrak satırı → uzun yanıp sönme; onay `0x80|wire`
//! - `A` → oto atış: LED **bir kez** kısa yanar; onay `0x80|WIRE_ACK_ATTACK`
//! - `ULTI` → R ile aynı efekt (eski uyumluluk)
//! - `STAT:…` → `[LOL] …` ile yanıt
//!
//! LED çoğu C3 kartında **aktif-düşük** — `LED_ACTIVE_LOW` ile hizala.

#![no_std]
#![no_main]

mod host_protocol;

use esp_backtrace as _;
use esp_hal::{
    clock::CpuClock,
    gpio::{Level, Output, OutputConfig},
    main,
    time::{Duration, Instant},
    usb_serial_jtag::{UsbSerialJtag, UsbSerialJtagTx},
    DriverMode,
};

use host_protocol::{
    is_attack_command_letter, trim_ascii_ws, wire_from_binary_line_byte, wire_from_skill_letter,
    WIRE_ACK_ATTACK, WIRE_ACK_BASE, WIRE_BIT_R,
};

esp_bootloader_esp_idf::esp_app_desc!();

// --- LED (görsel “açık/kapalı”, kart polaritesine göre); kart: dahili LED = GPIO8 ---

/// Çoğu ESP32-C3 kartında dahili LED **aktif-düşük** (GPIO LOW = yanar).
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

// --- Yetenek LED efekti (tüm slotlar aynı zamanlama) ---

const SKILL_BLINK_TOTAL_MS: u64 = 3000;
const SKILL_BLINK_TOGGLE_MS: u64 = 70;
/// Oto atış (`A`): LED açık kalma süresi (tek “nabız”).
const AUTO_ATTACK_ON_MS: u64 = 55;

#[derive(Clone, Copy)]
enum LedEffect {
    SkillBlinkLong {
        end_at: Instant,
        last_toggle: Instant,
    },
    /// Tek seferlik kısa yanma (yetenek uzun efektiyle karışmasın diye ayrı durum).
    AutoAttackPulse { off_at: Instant },
}

fn start_skill_blink(now: Instant) -> LedEffect {
    LedEffect::SkillBlinkLong {
        end_at: now + Duration::from_millis(SKILL_BLINK_TOTAL_MS),
        last_toggle: now,
    }
}

fn start_auto_attack_pulse(now: Instant) -> LedEffect {
    LedEffect::AutoAttackPulse {
        off_at: now + Duration::from_millis(AUTO_ATTACK_ON_MS),
    }
}

fn tick_led_effect(led: &mut Output<'_>, fx: LedEffect) -> Option<LedEffect> {
    let now = Instant::now();
    match fx {
        LedEffect::SkillBlinkLong {
            end_at,
            last_toggle,
        } => {
            if now >= end_at {
                led_visual_off(led);
                None
            } else if now - last_toggle >= Duration::from_millis(SKILL_BLINK_TOGGLE_MS) {
                led.toggle();
                Some(LedEffect::SkillBlinkLong {
                    end_at,
                    last_toggle: now,
                })
            } else {
                Some(LedEffect::SkillBlinkLong {
                    end_at,
                    last_toggle,
                })
            }
        }
        LedEffect::AutoAttackPulse { off_at } => {
            if now >= off_at {
                led_visual_off(led);
                None
            } else {
                Some(LedEffect::AutoAttackPulse { off_at })
            }
        }
    }
}

#[inline]
fn delay_busy_ms(ms: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {}
}

fn write_ack_byte<'d, Dm: DriverMode>(tx: &mut UsbSerialJtagTx<'d, Dm>, wire: u8) {
    let ack = WIRE_ACK_BASE | wire;
    let _ = tx.write(&[ack, b'\n']);
    let _ = tx.flush_tx();
}

fn trigger_skill_led(led: &mut Output<'_>, led_fx: &mut Option<LedEffect>, now: Instant) {
    led_visual_on(led);
    *led_fx = Some(start_skill_blink(now));
}

fn trigger_auto_attack_led(led: &mut Output<'_>, led_fx: &mut Option<LedEffect>, now: Instant) {
    led_visual_on(led);
    *led_fx = Some(start_auto_attack_pulse(now));
}

/// Tam satır geldiğinde (`\n` sonrası, `trim_ascii_ws` ile).
fn dispatch_host_line(
    trimmed: &[u8],
    led: &mut Output<'_>,
    led_fx: &mut Option<LedEffect>,
    tx: &mut UsbSerialJtagTx<'_, impl DriverMode>,
) {
    let now = Instant::now();

    if trimmed.eq_ignore_ascii_case(b"ULTI-LIGHT:PROBE") {
        let _ = tx.write(b"ULTI-LIGHT:OK\r\n");
        let _ = tx.flush_tx();
        return;
    }

    if trimmed.eq_ignore_ascii_case(b"ULTI") {
        trigger_skill_led(led, led_fx, now);
        write_ack_byte(tx, WIRE_BIT_R);
        return;
    }

    if trimmed.starts_with(b"STAT:") {
        let _ = tx.write(b"[LOL] ");
        let _ = tx.write(&trimmed[b"STAT:".len()..]);
        let _ = tx.write(b"\r\n");
        let _ = tx.flush_tx();
        return;
    }

    if trimmed.len() != 1 {
        return;
    }
    let b0 = trimmed[0];

    if is_attack_command_letter(b0) {
        trigger_auto_attack_led(led, led_fx, now);
        write_ack_byte(tx, WIRE_ACK_ATTACK);
        return;
    }

    if let Some(wire) = wire_from_skill_letter(b0) {
        trigger_skill_led(led, led_fx, now);
        write_ack_byte(tx, wire);
        return;
    }

    if let Some(compact) = wire_from_binary_line_byte(b0) {
        let flags = compact & host_protocol::WIRE_MASK_LOW_NIBBLE;
        if flags != 0 {
            trigger_skill_led(led, led_fx, now);
        } else {
            led_visual_off(led);
            *led_fx = None;
        }
        write_ack_byte(tx, compact);
    }
}

#[main]
fn main() -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    let led_idle = if LED_ACTIVE_LOW {
        Level::High
    } else {
        Level::Low
    };
    let mut led = Output::new(
        peripherals.GPIO8,
        led_idle,
        OutputConfig::default(),
    );

    let mut serial = UsbSerialJtag::new(peripherals.USB_DEVICE);
    let _ = serial.write(b"\r\n[hardwareside] ULTI-LIGHT | Q W E R | A | STAT:\r\n");
    let _ = serial.flush_tx();

    for _ in 0..5 {
        led_visual_on(&mut led);
        delay_busy_ms(120);
        led_visual_off(&mut led);
        delay_busy_ms(120);
    }

    let (mut rx, mut tx) = serial.split();

    let mut line = [0u8; host_protocol::LINE_CAP];
    let mut line_len: usize = 0;
    let mut led_fx: Option<LedEffect> = None;

    loop {
        if let Some(fx) = led_fx.take() {
            led_fx = tick_led_effect(&mut led, fx);
        }

        let mut chunk = [0u8; 64];
        let n = rx.drain_rx_fifo(&mut chunk);
        for &byte in chunk.iter().take(n) {
            if byte == b'\r' {
                continue;
            }
            if byte == b'\n' {
                if line_len > 0 {
                    let raw = &line[..line_len];
                    let trimmed = trim_ascii_ws(raw);
                    dispatch_host_line(trimmed, &mut led, &mut led_fx, &mut tx);
                }
                line_len = 0;
                continue;
            }
            if line_len < host_protocol::LINE_CAP {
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
