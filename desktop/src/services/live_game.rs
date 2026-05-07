//! Maç içi olaylar: **Q/W/E/R**, **oto atış (fiziksel hasar sayacı)**, can / mana eşikleri (`allgamedata`).
//!
//! - **HTTPS 2999** — kısa aralıklı poll (bu API için resmi WebSocket yok).
//! - Yetenek: CD sıfıra yakınken artış, “sıçrama” eşikleri, iç içe JSON’dan CD okuma; Q/W/E için ek sıçrama
//!   ve (CD hâlâ ~0 görünürken) diğer slotlar sabitken **mana düşümü** ipucu (`QWE_MANA_CD_NOW_MAX` gecikmeli API için gevşek).
//!   Master Yi **E (Wuju)** için ek CD sıçrama + mana bandı (Live Client CD kenarını kaçırma). R için ayrıca olay listesi + mana ipucu.
//! - **Oto atış:** `championStats` içinde `physicalDamageDealt` / `physicalDamageDealtToChampions` (varsa) artışı;
//!   aynı tick’te yetenek algısı yoksa ve debounce geçtiyse olay üretilir (API’de alan yoksa sessiz kalır).
//! - Q/W/E ve R için **mana düşümü** ipuçları yalnızca `resourceType == MANA` iken kullanılır; Yasuo (WIND/flow)
//!   gibi kaynaklarda `resourceValue` oynayınca yanlış yetenek + “ateşte LED yok” (yetenek sanılıp AA kesilir) oluşmaz.

use serde_json::Value;
use std::time::{Duration, Instant};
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
/// Q/W/E mana ipucunda “diğer slot CD’si bu tick’te sıçramadı” toleransı (saniye).
const OTHER_SLOT_CD_STABLE_EPS: f64 = 0.04;
/// Q/W/E mana ipucu: API’de CD hâlâ çok küçük kabulü (Live Client bazen bir tick geciktirir).
const QWE_MANA_CD_NOW_MAX: f64 = 0.55;
/// E slotu için mana ipucu alt sınırı (Q/W’den düşük maliyetli E’ler; örn. Master Yi Wuju ~50).
const QWE_MANA_DROP_MIN_E_SLOT: f64 = 18.0;
/// R: ulti ile birlikte görülen tipik tek tick mana düşümü alt sınırı.
const R_MANA_DROP_MIN: f64 = 90.0;

const AA_DAMAGE_STAT_KEYS: [&str; 2] =
    ["physicalDamageDealt", "physicalDamageDealtToChampions"];
/// Tek poll’da “fiziksel hasar arttı” eşiği (gürültü / kayan nokta).
const AA_DAMAGE_DELTA_MIN: f64 = 2.5;
/// Aynı tick’te birleşen çok büyük sıçramaları atış sayma (yetenek burst vb.).
const AA_DAMAGE_DELTA_MAX: f64 = 900.0;
/// Ardışık oto-atış LED’leri arası minimum süre.
const AA_DEBOUNCE: Duration = Duration::from_millis(170);
/// Aynı skill için tekrar LED tetiklerini filtrele.
const ABILITY_DEBOUNCE: Duration = Duration::from_millis(120);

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
    AbilityCast { slot: AbilitySlot },
    /// Sağ tık / oto atış ipucu (fiziksel hasar sayacı); ESP’ye `A` satırı gider.
    BasicAttack,
    Died,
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
    dead: bool,
    mana_low: bool,
    /// `physicalDamageDealt*` en yüksek değeri (yoksa `None` = oto atış devre dışı).
    last_physical_damage: Option<f64>,
    last_basic_attack_led: Option<Instant>,
    last_ability_led: [Option<Instant>; 4],
}

impl GameMachine {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn update(&mut self, json: &Value) -> Vec<GameplayEvent> {
        let mut out = Vec::new();
        let (hp_pct, mp_pct, current_mp) = read_hp_mp_pct(json);
        let (levels, cds) = read_ability_levels_cds(json);

        if !self.cd_warmed_up {
            self.last_cd = cds;
            self.cd_warmed_up = true;
        } else if self.first_sample {
            self.detect_ability_casts(json, levels, cds, current_mp, &mut out);
            let ability_fired = out
                .iter()
                .any(|e| matches!(e, GameplayEvent::AbilityCast { .. }));
            if !ability_fired {
                self.detect_basic_attack_damage(json, &mut out);
            }
            self.last_cd = cds;
        }

        self.last_mp = current_mp;
        self.first_sample = true;
        push_hp_mana_threshold_events(self, hp_pct, mp_pct, &mut out);
        out
    }

    fn detect_ability_casts(
        &mut self,
        json: &Value,
        levels: [u64; 4],
        cds: [f64; 4],
        current_mp: f64,
        out: &mut Vec<GameplayEvent>,
    ) {
        let resource_type = json["activePlayer"]["championStats"]["resourceType"]
            .as_str()
            .unwrap_or("");
        let use_mana_drop_hints = resource_type.eq_ignore_ascii_case("mana");

        let r_from_events = r_edge_hint_from_event_feed(json, self, &levels, &cds);
        let mana_lost = (self.last_mp - current_mp).max(0.0);

        for i in 0..4 {
            if levels[i] == 0 {
                self.last_cd[i] = cds[i];
                continue;
            }

            let prev = self.last_cd[i];
            let now = cds[i];

            let edge_ready_to_cd = prev <= CD_EPS && now > CD_EPS;
            let spike_generic = prev <= CD_SPIKE_PREV_MAX
                && (now - prev) >= CD_SPIKE_DELTA_MIN
                && now >= CD_SPIKE_NOW_MIN;
            let spike_qwe = i <= 2
                && prev <= QWE_SPIKE_PREV_MAX
                && (now - prev) >= QWE_SPIKE_DELTA_MIN
                && now >= QWE_SPIKE_NOW_MIN;

            let mut fire = edge_ready_to_cd || spike_generic || spike_qwe;

            if i <= 2 && levels[i] > 0 && use_mana_drop_hints {
                let mana_min = if i == 2 {
                    QWE_MANA_DROP_MIN_E_SLOT
                } else {
                    QWE_MANA_DROP_MIN
                };
                let qwe_mana_hint = prev <= CD_EPS * 1.5
                    && now <= QWE_MANA_CD_NOW_MAX
                    && mana_lost >= mana_min
                    && mana_lost <= QWE_MANA_DROP_MAX
                    && other_slots_stable_for_qwe(i, &self.last_cd, &cds);
                fire |= qwe_mana_hint;
            }

            // Master Yi E (Wuju): API bazen CD’yi 0’da tutup bir sonraki karede yükseltir; kenarı kaçırınca LED gitmez.
            if i == 2 && is_master_yi(json) && levels[2] > 0 && use_mana_drop_hints {
                let yi_e_hint = mana_lost >= 18.0
                    && mana_lost <= 80.0
                    && prev <= 4.5
                    && now > prev + 0.18
                    && now >= 0.15
                    && other_slots_stable_for_qwe(2, &self.last_cd, &cds);
                fire |= yi_e_hint;
            }

            if i == 3 && levels[3] > 0 {
                let pr = self.last_cd[3];
                if use_mana_drop_hints
                    && pr <= CD_EPS
                    && (self.last_mp - current_mp) > R_MANA_DROP_MIN
                {
                    fire = true;
                }
                fire |= r_from_events;
            }

            if fire {
                let now_t = Instant::now();
                let can_emit = self.last_ability_led[i]
                    .map(|t| now_t.duration_since(t) >= ABILITY_DEBOUNCE)
                    .unwrap_or(true);
                if can_emit {
                    self.last_ability_led[i] = Some(now_t);
                    out.push(GameplayEvent::AbilityCast {
                        slot: AbilitySlot::from_index(i).unwrap(),
                    });
                }
            }
        }
    }

    /// `physicalDamageDealt*` artışı; API’de alan yoksa veya aynı tick’te yetenek varsa (çağıran dışarıda) çağrılmaz.
    fn detect_basic_attack_damage(&mut self, json: &Value, out: &mut Vec<GameplayEvent>) {
        let stats = match json
            .get("activePlayer")
            .and_then(|p| p.get("championStats"))
        {
            Some(s) => s,
            None => return,
        };
        let Some(cur) = max_physical_damage_stats(stats) else {
            return;
        };

        let prev = match self.last_physical_damage {
            None => {
                self.last_physical_damage = Some(cur);
                return;
            }
            Some(p) => p,
        };

        if cur < prev {
            self.last_physical_damage = Some(cur);
            return;
        }

        let delta = cur - prev;
        self.last_physical_damage = Some(cur);

        if delta < AA_DAMAGE_DELTA_MIN || delta > AA_DAMAGE_DELTA_MAX {
            return;
        }

        if let Some(t) = self.last_basic_attack_led {
            if t.elapsed() < AA_DEBOUNCE {
                return;
            }
        }
        self.last_basic_attack_led = Some(Instant::now());
        out.push(GameplayEvent::BasicAttack);
    }
}

/// Yeni `EventID` geldiğinde R CD’si “hazır → dolu” ise olası ulti tick’i.
fn r_edge_hint_from_event_feed(
    json: &Value,
    machine: &mut GameMachine,
    levels: &[u64; 4],
    cds: &[f64; 4],
) -> bool {
    let Some(events) = json["events"]["Events"].as_array() else {
        return false;
    };
    let Some(last_event) = events.last() else {
        return false;
    };
    let id = last_event["EventID"].as_i64().unwrap_or(-1);
    if id <= machine.last_event_id {
        return false;
    }
    machine.last_event_id = id;
    let pr = machine.last_cd[3];
    let nr = cds[3];
    levels[3] > 0 && pr <= CD_EPS && nr > CD_EPS
}

fn is_master_yi(json: &Value) -> bool {
    let Some(name) = json
        .get("activePlayer")
        .and_then(|p| p.get("championName"))
        .and_then(|v| v.as_str())
    else {
        return false;
    };
    let t = name.trim();
    t.eq_ignore_ascii_case("Master Yi") || t.eq_ignore_ascii_case("MasterYi")
}

fn other_slots_stable_for_qwe(slot: usize, last_cd: &[f64; 4], cds: &[f64; 4]) -> bool {
    let eps = OTHER_SLOT_CD_STABLE_EPS;
    match slot {
        0 => slot_cd_not_spiking(1, last_cd, cds, eps)
            && slot_cd_not_spiking(2, last_cd, cds, eps)
            && slot_cd_not_spiking(3, last_cd, cds, eps),
        1 => slot_cd_not_spiking(0, last_cd, cds, eps)
            && slot_cd_not_spiking(2, last_cd, cds, eps)
            && slot_cd_not_spiking(3, last_cd, cds, eps),
        2 => slot_cd_not_spiking(0, last_cd, cds, eps)
            && slot_cd_not_spiking(1, last_cd, cds, eps)
            && slot_cd_not_spiking(3, last_cd, cds, eps),
        _ => false,
    }
}

#[inline]
fn slot_cd_not_spiking(i: usize, last_cd: &[f64; 4], cds: &[f64; 4], eps: f64) -> bool {
    cds[i] <= last_cd[i] + eps
}

/// Oto atış ipucu: Riot bazen yalnızca birini doldurur; varsa en büyük değeri kullan.
fn max_physical_damage_stats(stats: &Value) -> Option<f64> {
    let mut best: Option<f64> = None;
    for k in AA_DAMAGE_STAT_KEYS {
        if let Some(n) = stats.get(k).and_then(json_as_f64) {
            if n.is_finite() && n >= 0.0 {
                best = Some(best.map(|b| b.max(n)).unwrap_or(n));
            }
        }
    }
    best
}

fn read_hp_mp_pct(json: &Value) -> (u8, u8, f64) {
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

    (hp_pct, mp_pct, current_mp)
}

fn read_ability_levels_cds(json: &Value) -> ([u64; 4], [f64; 4]) {
    let mut levels = [0u64; 4];
    let mut cds = [0.0f64; 4];
    for i in 0..4 {
        if let Some(ab) = ability_ref(json, ABILITY_KEYS[i]) {
            levels[i] = ability_level(ab);
            cds[i] = ability_cooldown(ab);
        }
    }
    (levels, cds)
}

fn push_hp_mana_threshold_events(
    machine: &mut GameMachine,
    hp_pct: u8,
    mp_pct: u8,
    out: &mut Vec<GameplayEvent>,
) {
    let low_hp = low_hp_pct();
    let low_mana = low_mana_pct();
    let hp_recover = low_hp.saturating_add(5);
    let mana_recover = low_mana.saturating_add(5);

    if hp_pct == 0 && !machine.dead {
        machine.dead = true;
        out.push(GameplayEvent::Died);
    } else if hp_pct > 0 && machine.dead {
        machine.dead = false;
    }

    if hp_pct <= low_hp && !machine.hp_low {
        machine.hp_low = true;
        out.push(GameplayEvent::HpLow { pct: hp_pct });
    } else if hp_pct > hp_recover && machine.hp_low {
        machine.hp_low = false;
        out.push(GameplayEvent::HpRecovered { pct: hp_pct });
    }

    if mp_pct <= low_mana && !machine.mana_low {
        machine.mana_low = true;
        out.push(GameplayEvent::ManaLow { pct: mp_pct });
    } else if mp_pct > mana_recover && machine.mana_low {
        machine.mana_low = false;
        out.push(GameplayEvent::ManaRecovered { pct: mp_pct });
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
