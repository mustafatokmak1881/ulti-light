mod services;
use std::error::Error;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let json = services::lol::get_data().await?;

    // activePlayer -> championStats yolunu izleyelim
    if let Some(stats) = json
        .get("activePlayer")
        .and_then(|ap| ap.get("championStats"))
    {
        // Verileri çekiyoruz (as_f64 ile sayıya çeviriyoruz)
        let current_hp = stats["currentHealth"].as_f64().unwrap_or(0.0);
        let max_hp = stats["maxHealth"].as_f64().unwrap_or(1.0);
        let resource_value = stats["resourceValue"].as_f64().unwrap_or(0.0); // Mana veya Enerji
        let resource_max = stats["resourceMax"].as_f64().unwrap_or(1.0);

        // Yüzde hesaplama
        let hp_percent = (current_hp / max_hp * 100.0) as u8;
        let mp_percent = (resource_value / resource_max * 100.0) as u8;

        println!("--- AKTİF OYUNCU DURUMU ---");
        println!("Can: {}/{} (%{})", current_hp, max_hp, hp_percent);
        println!(
            "Kaynak (Mana/Enj): {}/{} (%{})",
            resource_value, resource_max, mp_percent
        );
    } else {
        println!(
            "Veri bulundu ama activePlayer stats kısmına ulaşılamadı. Oyun başlamamış olabilir mi?"
        );
    }

    Ok(())
}
