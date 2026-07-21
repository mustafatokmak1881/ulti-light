//! LoL in-match event → serial mapping (abilities, AA, recall, death).

use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::led::Milestone;
use crate::led_preempt::take_led_generation_with_line;
use crate::link_hub::LinkHub;
use crate::services::champions::{champions_needs_led_theme, themed_ability_wire_line};
use crate::services::live_game::{
    AbilitySlot, GameplayEvent, ability_serial_led_hold, game_poll_extend_hold,
    game_poll_hold_active,
};

pub fn log_milestone(ms: &Milestone) {
    match ms {
        Milestone::LeagueClientReady => {
            println!("[LOL] League client ready (LCU connected)");
        }
        Milestone::LobbyOrQueueWaiting { phase } => {
            println!("[LOL] Waiting in lobby or queue (phase: {phase})");
        }
        Milestone::ChampSelectEntered => {
            println!("[LOL] Champion select screen");
        }
        Milestone::ChampionLocked { champion_id } => {
            println!("[LOL] Champion locked (championId={champion_id})");
        }
        Milestone::ExitedMatchToClient { from_phase } => {
            println!("[LOL] Left match (previous phase: {from_phase})");
        }
        Milestone::MatchOutcome { won } => {
            if *won {
                println!("[LOL] Match won (EOG)");
            } else {
                println!("[LOL] Match lost (EOG)");
            }
        }
    }
}

pub fn handle_gameplay_event(
    link: &LinkHub,
    ability_led_hold: &Arc<Mutex<Option<Instant>>>,
    ge: GameplayEvent,
) {
    match ge {
        GameplayEvent::AbilityCast { slot, champion_led } => {
            let c = slot.as_char();
            if slot == AbilitySlot::R {
                println!("[LOL] Ultimate (R) cast");
            } else {
                println!("[LOL] Ability {c} cast");
            }
            if let Some(line) = themed_ability_wire_line(champion_led, slot.index()) {
                let sent = if champions_needs_led_theme(champion_led) {
                    take_led_generation_with_line(link, line);
                    true
                } else {
                    link.send_line_reliable(line)
                };
                if !sent {
                    eprintln!("[LOL serial] ability line not queued: {line}");
                }
                if let Some(d) = ability_serial_led_hold(line) {
                    game_poll_extend_hold(ability_led_hold, d);
                }
            } else {
                eprintln!(
                    "[LOL serial] no wire line for ability {c} (champion_led={champion_led:?})"
                );
            }
        }
        GameplayEvent::SummonerCast { slot, .. } => {
            let c = slot.as_char();
            println!("[LOL] Summoner spell {c} cast");
        }
        GameplayEvent::BasicAttack => {
            println!("[LOL] Basic attack (physical damage)");
            if !game_poll_hold_active(ability_led_hold) {
                let _ = link.send_line("A");
            }
        }
        GameplayEvent::ChampionStrike => {
            println!("[LOL] Hit on champion");
        }
        GameplayEvent::RecallStarted => {
            println!("[LOL] Recall");
            let _ = link.send_line("B");
        }
        GameplayEvent::Died => {
            println!("[LOL] Champion died");
            let _ = take_led_generation_with_line(link, "D");
        }
        GameplayEvent::HpLow { pct } => println!("[LOL] Low HP (%{pct})"),
        GameplayEvent::HpRecovered { pct } => println!("[LOL] HP recovered (%{pct})"),
        GameplayEvent::ManaLow { pct } => println!("[LOL] Low mana (%{pct})"),
        GameplayEvent::ManaRecovered { pct } => println!("[LOL] Mana recovered (%{pct})"),
    }
}
