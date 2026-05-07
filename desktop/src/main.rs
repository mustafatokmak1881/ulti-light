//! LoL → konsol + ESP32-C3 NeoPixel: LCU (WebSocket) kilometre taşları; maç içi (2999) yetenek / can / mana.

mod lcu_led_effects;
mod led;
mod serial_link;
mod services;

use lcu_led_effects::send_milestone_led;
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
                    send_milestone_led(&serial, &ms);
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
        Milestone::ChampSelectEntered => {
            println!("[NEOPIXEL] Şampiyon seçim ekranı");
        }
        Milestone::ChampionLocked { champion_id } => {
            println!("[NEOPIXEL] Karakteriniz seçildi (championId={champion_id})");
        }
        Milestone::ExitedMatchToClient { from_phase } => {
            println!("[NEOPIXEL] Maçtan çıkıldı (önceki faz: {from_phase})");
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
            println!("[GAME] Oto atış (fiziksel hasar)");
        }
        GameplayEvent::ChampionStrike => {
            // Gümüşi-beyaz kısa “kılıç” vuruşu (şampiyona hasar sayaçları).
            let _ = serial.send_line("NPX:FLASH:230,240,255,250,22,18,2");
            let _ = serial.send_line("NPX:CHASE:200,210,230,220,8,1");
            let _ = serial.send_line("NPX:CLEAR");
            println!("[GAME] Şampiyona isabet");
        }
        GameplayEvent::Died => {
            send_death_heartbeat_led(serial);
            println!("[GAME] Karakter öldü");
        }
        GameplayEvent::HpLow { pct } => println!("[GAME] Can düşük (%{pct})"),
        GameplayEvent::HpRecovered { pct } => println!("[GAME] Can toparlandı (%{pct})"),
        GameplayEvent::ManaLow { pct } => println!("[GAME] Mana düşük (%{pct})"),
        GameplayEvent::ManaRecovered { pct } => println!("[GAME] Mana toparlandı (%{pct})"),
    }
}

/// Ölüm: kırmızı tonlarda kalp atışı; parlaklık ve renk giderek azalır, sonra söner.
fn send_death_heartbeat_led(serial: &AutoSerialPort) {
    let beats: [(u8, u8, u8, u8, u16, u16, u8); 6] = [
        (230, 25, 45, 245, 52, 58, 1),
        (200, 18, 38, 210, 68, 72, 1),
        (165, 14, 32, 175, 82, 88, 1),
        (120, 10, 24, 130, 95, 100, 1),
        (75, 6, 16, 85, 110, 115, 1),
        (35, 3, 8, 45, 130, 140, 1),
    ];
    for (r, g, b, br, on_ms, off_ms, n) in beats {
        let _ = serial.send_line(&format!(
            "NPX:FLASH:{r},{g},{b},{br},{on_ms},{off_ms},{n}"
        ));
    }
    let _ = serial.send_line("NPX:CLEAR");
}

fn send_ability_effect(serial: &AutoSerialPort, slot: AbilitySlot) {
    // Tüm görsel komutlar desktop’tan NPX satırları ile gider; ESP sadece uygular.
    match slot {
        AbilitySlot::Q => {
            let _ = serial.send_line("NPX:CHASE:80,200,255,230,20,2");
            let _ = serial.send_line("NPX:CLEAR");
        }
        AbilitySlot::W => {
            let _ = serial.send_line("NPX:FLASH:60,180,255,200,120,90,4");
            let _ = serial.send_line("NPX:CLEAR");
        }
        AbilitySlot::E => {
            let _ = serial.send_line("NPX:CHASE:255,210,120,230,10,2");
            let _ = serial.send_line("NPX:CLEAR");
        }
        AbilitySlot::R => {
            let _ = serial.send_line("NPX:FLASH:255,255,255,255,40,40,6");
            let _ = serial.send_line("NPX:CLEAR");
        }
    }
}
