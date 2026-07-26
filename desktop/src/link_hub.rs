//! USB-serial and BLE transport multiplexer (USB preferred when both are up —
//! lower latency / fewer drops for dense CS2 fire traffic).

use std::sync::mpsc;

use serde::Serialize;

use crate::ble_link::{BleLink, BlePhase};
use crate::serial_link::AutoSerialPort;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TransportKind {
    None,
    Usb,
    Ble,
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
    pub ble_phase: BlePhaseDto,
}

#[derive(Clone)]
pub struct LinkHub {
    usb: AutoSerialPort,
    ble: BleLink,
}

impl LinkHub {
    pub fn start() -> Self {
        let (device_input_tx, device_input_rx) = mpsc::sync_channel(256);
        crate::mpu_mouse::start(device_input_rx);
        Self {
            usb: AutoSerialPort::start(device_input_tx.clone()),
            ble: BleLink::start(device_input_tx),
        }
    }

    pub fn status(&self) -> DeviceLinkStatus {
        DeviceLinkStatus {
            connected: self.is_connected(),
            transport: self.transport(),
            usb_connected: self.usb.is_connected(),
            ble_phase: self.ble.phase().into(),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.active_transport() != TransportKind::None
    }

    pub fn transport(&self) -> TransportKind {
        self.active_transport()
    }

    fn active_transport(&self) -> TransportKind {
        // Prefer USB when both are up — denser CS2 spray (`F` bursts) drops less than BLE.
        if self.usb.is_connected() {
            TransportKind::Usb
        } else if self.ble.is_connected() {
            TransportKind::Ble
        } else {
            TransportKind::None
        }
    }

    pub fn send_line_reliable(&self, line: &str) -> bool {
        match self.active_transport() {
            TransportKind::Usb => self.usb.send_line_reliable(line),
            TransportKind::Ble => self.ble.send_line_reliable(line),
            TransportKind::None => false,
        }
    }

    pub fn send_line(&self, line: &str) -> bool {
        match self.active_transport() {
            TransportKind::Usb => self.usb.send_line(line),
            TransportKind::Ble => self.ble.send_line(line),
            TransportKind::None => false,
        }
    }

    pub fn send_lines_concatenated(&self, lines: &[&str]) -> bool {
        match self.active_transport() {
            TransportKind::Usb => self.usb.send_lines_concatenated(lines),
            TransportKind::Ble => self.ble.send_lines_concatenated(lines),
            TransportKind::None => false,
        }
    }

    pub fn send_lines_reliable(&self, lines: &[&str]) -> bool {
        match self.active_transport() {
            TransportKind::Usb => self.usb.send_lines_reliable(lines),
            TransportKind::Ble => self.ble.send_lines_reliable(lines),
            TransportKind::None => false,
        }
    }

    /// Pause USB serial so an exclusive flasher (espflash) can open the COM port.
    pub fn begin_usb_flash_hold(&self) {
        self.usb.begin_flash_hold();
    }

    pub fn end_usb_flash_hold(&self) {
        self.usb.end_flash_hold();
    }
}
