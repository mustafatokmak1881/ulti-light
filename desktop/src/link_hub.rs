//! WiFi runtime + BLE provisioning hub (no USB-serial).
//!
//! Runtime TX goes over **WiFi only**:
//! - WiFi **music** → UDP 42424
//! - WiFi **commands** → TCP 42426 (autoconnect + state sync)
//! - Discovery → UDP 42425 `ULTI-HERE`
//!
//! Bluetooth is used solely to push WiFi SSID/password once per venue.

use serde::Serialize;

use crate::ble_link::{BleLink, BlePhase};
use crate::wifi_link::{WifiDeviceInfo, WifiLink};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TransportKind {
    None,
    /// Legacy — USB-serial removed from runtime; never reported.
    Usb,
    /// Kept for serde compatibility; operational path never reports pure Ble.
    Ble,
    Wifi,
    /// Legacy mixed USB+WiFi; never reported after USB removal.
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlePhaseDto {
    Idle,
    Scanning,
    Connecting,
    Connected,
    NotFound,
    Failed,
    Unavailable,
}

impl From<BlePhase> for BlePhaseDto {
    fn from(p: BlePhase) -> Self {
        match p {
            BlePhase::Idle => Self::Idle,
            BlePhase::Scanning => Self::Scanning,
            BlePhase::Connecting => Self::Connecting,
            BlePhase::Connected => Self::Connected,
            BlePhase::NotFound => Self::NotFound,
            BlePhase::Failed => Self::Failed,
            BlePhase::Unavailable => Self::Unavailable,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct DeviceLinkStatus {
    pub connected: bool,
    pub transport: TransportKind,
    /// Always false — USB-serial is no longer a runtime transport.
    pub usb_connected: bool,
    pub usb_count: u32,
    pub ble_count: u32,
    pub ble_phase: BlePhaseDto,
    pub wifi_connected: bool,
    pub wifi_count: u32,
    /// TCP control sessions (port 42426) currently up.
    pub wifi_tcp_count: u32,
    /// Legacy string list "ip:port"
    pub wifi_devices: Vec<String>,
    /// Live per-device status (IP, activity, HTTP URL, tcp_connected).
    pub wifi_device_infos: Vec<WifiDeviceInfo>,
}

#[derive(Clone)]
pub struct LinkHub {
    ble: BleLink,
    wifi: WifiLink,
}

impl LinkHub {
    pub fn start() -> Self {
        Self {
            ble: BleLink::start(),
            wifi: WifiLink::start(),
        }
    }

    /// Scan/connect BLE peers — only for WiFi credential push, not for runtime TX.
    pub fn connect_ble(&self) {
        self.ble.request_connect();
    }

    /// Force WiFi rediscovery: clear device list, rebind UDP, drop TCP control sessions.
    pub fn rescan_wifi(&self) {
        self.wifi.request_rescan();
    }

    pub fn wifi(&self) -> &WifiLink {
        &self.wifi
    }

    pub fn ble_count(&self) -> usize {
        self.ble.connected_count()
    }

    /// Push WiFi SSID + password to every currently connected BLE peer.
    /// Protocol (one line each, reliable):
    ///   `WSSID:<ssid>`
    ///   `WPASS:<password>`
    ///   `WAPPLY`
    pub fn provision_wifi(&self, ssid: &str, password: &str) -> Result<usize, String> {
        let ssid = ssid.trim();
        let password = password.trim();
        if ssid.is_empty() {
            return Err("SSID is empty".into());
        }
        if ssid.len() > 32 {
            return Err("SSID too long (max 32)".into());
        }
        if password.len() > 63 {
            return Err("Password too long (max 63)".into());
        }
        // Empty = open network. Non-empty WPA must be 8..=63 (1..=7 locks ESP on cyan).
        if !password.is_empty() && password.len() < 8 {
            return Err(
                "Open WiFi: leave password empty. WPA: at least 8 characters.".into(),
            );
        }
        if !self.ble.is_connected() {
            return Err("No Bluetooth device connected — press Scan first".into());
        }
        let n = self.ble.connected_count();
        let line_ssid = format!("WSSID:{ssid}");
        let line_pass = format!("WPASS:{password}");
        // Pace lines so the ESP line parser + BLE NUS buffer never merge/drop tokens.
        if !self.ble.send_line_reliable(&line_ssid) {
            return Err("Failed to send SSID over Bluetooth".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
        if !self.ble.send_line_reliable(&line_pass) {
            return Err("Failed to send password over Bluetooth".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
        if !self.ble.send_line_reliable("WAPPLY") {
            return Err("Failed to send WAPPLY over Bluetooth".into());
        }
        // ESP tears down STA (+ often BLE) on WAPPLY. Clear stale WiFi discovery/TCP
        // and force a BLE rescan so a second provision does not leave the UI dead.
        std::thread::sleep(std::time::Duration::from_millis(400));
        self.wifi.request_rescan();
        self.ble.request_connect();
        eprintln!(
            "[link] provision done — WiFi rescan + BLE reconnect armed ({} device(s))",
            n
        );
        Ok(n)
    }

    pub fn status(&self) -> DeviceLinkStatus {
        DeviceLinkStatus {
            connected: self.is_connected(),
            transport: self.transport(),
            usb_connected: false,
            usb_count: 0,
            ble_count: self.ble.connected_count() as u32,
            ble_phase: self.ble.phase().into(),
            wifi_connected: self.wifi.is_connected(),
            wifi_count: self.wifi.device_count() as u32,
            wifi_tcp_count: self.wifi.tcp_session_count() as u32,
            wifi_devices: self
                .wifi
                .device_ips()
                .into_iter()
                .map(|ip| format!("{ip}:{}", crate::wifi_link::ULTI_LIGHT_PORT))
                .collect(),
            wifi_device_infos: self.wifi.device_infos(),
        }
    }

    /// Operational link = WiFi only (BLE is provisioning, not runtime).
    pub fn is_connected(&self) -> bool {
        self.wifi.is_connected()
    }

    pub fn transport(&self) -> TransportKind {
        if self.wifi.is_connected() {
            TransportKind::Wifi
        } else {
            TransportKind::None
        }
    }

    pub fn send_line_reliable(&self, line: &str) -> bool {
        self.wifi.is_connected() && self.wifi.send_line_reliable(line)
    }

    pub fn send_line(&self, line: &str) -> bool {
        self.wifi.is_connected() && self.wifi.send_line(line)
    }

    pub fn send_raw(&self, data: &[u8]) -> bool {
        self.wifi.is_connected() && self.wifi.send_raw(data)
    }

    pub fn send_lines_concatenated(&self, lines: &[&str]) -> bool {
        self.wifi.is_connected() && self.wifi.send_lines_concatenated(lines)
    }

    pub fn send_lines_reliable(&self, lines: &[&str]) -> bool {
        self.wifi.is_connected() && self.wifi.send_lines_reliable(lines)
    }
}
