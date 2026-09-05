//! Local HTTP server that receives CS2 Game State Integration POST bodies.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use axum::{body::Bytes, http::StatusCode, routing::post, Router};
use serde_json::Value;
use tokio::sync::{mpsc, Mutex};

use super::config::default_gsi_port;
use super::state::GsiTracker;
use super::Cs2Event;
use crate::diag_log::{log_gsi_invalid_json, log_gsi_no_player_yet, log_gsi_post, log_gsi_server};

static NO_PLAYER_LOGGED: AtomicBool = AtomicBool::new(false);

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
    let state = Arc::new(Mutex::new(GsiTracker::default()));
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
    log_gsi_server(port);
    println!("[CS2-GSI] listening on http://{addr}/");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn handle_post(state: &Mutex<GsiTracker>, tx: &mpsc::Sender<Cs2Event>, body: &[u8]) {
    let Ok(json) = serde_json::from_slice::<Value>(body) else {
        log_gsi_invalid_json();
        if gsi_verbose_log() {
            eprintln!("[CS2-GSI] ignored POST (invalid JSON, {} bytes)", body.len());
        }
        return;
    };

    if gsi_verbose_log() {
        log_payload_summary(&json);
    }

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
    let hp = json
        .get("player")
        .and_then(|p| p.get("state"))
        .and_then(|s| s.get("health"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    let has_weapons = has_player_weapons(&json);
    log_gsi_post(map, phase, hp, has_weapons);
    if json.get("player").is_none() && !NO_PLAYER_LOGGED.swap(true, Ordering::Relaxed) {
        log_gsi_no_player_yet();
    }

    let mut tracker = state.lock().await;
    if has_weapons && !GSI_CONNECTED.swap(true, Ordering::Relaxed) {
        println!("[CS2-GSI] game connected — player weapons visible (cfg OK)");
    }

    for ev in tracker.ingest(&json) {
        let _ = tx.try_send(ev);
    }
}

fn has_player_weapons(json: &Value) -> bool {
    json.get("player")
        .and_then(|p| p.get("weapons"))
        .and_then(|w| w.as_object())
        .is_some_and(|o| !o.is_empty())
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
    let hp = json
        .get("player")
        .and_then(|p| p.get("state"))
        .and_then(|s| s.get("health"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    println!("[CS2-GSI] tick map={map} phase={phase} hp={hp}");
}
