//! League Client Update (LCU): local HTTPS + **WSS** (WAMP `OnJsonApiEvent`).
//!
//! Maç içi can / yetenek CD verisi hâlâ oyun istemcisinin 2999 portundaki Live Client API'de;
//! burada LCU WebSocket ile [`GameflowState`] güncellenir (ör. `InProgress` → hızlı 2999 poll).

use std::time::Duration;
use tokio::sync::watch;

use league_link::{authenticate, ws_connect_filtered};

#[derive(Clone, PartialEq)]
pub struct GameflowState {
    seq: u64,
    /// Son bilinen `lol-gameflow/v1/session` `phase` alanı; LCU kapalı / bağlantı yoksa `None`.
    pub phase: Option<String>,
}

const AUTH_POLL_MS: u64 = 2_000;
const AUTH_TIMEOUT_SECS: u64 = 120;
const RECONNECT_AFTER_WS: Duration = Duration::from_secs(1);
const RECONNECT_AFTER_AUTH_FAIL: Duration = Duration::from_secs(3);

/// LCU'ya WSS ile bağlanır, yalnızca `/lol-gameflow/v1/session` olaylarını dinler (düşük trafik).
pub fn spawn_gameflow_feed() -> watch::Receiver<GameflowState> {
    let (tx, rx) = watch::channel(GameflowState { seq: 0, phase: None });
    tokio::spawn(async move {
        let mut seq: u64 = 0;
        loop {
            let creds = match authenticate(AUTH_POLL_MS, AUTH_TIMEOUT_SECS).await {
                Ok(c) => c,
                Err(_) => {
                    seq += 1;
                    let _ = tx.send(GameflowState {
                        seq,
                        phase: None,
                    });
                    tokio::time::sleep(RECONNECT_AFTER_AUTH_FAIL).await;
                    continue;
                }
            };

            let mut stream = match ws_connect_filtered(
                &creds,
                &["/lol-gameflow/v1/session"],
                64,
            )
            .await
            {
                Ok(s) => s,
                Err(_) => {
                    tokio::time::sleep(RECONNECT_AFTER_WS).await;
                    continue;
                }
            };

            while let Some(ev) = stream.recv().await {
                let phase_log = ev
                    .data
                    .get("phase")
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "-".into());
                println!(
                    "[LCU] event {:?} {} phase={}",
                    ev.event_type, ev.uri, phase_log
                );

                if ev.uri != "/lol-gameflow/v1/session" {
                    continue;
                }
                let phase = ev
                    .data
                    .get("phase")
                    .and_then(|p| p.as_str())
                    .map(str::to_owned);
                seq += 1;
                let _ = tx.send(GameflowState { seq, phase });
            }

            seq += 1;
            let _ = tx.send(GameflowState {
                seq,
                phase: None,
            });
            tokio::time::sleep(RECONNECT_AFTER_WS).await;
        }
    });
    rx
}
