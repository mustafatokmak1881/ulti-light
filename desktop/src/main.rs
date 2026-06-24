//! CLI girişi — geliştirme ve `cargo run` için. Son kullanıcı: `ultilight` (Tauri).
use std::error::Error;

use ulti_light::serial_link::AutoSerialPort;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    if let Some(code) = ulti_light::launch_at_login::maybe_cli_exit()? {
        std::process::exit(code);
    }
    let serial = AutoSerialPort::start();
    ulti_light::run_bridge(serial).await;
    Ok(())
}
