//! League of Legends **Game Client** Live Client Data (localhost:2999).
//!
//! Riot documents this API as HTTPS only (`/liveclientdata/...`); there is no supported
//! WebSocket for the same JSON. We poll `allgamedata` over TLS (invalid cert ignored) and
//! push each snapshot through a [`tokio::sync::watch`] channel so `main` reacts as soon as
//! a new payload arrives (no extra sleep after handling).
//!
//! Poll hızı: LCU WebSocket’ten gelen [`crate::services::lcu::GameflowState`] — maçta
//! (`InProgress`) daha sık, menüde daha seyrek.

use serde_json::Value;
use std::error::Error;
use std::time::Duration;
use tokio::sync::watch;

use super::lcu::GameflowState;

const ALL_GAME_DATA: &str = "https://127.0.0.1:2999/liveclientdata/allgamedata";

#[derive(Clone, PartialEq)]
pub struct GameSnapshot {
    /// Monotonically increases every poll so identical consecutive `json` still notifies.
    seq: u64,
    pub json: Option<Value>,
}

fn poll_interval_in_game() -> Duration {
    let ms = std::env::var("ULTI_LIGHT_POLL_MS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&n| (1..=500).contains(&n))
        .unwrap_or(16);
    Duration::from_millis(ms)
}

fn poll_interval_menu() -> Duration {
    let ms = std::env::var("ULTI_LIGHT_MENU_POLL_MS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&n| (50..=5000).contains(&n))
        .unwrap_or(500);
    Duration::from_millis(ms)
}

fn poll_delay_for_phase(phase_rx: &watch::Receiver<GameflowState>) -> Duration {
    match phase_rx.borrow().phase.as_deref() {
        Some("InProgress") => poll_interval_in_game(),
        _ => poll_interval_menu(),
    }
}

fn http_client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .pool_max_idle_per_host(1)
        .build()
}

/// Latest game JSON from the local game client, updated on every successful poll.
///
/// `phase_rx`: LCU WebSocket’ten [`GameflowState`] (ör. `phase == InProgress` → hızlı poll).
pub fn spawn_live_snapshot_feed(
    mut phase_rx: watch::Receiver<GameflowState>,
) -> watch::Receiver<GameSnapshot> {
    let (tx, rx) = watch::channel(GameSnapshot { seq: 0, json: None });
    tokio::spawn(async move {
        let Ok(client) = http_client() else {
            return;
        };
        let mut seq: u64 = 0;
        loop {
            let delay = poll_delay_for_phase(&phase_rx);
            tokio::select! {
                biased;
                _ = phase_rx.changed() => {}
                _ = tokio::time::sleep(delay) => {}
            }
            seq += 1;
            let json = match client.get(ALL_GAME_DATA).send().await {
                Ok(resp) if resp.status().is_success() => match resp.json::<Value>().await {
                    Ok(v) => Some(v),
                    Err(_) => None,
                },
                _ => None,
            };
            let _ = tx.send(GameSnapshot { seq, json });
        }
    });
    rx
}

/// One-shot fetch (tests, tooling).
#[allow(dead_code)]
pub async fn get_data() -> Result<Value, Box<dyn Error>> {
    let client = http_client()?;
    let response = client.get(ALL_GAME_DATA).send().await?;
    let response_json: Value = response.json().await?;
    Ok(response_json)
}
