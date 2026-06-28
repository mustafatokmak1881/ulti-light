//! LoL → ESP32-C3 NeoPixel bridge (LCU + Live Client 2999).
mod lcu_led_effects;
mod led;
mod led_preempt;
pub mod idle_theme;
pub mod launch_at_login;
pub mod led_brightness;
pub mod serial_link;
pub mod services;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use lcu_led_effects::send_milestone_led;
use led::{LedTracker, Milestone};
use led_preempt::take_led_generation_with_line;
use serial_link::AutoSerialPort;
use services::champions::{champions_needs_led_theme, themed_ability_wire_line};
use services::live_game::{
    ability_serial_led_hold, game_poll_extend_hold, game_poll_hold_active, AbilitySlot,
    GameplayEvent, spawn_gameplay_event_feed,
};

/// Main bridge loop — called from CLI or Tauri background.
pub async fn run_bridge(serial: AutoSerialPort) {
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
}

fn log_milestone(ms: &Milestone) {
    match ms {
        Milestone::LeagueClientReady => {
            println!("[NEOPIXEL] League client ready (LCU connected)");
        }
        Milestone::LobbyOrQueueWaiting { phase } => {
            println!("[NEOPIXEL] Waiting in lobby or queue (phase: {phase})");
        }
        Milestone::ChampSelectEntered => {
            println!("[NEOPIXEL] Champion select screen");
        }
        Milestone::ChampionLocked { champion_id } => {
            println!("[NEOPIXEL] Champion locked (championId={champion_id})");
        }
        Milestone::ExitedMatchToClient { from_phase } => {
            println!("[NEOPIXEL] Left match (previous phase: {from_phase})");
        }
        Milestone::MatchOutcome { won } => {
            if *won {
                println!("[NEOPIXEL] Match won (EOG)");
            } else {
                println!("[NEOPIXEL] Match lost (EOG)");
            }
        }
    }
}

fn handle_game_event(
    serial: &AutoSerialPort,
    ability_led_hold: &Arc<Mutex<Option<Instant>>>,
    ge: GameplayEvent,
) {
    match ge {
        GameplayEvent::AbilityCast { slot, champion_led } => {
            let c = slot.as_char();
            if slot == AbilitySlot::R {
                println!("[GAME] Ultimate (R) cast");
            } else {
                println!("[GAME] Ability {c} cast");
            }
            if let Some(line) = themed_ability_wire_line(champion_led, slot.index()) {
                let sent = if champions_needs_led_theme(champion_led) {
                    // `c` + line on priority queue: cuts long effects (Teemo W stealth) and cannot be dropped.
                    take_led_generation_with_line(serial, line);
                    true
                } else {
                    serial.send_line_reliable(line)
                };
                if !sent {
                    eprintln!("[serial] ability line not queued: {line}");
                }
                if let Some(d) = ability_serial_led_hold(line) {
                    game_poll_extend_hold(ability_led_hold, d);
                }
            } else {
                eprintln!("[serial] no wire line for ability {c} (champion_led={champion_led:?})");
            }
        }
        GameplayEvent::SummonerCast { slot, .. } => {
            let c = slot.as_char();
            println!("[GAME] Summoner spell {c} cast");
        }
        GameplayEvent::BasicAttack => {
            println!("[GAME] Basic attack (physical damage)");
            if !game_poll_hold_active(ability_led_hold) {
                let _ = serial.send_line("A");
            }
        }
        GameplayEvent::ChampionStrike => {
            println!("[GAME] Hit on champion");
        }
        GameplayEvent::RecallStarted => {
            println!("[GAME] Recall");
            let _ = serial.send_line("B");
        }
        GameplayEvent::Died => {
            println!("[GAME] Champion died");
            let _ = take_led_generation_with_line(serial, "D");
        }
        GameplayEvent::HpLow { pct } => println!("[GAME] Low HP (%{pct})"),
        GameplayEvent::HpRecovered { pct } => println!("[GAME] HP recovered (%{pct})"),
        GameplayEvent::ManaLow { pct } => println!("[GAME] Low mana (%{pct})"),
        GameplayEvent::ManaRecovered { pct } => println!("[GAME] Mana recovered (%{pct})"),
    }
}
