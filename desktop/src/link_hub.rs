//! ESP-NOW runtime hub — PC USB serial to master dongle only.
//!
//! All game / idle / music traffic is written to the USB master; the dongle
//! broadcasts over ESP-NOW. BLE WiFi-provision and WiFi UDP/TCP runtime are
//! disabled (kept in the crate for compile compatibility, never started).

use serde::Serialize;

use crate::serial_link::AutoSerialPort;
use crate::wifi_link::WifiDeviceInfo;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TransportKind {
    None,
    Usb,
    Ble,
    Wifi,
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
    pub wifi_tcp_count: u32,
    pub wifi_devices: Vec<String>,
    pub wifi_device_infos: Vec<WifiDeviceInfo>,
}

#[derive(Clone)]
pub struct LinkHub {
    serial: AutoSerialPort,
}

impl LinkHub {
    pub fn start() -> Self {
        Self {
            serial: AutoSerialPort::start(),
        }
    }

    /// No-op — Bluetooth provision removed in pure ESP-NOW mode.
    pub fn connect_ble(&self) {}

    /// No-op — WiFi discovery removed.
    pub fn rescan_wifi(&self) {}

    /// Provision over BLE removed. Returns an explicit error so the UI can show it.
    pub fn provision_wifi(&self, _ssid: &str, _password: &str) -> Result<usize, String> {
        Err("WiFi provision removed — UltiLight is pure ESP-NOW (USB master dongle)".into())
    }

    pub fn status(&self) -> DeviceLinkStatus {
        let n = self.serial.connected_count() as u32;
        let up = n > 0;
        DeviceLinkStatus {
            connected: up,
            transport: if up {
                TransportKind::Usb
            } else {
                TransportKind::None
            },
            usb_connected: up,
            usb_count: n,
            ble_count: 0,
            ble_phase: BlePhaseDto::Unavailable,
            wifi_connected: false,
            wifi_count: 0,
            wifi_tcp_count: 0,
            wifi_devices: Vec::new(),
            wifi_device_infos: Vec::new(),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.serial.is_connected()
    }

    pub fn transport(&self) -> TransportKind {
        if self.is_connected() {
            TransportKind::Usb
        } else {
            TransportKind::None
        }
    }

    pub fn send_line_reliable(&self, line: &str) -> bool {
        self.serial.is_connected() && self.serial.send_line_reliable(line)
    }

    pub fn send_line(&self, line: &str) -> bool {
        self.serial.is_connected() && self.serial.send_line(line)
    }

    pub fn send_raw(&self, data: &[u8]) -> bool {
        self.serial.is_connected() && self.serial.send_raw(data)
    }

    pub fn send_lines_concatenated(&self, lines: &[&str]) -> bool {
        self.serial.is_connected() && self.serial.send_lines_concatenated(lines)
    }

    pub fn send_lines_reliable(&self, lines: &[&str]) -> bool {
        self.serial.is_connected() && self.serial.send_lines_reliable(lines)
    }

    pub fn ble_count(&self) -> usize {
        0
    }

    pub fn wifi(&self) -> WifiStub {
        WifiStub
    }
}

/// Minimal stand-in so call sites that only need a type keep compiling.
#[derive(Clone, Copy)]
pub struct WifiStub;

impl WifiStub {
    pub fn request_rescan(&self) {}
}
