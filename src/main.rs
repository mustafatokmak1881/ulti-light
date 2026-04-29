mod services;
use std::error::Error;
use std::time::Duration;
use tokio::time::sleep;
use std::io::{self, Write}; // Terminal çıktısını temiz tutmak için

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    // Ulti takibi için gereken değişkenler
    let mut r_was_ready = true; 
    let mut last_event_id: i64 = -1; 

    println!("🚀 LoL Veri İzleyici Başlatıldı! (Çıkmak için Ctrl+C)");

    loop {
        // API'den veriyi çekiyoruz
        match services::lol::get_data().await {
            Ok(json) => {
                // --- 1. KARAKTER ADINI BULMA ---
                let my_riot_id = json["activePlayer"]["riotId"].as_str().unwrap_or("");
                let mut my_champion = "Bilinmiyor";
                
                if let Some(players) = json["allPlayers"].as_array() {
                    for player in players {
                        if player["riotId"] == my_riot_id {
                            my_champion = player["championName"].as_str().unwrap_or("Bilinmiyor");
                            break;
                        }
                    }
                }

                // --- 2. CAN VE MANA HESAPLAMA ---
                let stats = &json["activePlayer"]["championStats"];
                
                let current_hp = stats["currentHealth"].as_f64().unwrap_or(0.0);
                let max_hp = stats["maxHealth"].as_f64().unwrap_or(1.0);
                let hp_pct = ((current_hp / max_hp) * 100.0) as u8;

                let current_mp = stats["resourceValue"].as_f64().unwrap_or(0.0);
                let max_mp = stats["resourceMax"].as_f64().unwrap_or(1.0);
                let mp_pct = ((current_mp / max_mp) * 100.0) as u8;

                // --- 3. ULTİ VE EVENT TAKİBİ ---
                let r_ability = &json["activePlayer"]["abilities"]["R"];
                let r_cooldown = r_ability["cooldownRawValue"].as_f64().unwrap_or(0.0);
                let r_level = r_ability["abilityLevel"].as_u64().unwrap_or(0);
                
                let mut ulti_display = "Beklemede";

                // Event listesini kontrol ederek "Ulti Atıldı" anını garantiliyoruz
                if let Some(events) = json["events"]["Events"].as_array() {
                    if let Some(last_event) = events.last() {
                        let current_event_id = last_event["EventID"].as_i64().unwrap_or(-1);

                        // Eğer yeni bir olay olduysa ve R cooldown'a girdiyse
                        if current_event_id > last_event_id {
                            if r_level > 0 && r_cooldown > 0.0 && r_was_ready {
                                println!("\n🚀 🔥 {} ULTİ ATTI!", my_champion);
                                ulti_display = "!!! ATILDI !!!";
                                r_was_ready = false;
                            }
                            last_event_id = current_event_id;
                        }
                    }
                }

                // Genel Ulti Durumu Güncelleme
                if r_cooldown == 0.0 && r_level > 0 {
                    ulti_display = "HAZIR";
                    r_was_ready = true;
                } else if !r_was_ready {
                    ulti_display = "Beklemede";
                }

                // --- 4. TEMİZ TERMİNAL ÇIKTISI ---
                // \r kullanarak satırı her seferinde baştan yazar, terminal kirlenmez.
                print!("\rŞampiyon: {:<12} | HP: %{:<3} | MP: %{:<3} | R: {:<12}", 
                       my_champion, hp_pct, mp_pct, ulti_display);
                io::stdout().flush().unwrap();

            }
            Err(_) => {
                print!("\r⚠️ Oyun bekleniyor... (Lütfen maça girin)          ");
                io::stdout().flush().unwrap();
            }
        }
        
        // 100ms stabil bekleme
        sleep(Duration::from_millis(100)).await;
    }
}