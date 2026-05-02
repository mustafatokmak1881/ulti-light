//! Maç içi **oyun durumu** olayları: **Q / W / E / R** kullanım kenarı, can / mana eşikleri.
//!
//! - **HTTPS (2999)** — `allgamedata` kısa aralıklı poll; Riot burada WebSocket sunmuyor.
//! - **LCU WebSocket** ayrı görevde (`main` içinde `select!`); maç yetenekleri yine bu JSON’dan türetilir.

use serde_json::Value;
use std::time::Duration;
use tokio::sync::mpsc;

const ALL_GAME_DATA: &str = "https://127.0.0.1:2999/liveclientdata/allgamedata";
const ABILITY_KEYS: [&str; 4] = ["Q", "W", "E", "R"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbilitySlot {
    Q,
    W,
    E,
    R,
}

impl AbilitySlot {
    fn from_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(Self::Q),
            1 => Some(Self::W),
            2 => Some(Self::E),
            3 => Some(Self::R),
            _ => None,
        }
    }

    pub fn as_char(self) -> char {
        match self {
            Self::Q => 'Q',
            Self::W => 'W',
            Self::E => 'E',
            Self::R => 'R',
        }
    }
}

#[derive(Debug, Clone)]
pub enum GameplayEvent {
    /// Yetenek CD 0 iken kullanım (CD > 0); R için ek olarak mana düşüşü / yeni oyun olayı ipucu.
    AbilityCast { slot: AbilitySlot },
    HpLow { pct: u8 },
    HpRecovered { pct: u8 },
    ManaLow { pct: u8 },
    ManaRecovered { pct: u8 },
}

#[derive(Default)]
struct GameMachine {
    /// `level > 0 && cooldown == 0` iken true; kullanım algılanınca false.
    slot_was_ready: [bool; 4],
    last_mp: f64,
    last_event_id: i64,
    first_sample: bool,
    hp_low: bool,
    mana_low: bool,
}

impl GameMachine {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn update(&mut self, json: &Value) -> Vec<GameplayEvent> {
        let mut out = Vec::new();

        let stats = &json["activePlayer"]["championStats"];
        let current_hp = stats["currentHealth"].as_f64().unwrap_or(0.0);
        let max_hp = stats["maxHealth"].as_f64().unwrap_or(1.0);
        let hp_pct = ((current_hp / max_hp) * 100.0).clamp(0.0, 100.0) as u8;

        let current_mp = stats["resourceValue"].as_f64().unwrap_or(0.0);
        let max_mp = stats["resourceMax"].as_f64().unwrap_or(1.0);
        let mp_pct = if max_mp > 0.0 {
            ((current_mp / max_mp) * 100.0).clamp(0.0, 100.0) as u8
        } else {
            100
        };

        let mut levels = [0u64; 4];
        let mut cds = [0.0f64; 4];

        for i in 0..4 {
            let ab = &json["activePlayer"]["abilities"][ABILITY_KEYS[i]];
            levels[i] = ab["abilityLevel"].as_u64().unwrap_or(0);
            cds[i] = ab["cooldownRawValue"].as_f64().unwrap_or(0.0);

            if levels[i] == 0 {
                self.slot_was_ready[i] = false;
            } else if cds[i] == 0.0 {
                self.slot_was_ready[i] = true;
            }
        }

        if self.first_sample {
            for i in 0..3 {
                if self.slot_was_ready[i] && cds[i] > 0.0 {
                    out.push(GameplayEvent::AbilityCast {
                        slot: AbilitySlot::from_index(i).unwrap(),
                    });
                    self.slot_was_ready[i] = false;
                }
            }

            let mut r_cast = false;
            if self.slot_was_ready[3] && cds[3] > 0.0 {
                r_cast = true;
            }
            if self.slot_was_ready[3] && (self.last_mp - current_mp) > 90.0 {
                r_cast = true;
            }

            if let Some(events) = json["events"]["Events"].as_array() {
                if let Some(last_event) = events.last() {
                    let current_event_id = last_event["EventID"].as_i64().unwrap_or(-1);
                    if current_event_id > self.last_event_id {
                        if self.slot_was_ready[3] && cds[3] > 0.0 {
                            r_cast = true;
                        }
                        self.last_event_id = current_event_id;
                    }
                }
            }

            if r_cast {
                out.push(GameplayEvent::AbilityCast {
                    slot: AbilitySlot::R,
                });
                self.slot_was_ready[3] = false;
            }
        }

        self.last_mp = current_mp;
        self.first_sample = true;

        let low_hp = low_hp_pct();
        let low_mana = low_mana_pct();
        let hp_recover = low_hp.saturating_add(5);
        let mana_recover = low_mana.saturating_add(5);

        if hp_pct <= low_hp && !self.hp_low {
            self.hp_low = true;
            out.push(GameplayEvent::HpLow { pct: hp_pct });
        } else if hp_pct > hp_recover && self.hp_low {
            self.hp_low = false;
            out.push(GameplayEvent::HpRecovered { pct: hp_pct });
        }

        if mp_pct <= low_mana && !self.mana_low {
            self.mana_low = true;
            out.push(GameplayEvent::ManaLow { pct: mp_pct });
        } else if mp_pct > mana_recover && self.mana_low {
            self.mana_low = false;
            out.push(GameplayEvent::ManaRecovered { pct: mp_pct });
        }

        out
    }
}

fn low_hp_pct() -> u8 {
    std::env::var("ULTI_LIGHT_LOW_HP_PCT")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n <= 100)
        .unwrap_or(30)
}

fn low_mana_pct() -> u8 {
    std::env::var("ULTI_LIGHT_LOW_MANA_PCT")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n <= 100)
        .unwrap_or(25)
}

fn poll_ms() -> u64 {
    std::env::var("ULTI_LIGHT_GAME_POLL_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (8..=200).contains(&n))
        .unwrap_or(32)
}

fn http_client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .pool_max_idle_per_host(1)
        .build()
}

/// Maç verisi yokken sessiz; maçtayken `GameplayEvent` üretir.
pub fn spawn_gameplay_event_feed() -> mpsc::Receiver<GameplayEvent> {
    let (tx, rx) = mpsc::channel(256);
    tokio::spawn(async move {
        let Ok(client) = http_client() else {
            return;
        };
        let mut machine = GameMachine::default();
        let mut interval = tokio::time::interval(Duration::from_millis(poll_ms()));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            interval.tick().await;
            let resp = client.get(ALL_GAME_DATA).send().await;
            let json = match resp {
                Ok(r) if r.status().is_success() => match r.json::<Value>().await {
                    Ok(v) => Some(v),
                    Err(_) => None,
                },
                _ => None,
            };

            let Some(ref doc) = json else {
                machine.reset();
                continue;
            };

            let events = machine.update(doc);
            for ev in events {
                if tx.send(ev).await.is_err() {
                    return;
                }
            }
        }
    });
    rx
}
