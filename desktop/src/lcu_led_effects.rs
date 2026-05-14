//! LCU kilometre taşları → ESP’ye tek bayt (`0`…`6`).

use crate::led::Milestone;
use crate::led_preempt::take_led_generation;
use crate::serial_link::AutoSerialPort;

pub fn send_milestone_led(serial: &AutoSerialPort, ms: &Milestone) {
    let _ = take_led_generation(serial);
    let line = match ms {
        Milestone::LeagueClientReady => "0",
        Milestone::LobbyOrQueueWaiting { .. } => "1",
        Milestone::ChampSelectEntered => "2",
        Milestone::ChampionLocked { .. } => "3",
        Milestone::ExitedMatchToClient { .. } => "4",
        Milestone::MatchOutcome { won: true } => "5",
        Milestone::MatchOutcome { won: false } => "6",
    };
    let _ = serial.send_line(line);
}
