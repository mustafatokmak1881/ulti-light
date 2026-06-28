//! Local HTTP server that receives CS2 Game State Integration POST bodies.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use axum::{body::Bytes, http::StatusCode, routing::post, Router};
use serde_json::Value;
use tokio::sync::{mpsc, Mutex};

use super::ammo::{AmmoTracker, FireDetection};
use super::config::default_gsi_port;
use super::Cs2Event;

const EVENT_BUFFER: usize = 256;
static GSI_CONNECTED: AtomicBool = AtomicBool::new(false);

fn gsi_verbose_log() -> bool {
    std::env::var("ULTI_LIGHT_CS2_GSI_LOG")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

pub fn spawn_server() -> mpsc::Receiver<Cs2Event> {
    let (tx, rx) = mpsc::channel(EVENT_BUFFER);
    tokio::spawn(async move {
        if let Err(e) = run_server(tx).await {
            eprintln!("[CS2-GSI] server stopped: {e}");
        }
    });
    rx
}

async fn run_server(tx: mpsc::Sender<Cs2Event>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let port = default_gsi_port();
    let state = Arc::new(Mutex::new(AmmoTracker::default()));
    let tx = Arc::new(tx);

    let app = Router::new().route(
        "/",
        post({
            let state = state.clone();
            let tx = tx.clone();
            move |body: Bytes| {
                let state = state.clone();
                let tx = tx.clone();
                async move {
                    handle_post(&state, &tx, &body).await;
                    StatusCode::OK
                }
            }
        }),
    );

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    println!("[CS2-GSI] listening on http://{addr}/");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn handle_post(
    state: &Mutex<AmmoTracker>,
    tx: &mpsc::Sender<Cs2Event>,
    body: &[u8],
) {
    let Ok(json) = serde_json::from_slice::<Value>(body) else {
        if gsi_verbose_log() {
            eprintln!("[CS2-GSI] ignored POST (invalid JSON, {} bytes)", body.len());
        }
        return;
    };

    if gsi_verbose_log() {
        log_payload_summary(&json);
    }

    let mut tracker = state.lock().await;
    if active_weapon_clip(&json).is_some()
        && !GSI_CONNECTED.swap(true, Ordering::Relaxed)
    {
        println!("[CS2-GSI] game connected — player weapons visible (cfg OK)");
    }

    let Some(det) = tracker.ingest(&json) else {
        return;
    };

    log_fire(&det);

    let _ = tx.try_send(Cs2Event::WeaponFired {
        shots: det.shots,
        weapon: det.weapon.clone(),
        prev_clip: det.prev_clip,
        new_clip: det.new_clip,
    });
}

fn log_fire(det: &FireDetection) {
    println!(
        "[CS2] FIRE {} | ammo {} -> {} | {} shot(s)",
        det.weapon, det.prev_clip, det.new_clip, det.shots
    );
}

fn log_payload_summary(json: &Value) {
    let map = json
        .get("map")
        .and_then(|m| m.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("-");
    let phase = json
        .get("round")
        .and_then(|r| r.get("phase"))
        .and_then(|v| v.as_str())
        .unwrap_or("-");
    if let Some((weapon, clip)) = active_weapon_clip(json) {
        println!("[CS2-GSI] tick map={map} phase={phase} active={weapon} clip={clip}");
    } else {
        println!("[CS2-GSI] tick map={map} phase={phase} (no active weapon)");
    }
}

fn active_weapon_clip(root: &Value) -> Option<(String, u32)> {
    let weapons = root.get("player")?.get("weapons")?.as_object()?;
    for weapon in weapons.values() {
        if weapon.get("state").and_then(|v| v.as_str()) != Some("active") {
            continue;
        }
        let name = weapon.get("name").and_then(|v| v.as_str())?.to_string();
        let clip = weapon.get("ammo_clip").and_then(json_u32)?;
        return Some((name, clip));
    }
    None
}

fn json_u32(v: &serde_json::Value) -> Option<u32> {
    if let Some(n) = v.as_u64() {
        return u32::try_from(n).ok();
    }
    if let Some(n) = v.as_i64() {
        return u32::try_from(n).ok();
    }
    v.as_str().and_then(|s| s.parse().ok())
}
