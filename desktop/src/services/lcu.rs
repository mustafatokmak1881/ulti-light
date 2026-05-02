//! League Client Update (LCU): `wss://127.0.0.1:{port}` üzerinde WAMP **`OnJsonApiEvent`** (tam akış).
//!
//! # LCU WebSocket ile hangi bilgilere erişebilirsin?
//!
//! Her olayda **`uri`** (hangi REST kaynağı değişti) + **`event_type`** (Create / Update / Delete) + **`data`** (yeni JSON) gelir. Örnek **yaygın** URI grupları (LCU Explorer / topluluk dokümantasyonu ile keşfedilir; Riot resmî listesi sabit değildir):
//!
//! | Alan | Örnek URI | Özet |
//! |------|-----------|------|
//! | Oyun akışı | `/lol-gameflow/v1/session` | Faz: Lobby, Matchmaking, ChampSelect, GameStart, InProgress, EndOfGame, … |
//! | Lobi | `/lol-lobby/v2/lobby`, `/lol-lobby/v2/party` | Kuyruk, parti, davet |
//! | Şamp seçimi | `/lol-champ-select/v1/session`, `.../summoners`, `.../pin-bans` | Pick/ban, takımlar, rünler |
//! | Çağırıcı | `/lol-summoner/v1/current-summoner` | Profil özeti |
//! | Sohbet | `/lol-chat/v1/conversations`, `.../me` | Konuşmalar |
//! | Koleksiyon | `/lol-collections/v1/inventories/...` | Kostüm / şamp envanteri |
//! | Dereceli | `/lol-ranked/v1/...` (oturuma göre) | Lig bilgisi |
//! | İstemci | `/riotclient/...` | Patch, yaşam döngüsü |
//!
//! **Ne yok:** Maç içi **can, Q/W/E/R cooldown, minimap** gibi veriler **LCU’da yok**; bunlar ayrı süreçteki **Live Client (2999)** tarafındadır. Bu yüzden bu modül yalnızca **istemci (lobi + akış)** olaylarını verir.
//!
//! Tam `OnJsonApiEvent` trafiği yüksektir; `mpsc` tamponu dolunca gönderici görev bekleyebilir.

pub use league_link::LcuEvent;

use std::time::Duration;
use tokio::sync::mpsc;

use league_link::{authenticate, ws_connect};

const AUTH_POLL_MS: u64 = 2_000;
const AUTH_TIMEOUT_SECS: u64 = 120;
const RECONNECT_AFTER_WS: Duration = Duration::from_secs(1);
const RECONNECT_AFTER_AUTH_FAIL: Duration = Duration::from_secs(3);
/// Tam akış için kanal derinliği (yüksek hacim).
const EVENT_BUFFER: usize = 4_096;

/// LCU’ya bağlanır, **`OnJsonApiEvent`** ile **tüm** JSON API olaylarını `mpsc` ile iletir. Bağlantı koptuğunda yeniden dener.
pub fn spawn_lcu_event_feed() -> mpsc::Receiver<LcuEvent> {
    let (tx, rx) = mpsc::channel(EVENT_BUFFER);
    tokio::spawn(async move {
        loop {
            let creds = match authenticate(AUTH_POLL_MS, AUTH_TIMEOUT_SECS).await {
                Ok(c) => c,
                Err(_) => {
                    eprintln!("[LCU] istemci yok veya zaman aşımı; {} sn sonra tekrar…", RECONNECT_AFTER_AUTH_FAIL.as_secs());
                    tokio::time::sleep(RECONNECT_AFTER_AUTH_FAIL).await;
                    continue;
                }
            };

            let mut stream = match ws_connect(&creds, EVENT_BUFFER).await {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("[LCU] WebSocket açılamadı: {e:?}");
                    tokio::time::sleep(RECONNECT_AFTER_WS).await;
                    continue;
                }
            };

            eprintln!(
                "[LCU] tam OnJsonApiEvent akışı (port {})",
                creds.port
            );

            while let Some(ev) = stream.recv().await {
                if tx.send(ev).await.is_err() {
                    return;
                }
            }

            eprintln!("[LCU] akış kapandı; yeniden bağlanılıyor…");
            tokio::time::sleep(RECONNECT_AFTER_WS).await;
        }
    });
    rx
}
