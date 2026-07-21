//! Counter-Strike 2 bridge — Game State Integration (GSI) HTTP listener.
mod ammo;
mod config;
mod grenades;
mod gsi;
mod gunshot_settings;
mod install;
mod state;
mod wire;

use tokio::sync::mpsc::Receiver;

use crate::link_hub::LinkHub;

pub use config::{default_gsi_port, gsi_cfg_template};
pub use gunshot_settings::{
    DEFAULT_B, DEFAULT_G, DEFAULT_R, DEFAULT_RANDOM, DEFAULT_RANDOM_VIVID, color_to_hex,
    parse_hex_color, wire_gunshot_color, wire_gunshot_random, wire_gunshot_random_vivid,
};
pub use install::{GSI_CFG_FILENAME, GsiInstallReport, install_gsi_cfg};

/// CS2 gameplay events derived from GSI payloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cs2Event {
    WeaponFired {
        shots: u8,
        weapon: String,
        prev_clip: u32,
        new_clip: u32,
    },
    Kill {
        total: u32,
    },
    HeadshotKill {
        total: u32,
    },
    Hit {
        damage: u8,
    },
    Died {
        health_before: u32,
    },
    Hurt {
        damage: u8,
        health: u8,
    },
    Assist,
    RoundLive,
    RoundWon,
    RoundLost,
    BombTicker {
        active: bool,
        tenths: Option<u16>,
    },
    BombDefused,
    SmokeThrown,
    FlashThrown,
    HeGrenadeThrown,
    SmokedOverlay {
        level: u8,
    },
    FlashedOverlay {
        level: u8,
    },
}

/// Start the local GSI HTTP server and return a channel of derived events.
pub fn spawn_event_feed() -> Receiver<Cs2Event> {
    gsi::spawn_server()
}

/// Map a CS2 event to NeoPixel serial lines.
pub fn handle_event(link: &LinkHub, ev: Cs2Event) {
    match &ev {
        Cs2Event::WeaponFired {
            shots,
            weapon,
            prev_clip,
            new_clip,
        } => {
            // One wire payload for the whole burst — BLE WithoutResponse drops many
            // tiny `F\r\n` writes under spray; USB also benefits from one queue slot.
            let n = (*shots as usize).min(8);
            let refs: [&str; 8] = [wire::LINE_GUNSHOT; 8];
            let ok = link.send_lines_concatenated(&refs[..n]);
            let sent = if ok { n as u8 } else { 0 };
            println!(
                "[CS2] FIRE {weapon} {prev_clip}->{new_clip} | LED {sent}/{shots} x F (batched)"
            );
            return;
        }
        Cs2Event::Kill { total } => println!("[CS2] KILL (total {total}) | LED -> CK"),
        Cs2Event::HeadshotKill { total } => {
            println!("[CS2] HEADSHOT KILL (total {total}) | LED -> CH")
        }
        Cs2Event::Hit { damage } => println!("[CS2] HIT +{damage} dmg | LED -> CI"),
        Cs2Event::Died { health_before } => {
            println!("[CS2] DIED (hp was {health_before}) | LED -> CX")
        }
        Cs2Event::Hurt { damage, health } => {
            println!("[CS2] HURT -{damage} hp (now {health}) | LED -> CV")
        }
        Cs2Event::Assist => println!("[CS2] ASSIST | LED -> CA"),
        Cs2Event::RoundLive => println!("[CS2] ROUND LIVE | LED -> CR"),
        Cs2Event::RoundWon => println!("[CS2] ROUND WON | LED -> CW"),
        Cs2Event::RoundLost => println!("[CS2] ROUND LOST | LED -> CL"),
        Cs2Event::BombTicker { active, tenths } => {
            println!(
                "[CS2] BOMB TICKER {} tenths={:?} | LED -> {}",
                if *active { "on" } else { "off" },
                tenths,
                wire::wire_bomb_ticker(*active, *tenths)
            );
            let line = wire::wire_bomb_ticker(*active, *tenths);
            if !link.send_line_reliable(&line) {
                eprintln!("[CS2] serial not queued: {line}");
            }
            return;
        }
        Cs2Event::BombDefused => println!("[CS2] BOMB DEFUSED | LED -> CD"),
        Cs2Event::SmokeThrown => println!("[CS2] SMOKE THROWN | LED -> CM"),
        Cs2Event::FlashThrown => {
            // Blind effect comes from GSI `flashed` overlay (`CF`), not on throw.
            println!("[CS2] FLASH THROWN (no LED — waits for pop)");
            return;
        }
        Cs2Event::HeGrenadeThrown => println!("[CS2] HE GRENADE THROWN | LED -> CE"),
        Cs2Event::SmokedOverlay { level } => {
            println!("[CS2] IN SMOKE level {level} | LED -> CU{level:03}");
            let line = wire::wire_smoked_level(*level);
            if !link.send_line_reliable(&line) {
                eprintln!("[CS2] serial not queued: {line}");
            }
            return;
        }
        Cs2Event::FlashedOverlay { level } => {
            println!("[CS2] FLASHED level {level} | LED -> CF{level:03}");
            let line = wire::wire_flashed_level(*level);
            if !link.send_line_reliable(&line) {
                eprintln!("[CS2] serial not queued: {line}");
            }
            return;
        }
    }

    let line = wire::line_for_event(&ev);
    if !link.send_line_reliable(line) {
        eprintln!("[CS2] serial not queued: {line}");
    }
}
