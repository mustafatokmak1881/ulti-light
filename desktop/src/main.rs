//! LoL → konsol + ESP32-C3 NeoPixel: LCU olayları; maç içi (2999) **`Q`**… **`R`** veya (**Master Yi**) **`YQ`**… **`YR`**, **`A`, `B`, `D`**.
//!
//! Açılışta kısa Q/W/E/R seri testi varsayılan açık (`c` + harf **tek kuyruk paketi**). Maçta
//! çakışma istemiyorsan **`ULTI_LIGHT_DEV_KEYS=0`** ile kapat.

mod lcu_led_effects;
mod led;
mod led_preempt;
mod serial_link;
mod services;

use lcu_led_effects::send_milestone_led;
use led::{LedTracker, Milestone};
use led_preempt::take_led_generation_with_line;
use serial_link::AutoSerialPort;
use services::champions::themed_ability_wire_line;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use services::live_game::{
    ability_serial_led_hold, game_poll_extend_hold, AbilitySlot, GameplayEvent,
    spawn_gameplay_event_feed,
};
use std::env;
use std::error::Error;
use std::time::Duration;

const DEV_KEYS_ENV: &str = "ULTI_LIGHT_DEV_KEYS";

fn dev_keys_startup_test_disabled() -> bool {
    matches!(
        env::var(DEV_KEYS_ENV)
            .ok()
            .as_deref()
            .map(str::trim)
            .map(|s| {
                s.eq_ignore_ascii_case("0")
                    | s.eq_ignore_ascii_case("false")
                    | s.eq_ignore_ascii_case("no")
                    | s.eq_ignore_ascii_case("off")
            }),
        Some(true)
    )
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let serial = AutoSerialPort::start();
    let mut tracker = LedTracker::new();
    let mut lcu_rx = services::lcu::spawn_lcu_event_feed();
    let game_ability_led_hold = Arc::new(Mutex::new(None::<Instant>));
    let mut game_rx = spawn_gameplay_event_feed(game_ability_led_hold.clone());

    if !dev_keys_startup_test_disabled() {
        let serial = serial.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            for (i, key) in ["Q", "W", "E", "R"].iter().enumerate() {
                if i > 0 {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
                let _ = take_led_generation_with_line(&serial, key);
                println!("[DEV] Simüle maç içi yetenek: {key}");
            }
        });
    }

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
            if let Some(line) = themed_ability_wire_line(champion_led, slot.index()) {
                if serial.send_line(line) {
                    if let Some(d) = ability_serial_led_hold(line) {
                        game_poll_extend_hold(ability_led_hold, d);
                    }
                }
            }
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
            let _ = take_led_generation_with_line(serial, "D");
        }
        GameplayEvent::HpLow { pct } => println!("[GAME] Can düşük (%{pct})"),
        GameplayEvent::HpRecovered { pct } => println!("[GAME] Can toparlandı (%{pct})"),
        GameplayEvent::ManaLow { pct } => println!("[GAME] Mana düşük (%{pct})"),
        GameplayEvent::ManaRecovered { pct } => println!("[GAME] Mana toparlandı (%{pct})"),
    }
}
