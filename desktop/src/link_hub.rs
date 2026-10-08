//! USB-serial + WiFi transport hub. BLE is provisioning-only (WiFi credentials).
//!
//! Runtime TX goes over **USB and/or WiFi**:
//! - WiFi **music** → UDP 42424
//! - WiFi **commands** → TCP 42426 (autoconnect + state sync)
//! - Discovery → UDP 42425 `ULTI-HERE`
//!
//! Bluetooth is used solely to push WiFi SSID/password once per venue.

use serde::Serialize;

use crate::ble_link::{BleLink, BlePhase};
use crate::serial_link::AutoSerialPort;
use crate::wifi_link::{WifiDeviceInfo, WifiLink};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TransportKind {
    None,
    Usb,
    /// Kept for serde compatibility; operational path never reports pure Ble.
    Ble,
    Wifi,
    /// USB and/or WiFi both active (or mixed with leftover BLE phase UI).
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
    usb: AutoSerialPort,
    ble: BleLink,
    wifi: WifiLink,
}

impl LinkHub {
    pub fn start() -> Self {
        Self {
            usb: AutoSerialPort::start(),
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
        if !self.ble.is_connected() {
            return Err("No Bluetooth device connected — press Connect first".into());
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
        // Give the ESP time to hard-disconnect before the host expects a new ULTI-HERE.
        std::thread::sleep(std::time::Duration::from_millis(200));
        // Also push over USB if any are plugged in (same venue setup path).
        if self.usb.is_connected() {
            let _ = self.usb.send_line_reliable(&line_ssid);
            let _ = self.usb.send_line_reliable(&line_pass);
            let _ = self.usb.send_line_reliable("WAPPLY");
        }
        Ok(n)
    }

    pub fn status(&self) -> DeviceLinkStatus {
        DeviceLinkStatus {
            connected: self.is_connected(),
            transport: self.transport(),
            usb_connected: self.usb.is_connected(),
            usb_count: self.usb.connected_count() as u32,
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

    /// Operational link = USB or WiFi (BLE is not a runtime transport).
    pub fn is_connected(&self) -> bool {
        self.usb.is_connected() || self.wifi.is_connected()
    }

    pub fn transport(&self) -> TransportKind {
        let u = self.usb.is_connected();
        let w = self.wifi.is_connected();
        match (u, w) {
            (false, false) => TransportKind::None,
            (true, false) => TransportKind::Usb,
            (false, true) => TransportKind::Wifi,
            (true, true) => TransportKind::Both,
        }
    }

    pub fn send_line_reliable(&self, line: &str) -> bool {
        let mut ok = false;
        if self.usb.is_connected() {
            ok |= self.usb.send_line_reliable(line);
        }
        if self.wifi.is_connected() {
            ok |= self.wifi.send_line_reliable(line);
        }
        ok
    }

    pub fn send_line(&self, line: &str) -> bool {
        let mut ok = false;
        if self.usb.is_connected() {
            ok |= self.usb.send_line(line);
        }
        if self.wifi.is_connected() {
            ok |= self.wifi.send_line(line);
        }
        ok
    }

    pub fn send_raw(&self, data: &[u8]) -> bool {
        let mut ok = false;
        if self.usb.is_connected() {
            ok |= self.usb.send_raw(data);
        }
        if self.wifi.is_connected() {
            ok |= self.wifi.send_raw(data);
        }
        ok
    }

    pub fn send_lines_concatenated(&self, lines: &[&str]) -> bool {
        let mut ok = false;
        if self.usb.is_connected() {
            ok |= self.usb.send_lines_concatenated(lines);
        }
        if self.wifi.is_connected() {
            ok |= self.wifi.send_lines_concatenated(lines);
        }
        ok
    }

    pub fn send_lines_reliable(&self, lines: &[&str]) -> bool {
        let mut ok = false;
        if self.usb.is_connected() {
            ok |= self.usb.send_lines_reliable(lines);
        }
        if self.wifi.is_connected() {
            ok |= self.wifi.send_lines_reliable(lines);
        }
        ok
    }
}
