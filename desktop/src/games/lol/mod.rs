//! League of Legends bridge — LCU lobby flow + Live Client in-match events.
mod handler;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use tokio::sync::mpsc::Receiver;

use crate::diag_log::log_lol_milestone;
use crate::lcu_led_effects::send_milestone_led;
use crate::led::LedTracker;
use crate::led_mirror::{emit_mirror_if_sent, LedMirrorEvent};
use crate::link_hub::LinkHub;
use crate::services::lcu::{self, LcuEvent};
use crate::services::live_game::{spawn_gameplay_event_feed, GameplayEvent};

pub use handler::log_milestone;

/// Handles for the LoL event feeds (LCU + Live Client poll).
pub struct LolFeeds {
    pub lcu_rx: Receiver<LcuEvent>,
    pub game_rx: Receiver<GameplayEvent>,
    pub tracker: LedTracker,
    ability_led_hold: Arc<Mutex<Option<Instant>>>,
}

impl LolFeeds {
    pub fn spawn() -> Self {
        let ability_led_hold = Arc::new(Mutex::new(None));
        Self {
            lcu_rx: lcu::spawn_lcu_event_feed(),
            game_rx: spawn_gameplay_event_feed(ability_led_hold.clone()),
            tracker: LedTracker::new(),
            ability_led_hold,
        }
    }

    pub fn on_lcu_event(
        &mut self,
        link: &LinkHub,
        ev: LcuEvent,
        mirror: Option<&(dyn Fn(LedMirrorEvent) + Send + Sync)>,
    ) {
        for ms in self.tracker.on_lcu_event(&ev) {
            if !self.tracker.should_skip_milestone_led_serial(&ms) {
                let line = match &ms {
                    crate::led::Milestone::LeagueClientReady => "0",
                    crate::led::Milestone::LobbyOrQueueWaiting { .. } => "1",
                    crate::led::Milestone::ChampSelectEntered => "2",
                    crate::led::Milestone::ChampionLocked { .. } => "3",
                    crate::led::Milestone::ExitedMatchToClient { .. } => "4",
                    crate::led::Milestone::MatchOutcome { won: true } => "5",
                    crate::led::Milestone::MatchOutcome { won: false } => "6",
                };
                let sent = send_milestone_led(link, &ms);
                emit_mirror_if_sent(mirror, line, sent, 1);
                log_lol_milestone(match &ms {
                    crate::led::Milestone::LeagueClientReady => "Client ready",
                    crate::led::Milestone::LobbyOrQueueWaiting { .. } => "Lobby / queue",
                    crate::led::Milestone::ChampSelectEntered => "Champ select",
                    crate::led::Milestone::ChampionLocked { .. } => "Champion locked",
                    crate::led::Milestone::ExitedMatchToClient { .. } => "Left match",
                    crate::led::Milestone::MatchOutcome { won: true } => "Victory",
                    crate::led::Milestone::MatchOutcome { won: false } => "Defeat",
                });
            }
            log_milestone(&ms);
        }
    }

    pub fn on_gameplay_event(
        &self,
        link: &LinkHub,
        ge: GameplayEvent,
        mirror: Option<&(dyn Fn(LedMirrorEvent) + Send + Sync)>,
    ) {
        handler::handle_gameplay_event(link, &self.ability_led_hold, ge, mirror);
    }
}
