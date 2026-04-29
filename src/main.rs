mod services;
use std::error::Error;
use std::time::Duration;
use tokio::time::sleep;
use std::io::{self, Write};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut last_event_id: i64 = -1; 
    let mut r_was_ready = false;

    println!("🚀 LoL Ulti Takip Sistemi Aktif!");

    loop {
        match services::lol::get_data().await {
            Ok(json) => {
                // 1. Karakter Adı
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

                // 2. Can ve Mana (Hızlı hesaplama)
                let stats = &json["activePlayer"]["championStats"];
                let hp_pct = (stats["currentHealth"].as_f64().unwrap_or(0.0) / stats["maxHealth"].as_f64().unwrap_or(1.0) * 100.0) as u8;
                let mp_pct = (stats["resourceValue"].as_f64().unwrap_or(0.0) / stats["resourceMax"].as_f64().unwrap_or(1.0) * 100.0) as u8;

                // 3. ULTİ TAKİBİ (YENİ MANTIK)
                let r_ability = &json["activePlayer"]["abilities"]["R"];
                let r_cooldown = r_ability["cooldownRawValue"].as_f64().unwrap_or(0.0);
                let r_level = r_ability["abilityLevel"].as_u64().unwrap_or(0);
                
                let mut ulti_display = "Beklemede";

                // Önce ultinin öğrenilip öğrenilmediğine ve hazır olup olmadığına bakıyoruz
                if r_level > 0 && r_cooldown == 0.0 {
                    r_was_ready = true;
                    ulti_display = "HAZIR";
                }

                // EĞER: Ulti hazırdıysa VE şu an cooldown > 0 ise -> ULTİ ATILDI!
                // (Bu mantık cooldown verisi 0.1 bile olsa yakalar)
                if r_was_ready && r_cooldown > 0.0 {
                    println!("\n🔥 {} ULTİ ATTI! (Sinyal Yakalandı)", my_champion);
                    ulti_display = "!!! ATILDI !!!";
                    r_was_ready = false; // Resetliyoruz
                }

                // EKSTRA GÜVENLİK: Event Listesi Takibi
                if let Some(events) = json["events"]["Events"].as_array() {
                    if let Some(last_event) = events.last() {
                        let current_event_id = last_event["EventID"].as_i64().unwrap_or(-1);
                        
                        // Eğer yeni bir event varsa ve biz hala r_was_ready=true isek bir şeyler ters gitmiş demektir.
                        // Bu kısım cooldown kaçarsa devreye giren emniyet kemeridir.
                        if current_event_id > last_event_id {
                            if r_was_ready && r_cooldown > 0.1 {
                                println!("\n⚡ [EVENT] Ulti kullanımı doğrulandı!");
                                r_was_ready = false;
                            }
                            last_event_id = current_event_id;
                        }
                    }
                }

                print!("\rŞampiyon: {:<12} | HP: %{:<3} | MP: %{:<3} | R: {:<12}", 
                       my_champion, hp_pct, mp_pct, ulti_display);
                io::stdout().flush().unwrap();
            }
            Err(_) => {
                print!("\r⚠️ Oyun bekleniyor...                         ");
                io::stdout().flush().unwrap();
                r_was_ready = false; // Oyun kapalıysa durumu sıfırla
            }
        }
        sleep(Duration::from_millis(100)).await;
    }
}