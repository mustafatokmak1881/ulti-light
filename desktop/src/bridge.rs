//! Multiplexes LoL and CS2 feeds onto one device link (USB or BLE).

use std::sync::Arc;

use crate::diag_log::log_bridge_started;
use crate::games::{cs2, lol};
use crate::led_mirror::LedMirrorEvent;
use crate::link_hub::LinkHub;

pub type MirrorHook = Arc<dyn Fn(LedMirrorEvent) + Send + Sync>;

/// Main bridge loop — LoL (LCU + Live Client) and CS2 (GSI) run concurrently.
pub async fn run_bridge(link: LinkHub, mirror: Option<MirrorHook>) {
    log_bridge_started();
    let mut lol = lol::LolFeeds::spawn();
    let mut cs2_rx = cs2::spawn_event_feed();

    loop {
        tokio::select! {
            m = lol.lcu_rx.recv() => {
                let Some(ev) = m else { break };
                lol.on_lcu_event(&link, ev, mirror.as_deref());
            }
            m = lol.game_rx.recv() => {
                let Some(ge) = m else { break };
                lol.on_gameplay_event(&link, ge, mirror.as_deref());
            }
            m = cs2_rx.recv() => {
                let Some(ev) = m else { break };
                cs2::handle_event(&link, ev, mirror.as_deref());
            }
        }
    }
}
