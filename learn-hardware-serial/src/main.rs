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

use esp_backtrace as _;

// Cancel app_desc
esp_bootloader_esp_idf::esp_app_desc!();

use esp_hal::main;

#[main]
fn main() -> ! {
    loop {}

}
