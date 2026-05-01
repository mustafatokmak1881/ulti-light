mod serial_link;
mod services;

use serial_link::{
    ascii_snippet, AutoSerialPort, WIRE_ACK_BASE, WIRE_BIT_E, WIRE_BIT_Q, WIRE_BIT_R,
    WIRE_BIT_W,
};
use services::lol::{ability_remaining_sec, skill_just_cast, ABILITY_CD_READY};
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
    let mut w_was_ready = false;
    let mut r_prev_cd = 0.0f64;
    let mut e_prev_cd = 0.0f64;
    let mut q_prev_cd = 0.0f64;
    let mut w_prev_cd = 0.0f64;
    let mut prev_cd_initialized = false;
    let mut last_mp = 0.0;

    let esp = AutoSerialPort::start();

    println!(
        "LoL→ESP tek bayt bayrak: R=0x{:02X} E=0x{:02X} Q=0x{:02X} W=0x{:02X} (OR); onay ESP 0x{:02X}|flags+LF.",
        WIRE_BIT_R,
        WIRE_BIT_E,
        WIRE_BIT_Q,
        WIRE_BIT_W,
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
                let r_cooldown = ability_remaining_sec(r_ability);
                let r_level = r_ability["abilityLevel"].as_u64().unwrap_or(0);

                let e_ability = &json["activePlayer"]["abilities"]["E"];
                let e_cooldown = ability_remaining_sec(e_ability);
                let e_level = e_ability["abilityLevel"].as_u64().unwrap_or(0);

                let q_ability = &json["activePlayer"]["abilities"]["Q"];
                let q_cooldown = ability_remaining_sec(q_ability);
                let q_level = q_ability["abilityLevel"].as_u64().unwrap_or(0);

                let w_ability = &json["activePlayer"]["abilities"]["W"];
                let w_cooldown = ability_remaining_sec(w_ability);
                let w_level = w_ability["abilityLevel"].as_u64().unwrap_or(0);

                if !prev_cd_initialized {
                    r_prev_cd = r_cooldown;
                    e_prev_cd = e_cooldown;
                    q_prev_cd = q_cooldown;
                    w_prev_cd = w_cooldown;
                    prev_cd_initialized = true;
                }

                let mut ulti_triggered = false;

                if r_level > 0 && r_cooldown < ABILITY_CD_READY {
                    r_was_ready = true;
                }

                if r_was_ready && r_cooldown > ABILITY_CD_READY {
                    ulti_triggered = true;
                }

                if r_prev_cd < ABILITY_CD_READY && r_cooldown > ABILITY_CD_READY && r_level > 0 {
                    ulti_triggered = true;
                }

                if r_was_ready && (last_mp - current_mp) > 90.0 {
                    ulti_triggered = true;
                }

                // Yeni oyun olayları: sadece `.last()` güvenilir değil (sıra / birden fazla yeni id).
                if let Some(events) = json["events"]["Events"].as_array() {
                    if let Some(max_id) = events
                        .iter()
                        .filter_map(|e| e.get("EventID").and_then(|v| v.as_i64()))
                        .max()
                    {
                        if max_id > last_event_id {
                            if r_was_ready && r_cooldown > ABILITY_CD_READY {
                                ulti_triggered = true;
                            }
                            last_event_id = max_id;
                        }
                    }
                }

                let e_cast = skill_just_cast(e_level, e_prev_cd, e_cooldown, &mut e_was_ready);
                let q_cast = skill_just_cast(q_level, q_prev_cd, q_cooldown, &mut q_was_ready);
                let w_cast = skill_just_cast(w_level, w_prev_cd, w_cooldown, &mut w_was_ready);

                let r_token = if ulti_triggered {
                    "CAST"
                } else if r_level == 0 {
                    "LOCK"
                } else if r_cooldown > ABILITY_CD_READY {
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
                }
                if q_cast {
                    wire |= WIRE_BIT_Q;
                }
                if w_cast {
                    wire |= WIRE_BIT_W;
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
                r_prev_cd = r_cooldown;
                e_prev_cd = e_cooldown;
                q_prev_cd = q_cooldown;
                w_prev_cd = w_cooldown;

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
                w_was_ready = false;
                prev_cd_initialized = false;
            }
        }

        sleep(Duration::from_millis(100)).await;
    }
}
