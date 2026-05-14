//! LoL → konsol + ESP32-C3 NeoPixel: LCU olayları; maç içi (2999) tek bayt seri (`Q`…`R`, `A`, `B`, `D`).

mod lcu_led_effects;
mod led;
mod led_preempt;
mod serial_link;
mod services;

use lcu_led_effects::send_milestone_led;
use led::{LedTracker, Milestone};
use led_preempt::take_led_generation;
use serial_link::AutoSerialPort;
use services::live_game::{AbilitySlot, GameplayEvent, spawn_gameplay_event_feed};
use std::error::Error;
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let serial = AutoSerialPort::start();
    let mut tracker = LedTracker::new();
    let mut lcu_rx = services::lcu::spawn_lcu_event_feed();
    let mut game_rx = spawn_gameplay_event_feed();

    // Geçici: oyuna girmeden seri/LED testi — sonra kaldırılacak.
    {
        let serial = serial.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            for (i, key) in ["Q", "W", "E", "R"].iter().enumerate() {
                if i > 0 {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
                let _ = take_led_generation(&serial);
                let _ = serial.send_line(key);
                println!("[DEV] Simüle maç içi yetenek: {key}");
            }
        });
    }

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
        Milestone::MatchOutcome { won } => {
            if *won {
                println!("[NEOPIXEL] Maç kazanıldı (EOG)");
            } else {
                println!("[NEOPIXEL] Maç kaybedildi (EOG)");
            }
        }
    }
}

fn ability_wire_line(slot: AbilitySlot) -> &'static str {
    match slot {
        AbilitySlot::Q => "Q",
        AbilitySlot::W => "W",
        AbilitySlot::E => "E",
        AbilitySlot::R => "R",
    }
}

fn handle_game_event(serial: &AutoSerialPort, ge: GameplayEvent) {
    match ge {
        GameplayEvent::AbilityCast {
            slot,
            miss_fortune_ability_leds,
        } => {
            let c = slot.as_char();
            if slot == AbilitySlot::R {
                println!("[GAME] Ulti (R) kullanıldı");
            } else {
                println!("[GAME] Yetenek {c} kullanıldı");
            }
            if miss_fortune_ability_leds {
                let _ = take_led_generation(serial);
                let _ = serial.send_line(ability_wire_line(slot));
            }
        }
        GameplayEvent::MissFortuneBulletTimeLedEnd => {
            println!("[GAME] MF Bullet Time bitti / kesildi → LED söndür");
            let _ = take_led_generation(serial);
            let _ = serial.send_line("c");
        }
        GameplayEvent::SummonerCast { slot, .. } => {
            let c = slot.as_char();
            println!("[GAME] Büyücü {c} kullanıldı");
        }
        GameplayEvent::BasicAttack => {
            println!("[GAME] Oto atış (fiziksel hasar)");
            let _ = serial.send_line("A");
        }
        GameplayEvent::ChampionStrike => {
            println!("[GAME] Şampiyona isabet");
        }
        GameplayEvent::RecallStarted => {
            println!("[GAME] Recall");
            let _ = serial.send_line("B");
        }
        GameplayEvent::Died => {
            println!("[GAME] Karakter öldü");
            let _ = take_led_generation(serial);
            let _ = serial.send_line("D");
        }
        GameplayEvent::HpLow { pct } => println!("[GAME] Can düşük (%{pct})"),
        GameplayEvent::HpRecovered { pct } => println!("[GAME] Can toparlandı (%{pct})"),
        GameplayEvent::ManaLow { pct } => println!("[GAME] Mana düşük (%{pct})"),
        GameplayEvent::ManaRecovered { pct } => println!("[GAME] Mana toparlandı (%{pct})"),
    }
}
