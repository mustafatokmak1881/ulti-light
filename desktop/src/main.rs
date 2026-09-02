//! CLI entry — for development and `cargo run`. End users: `ultilight` (Tauri).
use std::error::Error;

use ulti_light::link_hub::LinkHub;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let link = LinkHub::start();
    ulti_light::run_bridge(link, None).await;
    Ok(())
}
