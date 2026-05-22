//! Masaüstü `lcu_led_effects`: `0`…`6` tek satır.
//!
//! Her aşama oyundaki anla eşleşen ayırt edilebilir bir karakterde:
//! - `0` League açıldı  → yumuşak mavi yükselen aydınlanma (booting)
//! - `1` lobi/kuyruk    → yavaş amber nabız (bekleme)
//! - `2` champ select   → 3 hızlı mor flaş (karar zamanı)
//! - `3` şampiyon kilit → güçlü altın "lock-in" + sürekli altın hold
//! - `4` maçtan çıkış   → kısa turkuaz iniş (lobiye dönüş)
//! - `5` ZAFER          → patlama: beyaz → altın → yeşil → pearl + sürdürülen altın
//! - `6` YENİLGİ        → ağır kırmızı vuruş + yavaş mor-mavi sönüm

use crate::host_protocol::LineAccumulator;
use crate::primitives::{run_flash, run_solid};
use esp_hal::delay::Delay;
use smart_leds::{RGB8, SmartLedsWrite};

pub fn run_lcu_milestone<W, F>(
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
        b'0' => run_league_ready(led, delay, rx_drain, acc),
        b'1' => run_queue_waiting(led, delay, rx_drain, acc),
        b'2' => run_champ_select(led, delay, rx_drain, acc),
        b'3' => run_champion_locked(led, delay, rx_drain, acc),
        b'4' => run_exit_match(led, delay, rx_drain, acc),
        b'5' => run_victory(led, delay, rx_drain, acc),
        b'6' => run_defeat(led, delay, rx_drain, acc),
        _ => {}
    }
}

/// 0 — League istemcisi hazır: yumuşak mavi açılış aydınlanması.
fn run_league_ready<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // Karanlıktan ışığa kademeli yükselen mavi (boot up).
    let _ = run_solid(led, delay, rx_drain, acc, 20, 60, 150, 100, 180);
    let _ = run_solid(led, delay, rx_drain, acc, 40, 110, 200, 180, 200);
    let _ = run_solid(led, delay, rx_drain, acc, 70, 170, 240, 240, 220);
    let _ = run_solid(led, delay, rx_drain, acc, 90, 200, 255, 250, 280);
    // Yumuşak iniş.
    let _ = run_solid(led, delay, rx_drain, acc, 40, 110, 180, 150, 240);
    let _ = run_solid(led, delay, rx_drain, acc, 15, 50, 100, 80, 220);
}

/// 1 — Lobi / kuyrukta bekleme: yavaş amber nabız (anticipation).
fn run_queue_waiting<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // 2 ağır nabız: parlak amber → karanlık → parlak → karanlık.
    let _ = run_solid(led, delay, rx_drain, acc, 255, 140, 30, 220, 280);
    let _ = run_solid(led, delay, rx_drain, acc, 90, 50, 12, 110, 260);
    let _ = run_solid(led, delay, rx_drain, acc, 255, 140, 30, 220, 280);
    let _ = run_solid(led, delay, rx_drain, acc, 60, 30, 8, 80, 320);
}

/// 2 — Şampiyon seçimi: 3 hızlı mor flaş + kısa hold.
fn run_champ_select<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // Mor patlama: karar zamanının enerjisi.
    let _ = run_flash(led, delay, rx_drain, acc, 175, 70, 230, 240, 70, 55, 3);
    let _ = run_solid(led, delay, rx_drain, acc, 110, 50, 190, 170, 280);
    let _ = run_solid(led, delay, rx_drain, acc, 50, 25, 95, 90, 220);
}

/// 3 — Şampiyon kilitlendi: güçlü altın flaş + sürdürülen altın hold.
fn run_champion_locked<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // Tek büyük lock-in flaşı.
    let _ = run_flash(led, delay, rx_drain, acc, 255, 235, 80, 255, 130, 70, 1);
    // 2 küçük doğrulama flaşı.
    let _ = run_flash(led, delay, rx_drain, acc, 255, 210, 60, 240, 75, 50, 2);
    // Uzun altın hold (bu şampiyonsun).
    let _ = run_solid(led, delay, rx_drain, acc, 255, 195, 50, 235, 520);
    // Yumuşak iniş.
    let _ = run_solid(led, delay, rx_drain, acc, 130, 95, 25, 130, 260);
    let _ = run_solid(led, delay, rx_drain, acc, 55, 40, 10, 70, 220);
}

/// 4 — Maçtan istemciye dönüş: kısa turkuaz iniş.
fn run_exit_match<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // 3 adımlı turkuaz iniş: parlak → orta → sönük.
    let _ = run_solid(led, delay, rx_drain, acc, 80, 220, 230, 220, 220);
    let _ = run_solid(led, delay, rx_drain, acc, 40, 140, 160, 140, 220);
    let _ = run_solid(led, delay, rx_drain, acc, 15, 70, 85, 70, 220);
}

/// 5 — Zafer: patlama + renkli kutlama + sürdürülen altın + iniş.
fn run_victory<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // 1) Beyaz patlama (sevinç anı).
    let _ = run_flash(led, delay, rx_drain, acc, 255, 255, 255, 255, 85, 35, 2);
    // 2) Altın burst (3 büyük flaş).
    let _ = run_flash(led, delay, rx_drain, acc, 255, 225, 65, 255, 95, 55, 3);
    // 3) Renkli kutlama dizisi: yeşil → camgöbeği → pembe → pearl.
    let _ = run_flash(led, delay, rx_drain, acc,  60, 255, 110, 240, 75, 45, 2);
    let _ = run_flash(led, delay, rx_drain, acc,  90, 220, 255, 240, 70, 45, 1);
    let _ = run_flash(led, delay, rx_drain, acc, 255,  90, 200, 245, 70, 45, 1);
    let _ = run_flash(led, delay, rx_drain, acc, 255, 255, 220, 250, 80, 55, 2);
    // 4) Uzun altın zafer hold.
    let _ = run_solid(led, delay, rx_drain, acc, 255, 200, 55, 235, 500);
    // 5) Yumuşak iniş.
    let _ = run_solid(led, delay, rx_drain, acc, 130, 100, 25, 130, 280);
    let _ = run_solid(led, delay, rx_drain, acc,  50,  40, 10,  60, 240);
}

/// 6 — Yenilgi: ağır kırmızı vuruş + uzun mor-mavi sönüm.
fn run_defeat<W, F>(led: &mut W, delay: &Delay, rx_drain: &mut F, acc: &mut LineAccumulator)
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    // 1) Ağır kırmızı vuruş (kalp düşüyor).
    let _ = run_solid(led, delay, rx_drain, acc, 200, 30, 35, 235, 260);
    // 2) Kısa karanlık (yutkunma).
    let _ = run_solid(led, delay, rx_drain, acc,   8,  3,  4,  20, 140);
    // 3) Yavaş kademeli mor-mavi sönüm (umutsuzluğa iniş).
    let _ = run_solid(led, delay, rx_drain, acc, 110, 30, 90, 180, 340);
    let _ = run_solid(led, delay, rx_drain, acc,  75, 25, 85, 140, 360);
    let _ = run_solid(led, delay, rx_drain, acc,  50, 20, 70, 100, 380);
    let _ = run_solid(led, delay, rx_drain, acc,  30, 15, 50,  70, 400);
    let _ = run_solid(led, delay, rx_drain, acc,  15, 10, 30,  40, 420);
    let _ = run_solid(led, delay, rx_drain, acc,   6,  4, 14,  18, 460);
}
