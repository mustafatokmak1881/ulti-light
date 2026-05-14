/// `main` içindeki `smart_led_buffer!(N)` ile aynı olmalı.
pub const LED_COUNT: usize = 12;
pub const USB_SAFE_MAX_BRIGHTNESS: u8 = 100;

/// Miss Fortune **E — Make It Rain**: yavaşlama/hasar alanı zeminde ~**2 s** (LoL wiki / yetenek verisi).
pub const MF_E_RAIN_MS: u32 = 2000;
/// Miss Fortune **R — Bullet Time**: tam kanal ~**3 s** (14–18 dalga, ~3 s pencere).
pub const MF_R_RAIN_MS: u32 = 3000;
