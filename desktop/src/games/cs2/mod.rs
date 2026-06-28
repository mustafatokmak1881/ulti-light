//! Counter-Strike 2 bridge — Game State Integration (GSI) HTTP listener.
mod ammo;
mod config;
mod gsi;
mod wire;

use tokio::sync::mpsc::Receiver;

use crate::serial_link::AutoSerialPort;

pub use config::{gsi_cfg_template, default_gsi_port};

/// CS2 gameplay events derived from GSI payloads.
#[derive(Debug, Clone)]
pub enum Cs2Event {
    /// Active weapon `ammo_clip` decreased (one or more shots in a single GSI tick).
    WeaponFired {
        shots: u8,
        weapon: String,
        prev_clip: u32,
        new_clip: u32,
    },
}

/// Start the local GSI HTTP server and return a channel of derived events.
pub fn spawn_event_feed() -> Receiver<Cs2Event> {
    gsi::spawn_server()
}

/// Map a CS2 event to NeoPixel serial lines.
pub fn handle_event(serial: &AutoSerialPort, ev: Cs2Event) {
    match ev {
        Cs2Event::WeaponFired {
            shots,
            weapon,
            prev_clip,
            new_clip,
        } => {
            let mut sent = 0u8;
            for _ in 0..shots {
                if serial.send_line(wire::LINE_GUNSHOT) {
                    sent += 1;
                }
            }
            println!(
                "[CS2] LED -> sent {sent}/{shots} x '{}' ({weapon} {prev_clip}->{new_clip})",
                wire::LINE_GUNSHOT
            );
        }
    }
}
