//! LCU milestones → single byte to ESP (`0`…`6`).
//!
//! No leading `c` (preempt) is sent. During **`GameStart` / `InProgress`**, `main` + `LedTracker`
//! skip writing these lines to serial (no short LCU flash colliding with E/R); only EOG **`5`/`6`** is sent.

use crate::led::Milestone;
use crate::serial_link::AutoSerialPort;

pub fn send_milestone_led(serial: &AutoSerialPort, ms: &Milestone) {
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
