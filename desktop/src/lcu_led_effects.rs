//! LCU kilometre taşları → NPX satırları (şampiyon kimliğine göre vurgu renkleri).

use crate::effect_log::EffectSpan;
use crate::led::Milestone;
use crate::led_preempt::take_led_generation;
use crate::serial_link::AutoSerialPort;

/// Riot `championId` → strip vurgusu (bilinmeyenler için altın ton).
fn champion_accent_rgb(id: u64) -> (u8, u8, u8) {
    match id {
        103 => (255, 120, 200),  // Ahri
        157 => (80, 200, 255),   // Yasuo
        777 => (220, 80, 90),    // Yone
        238 => (140, 40, 200),   // Zed
        64 => (255, 190, 60),    // Lee Sin
        11 => (40, 230, 110),    // Master Yi — yeşilimsi wuju / alpha vurgusu
        21 => (255, 80, 120),    // Miss Fortune
        222 => (255, 60, 180),   // Jinx
        412 => (40, 200, 100),   // Thresh
        99 => (200, 220, 255),   // Lux
        81 => (120, 200, 255),   // Ezreal
        145 => (180, 60, 255),   // Kai'Sa
        147 => (255, 160, 220),  // Seraphine
        234 => (50, 200, 130),   // Viego
        875 => (255, 140, 80),   // Sett
        266 => (200, 40, 60),    // Aatrox
        84 => (200, 40, 80),     // Akali
        142 => (255, 220, 60),   // Ziggs
        51 => (80, 200, 255),    // Corki
        18 => (255, 200, 100),   // Tristana
        67 => (100, 255, 120),   // Vayne (night green)
        114 => (180, 255, 100),  // Fiora
        39 => (255, 200, 240),   // Kennen
        _ => (255, 200, 90),     // genel kilit / bilinmeyen
    }
}

pub fn send_milestone_led(serial: &AutoSerialPort, ms: &Milestone) {
    match ms {
        Milestone::LeagueClientReady => {
            let _span = EffectSpan::begin("lcu_league_client_ready");
            // İstemci hazır: kısa mavi-cyan nabız
            let _ = take_led_generation(serial);
            let _ = serial.send_line("NPX:FLASH:40,160,255,220,70,70,2");
            let _ = serial.send_line("NPX:FLASH:20,100,200,200,50,50,2");
            let _ = serial.send_line("NPX:CLEAR");
        }
        Milestone::LobbyOrQueueWaiting { .. } => {
            let _span = EffectSpan::begin("lcu_lobby_or_queue_waiting");
            // Lobi / kuyruk: sıcak amber — dönüş yok (CHASE kaldırıldı).
            let _ = take_led_generation(serial);
            let _ = serial.send_line("NPX:FLASH:255,160,40,230,32,28,2");
            let _ = serial.send_line("NPX:CLEAR");
        }
        Milestone::ChampSelectEntered => {
            let _span = EffectSpan::begin("lcu_champ_select_entered");
            // Pick ekranı: mor-lavanta — dönüş yok.
            let _ = take_led_generation(serial);
            let _ = serial.send_line("NPX:FLASH:160,100,255,210,38,32,2");
            let _ = serial.send_line("NPX:CLEAR");
        }
        Milestone::ChampionLocked { champion_id } => {
            let _span = EffectSpan::begin("lcu_champion_locked");
            let _ = take_led_generation(serial);
            let (r, g, b) = champion_accent_rgb(*champion_id);
            let _ = serial.send_line(&format!(
                "NPX:FLASH:{r},{g},{b},245,55,55,3"
            ));
            let _ = serial.send_line(&format!(
                "NPX:FLASH:{r},{g},{b},235,40,36,2"
            ));
            let _ = serial.send_line("NPX:CLEAR");
        }
        Milestone::ExitedMatchToClient { .. } => {
            let _span = EffectSpan::begin("lcu_exited_match_to_client");
            // Maçtan çıkıp istemci / lobi: sakin teal–beyaz “eve dönüş”
            let _ = take_led_generation(serial);
            let _ = serial.send_line("NPX:FLASH:50,190,215,215,36,32,2");
            let _ = serial.send_line("NPX:FLASH:210,235,255,195,45,50,2");
            let _ = serial.send_line("NPX:SOLID:30,120,150,120,180");
            let _ = serial.send_line("NPX:CLEAR");
        }
        Milestone::MatchOutcome { won } => {
            let _span = EffectSpan::begin("lcu_match_outcome");
            let _ = take_led_generation(serial);
            if *won {
                let _ = serial.send_line("NPX:SOLID:30,255,95,255,180");
                let _ = serial.send_line("NPX:FLASH:255,245,80,245,38,34,4");
                let _ = serial.send_line("NPX:FLASH:70,255,130,240,32,28,2");
                let _ = serial.send_line("NPX:FLASH:240,255,255,230,48,40,3");
                let _ = serial.send_line("NPX:SOLID:40,200,100,200,420");
            } else {
                let _ = serial.send_line("NPX:SOLID:90,40,120,245,220");
                let _ = serial.send_line("NPX:FLASH:140,80,200,200,95,95,2");
                let _ = serial.send_line("NPX:FLASH:60,55,110,175,40,36,2");
                let _ = serial.send_line("NPX:FLASH:40,50,95,150,120,130,2");
                let _ = serial.send_line("NPX:SOLID:15,25,55,95,650");
            }
            let _ = serial.send_line("NPX:CLEAR");
        }
    }
}
