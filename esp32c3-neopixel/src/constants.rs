/// `main` içindeki `smart_led_buffer!(N)` ile aynı olmalı.
pub const LED_COUNT: usize = 12;
pub const USB_SAFE_MAX_BRIGHTNESS: u8 = 100;

/// Miss Fortune **E — Make It Rain**.
pub const MF_E_RAIN_MS: u32 = 2000;
/// Miss Fortune **R — Bullet Time**.
pub const MF_R_RAIN_MS: u32 = 3000;

/// Master Yi — Wuju / çimen yeşili (yakın süre MF E ile).
pub const YI_E_RAIN_MS: u32 = 1900;
/// Yi **R Highlander**: altın‑yeşil akış (~MF R süresi ile).
pub const YI_R_RAIN_MS: u32 = 2800;
/// Meditate (**YW**): host LED süresi; kanalla uyumlu, kesinti yok (**blocking_rx** ile).
pub const YI_W_MEDITATE_MS: u32 = 4200;
