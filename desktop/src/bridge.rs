//! Multiplexes LoL and CS2 feeds onto one device link (USB or BLE).

use crate::games::{cs2, lol};
use crate::link_hub::LinkHub;

/// Main bridge loop — LoL (LCU + Live Client) and CS2 (GSI) run concurrently.
pub async fn run_bridge(link: LinkHub) {
    let mut lol = lol::LolFeeds::spawn();
    let mut cs2_rx = cs2::spawn_event_feed();

    loop {
        tokio::select! {
            m = lol.lcu_rx.recv() => {
                let Some(ev) = m else { break };
                lol.on_lcu_event(&link, ev);
            }
            m = lol.game_rx.recv() => {
                let Some(ge) = m else { break };
                lol.on_gameplay_event(&link, ge);
            }
            m = cs2_rx.recv() => {
                let Some(ev) = m else { break };
                cs2::handle_event(&link, ev);
            }
        }
    }
}
