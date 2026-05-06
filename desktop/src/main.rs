//! LoL → konsol + ESP32-C3 NeoPixel: LCU (WebSocket) kilometre taşları; maç içi (2999) yetenek / can / mana.

mod led;
mod serial_link;
mod services;

use led::{LedTracker, Milestone};
use serial_link::AutoSerialPort;
use services::live_game::{AbilitySlot, GameplayEvent, spawn_gameplay_event_feed};
use std::error::Error;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let serial = AutoSerialPort::start();
    let mut tracker = LedTracker::new();
    let mut lcu_rx = services::lcu::spawn_lcu_event_feed();
    let mut game_rx = spawn_gameplay_event_feed();

    loop {
        tokio::select! {
            m = lcu_rx.recv() => {
                let Some(ev) = m else { break };
                for ms in tracker.on_lcu_event(&ev) {
                    log_milestone(&ms);
                }
            }
            m = game_rx.recv() => {
                let Some(ge) = m else { break };
                handle_game_event(&serial, ge);
            }
        }
    }

    Ok(())
}

fn log_milestone(ms: &Milestone) {
    match ms {
        Milestone::LeagueClientReady => {
            println!("[NEOPIXEL] League istemcisi hazır (LCU bağlandı)");
        }
        Milestone::LobbyOrQueueWaiting { phase } => {
            println!("[NEOPIXEL] Lobide veya kuyrukta oyun bekleniyor (faz: {phase})");
        }
        Milestone::ChampionLocked { champion_id } => {
            println!("[NEOPIXEL] Karakteriniz seçildi (championId={champion_id})");
        }
    }
}

fn handle_game_event(serial: &AutoSerialPort, ge: GameplayEvent) {
    match ge {
        GameplayEvent::AbilityCast { slot } => {
            send_ability_effect(serial, slot);
            let c = slot.as_char();
            if slot == AbilitySlot::R {
                println!("[GAME] Ulti (R) kullanıldı");
            } else {
                println!("[GAME] Yetenek {c} kullanıldı");
            }
        }
        GameplayEvent::BasicAttack => {
            let _ = serial.send_line("A");
            println!("[GAME] Oto atış (fiziksel hasar)");
        }
        GameplayEvent::Died => {
            let _ = serial.send_line("NPX:FLASH:120,40,60,220,140,140,4");
            let _ = serial.send_line("NPX:CLEAR");
            let _ = serial.send_line("DEATH");
            println!("[GAME] Karakter öldü");
        }
        GameplayEvent::HpLow { pct } => println!("[GAME] Can düşük (%{pct})"),
        GameplayEvent::HpRecovered { pct } => println!("[GAME] Can toparlandı (%{pct})"),
        GameplayEvent::ManaLow { pct } => println!("[GAME] Mana düşük (%{pct})"),
        GameplayEvent::ManaRecovered { pct } => println!("[GAME] Mana toparlandı (%{pct})"),
    }
}

fn send_ability_effect(serial: &AutoSerialPort, slot: AbilitySlot) {
    // Desktop controls visuals; ESP only renders NPX commands.
    match slot {
        AbilitySlot::Q => {
            let _ = serial.send_line("NPX:CHASE:80,200,255,230,20,2");
            let _ = serial.send_line("NPX:CLEAR");
            let _ = serial.send_line("Q");
        }
        AbilitySlot::W => {
            let _ = serial.send_line("NPX:FLASH:60,180,255,200,120,90,4");
            let _ = serial.send_line("NPX:CLEAR");
            let _ = serial.send_line("W");
        }
        AbilitySlot::E => {
            let _ = serial.send_line("NPX:CHASE:255,210,120,230,10,2");
            let _ = serial.send_line("NPX:CLEAR");
            let _ = serial.send_line("E");
        }
        AbilitySlot::R => {
            let _ = serial.send_line("NPX:FLASH:255,255,255,255,40,40,6");
            let _ = serial.send_line("NPX:CLEAR");
            let _ = serial.send_line("R");
        }
    }
}
