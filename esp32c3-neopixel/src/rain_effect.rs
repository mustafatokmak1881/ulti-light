use crate::constants::LED_COUNT;
use crate::host_protocol::LineAccumulator;
use crate::led_io::{clear_leds, write_frame};
use crate::rng_rain::{XorShift, add_px, decay_px, rain_drop_rgb, rain_mist_rgb};
use crate::timing::{blocking_ms_drain_rx, interruptible_ms};
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

/// Make It Rain / Bullet Time: sönüm + damlacıklar + sis. `allow_preempt`: yeni satır gelince kesilir.
pub fn run_rain<W, F>(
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
    acc.reset_line_buffer_only();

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
                clear_leds(led);
                return true;
            }
        } else if blocking_ms_drain_rx(delay, rx_drain, acc, tick_this) {
            clear_leds(led);
            return true;
        }
        spent += tick_this;
    }
    clear_leds(led);
    false
}
