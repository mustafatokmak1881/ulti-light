//! WiFi UDP transport — fire-and-forget music frames + reliable commands.
//!
//! Discovery: ESPs broadcast `ULTI-HERE <mode>` to UDP 42425 every ~3s.
//! Mode is one of: idle | music | game.
//!
//! After the PC or modem loses the LAN (adapter down / DHCP renew / sleep),
//! Windows UDP sockets frequently stop receiving broadcasts or silently drop
//! TX packets until the socket is rebound.  Symptoms users see:
//!   - commands stop reaching the ESP
//!   - `ipconfig /flushdns` (or any network-stack refresh) "fixes" it
//!
//! Mitigations in this module:
//!   1. SO_REUSEADDR on the RX socket so rapid rebind works on Windows.
//!   2. Periodic RX *and* TX socket recreation (not only on hard error).
//!   3. Commands always dual-send: unicast to known IPs **and** limited
//!      broadcast, so a stale cached IP never blocks delivery.
//!   4. Tighter rebind intervals after network flaps.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use socket2::{Domain, Protocol, Socket, Type};

/// UDP port every Ulti Light firmware listens on.
pub const ULTI_LIGHT_PORT: u16 = 42424;
const SUBNET_BROADCAST: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 255);
/// Drop devices that stop announcing (3s interval → miss a few).
const STALE_SECS: u64 = 15;
/// Rebind announce listener after this many consecutive recv failures (not timeouts).
const RX_FAIL_REBIND: u32 = 6;
/// How often to force-rebind RX even when quiet (picks up new interface after modem reboot).
const RX_REBIND_INTERVAL: Duration = Duration::from_secs(12);
/// When no devices are known, rebind more often so modem recovery is snappy.
const RX_REBIND_WHEN_EMPTY: Duration = Duration::from_secs(5);
/// Also refresh the TX socket on the same cadence so silent route breakage recovers.
const TX_REFRESH_INTERVAL: Duration = Duration::from_secs(15);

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
    /// Shared TX socket — may be replaced after network changes.
    socket: Arc<Mutex<UdpSocket>>,
    devices: Arc<Mutex<HashMap<IpAddr, TrackedDevice>>>,
    connected: Arc<AtomicBool>,
    count: Arc<AtomicUsize>,
    active: Arc<AtomicBool>,
}

fn open_tx_socket() -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.set_broadcast(true)?;
    socket.set_nonblocking(false)?;
    // Ephemeral local port.
    socket.bind(&SocketAddr::from(([0, 0, 0, 0], 0)).into())?;
    Ok(socket.into())
}

fn open_rx_socket() -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    // Critical on Windows: without REUSEADDR rapid rebind after adapter flaps fails.
    socket.set_reuse_address(true)?;
    socket.set_nonblocking(false)?;
    socket.bind(&SocketAddr::from(([0, 0, 0, 0], ULTI_LIGHT_PORT + 1)).into())?;
    let listen: UdpSocket = socket.into();
    listen.set_read_timeout(Some(Duration::from_millis(500)))?;
    Ok(listen)
}

impl WifiLink {
    pub fn start() -> Self {
        let socket = open_tx_socket()
            .expect("[wifi] UDP socket bind failed — ensure a network interface is up");
        let socket = Arc::new(Mutex::new(socket));
        let devices: Arc<Mutex<HashMap<IpAddr, TrackedDevice>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let connected = Arc::new(AtomicBool::new(false));
        let count = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicBool::new(true));

        {
            let devices = devices.clone();
            let connected = connected.clone();
            let count = count.clone();
            let tx_socket = socket.clone();
            thread::Builder::new()
                .name("wifi-rx".into())
                .spawn(move || {
                    let mut listen = match open_rx_socket() {
                        Ok(s) => s,
                        Err(e) => {
                            eprintln!("[wifi] announce listener bind failed: {e}");
                            return;
                        }
                    };
                    eprintln!(
                        "[wifi] announce listener on UDP {} (ULTI-HERE)",
                        ULTI_LIGHT_PORT + 1
                    );
                    let mut buf = [0u8; 64];
                    let mut consecutive_fails: u32 = 0;
                    let mut last_rebind = Instant::now();
                    let mut last_tx_refresh = Instant::now();

                    loop {
                        // Periodic rebind so a dead socket after modem/AP reboot recovers
                        // even when recv only times out (no hard error).
                        let empty = count.load(Ordering::Relaxed) == 0;
                        let interval = if empty {
                            RX_REBIND_WHEN_EMPTY
                        } else {
                            RX_REBIND_INTERVAL
                        };
                        if last_rebind.elapsed() >= interval {
                            match open_rx_socket() {
                                Ok(s) => {
                                    listen = s;
                                    last_rebind = Instant::now();
                                    consecutive_fails = 0;
                                    eprintln!(
                                        "[wifi] announce listener rebound (periodic, empty={empty})"
                                    );
                                }
                                Err(e) => {
                                    eprintln!("[wifi] periodic rebind failed: {e}");
                                }
                            }
                        }

                        // Periodic TX refresh — send() can return Ok while the OS
                        // silently drops packets after a routing/DHCP change.
                        // flushdns / network-stack refresh used to mask this; we
                        // now recover automatically.
                        if last_tx_refresh.elapsed() >= TX_REFRESH_INTERVAL {
                            if let Ok(mut g) = tx_socket.lock() {
                                match open_tx_socket() {
                                    Ok(s) => {
                                        *g = s;
                                        last_tx_refresh = Instant::now();
                                        eprintln!("[wifi] TX socket refreshed (periodic)");
                                    }
                                    Err(e) => {
                                        eprintln!("[wifi] TX periodic refresh failed: {e}");
                                    }
                                }
                            }
                        }

                        match listen.recv_from(&mut buf) {
                            Ok((n, addr)) => {
                                consecutive_fails = 0;
                                if n >= 9 && &buf[..9] == b"ULTI-HERE" {
                                    let rest = std::str::from_utf8(&buf[9..n])
                                        .unwrap_or("")
                                        .trim();
                                    let activity = if rest.is_empty() {
                                        "idle".to_string()
                                    } else {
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
                            Err(e) => {
                                let timed_out = e.kind() == std::io::ErrorKind::TimedOut
                                    || e.kind() == std::io::ErrorKind::WouldBlock;
                                if timed_out {
                                    if let Ok(mut d) = devices.lock() {
                                        let before = d.len();
                                        d.retain(|_, t| t.last_seen.elapsed().as_secs() < STALE_SECS);
                                        if d.len() != before {
                                            count.store(d.len(), Ordering::Relaxed);
                                            connected.store(!d.is_empty(), Ordering::Relaxed);
                                            if d.is_empty() {
                                                eprintln!(
                                                    "[wifi] all devices stale — waiting for ULTI-HERE"
                                                );
                                            }
                                        }
                                    }
                                } else {
                                    consecutive_fails = consecutive_fails.saturating_add(1);
                                    eprintln!(
                                        "[wifi] recv error ({consecutive_fails}): {e}"
                                    );
                                    if consecutive_fails >= RX_FAIL_REBIND {
                                        match open_rx_socket() {
                                            Ok(s) => {
                                                listen = s;
                                                consecutive_fails = 0;
                                                last_rebind = Instant::now();
                                                eprintln!(
                                                    "[wifi] announce listener rebound after errors"
                                                );
                                            }
                                            Err(re) => {
                                                eprintln!("[wifi] rebind failed: {re}");
                                                thread::sleep(Duration::from_secs(2));
                                            }
                                        }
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

    fn with_tx_socket<F>(&self, mut f: F) -> bool
    where
        F: FnMut(&UdpSocket) -> std::io::Result<()>,
    {
        let Ok(guard) = self.socket.lock() else {
            return false;
        };
        match f(&*guard) {
            Ok(()) => true,
            Err(e) => {
                eprintln!("[wifi] TX error: {e} — recreating socket");
                drop(guard);
                if let Ok(mut g) = self.socket.lock() {
                    match open_tx_socket() {
                        Ok(s) => {
                            *g = s;
                            eprintln!("[wifi] TX socket recreated");
                            f(&*g).is_ok()
                        }
                        Err(re) => {
                            eprintln!("[wifi] TX recreate failed: {re}");
                            false
                        }
                    }
                } else {
                    false
                }
            }
        }
    }

    pub fn send_raw(&self, data: &[u8]) -> bool {
        if !self.active.load(Ordering::Relaxed) || data.is_empty() {
            return false;
        }
        let is_music = data.len() >= 2 && data[0] == 0x02 && data[1] == 0x4D;
        let mut sent_any = false;

        // Always try limited broadcast first for music (high rate, many devices).
        // For commands also always broadcast so a stale unicast IP never blocks delivery
        // (the classic "flushdns fixed it" scenario after DHCP / modem flap).
        let bcast = SocketAddr::new(IpAddr::V4(SUBNET_BROADCAST), ULTI_LIGHT_PORT);
        if self.with_tx_socket(|s| {
            s.send_to(data, bcast)?;
            Ok(())
        }) {
            sent_any = true;
        }

        if let Ok(d) = self.devices.lock() {
            for ip in d.keys() {
                let target = SocketAddr::new(*ip, ULTI_LIGHT_PORT);
                if is_music {
                    // Best-effort; ignore individual failures for high-rate music.
                    let _ = self.with_tx_socket(|s| {
                        let _ = s.send_to(data, target);
                        Ok(())
                    });
                } else if self.with_tx_socket(|s| {
                    s.send_to(data, target)?;
                    Ok(())
                }) {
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
