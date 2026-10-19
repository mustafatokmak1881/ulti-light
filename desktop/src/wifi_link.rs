//! WiFi transport: **UDP music** + **TCP control** + UDP discovery.
//!
//! - Discovery: ESPs broadcast `ULTI-HERE <mode>` → UDP 42425 every ~3s
//! - Music: fire-and-forget binary frames → UDP 42424
//! - Commands (theme, brightness, game FX, Ls, CF/CU…): TCP 42426 with autoconnect
//!
//! After DHCP / adapter flaps, Windows UDP sockets can go stale; TCP control still
//! delivers critical lines. TX/RX UDP sockets are still rebound periodically for music.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use socket2::{Domain, Protocol, Socket, Type};

use crate::idle_theme;
use crate::led_brightness;
use crate::music_react::idle_suppress_wire_line;

/// UDP port — music frames (and legacy command fallback).
pub const ULTI_LIGHT_PORT: u16 = 42424;
/// TCP control plane (ESP listens).
pub const CONTROL_PORT: u16 = 42426;
const SUBNET_BROADCAST: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 255);
const STALE_SECS: u64 = 25;
const RX_FAIL_REBIND: u32 = 6;
const RX_REBIND_INTERVAL: Duration = Duration::from_secs(12);
const RX_REBIND_WHEN_EMPTY: Duration = Duration::from_secs(5);
const TX_REFRESH_INTERVAL: Duration = Duration::from_secs(15);
// Keep TCP I/O short so UI status polls never wait behind dead sockets.
const TCP_CONNECT_TIMEOUT: Duration = Duration::from_millis(800);
const TCP_RW_TIMEOUT: Duration = Duration::from_millis(250);
const TCP_HEARTBEAT: Duration = Duration::from_secs(5);
const TCP_MANAGER_TICK: Duration = Duration::from_millis(400);

#[derive(Clone, Debug, Serialize)]
pub struct WifiDeviceInfo {
    pub ip: String,
    pub port: u16,
    /// idle | music | game
    pub activity: String,
    pub http_url: String,
    /// TCP control session up
    #[serde(default)]
    pub tcp_connected: bool,
}

#[derive(Clone)]
struct TrackedDevice {
    activity: String,
    last_seen: Instant,
}

struct TcpSession {
    stream: TcpStream,
    last_ok: Instant,
    last_hb: Instant,
}

#[derive(Clone)]
pub struct WifiLink {
    socket: Arc<Mutex<UdpSocket>>,
    devices: Arc<Mutex<HashMap<IpAddr, TrackedDevice>>>,
    tcp: Arc<Mutex<HashMap<IpAddr, TcpSession>>>,
    connected: Arc<AtomicBool>,
    count: Arc<AtomicUsize>,
    tcp_count: Arc<AtomicUsize>,
    active: Arc<AtomicBool>,
    /// Set by UI "Rescan" — RX thread rebinds sockets; TCP sessions dropped.
    rescan_req: Arc<AtomicBool>,
}

fn open_tx_socket() -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.set_broadcast(true)?;
    // Non-blocking: dead/stale unicast must not stall the music thread.
    socket.set_nonblocking(true)?;
    socket.bind(&SocketAddr::from(([0, 0, 0, 0], 0)).into())?;
    let udp: UdpSocket = socket.into();
    let _ = udp.set_write_timeout(Some(Duration::from_millis(20)));
    Ok(udp)
}

fn open_rx_socket() -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.set_nonblocking(false)?;
    socket.bind(&SocketAddr::from(([0, 0, 0, 0], ULTI_LIGHT_PORT + 1)).into())?;
    let listen: UdpSocket = socket.into();
    listen.set_read_timeout(Some(Duration::from_millis(500)))?;
    Ok(listen)
}

fn tcp_connect(ip: IpAddr) -> std::io::Result<TcpStream> {
    let addr = SocketAddr::new(ip, CONTROL_PORT);
    let stream = TcpStream::connect_timeout(&addr, TCP_CONNECT_TIMEOUT)?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(TCP_RW_TIMEOUT));
    let _ = stream.set_write_timeout(Some(TCP_RW_TIMEOUT));
    Ok(stream)
}

fn tcp_write_line(stream: &mut TcpStream, line: &str) -> std::io::Result<()> {
    let mut v = Vec::with_capacity(line.len() + 2);
    v.extend_from_slice(line.as_bytes());
    v.extend_from_slice(b"\r\n");
    stream.write_all(&v)?;
    stream.flush()?;
    Ok(())
}

fn push_state_sync(stream: &mut TcpStream) {
    let _ = tcp_write_line(stream, idle_suppress_wire_line());
    let _ = tcp_write_line(stream, &idle_theme::wire_line_for(idle_theme::get()));
    let _ = tcp_write_line(stream, &led_brightness::wire_idle_brightness(led_brightness::idle_level()));
    let _ = tcp_write_line(stream, &led_brightness::wire_fx_brightness(led_brightness::fx_level()));
    let _ = tcp_write_line(stream, &led_brightness::wire_music_brightness(led_brightness::music_level()));
}

impl WifiLink {
    pub fn start() -> Self {
        let socket = open_tx_socket()
            .expect("[wifi] UDP socket bind failed — ensure a network interface is up");
        let socket = Arc::new(Mutex::new(socket));
        let devices: Arc<Mutex<HashMap<IpAddr, TrackedDevice>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let tcp: Arc<Mutex<HashMap<IpAddr, TcpSession>>> = Arc::new(Mutex::new(HashMap::new()));
        let connected = Arc::new(AtomicBool::new(false));
        let count = Arc::new(AtomicUsize::new(0));
        let tcp_count = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicBool::new(true));
        let rescan_req = Arc::new(AtomicBool::new(false));

        // Discovery RX + UDP TX refresh
        {
            let devices = devices.clone();
            let connected = connected.clone();
            let count = count.clone();
            let tx_socket = socket.clone();
            let rescan_req = rescan_req.clone();
            thread::Builder::new()
                .name("wifi-rx".into())
                .spawn(move || {
                    let mut listen = loop {
                        match open_rx_socket() {
                            Ok(s) => break s,
                            Err(e) => {
                                eprintln!("[wifi] announce listener bind failed: {e} — retry in 2s");
                                thread::sleep(Duration::from_secs(2));
                            }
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
                        if rescan_req.swap(false, Ordering::SeqCst) {
                            eprintln!("[wifi] rescan requested — rebind UDP + clear discovery cache");
                            if let Ok(mut d) = devices.lock() {
                                d.clear();
                                count.store(0, Ordering::Relaxed);
                                connected.store(false, Ordering::Relaxed);
                            }
                            match open_rx_socket() {
                                Ok(s) => {
                                    listen = s;
                                    last_rebind = Instant::now();
                                    consecutive_fails = 0;
                                    eprintln!("[wifi] announce listener rebound (rescan)");
                                }
                                Err(e) => eprintln!("[wifi] rescan RX bind failed: {e}"),
                            }
                            if let Ok(mut g) = tx_socket.lock() {
                                match open_tx_socket() {
                                    Ok(s) => {
                                        *g = s;
                                        last_tx_refresh = Instant::now();
                                        eprintln!("[wifi] UDP TX rebound (rescan)");
                                    }
                                    Err(e) => eprintln!("[wifi] rescan TX bind failed: {e}"),
                                }
                            }
                        }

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
                                Err(e) => eprintln!("[wifi] periodic rebind failed: {e}"),
                            }
                        }

                        // Only recycle TX when discovery is empty — refreshing while
                        // units are live drops music frames on every device together.
                        if empty && last_tx_refresh.elapsed() >= TX_REFRESH_INTERVAL {
                            if let Ok(mut g) = tx_socket.lock() {
                                match open_tx_socket() {
                                    Ok(s) => {
                                        *g = s;
                                        last_tx_refresh = Instant::now();
                                        eprintln!("[wifi] UDP TX socket refreshed (no devices)");
                                    }
                                    Err(e) => eprintln!("[wifi] UDP TX refresh failed: {e}"),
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
                                        d.retain(|_, t| {
                                            t.last_seen.elapsed().as_secs() < STALE_SECS
                                        });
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
                                        d.retain(|_, t| {
                                            t.last_seen.elapsed().as_secs() < STALE_SECS
                                        });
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
                                    eprintln!("[wifi] recv error ({consecutive_fails}): {e}");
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

        // TCP autoconnect + heartbeat manager
        {
            let devices = devices.clone();
            let tcp = tcp.clone();
            let tcp_count = tcp_count.clone();
            let rescan_req_tcp = rescan_req.clone();
            thread::Builder::new()
                .name("wifi-tcp".into())
                .spawn(move || {
                    eprintln!("[wifi] TCP control manager on port {CONTROL_PORT}");
                    loop {
                        thread::sleep(TCP_MANAGER_TICK);

                        // Rescan drops TCP so manager reconnects after fresh ULTI-HERE.
                        if rescan_req_tcp.load(Ordering::SeqCst) {
                            if let Ok(mut map) = tcp.lock() {
                                for (ip, s) in map.drain() {
                                    let _ = s.stream.shutdown(Shutdown::Both);
                                    eprintln!("[wifi] TCP closed on rescan {ip}");
                                }
                                tcp_count.store(0, Ordering::Relaxed);
                            }
                        }

                        let wanted: Vec<IpAddr> = devices
                            .lock()
                            .map(|d| d.keys().copied().collect())
                            .unwrap_or_default();

                        // Drop sessions for IPs no longer announced.
                        if let Ok(mut map) = tcp.lock() {
                            let drop_ips: Vec<IpAddr> = map
                                .keys()
                                .copied()
                                .filter(|ip| !wanted.contains(ip))
                                .collect();
                            for ip in drop_ips {
                                if let Some(s) = map.remove(&ip) {
                                    let _ = s.stream.shutdown(Shutdown::Both);
                                    eprintln!("[wifi] TCP drop stale {ip}");
                                }
                            }
                        }

                        for ip in &wanted {
                            let need_connect = tcp
                                .lock()
                                .map(|m| !m.contains_key(ip))
                                .unwrap_or(true);
                            if need_connect {
                                match tcp_connect(*ip) {
                                    Ok(mut stream) => {
                                        // Probe + full state sync on every (re)connect.
                                        let _ = tcp_write_line(&mut stream, "ULTI-LIGHT:PROBE");
                                        // Drain OK (best-effort, non-blocking-ish)
                                        let mut ack = [0u8; 64];
                                        let _ = stream.read(&mut ack);
                                        push_state_sync(&mut stream);
                                        eprintln!("[wifi] TCP connected + state sync → {ip}");
                                        if let Ok(mut map) = tcp.lock() {
                                            map.insert(
                                                *ip,
                                                TcpSession {
                                                    stream,
                                                    last_ok: Instant::now(),
                                                    last_hb: Instant::now(),
                                                },
                                            );
                                            tcp_count.store(map.len(), Ordering::Relaxed);
                                        }
                                    }
                                    Err(e) => {
                                        // Quiet unless verbose — devices may still be booting.
                                        let _ = e;
                                    }
                                }
                                continue;
                            }

                            // Heartbeat existing session.
                            if let Ok(mut map) = tcp.lock() {
                                if let Some(sess) = map.get_mut(ip) {
                                    if sess.last_hb.elapsed() >= TCP_HEARTBEAT {
                                        match tcp_write_line(&mut sess.stream, "PING") {
                                            Ok(()) => {
                                                sess.last_hb = Instant::now();
                                                sess.last_ok = Instant::now();
                                                let mut ack = [0u8; 32];
                                                let _ = sess.stream.read(&mut ack);
                                            }
                                            Err(e) => {
                                                eprintln!(
                                                    "[wifi] TCP heartbeat fail {ip}: {e} — reconnect"
                                                );
                                                let _ = sess.stream.shutdown(Shutdown::Both);
                                                map.remove(ip);
                                                tcp_count.store(map.len(), Ordering::Relaxed);
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        if let Ok(map) = tcp.lock() {
                            tcp_count.store(map.len(), Ordering::Relaxed);
                        }
                    }
                })
                .expect("[wifi] spawn tcp manager");
        }

        Self {
            socket,
            devices,
            tcp,
            connected,
            count,
            tcp_count,
            active,
            rescan_req,
        }
    }

    /// Clear discovery cache, rebind UDP sockets, drop TCP sessions.
    /// Devices reappear on next `ULTI-HERE` (~3s); TCP reconnects automatically.
    pub fn request_rescan(&self) {
        self.rescan_req.store(true, Ordering::SeqCst);
        // Also clear devices immediately so UI shows empty until rediscovery.
        if let Ok(mut d) = self.devices.lock() {
            d.clear();
            self.count.store(0, Ordering::Relaxed);
            self.connected.store(false, Ordering::Relaxed);
        }
        if let Ok(mut map) = self.tcp.lock() {
            for (ip, s) in map.drain() {
                let _ = s.stream.shutdown(Shutdown::Both);
                eprintln!("[wifi] TCP closed (rescan) {ip}");
            }
            self.tcp_count.store(0, Ordering::Relaxed);
        }
        eprintln!("[wifi] rescan requested");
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
        // Prefer TCP control, else discovery presence (music may still work).
        self.tcp_count.load(Ordering::Relaxed) > 0
            || self.connected.load(Ordering::Relaxed)
    }

    pub fn device_count(&self) -> usize {
        self.count.load(Ordering::Relaxed)
    }

    pub fn tcp_session_count(&self) -> usize {
        self.tcp_count.load(Ordering::Relaxed)
    }

    pub fn device_ips(&self) -> Vec<IpAddr> {
        // try_lock: never block the UI poll behind a TCP write.
        match self.devices.try_lock() {
            Ok(d) => d.keys().copied().collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn device_infos(&self) -> Vec<WifiDeviceInfo> {
        // try_lock on both maps so a stuck TCP write cannot freeze get_device_status.
        let Ok(d) = self.devices.try_lock() else {
            return Vec::new();
        };
        let tcp_ips: std::collections::HashSet<IpAddr> = self
            .tcp
            .try_lock()
            .map(|m| m.keys().copied().collect())
            .unwrap_or_default();
        let mut list: Vec<WifiDeviceInfo> = d
            .iter()
            .map(|(ip, t)| WifiDeviceInfo {
                ip: ip.to_string(),
                port: ULTI_LIGHT_PORT,
                activity: t.activity.clone(),
                http_url: format!("http://{ip}/"),
                tcp_connected: tcp_ips.contains(ip),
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
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                true
            }
            Err(e) => {
                eprintln!("[wifi] UDP TX error: {e} — recreating socket");
                drop(guard);
                if let Ok(mut g) = self.socket.lock() {
                    match open_tx_socket() {
                        Ok(s) => {
                            *g = s;
                            eprintln!("[wifi] UDP TX socket recreated");
                            f(&*g).is_ok()
                        }
                        Err(re) => {
                            eprintln!("[wifi] UDP TX recreate failed: {re}");
                            false
                        }
                    }
                } else {
                    false
                }
            }
        }
    }

    /// Music binary → UDP only. Text lines should use [`send_line`].
    pub fn send_raw(&self, data: &[u8]) -> bool {
        if !self.active.load(Ordering::Relaxed) || data.is_empty() {
            return false;
        }
        let is_music = data.len() >= 2 && data[0] == 0x02 && data[1] == 0x4D;
        if !is_music {
            // Treat as line without assuming UTF-8 structure — TCP path.
            if let Ok(s) = std::str::from_utf8(data) {
                let line = s.trim_end_matches(['\r', '\n']);
                if !line.is_empty() {
                    return self.send_line(line);
                }
            }
            return self.send_udp_payload(data);
        }

        // Snapshot IPs under a short lock, then fan-out under one socket lock.
        // Never hold `devices` while calling send_to (blocks discovery + UI).
        let ips: Vec<IpAddr> = self
            .devices
            .lock()
            .map(|d| d.keys().copied().collect())
            .unwrap_or_default();

        let bcast = SocketAddr::new(IpAddr::V4(SUBNET_BROADCAST), ULTI_LIGHT_PORT);
        self.with_tx_socket(|s| {
            let _ = s.send_to(data, bcast);
            // Directed /24 broadcast (often more reliable on Windows than 255.255.255.255).
            let mut directed = std::collections::HashSet::new();
            for ip in &ips {
                if let IpAddr::V4(v4) = ip {
                    let o = v4.octets();
                    directed.insert(Ipv4Addr::new(o[0], o[1], o[2], 255));
                }
            }
            for db in directed {
                let _ = s.send_to(data, SocketAddr::new(IpAddr::V4(db), ULTI_LIGHT_PORT));
            }
            // Unicast every live unit — required when broadcast is filtered.
            for ip in &ips {
                let _ = s.send_to(data, SocketAddr::new(*ip, ULTI_LIGHT_PORT));
            }
            Ok(())
        })
    }

    fn send_udp_payload(&self, data: &[u8]) -> bool {
        let ips: Vec<IpAddr> = self
            .devices
            .lock()
            .map(|d| d.keys().copied().collect())
            .unwrap_or_default();
        let bcast = SocketAddr::new(IpAddr::V4(SUBNET_BROADCAST), ULTI_LIGHT_PORT);
        self.with_tx_socket(|s| {
            let _ = s.send_to(data, bcast);
            for ip in &ips {
                let _ = s.send_to(data, SocketAddr::new(*ip, ULTI_LIGHT_PORT));
            }
            Ok(())
        })
    }

    fn send_tcp_line(&self, line: &str) -> bool {
        let mut sent_any = false;
        let mut dead: Vec<IpAddr> = Vec::new();
        if let Ok(mut map) = self.tcp.lock() {
            for (ip, sess) in map.iter_mut() {
                match tcp_write_line(&mut sess.stream, line) {
                    Ok(()) => {
                        sess.last_ok = Instant::now();
                        sent_any = true;
                    }
                    Err(e) => {
                        eprintln!("[wifi] TCP write {ip} failed: {e}");
                        dead.push(*ip);
                    }
                }
            }
            for ip in dead {
                if let Some(s) = map.remove(&ip) {
                    let _ = s.stream.shutdown(Shutdown::Both);
                }
            }
            self.tcp_count.store(map.len(), Ordering::Relaxed);
        }
        sent_any
    }

    pub fn send_line(&self, line: &str) -> bool {
        if !self.active.load(Ordering::Relaxed) {
            return false;
        }
        let mut ok = self.send_tcp_line(line);
        // Fallback while TCP is still connecting after discovery.
        if !ok {
            let mut v = Vec::with_capacity(line.len() + 2);
            v.extend_from_slice(line.as_bytes());
            v.extend_from_slice(b"\r\n");
            ok = self.send_udp_payload(&v);
        }
        ok
    }

    pub fn send_line_reliable(&self, line: &str) -> bool {
        self.send_line(line)
    }

    pub fn send_lines_concatenated(&self, lines: &[&str]) -> bool {
        if lines.is_empty() {
            return true;
        }
        let mut ok = false;
        for line in lines {
            ok |= self.send_line(line);
        }
        ok
    }

    pub fn send_lines_reliable(&self, lines: &[&str]) -> bool {
        self.send_lines_concatenated(lines)
    }
}
