//! LCU kilometre taşları → ESP’ye `F:` / `W:` dizisi (efekt tamamen masaüstünde).
//!
//! **`GameStart` / `InProgress`** sırasında LedTracker bu satırları filtreleyebilir; yalnızca EOG **`5`/`6`** vb. kalır.

use std::thread;

use crate::host_led::lcu_milestone_wire;
use crate::led::Milestone;
use crate::serial_link::AutoSerialPort;

pub fn send_milestone_led(serial: &AutoSerialPort, ms: &Milestone) {
    let digit: u8 = match ms {
        Milestone::LeagueClientReady => b'0',
        Milestone::LobbyOrQueueWaiting { .. } => b'1',
        Milestone::ChampSelectEntered => b'2',
        Milestone::ChampionLocked { .. } => b'3',
        Milestone::ExitedMatchToClient { .. } => b'4',
        Milestone::MatchOutcome { won: true } => b'5',
        Milestone::MatchOutcome { won: false } => b'6',
    };
    let lines = lcu_milestone_wire(digit);
    let s = serial.clone();
    thread::spawn(move || {
        for line in lines {
            if !s.send_line(&line) {
                break;
            }
        }
    });
}
