//! LoL → konsol + ESP32-C3 NeoPixel: LCU (WebSocket) kilometre taşları; maç içi (2999) yetenek / can / mana.

mod lcu_led_effects;
mod led;
mod led_preempt;
mod serial_link;
mod services;
mod ult_theater;
mod yi_timed_fx;

use lcu_led_effects::send_milestone_led;
use led::{LedTracker, Milestone};
use led_preempt::{led_visual_current, take_led_generation};
use serial_link::AutoSerialPort;
use services::live_game::{AbilitySlot, GameplayEvent, spawn_gameplay_event_feed};
use ult_theater::spawn_ult_theater;
use yi_timed_fx::{spawn_yi_highlander_timed, spawn_yi_meditate_timed};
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
        GameplayEvent::AbilityCast {
            slot,
            master_yi_timed,
        } => {
            match (slot, master_yi_timed) {
                (AbilitySlot::R, true) => {
                    spawn_yi_highlander_timed(serial.clone());
                }
                (AbilitySlot::W, true) => {
                    spawn_yi_meditate_timed(serial.clone());
                }
                (AbilitySlot::R, false) => {
                    spawn_ult_theater(serial.clone());
                }
                _ => {
                    send_ability_effect(serial, slot);
                }
            }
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
            let _ = take_led_generation(serial);
            let _ = serial.send_line("NPX:FLASH:230,240,255,250,22,18,2");
            let _ = serial.send_line("NPX:CHASE:200,210,230,220,8,1");
            let _ = serial.send_line("NPX:CLEAR");
            println!("[GAME] Şampiyona isabet");
        }
        GameplayEvent::RecallStarted => {
            // Eve dönüş: mavi-beyaz nabız + parlak çizgi hissi.
            let _ = take_led_generation(serial);
            let _ = serial.send_line("NPX:CHASE:130,215,255,235,26,5");
            let _ = serial.send_line("NPX:FLASH:220,248,255,210,42,42,3");
            let _ = serial.send_line("NPX:CLEAR");
            println!("[GAME] Recall");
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

/// Ölüm: kırmızı kalp atışı; **3 tur** lub‑dub, her tur daha soluk/yavaş nabızlar; toplam süre daha uzun.
fn send_death_heartbeat_led(serial: &AutoSerialPort) {
    let death_gen = take_led_generation(serial);
    let serial = serial.clone();

    tokio::spawn(async move {
        let cycles = [
            ((230_u8, 22_u8, 38_u8), 238_u8, 95_u16, 92_u16, 68_u16, 100_u16, 280_u16),
            ((175_u8, 14_u8, 30_u8), 188_u8, 110_u16, 118_u16, 76_u16, 134_u16, 340_u16),
            ((105_u8, 8_u8, 18_u8), 120_u8, 128_u16, 150_u16, 82_u16, 168_u16, 380_u16),
        ];

        for (rgb, br, lub_on, lub_off, dub_on, dub_off, rest_dark) in cycles {
            if !led_visual_current(death_gen) {
                let _ = serial.send_line("NPX:CLEAR");
                return;
            }
            let (r, g, b) = rgb;
            let dub_scale = |x: u8| -> u8 { (x as u16 * 85 / 100).min(255) as u8 };
            let dr = dub_scale(r);
            let dg = dub_scale(g);
            let db = dub_scale(b);
            let dub_br = (br as u16 * 78 / 100).min(255) as u8;

            let _ = serial.send_line(&format!(
                "NPX:FLASH:{r},{g},{b},{br},{lub_on},{lub_off},1"
            ));
            let _ = serial.send_line(&format!(
                "NPX:FLASH:{dr},{dg},{db},{dub_br},{dub_on},{dub_off},1"
            ));
            let _ = serial.send_line(&format!("NPX:SOLID:0,0,0,255,{rest_dark}"));

            tokio::time::sleep(tokio::time::Duration::from_millis(40)).await;
        }

        if led_visual_current(death_gen) {
            let _ = serial.send_line("NPX:CLEAR");
        }
    });
}

fn send_ability_effect(serial: &AutoSerialPort, slot: AbilitySlot) {
    let _ = take_led_generation(serial);
    // R → `spawn_ult_theater` (bu fonksiyonçağrılmaz).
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
        AbilitySlot::R => {}
    }
}
