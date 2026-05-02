mod serial_link;
mod services;

use serial_link::{ascii_snippet, AutoSerialPort};
use std::error::Error;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let esp = AutoSerialPort::start();
    let mut lcu_rx = services::lcu::spawn_lcu_event_feed();

    while let Some(ev) = lcu_rx.recv().await {
        let phase_snip = ev
            .data
            .get("phase")
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".into());
        println!(
            "[LCU] {:?} {} data.phase={}",
            ev.event_type, ev.uri, phase_snip
        );

        if ev.uri == "/lol-gameflow/v1/session" {
            if let Some(phase) = ev.data.get("phase").and_then(|p| p.as_str()) {
                let p = ascii_snippet(phase, 24);
                let line = format!("STAT:LCU:0:0:{p}");
                let _ = esp.send_line(&line);
            }
        }
    }

    Ok(())
}
