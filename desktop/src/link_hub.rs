//! USB-serial (multi-device), BLE, and WiFi UDP transport hub.
//!
//! Broadcasts every TX to **all** connected Ulti Light units (every USB port + BLE
//! + WiFi when present). All three can be up at the same time so mixed fleets work.

use serde::Serialize;

use crate::ble_link::{BleLink, BlePhase};
use crate::serial_link::AutoSerialPort;
use crate::wifi_link::WifiLink;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TransportKind {
    None,
    Usb,
    Ble,
    Wifi,
    /// Multiple transports active — TX fans out to all.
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

#[derive(Clone, Copy, Debug, Serialize)]
pub struct DeviceLinkStatus {
    pub connected: bool,
    pub transport: TransportKind,
    pub usb_connected: bool,
    pub usb_count: u32,
    pub ble_count: u32,
    pub ble_phase: BlePhaseDto,
    pub wifi_count: u32,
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

    pub fn connect_ble(&self) {
        self.ble.request_connect();
    }

    pub fn wifi(&self) -> &WifiLink {
        &self.wifi
    }

    /// Number of BLE peers currently connected (used by music_react to pick tick rate).
    pub fn ble_count(&self) -> usize {
        self.ble.connected_count()
    }

    pub fn status(&self) -> DeviceLinkStatus {
        DeviceLinkStatus {
            connected: self.is_connected(),
            transport: self.transport(),
            usb_connected: self.usb.is_connected(),
            usb_count: self.usb.connected_count() as u32,
            ble_count: self.ble.connected_count() as u32,
            ble_phase: self.ble.phase().into(),
            wifi_count: self.wifi.device_count() as u32,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.usb.is_connected() || self.ble.is_connected() || self.wifi.is_connected()
    }

    pub fn transport(&self) -> TransportKind {
        let u = self.usb.is_connected();
        let b = self.ble.is_connected();
        let w = self.wifi.is_connected();
        match (u, b, w) {
            (false, false, false) => TransportKind::None,
            (true, false, false) => TransportKind::Usb,
            (false, true, false) => TransportKind::Ble,
            (false, false, true) => TransportKind::Wifi,
            _ => TransportKind::Both,
        }
    }

    pub fn send_line_reliable(&self, line: &str) -> bool {
        let mut ok = false;
        if self.usb.is_connected() {
            ok |= self.usb.send_line_reliable(line);
        }
        if self.ble.is_connected() {
            ok |= self.ble.send_line_reliable(line);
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
        if self.ble.is_connected() {
            ok |= self.ble.send_line(line);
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
        if self.ble.is_connected() {
            ok |= self.ble.send_raw(data);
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
        if self.ble.is_connected() {
            ok |= self.ble.send_lines_concatenated(lines);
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
        if self.ble.is_connected() {
            ok |= self.ble.send_lines_reliable(lines);
        }
        if self.wifi.is_connected() {
            ok |= self.wifi.send_lines_reliable(lines);
        }
        ok
    }
}
