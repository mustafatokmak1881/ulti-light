/// `main` içindeki `smart_led_buffer!(N)` ile aynı olmalı.
pub const LED_COUNT: usize = 12;
pub const USB_SAFE_MAX_BRIGHTNESS: u8 = 100;

/// Miss Fortune **E — Make It Rain**.
pub const MF_E_RAIN_MS: u32 = 2000;
/// Miss Fortune **R — Bullet Time**.
pub const MF_R_RAIN_MS: u32 = 3000;

/// Master Yi — Wuju / çimen yeşili (LoL pasif E penceresine yakın, LED tahmini).
pub const YI_E_RAIN_MS: u32 = 1900;
/// Alpha Strike: wiki’deki **4 işaret** sonrası tam pencere (**~1.087 s**); donanım yanıp sönüş bu süreye yayılır.
pub const YI_Q_ALPHA_STRIKE_MS: u32 = 1087;
/// Highlander (R): wiki’deki **taban ulti süresi (~7 s)**. Katille uzatma takip edilmiyor (host şu an tek olay).
pub const YI_R_RAIN_MS: u32 = 7000;
