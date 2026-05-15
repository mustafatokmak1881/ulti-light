//! Görsel olay önceliği: önceki animasyonu kesmek için nesil sayacı + seriye `c`.
//!
//! Ölüm vb. çok satırlı efektler masaüstünde üretildiğinden, `c` sonrası **`F:` / `W:`** dizisi ayrı gönderilir.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::serial_link::AutoSerialPort;

static LED_VISUAL_GENERATION: AtomicU64 = AtomicU64::new(0);

/// Önceki LED görsel neslini artırır ve tek `c` yollar (ESP halkayı söndürür).
#[inline]
pub fn take_led_generation_with_clear(serial: &AutoSerialPort) -> u64 {
    let g = LED_VISUAL_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = serial.send_line("c");
    g
}
