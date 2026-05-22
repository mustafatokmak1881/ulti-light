/// `main` içindeki `smart_led_buffer!(N)` ile aynı olmalı.
pub const LED_COUNT: usize = 12;
pub const USB_SAFE_MAX_BRIGHTNESS: u8 = 100;

/// Miss Fortune **E — Make It Rain**.
pub const MF_E_RAIN_MS: u32 = 2000;
/// Miss Fortune **R — Bullet Time**.
pub const MF_R_RAIN_MS: u32 = 3000;

/// Master Yi **Q — Alpha Strike**: 4 darbe × ~250 ms ≈ 1 sn.
/// (Fonksiyon içinde sabit; bilgi amaçlı.)
#[allow(dead_code)]
pub const YI_Q_TOTAL_MS: u32 = 1000;
/// Master Yi **W — Meditate**: oyun içi kanal süresi (4 sn).
pub const YI_W_MEDITATE_MS: u32 = 4000;
/// Master Yi **E — Wuju Style**: oyun içi buff (5 sn).
pub const YI_E_WUJU_MS: u32 = 5000;
/// Master Yi **R — Highlander**: oyun içi buff (7 sn).
pub const YI_R_HIGHLANDER_MS: u32 = 7000;

/// Shaco **Q — Deceive**: oyun içi görünmezlik süresi (~3.5 sn).
pub const SHACO_Q_DECEIVE_MS: u32 = 3500;
/// Shaco **W — Jack In The Box**: palyaço deploy animasyonu (~1.1 sn).
/// (Fonksiyon içinde sabit; bilgi amaçlı.)
#[allow(dead_code)]
pub const SHACO_W_JACK_MS: u32 = 1100;
/// Shaco **E — Two-Shiv Poison**: zehir slow süresi (~2.5 sn).
pub const SHACO_E_POISON_MS: u32 = 2500;
/// Shaco **R — Hallucinate**: klon ömrü (18 sn — uzun blok!).
pub const SHACO_R_CLONE_MS: u32 = 18000;
