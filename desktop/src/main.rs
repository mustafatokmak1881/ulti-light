//! CLI girişi — geliştirme ve `cargo run` için. Son kullanıcı: `ultilight` (Tauri).
use std::error::Error;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    if let Some(code) = ulti_light::launch_at_login::maybe_cli_exit()? {
        std::process::exit(code);
    }
    ulti_light::run_bridge().await;
    Ok(())
}
