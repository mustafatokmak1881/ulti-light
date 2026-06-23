//! LCU kilometre taşları → ESP’ye tek bayt (`0`…`6`).
//!
//! Ön `c` (preempt) gönderilmez. **`GameStart` / `InProgress`** sırasında bu satırlar `main` + `LedTracker`
//! ile seriye hiç yazılmaz (E/R ile çakışan kısa LCU flaşı yok); yalnızca EOG **`5`/`6`** gönderilir.

use crate::led::Milestone;
use crate::serial_link::AutoSerialPort;

/// Oyun dışı bardak-altı ambient (ESP `idle_effect`).
pub fn send_idle_led(serial: &AutoSerialPort) {
    let _ = serial.send_line("i");
}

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
