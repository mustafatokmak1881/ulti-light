mod services;
use std::error::Error;
use std::time::Duration;
use tokio::time::sleep;
use std::io::{self, Write};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    // Takip Değişkenleri
    let mut last_event_id: i64 = -1;
    let mut r_was_ready = false;
    let mut last_mp = 0.0;

    println!("🚀 LoL Prototip - Tüm Şampiyonlar İçin Stabil Ulti Takibi Aktif!");

    loop {
        match services::lol::get_data().await {
            Ok(json) => {
                // 1. KARAKTER ADI BULMA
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

                // 2. CAN VE MANA HESAPLAMA
                let stats = &json["activePlayer"]["championStats"];
                let current_hp = stats["currentHealth"].as_f64().unwrap_or(0.0);
                let max_hp = stats["maxHealth"].as_f64().unwrap_or(1.0);
                let hp_pct = ((current_hp / max_hp) * 100.0) as u8;

                let current_mp = stats["resourceValue"].as_f64().unwrap_or(0.0);
                let max_mp = stats["resourceMax"].as_f64().unwrap_or(1.0);
                let mp_pct = ((current_mp / max_mp) * 100.0) as u8;

                // 3. ULTİ (R) DURUMU
                let r_ability = &json["activePlayer"]["abilities"]["R"];
                let r_cooldown = r_ability["cooldownRawValue"].as_f64().unwrap_or(0.0);
                let r_level = r_ability["abilityLevel"].as_u64().unwrap_or(0);
                
                let mut ulti_triggered = false;

                // Ulti öğrenilmiş ve bekleme süresi yoksa "Hazır" olarak işaretle
                if r_level > 0 && r_cooldown == 0.0 {
                    r_was_ready = true;
                }

                // --- ULTİ TETİKLEME KONTROLLERİ ---
                
                // Kontrol 1: Cooldown aniden başladıysa (Klasik yöntem)
                if r_was_ready && r_cooldown > 0.0 {
                    ulti_triggered = true;
                }

                // Kontrol 2: Mana aniden düştüyse (MF gibi channeling karakterler için emniyet kemeri)
                // 100ms içinde 90 birimden fazla mana harcanmışsa ve ulti hazırdıysa tetikle.
                if r_was_ready && (last_mp - current_mp) > 90.0 {
                    ulti_triggered = true;
                }

                // Kontrol 3: Event ID takibi (Sistem genelinde yeni bir olay olduysa)
                if let Some(events) = json["events"]["Events"].as_array() {
                    if let Some(last_event) = events.last() {
                        let current_event_id = last_event["EventID"].as_i64().unwrap_or(-1);
                        if current_event_id > last_event_id {
                            // Yeni bir olay varsa ve cooldown başlamışsa garantile
                            if r_was_ready && r_cooldown > 0.0 {
                                ulti_triggered = true;
                            }
                            last_event_id = current_event_id;
                        }
                    }
                }

                // --- SONUÇ VE EKRAN ÇIKTISI ---
                let mut ulti_status_text = "Beklemede";

                if ulti_triggered {
                    println!("\n🔥 {} ULTİ ATTI!", my_champion);
                    ulti_status_text = "!!! ATILDI !!!";
                    r_was_ready = false; // Resetle ki tekrar tekrar tetiklenmesin
                } else if r_was_ready {
                    ulti_status_text = "HAZIR";
                }

                last_mp = current_mp; // Bir sonraki döngü için manayı kaydet

                print!("\rŞampiyon: {:<12} | HP: %{:<3} | MP: %{:<3} | R: {:<12}", 
                       my_champion, hp_pct, mp_pct, ulti_status_text);
                io::stdout().flush().unwrap();

            }
            Err(_) => {
                print!("\r⚠️ Oyun verisi bekleniyor (Maça girin)...          ");
                io::stdout().flush().unwrap();
                r_was_ready = false;
            }
        }
        
        // 100ms döngü hızı
        sleep(Duration::from_millis(100)).await;
    }
}