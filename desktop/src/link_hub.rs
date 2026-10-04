//! USB-serial (multi-device) and BLE transport hub.
//!
//! Broadcasts every TX to **all** connected Ulti Light units (every USB port + BLE
//! when present). USB and BLE can be up at the same time so mixed fleets work.

use serde::Serialize;

use crate::ble_link::{BleLink, BlePhase};
use crate::serial_link::AutoSerialPort;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TransportKind {
    None,
    Usb,
    Ble,
    /// Both USB (any count) and BLE are connected — TX fans out to all.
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
    /// Number of USB Ulti Light devices currently open.
    pub usb_count: u32,
    pub ble_count: u32,
    pub ble_phase: BlePhaseDto,
}

#[derive(Clone)]
pub struct LinkHub {
    usb: AutoSerialPort,
    ble: BleLink,
}

impl LinkHub {
    pub fn start() -> Self {
        // USB multi-device + BLE stay independent so a BLE-only unit still works
        // while other units are on USB.
        Self {
            usb: AutoSerialPort::start(),
            ble: BleLink::start(),
        }
    }

    /// Manual Bluetooth connect — one scan cycle, then hold links (no auto-rescan).
    pub fn connect_ble(&self) {
        self.ble.request_connect();
    }

    pub fn status(&self) -> DeviceLinkStatus {
        DeviceLinkStatus {
            connected: self.is_connected(),
            transport: self.transport(),
            usb_connected: self.usb.is_connected(),
            usb_count: self.usb.connected_count() as u32,
            ble_count: self.ble.connected_count() as u32,
            ble_phase: self.ble.phase().into(),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.usb.is_connected() || self.ble.is_connected()
    }

    pub fn transport(&self) -> TransportKind {
        let u = self.usb.is_connected();
        let b = self.ble.is_connected();
        match (u, b) {
            (true, true) => TransportKind::Both,
            (true, false) => TransportKind::Usb,
            (false, true) => TransportKind::Ble,
            (false, false) => TransportKind::None,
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
        ok
    }
}
