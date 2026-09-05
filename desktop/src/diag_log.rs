//! In-app diagnostic log for customer support (CS2 pipeline, ESP link, errors).

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

const MAX_ENTRIES: usize = 200;

type Listener = std::sync::Arc<dyn Fn(DiagEntry) + Send + Sync>;

#[derive(Clone, Debug, Serialize)]
pub struct DiagEntry {
    pub time: String,
    pub level: String,
    pub tag: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DiagStatus {
    pub cs2_gsi_live: bool,
    pub cs2_in_match: bool,
    pub cs2_map: Option<String>,
    pub cs2_phase: Option<String>,
    pub last_fire_summary: Option<String>,
}

struct Inner {
    entries: VecDeque<DiagEntry>,
    listener: Option<Listener>,
    status: DiagStatus,
    last_gsi_post: Option<Instant>,
}

static LOG: OnceLock<Mutex<Inner>> = OnceLock::new();

fn inner() -> &'static Mutex<Inner> {
    LOG.get_or_init(|| {
        Mutex::new(Inner {
            entries: VecDeque::new(),
            listener: None,
            status: DiagStatus::default(),
            last_gsi_post: None,
        })
    })
}

fn now_hms() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let h = (secs / 3600) % 24;
    let m = (secs / 60) % 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

fn push(level: &str, tag: &str, message: impl Into<String>) {
    let entry = DiagEntry {
        time: now_hms(),
        level: level.to_string(),
        tag: tag.to_string(),
        message: message.into(),
    };
    let listener = {
        let mut g = inner().lock().expect("diag log");
        g.entries.push_back(entry.clone());
        while g.entries.len() > MAX_ENTRIES {
            g.entries.pop_front();
        }
        g.listener.clone()
    };
    if let Some(h) = listener {
        h(entry);
    }
}

pub fn set_listener(listener: Listener) {
    inner().lock().expect("diag log").listener = Some(listener);
}

pub fn clear() {
    let mut g = inner().lock().expect("diag log");
    g.entries.clear();
}

pub fn entries() -> Vec<DiagEntry> {
    inner()
        .lock()
        .expect("diag log")
        .entries
        .iter()
        .cloned()
        .collect()
}

pub fn status() -> DiagStatus {
    let mut g = inner().lock().expect("diag log");
    g.status.cs2_gsi_live = g
        .last_gsi_post
        .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(12));
    g.status.clone()
}

pub fn export_text() -> String {
    let g = inner().lock().expect("diag log");
    let mut out = String::from("Ulti Light diagnostic log\n");
    out.push_str(&format!(
        "Generated: {}\n",
        chrono_like_timestamp()
    ));
    out.push_str(&format!(
        "CS2 GSI live: {} | in match: {} | map: {:?} | phase: {:?}\n\n",
        g.status.cs2_gsi_live,
        g.status.cs2_in_match,
        g.status.cs2_map,
        g.status.cs2_phase
    ));
    for e in &g.entries {
        out.push_str(&format!(
            "{} [{:4}] {:3} {}\n",
            e.time, e.tag, e.level, e.message
        ));
    }
    out
}

fn chrono_like_timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix-{secs}")
}

pub fn desktop_export_path() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let desktop = std::path::PathBuf::from(profile).join("Desktop");
            if desktop.is_dir() {
                let secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                return Some(
                    desktop.join(format!("ultilight-diag-{secs}.txt")),
                );
            }
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let desktop = std::path::PathBuf::from(home).join("Desktop");
        if desktop.is_dir() {
            let secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            return Some(desktop.join(format!("ultilight-diag-{secs}.txt")));
        }
    }
    None
}

pub fn info(tag: &str, message: impl Into<String>) {
    push("INFO", tag, message);
}

pub fn ok(tag: &str, message: impl Into<String>) {
    push("OK", tag, message);
}

pub fn warn(tag: &str, message: impl Into<String>) {
    push("WARN", tag, message);
}

pub fn err(tag: &str, message: impl Into<String>) {
    push("ERR", tag, message);
}

/// GSI server bound and listening.
pub fn log_gsi_server(port: u16) {
    ok("GSI", format!("Listening on http://127.0.0.1:{port}/"));
}

pub fn log_gsi_cfg_installed(paths: &[std::path::PathBuf]) {
    if paths.is_empty() {
        warn("GSI", "Config file not written");
        return;
    }
    ok(
        "GSI",
        format!(
            "Config installed ({}): {}",
            paths.len(),
            paths
                .first()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        ),
    );
}

pub fn log_gsi_cfg_failed(msg: &str) {
    err("GSI", format!("Config install failed — {msg}"));
}

/// Called on every valid GSI POST (heartbeat ~2s in-game).
pub fn log_gsi_post(map: &str, phase: &str, hp: u32, has_weapons: bool) {
    let mut g = inner().lock().expect("diag log");
    g.last_gsi_post = Some(Instant::now());

    let map_s = if map.is_empty() || map == "-" {
        None
    } else {
        Some(map.to_string())
    };
    let phase_s = if phase.is_empty() || phase == "-" {
        None
    } else {
        Some(phase.to_string())
    };

    let prev_map = g.status.cs2_map.clone();
    let prev_phase = g.status.cs2_phase.clone();
    let prev_match = g.status.cs2_in_match;

    g.status.cs2_map = map_s.clone();
    g.status.cs2_phase = phase_s.clone();
    g.status.cs2_in_match = has_weapons;

    if has_weapons && !prev_match {
        drop(g);
        ok(
            "CS2",
            format!(
                "In game — map {} | round {} | HP {hp}",
                map_s.as_deref().unwrap_or("?"),
                phase_s.as_deref().unwrap_or("?")
            ),
        );
        return;
    }

    if !has_weapons && map_s.is_some() && hp == 0 {
        drop(g);
        info("CS2", "GSI data — likely menu / spectator (no active weapon)");
        return;
    }

    if prev_map.as_deref() != map_s.as_deref() {
        if let Some(m) = map_s {
            drop(g);
            info("CS2", format!("Map → {m}"));
            return;
        }
    }

    if prev_phase.as_deref() != phase_s.as_deref() {
        if let Some(p) = phase_s {
            drop(g);
            info("CS2", format!("Round phase → {p}"));
        }
    }
}

pub fn log_gsi_invalid_json() {
    warn("GSI", "Bad JSON from CS2 — check firewall / port 31337");
}

pub fn log_gsi_no_player_yet() {
    info("GSI", "Heartbeat OK but no player yet (main menu?)");
}

pub fn log_cs2_fire(weapon: &str, prev: u32, new: u32, shots: u8) {
    {
        let mut g = inner().lock().expect("diag log");
        g.status.last_fire_summary = Some(format!("{weapon} {prev}→{new} x{shots}"));
    }
    ok(
        "CS2",
        format!("Fire detected — {weapon} clip {prev}→{new} ({shots} shot(s))"),
    );
}

pub fn log_cs2_event(label: &str, wire: &str) {
    info("CS2", format!("{label} → wire `{wire}`"));
}

pub fn log_esp_send(wire: &str, sent: bool, transport: &str) {
    if sent {
        ok("ESP", format!("Sent `{wire}` via {transport}"));
    } else {
        err(
            "ESP",
            format!("Failed `{wire}` — not connected ({transport})"),
        );
    }
}

pub fn log_bridge_started() {
    ok("APP", "Bridge running (LoL + CS2)");
}

pub fn log_esp_link(connected: bool, transport: &str) {
    if connected {
        ok("ESP", format!("Device connected ({transport})"));
    } else {
        warn("ESP", "Device not connected — USB or Bluetooth");
    }
}

pub fn log_lol_milestone(label: &str) {
    info("LoL", label);
}

pub fn log_app(msg: impl Into<String>) {
    info("APP", msg);
}
