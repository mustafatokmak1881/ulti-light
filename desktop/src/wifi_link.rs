//! WiFi UDP transport — fire-and-forget music frames + reliable commands.
//!
//! Broadcasts music frames to the subnet (low latency, no connection setup).
//! Commands (brightness, theme, idle) are sent as unicast to every known device
//! for reliability.
//!
//! Discovery: listens for mDNS `_ulti-light._udp.local.` advertisements and
//! remembers every ESP that announces itself. Falls back to subnet broadcast
//! when no device is yet discovered.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// UDP port every Ulti Light firmware listens on.
pub const ULTI_LIGHT_PORT: u16 = 42424;
/// Broadcast address for music frames when no device has announced itself yet.
const SUBNET_BROADCAST: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 255);

#[derive(Clone)]
pub struct WifiLink {
    socket: Arc<UdpSocket>,
    devices: Arc<Mutex<HashSet<IpAddr>>>,
    connected: Arc<AtomicBool>,
    count: Arc<AtomicUsize>,
    active: Arc<AtomicBool>,
}

impl WifiLink {
    /// Start the WiFi UDP transport.
    /// Spawns a background thread that periodically announces discovery
    /// and tracks devices via mDNS (future) or explicit registration.
    pub fn start() -> Self {
        let socket = UdpSocket::bind("0.0.0.0:0")
            .expect("[wifi] UDP socket bind failed — ensure a network interface is up");
        socket
            .set_broadcast(true)
            .expect("[wifi] set_broadcast(true) failed");
        socket
            .set_nonblocking(false)
            .expect("[wifi] set_nonblocking failed");

        let socket = Arc::new(socket);
        let devices: Arc<Mutex<HashSet<IpAddr>>> = Arc::new(Mutex::new(HashSet::new()));
        let connected = Arc::new(AtomicBool::new(false));
        let count = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicBool::new(true));

        // Receiver thread: listens for "ULTI-HERE" announcements from ESPs
        {
            let devices = devices.clone();
            let connected = connected.clone();
            let count = count.clone();
            thread::Builder::new()
                .name("wifi-rx".into())
                .spawn(move || {
                    let listen = match UdpSocket::bind(format!("0.0.0.0:{}", ULTI_LIGHT_PORT + 1))
                    {
                        Ok(s) => s,
                        Err(e) => {
                            eprintln!("[wifi] announce listener bind failed: {e}");
                            return;
                        }
                    };
                    listen
                        .set_read_timeout(Some(Duration::from_millis(500)))
                        .ok();
                    let mut buf = [0u8; 64];
                    loop {
                        match listen.recv_from(&mut buf) {
                            Ok((n, addr)) => {
                                if n >= 9 && &buf[..9] == b"ULTI-HERE" {
                                    if let Ok(mut d) = devices.lock() {
                                        let ip = addr.ip();
                                        if d.insert(ip) {
                                            eprintln!("[wifi] device discovered: {ip}");
                                            count.store(d.len(), Ordering::Relaxed);
                                            connected.store(true, Ordering::Relaxed);
                                        }
                                    }
                                }
                            }
                            Err(_) => {}
                        }
                    }
                })
                .expect("[wifi] spawn rx thread");
        }

        Self {
            socket,
            devices,
            connected,
            count,
            active,
        }
    }

    /// Manually register a device IP (e.g. from a UI input or config file).
    pub fn add_device(&self, ip: IpAddr) {
        if let Ok(mut d) = self.devices.lock() {
            if d.insert(ip) {
                eprintln!("[wifi] device registered manually: {ip}");
                self.count.store(d.len(), Ordering::Relaxed);
                self.connected.store(true, Ordering::Relaxed);
            }
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    pub fn device_count(&self) -> usize {
        self.count.load(Ordering::Relaxed)
    }

    /// Snapshot of discovered device IPs (from ULTI-HERE on :42425).
    pub fn device_ips(&self) -> Vec<IpAddr> {
        self.devices
            .lock()
            .map(|d| d.iter().copied().collect())
            .unwrap_or_default()
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    pub fn set_active(&self, on: bool) {
        self.active.store(on, Ordering::Relaxed);
    }

    /// Send a raw payload. Music frames (0x02 0x4D …) are broadcast to the subnet
    /// so every Ulti Light sees them simultaneously. Everything else is unicast
    /// to every known device for reliability.
    pub fn send_raw(&self, data: &[u8]) -> bool {
        if !self.active.load(Ordering::Relaxed) || data.is_empty() {
            return false;
        }
        let is_music = data.len() >= 2 && data[0] == 0x02 && data[1] == 0x4D;
        let mut sent_any = false;

        if is_music {
            // Music: broadcast — every device gets it at the same instant.
            let target = SocketAddr::new(IpAddr::V4(SUBNET_BROADCAST), ULTI_LIGHT_PORT);
            if self.socket.send_to(data, target).is_ok() {
                sent_any = true;
            }
            // Also unicast to every known device (in case broadcast is filtered)
            if let Ok(d) = self.devices.lock() {
                for ip in d.iter() {
                    let target = SocketAddr::new(*ip, ULTI_LIGHT_PORT);
                    let _ = self.socket.send_to(data, target);
                }
            }
        } else {
            // Reliable commands: unicast to every known device
            if let Ok(d) = self.devices.lock() {
                for ip in d.iter() {
                    let target = SocketAddr::new(*ip, ULTI_LIGHT_PORT);
                    if self.socket.send_to(data, target).is_ok() {
                        sent_any = true;
                    }
                }
            }
            // If no devices known, broadcast as fallback
            if !sent_any {
                let target = SocketAddr::new(IpAddr::V4(SUBNET_BROADCAST), ULTI_LIGHT_PORT);
                if self.socket.send_to(data, target).is_ok() {
                    sent_any = true;
                }
            }
        }
        sent_any
    }

    pub fn send_line(&self, line: &str) -> bool {
        let mut v = Vec::with_capacity(line.len() + 2);
        v.extend_from_slice(line.as_bytes());
        v.extend_from_slice(b"\r\n");
        self.send_raw(&v)
    }

    pub fn send_line_reliable(&self, line: &str) -> bool {
        self.send_line(line)
    }

    pub fn send_lines_concatenated(&self, lines: &[&str]) -> bool {
        if lines.is_empty() {
            return true;
        }
        let cap: usize = lines.iter().map(|s| s.len() + 2).sum();
        let mut v = Vec::with_capacity(cap);
        for line in lines {
            v.extend_from_slice(line.as_bytes());
            v.extend_from_slice(b"\r\n");
        }
        self.send_raw(&v)
    }

    pub fn send_lines_reliable(&self, lines: &[&str]) -> bool {
        self.send_lines_concatenated(lines)
    }
}
