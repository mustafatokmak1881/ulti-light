mod led;
mod serial_link;
mod services;

use led::{LedTracker, Milestone};
use services::live_game::{AbilitySlot, GameplayEvent, spawn_gameplay_event_feed};
use std::error::Error;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let serial = serial_link::AutoSerialPort::start();
    let mut tracker = LedTracker::new();
    // LCU: WebSocket (tam OnJsonApiEvent). Maç verisi: HTTPS 2999 — ikisi paralel.
    let mut lcu_rx = services::lcu::spawn_lcu_event_feed();
    let mut game_rx = spawn_gameplay_event_feed();

    loop {
        tokio::select! {
            m = lcu_rx.recv() => {
                let Some(ev) = m else { break };
                for ms in tracker.on_lcu_event(&ev) {
                    match ms {
                        Milestone::LeagueClientReady => {
                            println!("[LED] League istemcisi hazır (LCU bağlandı)");
                        }
                        Milestone::LobbyOrQueueWaiting { phase } => {
                            println!("[LED] Lobide veya kuyrukta oyun bekleniyor (faz: {phase})");
                        }
                        Milestone::ChampionLocked { champion_id } => {
                            println!("[LED] Karakteriniz seçildi (championId={champion_id})");
                        }
                    }
                }
            }
            m = game_rx.recv() => {
                let Some(ge) = m else { break };
                match ge {
                    GameplayEvent::AbilityCast { slot } => {
                        let c = slot.as_char();
                        // ASCII satır: bazı sürücülerde 0x02 (E bayrağı) STX gibi kaybolabiliyor; Q/W/E/R metin güvenli.
                        let line = match slot {
                            AbilitySlot::Q => "Q",
                            AbilitySlot::W => "W",
                            AbilitySlot::E => "E",
                            AbilitySlot::R => "R",
                        };
                        let _ = serial.send_line(line);
                        if slot == AbilitySlot::R {
                            println!("[GAME] Ulti (R) kullanıldı");
                        } else {
                            println!("[GAME] Yetenek {c} kullanıldı");
                        }
                    }
                    GameplayEvent::HpLow { pct } => println!("[GAME] Can düşük (%{pct})"),
                    GameplayEvent::HpRecovered { pct } => println!("[GAME] Can toparlandı (%{pct})"),
                    GameplayEvent::ManaLow { pct } => println!("[GAME] Mana düşük (%{pct})"),
                    GameplayEvent::ManaRecovered { pct } => println!("[GAME] Mana toparlandı (%{pct})"),
                }
            }
        }
    }

    Ok(())
}
