mod serial_link;
mod services;

use serial_link::{
    ascii_snippet, AutoSerialPort, WIRE_ACK_BASE, WIRE_BIT_E, WIRE_BIT_Q, WIRE_BIT_R,
};
use std::error::Error;
use std::io::{self, Write};
use std::time::Duration;
use tokio::time::sleep;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut last_event_id: i64 = -1;
    let mut r_was_ready = false;
    let mut e_was_ready = false;
    let mut q_was_ready = false;
    let mut last_mp = 0.0;

    let esp = AutoSerialPort::start();

    println!(
        "LoL→ESP tek bayt bayrak: R=0x{:02X} E=0x{:02X} Q=0x{:02X} (OR); onay ESP 0x{:02X}|flags+LF.",
        WIRE_BIT_R,
        WIRE_BIT_E,
        WIRE_BIT_Q,
        WIRE_ACK_BASE
    );

    // --- TEST kolaylığı (ESP LED): Sadece ulti değil, her can yüzdesi değişiminde de efekt görmek için
    // şu satırın ve döngü içindeki `TEST: HP değişimi` bloğunun yorumunu birlikte kaldırın.
    // let mut last_hp_pct_for_test: Option<u8> = None;

    loop {
        match services::lol::get_data().await {
            Ok(json) => {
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

                let stats = &json["activePlayer"]["championStats"];
                let current_hp = stats["currentHealth"].as_f64().unwrap_or(0.0);
                let max_hp = stats["maxHealth"].as_f64().unwrap_or(1.0);
                let hp_pct = ((current_hp / max_hp) * 100.0) as u8;

                let current_mp = stats["resourceValue"].as_f64().unwrap_or(0.0);
                let max_mp = stats["resourceMax"].as_f64().unwrap_or(1.0);
                let mp_pct = ((current_mp / max_mp) * 100.0) as u8;

                let r_ability = &json["activePlayer"]["abilities"]["R"];
                let r_cooldown = r_ability["cooldownRawValue"].as_f64().unwrap_or(0.0);
                let r_level = r_ability["abilityLevel"].as_u64().unwrap_or(0);

                let e_ability = &json["activePlayer"]["abilities"]["E"];
                let e_cooldown = e_ability["cooldownRawValue"].as_f64().unwrap_or(0.0);
                let e_level = e_ability["abilityLevel"].as_u64().unwrap_or(0);

                let q_ability = &json["activePlayer"]["abilities"]["Q"];
                let q_cooldown = q_ability["cooldownRawValue"].as_f64().unwrap_or(0.0);
                let q_level = q_ability["abilityLevel"].as_u64().unwrap_or(0);

                let mut ulti_triggered = false;

                if r_level > 0 && r_cooldown == 0.0 {
                    r_was_ready = true;
                }

                if r_was_ready && r_cooldown > 0.0 {
                    ulti_triggered = true;
                }

                if r_was_ready && (last_mp - current_mp) > 90.0 {
                    ulti_triggered = true;
                }

                if let Some(events) = json["events"]["Events"].as_array() {
                    if let Some(last_event) = events.last() {
                        let current_event_id = last_event["EventID"].as_i64().unwrap_or(-1);
                        if current_event_id > last_event_id {
                            if r_was_ready && r_cooldown > 0.0 {
                                ulti_triggered = true;
                            }
                            last_event_id = current_event_id;
                        }
                    }
                }

                let mut e_cast = false;
                if e_level > 0 && e_cooldown == 0.0 {
                    e_was_ready = true;
                }
                if e_was_ready && e_cooldown > 0.0 {
                    e_cast = true;
                }

                let mut q_cast = false;
                if q_level > 0 && q_cooldown == 0.0 {
                    q_was_ready = true;
                }
                if q_was_ready && q_cooldown > 0.0 {
                    q_cast = true;
                }

                let r_token = if ulti_triggered {
                    "CAST"
                } else if r_level == 0 {
                    "LOCK"
                } else if r_cooldown > 0.0 {
                    "CD"
                } else {
                    "READY"
                };

                let champ_s = ascii_snippet(my_champion, 24);
                let stat_line = format!("STAT:{champ_s}:{hp_pct}:{mp_pct}:{r_token}");
                let _ = esp.send_line(&stat_line);

                // TEST: HP değişimi → ESP'ye bayrak (ör. sadece R biti). Üstteki `last_hp_pct_for_test` ile açın.
                // if last_hp_pct_for_test != Some(hp_pct) {
                //     last_hp_pct_for_test = Some(hp_pct);
                //     let _ = esp.send_bytes(&[WIRE_BIT_R, b'\n']);
                // }

                let mut ulti_status_text = "Beklemede";

                let mut wire: u8 = 0;
                if ulti_triggered {
                    wire |= WIRE_BIT_R;
                    r_was_ready = false;
                }
                if e_cast {
                    wire |= WIRE_BIT_E;
                    e_was_ready = false;
                }
                if q_cast {
                    wire |= WIRE_BIT_Q;
                    q_was_ready = false;
                }

                if wire != 0 {
                    println!("\n@0x{:02X} {}", wire, my_champion);
                    if !esp.send_bytes(&[wire, b'\n']) {
                        eprintln!("0x{:02X} seriye yazılamadı (ESP yok/kopuk).", wire);
                    }
                    ulti_status_text = "!!! ATILDI !!!";
                } else if r_was_ready {
                    ulti_status_text = "HAZIR";
                }

                last_mp = current_mp;

                print!(
                    "\rŞampiyon: {:<12} | HP: %{:<3} | MP: %{:<3} | R: {:<12}",
                    my_champion, hp_pct, mp_pct, ulti_status_text
                );
                io::stdout().flush().unwrap();
            }
            Err(_) => {
                print!("\rOyun verisi bekleniyor (Maça girin)...          ");
                io::stdout().flush().unwrap();
                r_was_ready = false;
                e_was_ready = false;
                q_was_ready = false;
            }
        }

        sleep(Duration::from_millis(100)).await;
    }
}
