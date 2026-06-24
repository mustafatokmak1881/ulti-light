//! League Client Update (LCU): WAMP **`OnJsonApiEvent`** on `wss://127.0.0.1:{port}` (full stream).
//!
//! # What can you access via the LCU WebSocket?
//!
//! Each event carries **`uri`** (which REST resource changed) + **`event_type`** (Create / Update / Delete) + **`data`** (new JSON). Example **common** URI groups (discovered via LCU Explorer / community docs; Riot does not publish a fixed list):
//!
//! | Area | Example URI | Summary |
//! |------|-----------|------|
//! | Game flow | `/lol-gameflow/v1/session` | Phase: Lobby, Matchmaking, ChampSelect, GameStart, InProgress, EndOfGame, … |
//! | End of game | `/lol-end-of-game/v1/eog-stats-block` | `teams`: `isPlayerTeam` + `isWinningTeam` (win / loss) |
//! | Lobby | `/lol-lobby/v2/lobby`, `/lol-lobby/v2/party` | Queue, party, invite |
//! | Champ select | `/lol-champ-select/v1/session`, `.../summoners`, `.../pin-bans` | Pick/ban, teams, runes |
//! | Summoner | `/lol-summoner/v1/current-summoner` | Profile summary |
//! | Chat | `/lol-chat/v1/conversations`, `.../me` | Conversations |
//! | Collection | `/lol-collections/v1/inventories/...` | Skins / champion inventory |
//! | Ranked | `/lol-ranked/v1/...` (session-dependent) | Rank info |
//! | Client | `/riotclient/...` | Patch, lifecycle |
//!
//! **Not available:** In-match **HP, Q/W/E/R cooldown, minimap**, etc. are **not in LCU**; they live in the separate **Live Client (2999)** process. This module therefore exposes only **client (lobby + flow)** events.
//!
//! Full `OnJsonApiEvent` traffic is heavy; when the `mpsc` buffer fills, the sender task may block.

pub use league_link::LcuEvent;

use std::time::Duration;
use tokio::sync::mpsc;

use league_link::{authenticate, ws_connect};

const AUTH_POLL_MS: u64 = 2_000;
const AUTH_TIMEOUT_SECS: u64 = 120;
const RECONNECT_AFTER_WS: Duration = Duration::from_secs(1);
const RECONNECT_AFTER_AUTH_FAIL: Duration = Duration::from_secs(3);
/// Channel depth for the full stream (high volume).
const EVENT_BUFFER: usize = 4_096;

/// Connects to LCU and forwards **all** JSON API events over `mpsc` via **`OnJsonApiEvent`**. Retries when the connection drops.
pub fn spawn_lcu_event_feed() -> mpsc::Receiver<LcuEvent> {
    let (tx, rx) = mpsc::channel(EVENT_BUFFER);
    tokio::spawn(async move {
        loop {
            let creds = match authenticate(AUTH_POLL_MS, AUTH_TIMEOUT_SECS).await {
                Ok(c) => c,
                Err(_) => {
                    tokio::time::sleep(RECONNECT_AFTER_AUTH_FAIL).await;
                    continue;
                }
            };

            let mut stream = match ws_connect(&creds, EVENT_BUFFER).await {
                Ok(s) => s,
                Err(_) => {
                    tokio::time::sleep(RECONNECT_AFTER_WS).await;
                    continue;
                }
            };

            while let Some(ev) = stream.recv().await {
                if tx.send(ev).await.is_err() {
                    return;
                }
            }

            tokio::time::sleep(RECONNECT_AFTER_WS).await;
        }
    });
    rx
}
