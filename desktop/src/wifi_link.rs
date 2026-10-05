//! WiFi UDP transport — fire-and-forget music frames + reliable commands.
//!
//! Discovery: ESPs broadcast `ULTI-HERE <mode>` to UDP 42425 every ~3s.
//! Mode is one of: idle | music | game.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

/// UDP port every Ulti Light firmware listens on.
pub const ULTI_LIGHT_PORT: u16 = 42424;
const SUBNET_BROADCAST: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 255);
/// Drop devices that stop announcing (3s interval → miss a few).
const STALE_SECS: u64 = 12;

#[derive(Clone, Debug, Serialize)]
pub struct WifiDeviceInfo {
    pub ip: String,
    pub port: u16,
    /// idle | music | game
    pub activity: String,
    pub http_url: String,
}

#[derive(Clone)]
struct TrackedDevice {
    activity: String,
    last_seen: Instant,
}

#[derive(Clone)]
pub struct WifiLink {
    socket: Arc<UdpSocket>,
    devices: Arc<Mutex<HashMap<IpAddr, TrackedDevice>>>,
    connected: Arc<AtomicBool>,
    count: Arc<AtomicUsize>,
    active: Arc<AtomicBool>,
}

impl WifiLink {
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
        let devices: Arc<Mutex<HashMap<IpAddr, TrackedDevice>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let connected = Arc::new(AtomicBool::new(false));
        let count = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicBool::new(true));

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
                                    let rest = std::str::from_utf8(&buf[9..n])
                                        .unwrap_or("")
                                        .trim();
                                    let activity = if rest.is_empty() {
                                        "idle".to_string()
                                    } else {
                                        // " idle" or " music" etc.
                                        rest.trim().to_lowercase()
                                    };
                                    let activity = match activity.as_str() {
                                        "music" | "game" | "idle" => activity,
                                        _ => "idle".to_string(),
                                    };
                                    let ip = addr.ip();
                                    if let Ok(mut d) = devices.lock() {
                                        let is_new = !d.contains_key(&ip);
                                        d.insert(
                                            ip,
                                            TrackedDevice {
                                                activity: activity.clone(),
                                                last_seen: Instant::now(),
                                            },
                                        );
                                        // prune stale
                                        d.retain(|_, t| t.last_seen.elapsed().as_secs() < STALE_SECS);
                                        count.store(d.len(), Ordering::Relaxed);
                                        connected.store(!d.is_empty(), Ordering::Relaxed);
                                        if is_new {
                                            eprintln!(
                                                "[wifi] device discovered: {ip} activity={activity}"
                                            );
                                        }
                                    }
                                }
                            }
                            Err(_) => {
                                // timeout — prune stale
                                if let Ok(mut d) = devices.lock() {
                                    let before = d.len();
                                    d.retain(|_, t| t.last_seen.elapsed().as_secs() < STALE_SECS);
                                    if d.len() != before {
                                        count.store(d.len(), Ordering::Relaxed);
                                        connected.store(!d.is_empty(), Ordering::Relaxed);
                                    }
                                }
                            }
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

    pub fn add_device(&self, ip: IpAddr) {
        if let Ok(mut d) = self.devices.lock() {
            d.insert(
                ip,
                TrackedDevice {
                    activity: "idle".into(),
                    last_seen: Instant::now(),
                },
            );
            self.count.store(d.len(), Ordering::Relaxed);
            self.connected.store(true, Ordering::Relaxed);
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    pub fn device_count(&self) -> usize {
        self.count.load(Ordering::Relaxed)
    }

    pub fn device_ips(&self) -> Vec<IpAddr> {
        self.devices
            .lock()
            .map(|d| d.keys().copied().collect())
            .unwrap_or_default()
    }

    /// Live list for UI: IP, UDP port, activity, HTTP link.
    pub fn device_infos(&self) -> Vec<WifiDeviceInfo> {
        let Ok(d) = self.devices.lock() else {
            return Vec::new();
        };
        let mut list: Vec<WifiDeviceInfo> = d
            .iter()
            .map(|(ip, t)| WifiDeviceInfo {
                ip: ip.to_string(),
                port: ULTI_LIGHT_PORT,
                activity: t.activity.clone(),
                http_url: format!("http://{ip}/"),
            })
            .collect();
        list.sort_by(|a, b| a.ip.cmp(&b.ip));
        list
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    pub fn set_active(&self, on: bool) {
        self.active.store(on, Ordering::Relaxed);
    }

    pub fn send_raw(&self, data: &[u8]) -> bool {
        if !self.active.load(Ordering::Relaxed) || data.is_empty() {
            return false;
        }
        let is_music = data.len() >= 2 && data[0] == 0x02 && data[1] == 0x4D;
        let mut sent_any = false;

        if is_music {
            let target = SocketAddr::new(IpAddr::V4(SUBNET_BROADCAST), ULTI_LIGHT_PORT);
            if self.socket.send_to(data, target).is_ok() {
                sent_any = true;
            }
            if let Ok(d) = self.devices.lock() {
                for ip in d.keys() {
                    let target = SocketAddr::new(*ip, ULTI_LIGHT_PORT);
                    let _ = self.socket.send_to(data, target);
                }
            }
        } else {
            if let Ok(d) = self.devices.lock() {
                for ip in d.keys() {
                    let target = SocketAddr::new(*ip, ULTI_LIGHT_PORT);
                    if self.socket.send_to(data, target).is_ok() {
                        sent_any = true;
                    }
                }
            }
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
