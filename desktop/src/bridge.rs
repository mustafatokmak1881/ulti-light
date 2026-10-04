//! Multiplexes LoL and CS2 feeds onto one device link (USB or BLE).
//! Also starts system-audio music reactivity for idle themes.

use std::sync::Arc;

use crate::diag_log::log_bridge_started;
use crate::games::{cs2, lol};
use crate::led_mirror::LedMirrorEvent;
use crate::link_hub::LinkHub;
use crate::music_react;

pub type MirrorHook = Arc<dyn Fn(LedMirrorEvent) + Send + Sync>;

/// Main bridge loop — LoL (LCU + Live Client) and CS2 (GSI) run concurrently.
/// Music reactivity is spawned once and runs in the background for the whole lifetime.
pub async fn run_bridge(link: LinkHub, mirror: Option<MirrorHook>) {
    log_bridge_started();

    music_react::set_mirror_hook(mirror.clone());
    music_react::spawn(link.clone());

    let mut lol = lol::LolFeeds::spawn();
    let mut cs2_rx = cs2::spawn_event_feed();

    loop {
        tokio::select! {
            m = lol.lcu_rx.recv() => {
                let Some(ev) = m else { break };
                if music_react::game_allowed() {
                    music_react::note_game_activity();
                    lol.on_lcu_event(&link, ev, mirror.as_deref());
                }
            }
            m = lol.game_rx.recv() => {
                let Some(ge) = m else { break };
                if music_react::game_allowed() {
                    music_react::note_game_activity();
                    lol.on_gameplay_event(&link, ge, mirror.as_deref());
                }
            }
            m = cs2_rx.recv() => {
                let Some(ev) = m else { break };
                if music_react::game_allowed() {
                    music_react::note_game_activity();
                    cs2::handle_event(&link, ev, mirror.as_deref());
                }
            }
        }
    }
}
