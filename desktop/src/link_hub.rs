//! USB-serial and BLE transport multiplexer (USB preferred when both are up —
//! lower latency / fewer drops for dense CS2 fire traffic).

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
        let usb = AutoSerialPort::start();
        let ble = BleLink::start();
        // USB varken BLE taramasın / bağlanmasın (radyo açma, gereksiz bağlantı yok).
        {
            let usb = usb.clone();
            let ble = ble.clone();
            std::thread::spawn(move || {
                loop {
                    let usb_up = usb.is_connected();
                    ble.set_paused(usb_up);
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
            });
        }
        Self { usb, ble }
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

    /// Raw binary (no CR/LF). Preferred for high-rate music spectrum.
    pub fn send_raw(&self, data: &[u8]) -> bool {
        match self.active_transport() {
            TransportKind::Usb => self.usb.send_raw(data),
            TransportKind::Ble => self.ble.send_raw(data),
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
}
