//! Tüm NeoPixel görsel işleri tek **nesil** sayacı paylaşır: yeni olay önce şeridi temizler,
//! önceki `tokio` görevleri `CLEAR` ile tamamlayıp çıkar — ult, Yi W/R vb. iç içe aksın.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::effect_log::EffectSpan;
use crate::serial_link::AutoSerialPort;

static LED_VISUAL_GENERATION: AtomicU64 = AtomicU64::new(0);

#[inline]
pub fn take_led_generation(serial: &AutoSerialPort) -> u64 {
    let g = LED_VISUAL_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let _span = EffectSpan::begin(format!("led_preempt_take_gen_{g}"));
    // Çift CLEAR + kısa bekleme: USB-serial tamponunda kalan eski NPX satırlarının önüne “kes” işareti.
    let _ = serial.send_line("NPX:CLEAR");
    std::thread::sleep(Duration::from_millis(2));
    let _ = serial.send_line("NPX:CLEAR");
    g
}

#[inline]
pub fn led_visual_current(generation: u64) -> bool {
    LED_VISUAL_GENERATION.load(Ordering::SeqCst) == generation
}
