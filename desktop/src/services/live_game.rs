//! Maç içi **oyun durumu** olayları: **Q / W / E / R** kullanım kenarı, can / mana eşikleri.
//!
//! - **HTTPS (2999)** — `allgamedata` kısa aralıklı poll; Riot burada WebSocket sunmuyor.
//! - **LCU WebSocket** ayrı görevde (`main` içinde `select!`); maç yetenekleri yine bu JSON’dan türetilir.
//!
//! Yetenek tespiti: CD **~0 → anlamlı pozitif**, **sıçrama** kuralları, iç içe JSON’daki CD alanları,
//! **Q / W / E** için gevşek sıçrama + **CD ~0 iken** diğer slotların CD’si artmadan **mana düşümü** ipucu (R hariç; R ayrı ult ipuçları).

use serde_json::Value;
use std::time::Duration;
use tokio::sync::mpsc;

const ALL_GAME_DATA: &str = "https://127.0.0.1:2999/liveclientdata/allgamedata";
const ABILITY_KEYS: [&str; 4] = ["Q", "W", "E", "R"];
/// “Hazır” kabulü (API float + bir tick gecikme).
const CD_EPS: f64 = 0.08;
/// Önceki CD küçükken, bir karede büyük artış = kullanım (0 okuması kaçtıysa).
const CD_SPIKE_PREV_MAX: f64 = 0.35;
const CD_SPIKE_DELTA_MIN: f64 = 0.55;
const CD_SPIKE_NOW_MIN: f64 = 0.45;
/// Q/W/E: CD bir karede küçük artışla gelir (API gecikmesi); R’de genel `CD_SPIKE_*` + ult kuralları.
const QWE_SPIKE_PREV_MAX: f64 = 1.6;
const QWE_SPIKE_DELTA_MIN: f64 = 0.18;
const QWE_SPIKE_NOW_MIN: f64 = 0.28;
/// Q/W/E: API CD ~0 iken mana düşümü (diğer slotların CD’si bu tick’te sıçramadan).
const QWE_MANA_DROP_MIN: f64 = 38.0;
const QWE_MANA_DROP_MAX: f64 = 118.0;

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

    /// ESP kablo protokolü: bit0=R, bit1=E, bit2=Q, bit3=W (`hardwareside` ile aynı).
    pub fn wire_flag(self) -> u8 {
        match self {
            Self::R => 1 << 0,
            Self::E => 1 << 1,
            Self::Q => 1 << 2,
            Self::W => 1 << 3,
        }
    }
}

#[derive(Debug, Clone)]
pub enum GameplayEvent {
    AbilityCast { slot: AbilitySlot },
    HpLow { pct: u8 },
    HpRecovered { pct: u8 },
    ManaLow { pct: u8 },
    ManaRecovered { pct: u8 },
}

#[derive(Default)]
struct GameMachine {
    last_cd: [f64; 4],
    cd_warmed_up: bool,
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
            if let Some(ab) = ability_ref(json, ABILITY_KEYS[i]) {
                levels[i] = ability_level(ab);
                cds[i] = ability_cooldown(ab);
            } else {
                levels[i] = 0;
                cds[i] = 0.0;
            }
        }

        if !self.cd_warmed_up {
            self.last_cd = cds;
            self.cd_warmed_up = true;
        } else if self.first_sample {
            let mut event_r_hint = false;
            if let Some(events) = json["events"]["Events"].as_array() {
                if let Some(last_event) = events.last() {
                    let current_event_id = last_event["EventID"].as_i64().unwrap_or(-1);
                    if current_event_id > self.last_event_id {
                        let pr = self.last_cd[3];
                        let nr = cds[3];
                        if levels[3] > 0 && pr <= CD_EPS && nr > CD_EPS {
                            event_r_hint = true;
                        }
                        self.last_event_id = current_event_id;
                    }
                }
            }

            let dmp = (self.last_mp - current_mp).max(0.0);

            for i in 0..4 {
                if levels[i] == 0 {
                    self.last_cd[i] = cds[i];
                    continue;
                }

                let prev = self.last_cd[i];
                let now = cds[i];

                let edge = prev <= CD_EPS && now > CD_EPS;
                let spike = prev <= CD_SPIKE_PREV_MAX
                    && (now - prev) >= CD_SPIKE_DELTA_MIN
                    && now >= CD_SPIKE_NOW_MIN;

                let spike_qwe = i <= 2
                    && prev <= QWE_SPIKE_PREV_MAX
                    && (now - prev) >= QWE_SPIKE_DELTA_MIN
                    && now >= QWE_SPIKE_NOW_MIN;

                let mut fire = edge || spike || spike_qwe;

                if i <= 2 && levels[i] > 0 {
                    let stable = match i {
                        0 => {
                            cds[1] <= self.last_cd[1] + 0.04
                                && cds[2] <= self.last_cd[2] + 0.04
                                && cds[3] <= self.last_cd[3] + 0.04
                        }
                        1 => {
                            cds[0] <= self.last_cd[0] + 0.04
                                && cds[2] <= self.last_cd[2] + 0.04
                                && cds[3] <= self.last_cd[3] + 0.04
                        }
                        2 => {
                            cds[0] <= self.last_cd[0] + 0.04
                                && cds[1] <= self.last_cd[1] + 0.04
                                && cds[3] <= self.last_cd[3] + 0.04
                        }
                        _ => false,
                    };
                    let qwe_mana = prev <= CD_EPS * 1.5
                        && now <= 0.22
                        && dmp >= QWE_MANA_DROP_MIN
                        && dmp <= QWE_MANA_DROP_MAX
                        && stable;
                    fire |= qwe_mana;
                }

                if i == 3 && levels[3] > 0 {
                    let pr = self.last_cd[3];
                    if pr <= CD_EPS && (self.last_mp - current_mp) > 90.0 {
                        fire = true;
                    }
                    fire |= event_r_hint;
                }

                if fire {
                    out.push(GameplayEvent::AbilityCast {
                        slot: AbilitySlot::from_index(i).unwrap(),
                    });
                }
            }

            self.last_cd = cds;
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

fn json_as_f64(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_i64().map(|i| i as f64))
        .or_else(|| v.as_u64().map(|u| u as f64))
}

fn ability_ref<'a>(json: &'a Value, slot: &str) -> Option<&'a Value> {
    let m = json
        .get("activePlayer")?
        .get("abilities")?
        .as_object()?;
    m.get(slot)
        .or_else(|| m.get(&slot.to_ascii_lowercase()))
}

fn ability_level(ab: &Value) -> u64 {
    if let Some(u) = ab.get("abilityLevel").and_then(|v| v.as_u64()) {
        return u;
    }
    ab.get("abilityLevel")
        .and_then(json_as_f64)
        .map(|x| x.round().clamp(0.0, 6.0) as u64)
        .unwrap_or(0)
}

/// Tüm olası CD alanlarından **kalan süre** için en güvenilir büyük değer.
fn ability_cooldown(ab: &Value) -> f64 {
    let mut best = 0.0f64;
    let explicit = [
        "cooldownRawValue",
        "cooldown",
        "cooldownRemaining",
        "remainingCooldown",
        "timeRemaining",
    ];
    for k in explicit {
        if let Some(n) = ab.get(k).and_then(json_as_f64) {
            if n.is_finite() && n > best {
                best = n;
            }
        }
    }
    if let Some(obj) = ab.as_object() {
        for (k, v) in obj {
            let kl = k.to_ascii_lowercase();
            if kl.contains("cooldown") || kl == "timeremaining" {
                if let Some(n) = json_as_f64(v) {
                    if n.is_finite() && n < 900.0 && n > best {
                        best = n;
                    }
                }
            }
            if let Some(inner) = v.as_object() {
                for (k2, v2) in inner {
                    let k2l = k2.to_ascii_lowercase();
                    if k2l.contains("cool")
                        || k2l.contains("remain")
                        || k2l.contains("timer")
                    {
                        if let Some(n) = json_as_f64(v2) {
                            if n.is_finite() && n < 900.0 && n > best {
                                best = n;
                            }
                        }
                    }
                }
            }
        }
    }
    if best.is_finite() {
        best.max(0.0).min(900.0)
    } else {
        0.0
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
        .unwrap_or(12)
}

fn http_client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .pool_max_idle_per_host(1)
        .build()
}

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
