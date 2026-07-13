//! WiFi provisioning lines over USB (`WS:` / `WP:` / `WC` / `W?`).

/// Must match ESP `constants::WIFI_*`.
pub const WIFI_STATIC_IP: &str = "192.168.1.99";
pub const WIFI_HTTP_PORT: u16 = 10181;

pub fn panel_url() -> String {
    format!("http://{WIFI_STATIC_IP}:{WIFI_HTTP_PORT}/ui")
}

pub fn wire_ssid(ssid: &str) -> String {
    format!("WS:{ssid}")
}

pub fn wire_password(password: &str) -> String {
    format!("WP:{password}")
}

pub fn wire_connect() -> &'static str {
    "WC"
}

pub fn wire_status_query() -> &'static str {
    "W?"
}
