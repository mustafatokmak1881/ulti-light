//! CLI entry — for development and `cargo run`. End users: `gunlight` (Tauri).
use std::error::Error;

use ulti_light::link_hub::LinkHub;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let link = LinkHub::start();
    ulti_light::run_bridge(link).await;
    Ok(())
}
