use core::cell::Cell;

use critical_section::Mutex;
use crate::constants::{LED_COUNT, USB_SAFE_MAX_BRIGHTNESS};
use crate::led_brightness::{fx_brightness_cap, idle_min_max, idle_level, music_brightness_cap};
use esp_println::println;
use smart_leds::{brightness, RGB8, SmartLedsWrite};

static LED_WRITE_ERRS: Mutex<Cell<u32>> = Mutex::new(Cell::new(0));

#[inline]
fn log_write_err(op: &str) {
    critical_section::with(|cs| {
        let cell = LED_WRITE_ERRS.borrow(cs);
        let n = cell.get().wrapping_add(1);
        cell.set(n);
        if n <= 8 || n % 64 == 0 {
            println!("[neopixel][led_err] {op} (count={n})");
        }
    });
}

/// Scale effect frame level (0–255) into 0…[`USB_SAFE_MAX_BRIGHTNESS`] via **game** FX slider.
#[inline]
pub fn usb_safe(level: u8) -> u8 {
    let cap = fx_brightness_cap();
    ((level as u16 * cap as u16) / 255) as u8
}

/// Scale level via **music** slider only (`Bm`).
#[inline]
pub fn music_safe(level: u8) -> u8 {
    let cap = music_brightness_cap();
    ((level as u16 * cap as u16) / 255) as u8
}

pub fn write_frame<W>(led: &mut W, frame: &[RGB8; LED_COUNT], level: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    if led.write(brightness(frame.iter().cloned(), usb_safe(level))).is_err() {
        log_write_err("write_frame");
    }
}

/// Music spectrum / beat visualizer — respects Music brightness, not Game.
pub fn write_music_frame<W>(led: &mut W, frame: &[RGB8; LED_COUNT], level: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    use crate::led_brightness::music_level;
    let mut b = music_safe(level);
    // Bm==0 → user muted. Otherwise never fully black (low % was collapsing to 0).
    if b == 0 {
        if music_level() == 0 {
            clear_leds(led);
            return;
        }
        b = 24;
    }
    if led.write(brightness(frame.iter().cloned(), b)).is_err() {
        log_write_err("write_music_frame");
    }
}

/// Idle ambient: user `BiN` level scales min/max pulse (separate from game effects).
pub fn write_idle_frame<W>(led: &mut W, frame: &[RGB8; LED_COUNT], breath: u8)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let bi = idle_level();
    let (min, max) = idle_min_max(bi);
    if min == 0 && max == 0 {
        // Rate-limited: Bi=0 forces black idle
        static BLACK_LOG: Mutex<Cell<u32>> = Mutex::new(Cell::new(0));
        critical_section::with(|cs| {
            let c = BLACK_LOG.borrow(cs);
            let n = c.get().wrapping_add(1);
            c.set(n);
            if n <= 3 || n % 80 == 0 {
                println!("[led] write_idle Bi={bi} → BLACK (min=max=0) n={n}");
            }
        });
        clear_leds(led);
        return;
    }
    let span = (max - min) as u16;
    let b = (min + ((breath as u16 * span) / 255) as u8).min(USB_SAFE_MAX_BRIGHTNESS);
    static OK_LOG: Mutex<Cell<u32>> = Mutex::new(Cell::new(0));
    critical_section::with(|cs| {
        let c = OK_LOG.borrow(cs);
        let n = c.get().wrapping_add(1);
        c.set(n);
        if n <= 2 || n % 120 == 0 {
            println!("[led] write_idle Bi={bi} breath={breath} pwm={b} (min={min} max={max}) n={n}");
        }
    });
    if led.write(brightness(frame.iter().cloned(), b)).is_err() {
        log_write_err("write_idle_frame");
    }
}

pub fn clear_leds<W>(led: &mut W)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    let off = [RGB8::new(0, 0, 0); LED_COUNT];
    if led.write(off.iter().cloned()).is_err() {
        log_write_err("clear_leds");
    }
}
