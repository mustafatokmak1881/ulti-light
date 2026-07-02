//! CLI entry — for development and `cargo run`. End users: `ultilight` (Tauri).
use std::error::Error;

use ulti_light::serial_link::AutoSerialPort;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let serial = AutoSerialPort::start();
    ulti_light::run_bridge(serial).await;
    Ok(())
}
