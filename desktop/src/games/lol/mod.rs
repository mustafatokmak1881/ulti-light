//! League of Legends bridge — LCU lobby flow + Live Client in-match events.
mod handler;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use tokio::sync::mpsc::Receiver;

use crate::lcu_led_effects::send_milestone_led;
use crate::led::LedTracker;
use crate::serial_link::AutoSerialPort;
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

    pub fn on_lcu_event(&mut self, serial: &AutoSerialPort, ev: LcuEvent) {
        for ms in self.tracker.on_lcu_event(&ev) {
            if !self.tracker.should_skip_milestone_led_serial(&ms) {
                send_milestone_led(serial, &ms);
            }
            log_milestone(&ms);
        }
    }

    pub fn on_gameplay_event(&self, serial: &AutoSerialPort, ge: GameplayEvent) {
        handler::handle_gameplay_event(serial, &self.ability_led_hold, ge);
    }
}
