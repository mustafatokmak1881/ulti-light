//! LoL → konsol + ESP32-C3 NeoPixel: tüm LED efektleri masaüstünde **`F:`** / **`W:ms`** / **`c`**; ESP sadece uygular.

mod host_led;
mod lcu_led_effects;
mod led;
mod led_preempt;
mod serial_link;
mod services;

use host_led::{basic_attack_wire, death_wire, recall_wire};
use lcu_led_effects::send_milestone_led;
use led::{LedTracker, Milestone};
use led_preempt::take_led_generation_with_clear;
use serial_link::AutoSerialPort;
use services::champions::themed_ability_script;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use services::live_game::{
    game_poll_extend_hold, AbilitySlot, GameplayEvent,
    spawn_gameplay_event_feed,
};
use std::error::Error;
#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let serial = AutoSerialPort::start();
    let mut tracker = LedTracker::new();
    let mut lcu_rx = services::lcu::spawn_lcu_event_feed();
    let game_ability_led_hold = Arc::new(Mutex::new(None::<Instant>));
    let mut game_rx = spawn_gameplay_event_feed(game_ability_led_hold.clone());

    loop {
        tokio::select! {
            m = lcu_rx.recv() => {
                let Some(ev) = m else { break };
                for ms in tracker.on_lcu_event(&ev) {
                    if !tracker.should_skip_milestone_led_serial(&ms) {
                        send_milestone_led(&serial, &ms);
                    }
                    log_milestone(&ms);
                }
            }
            m = game_rx.recv() => {
                let Some(ge) = m else { break };
                handle_game_event(&serial, &game_ability_led_hold, ge);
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

fn handle_game_event(serial: &AutoSerialPort, ability_led_hold: &Arc<Mutex<Option<Instant>>>, ge: GameplayEvent) {
    match ge {
        GameplayEvent::AbilityCast { slot, champion_led } => {
            let c = slot.as_char();
            if slot == AbilitySlot::R {
                println!("[GAME] Ulti (R) kullanıldı");
            } else {
                println!("[GAME] Yetenek {c} kullanıldı");
            }
            if let Some(script) = themed_ability_script(champion_led, slot.index()) {
                let serial_t = serial.clone();
                let hold = script.poll_hold;
                let lines = script.lines;
                thread::spawn(move || {
                    for line in lines {
                        if !serial_t.send_line(&line) {
                            break;
                        }
                    }
                });
                game_poll_extend_hold(ability_led_hold, hold);
            }
        }
        GameplayEvent::SummonerCast { slot, .. } => {
            let c = slot.as_char();
            println!("[GAME] Büyücü {c} kullanıldı");
        }
        GameplayEvent::BasicAttack => {
            println!("[GAME] Oto atış (fiziksel hasar)");
            let s = serial.clone();
            thread::spawn(move || {
                for line in basic_attack_wire() {
                    if !s.send_line(&line) {
                        break;
                    }
                }
            });
        }
        GameplayEvent::ChampionStrike => {
            println!("[GAME] Şampiyona isabet");
        }
        GameplayEvent::RecallStarted => {
            println!("[GAME] Recall");
            let s = serial.clone();
            thread::spawn(move || {
                for line in recall_wire() {
                    if !s.send_line(&line) {
                        break;
                    }
                }
            });
        }
        GameplayEvent::Died => {
            println!("[GAME] Karakter öldü");
            let _ = take_led_generation_with_clear(serial);
            let s = serial.clone();
            thread::spawn(move || {
                for line in death_wire() {
                    if !s.send_line(&line) {
                        break;
                    }
                }
            });
        }
        GameplayEvent::HpLow { pct } => println!("[GAME] Can düşük (%{pct})"),
        GameplayEvent::HpRecovered { pct } => println!("[GAME] Can toparlandı (%{pct})"),
        GameplayEvent::ManaLow { pct } => println!("[GAME] Mana düşük (%{pct})"),
        GameplayEvent::ManaRecovered { pct } => println!("[GAME] Mana toparlandı (%{pct})"),
    }
}
