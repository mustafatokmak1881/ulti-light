//! Master Yi doğrulama + mana‑path tahmini (yetenek `id`, WujuStyle, vb.).
use serde_json::Value;

use super::helpers::{ability_block, active_player_champion_name};

/// Riot Live Client’da çoğu sürümde bu kimlikler; prefix `MasterYi*` veya VG sonrası farkları `masteryi` ile yakalıyoruz.
const YI_ABILITY_SPELL_IDS: &[&str] = &[
    "AlphaStrike",
    "Meditate",
    "WujuStyle",
    "Highlander",
];

pub fn has_alpha_strike_q(json: &Value) -> bool {
    ability_block(json, "Q")
        .and_then(|q| q.get("id"))
        .and_then(|v| v.as_str())
        .is_some_and(|id| id.eq_ignore_ascii_case("AlphaStrike"))
}

fn champion_name_suggests_master_yi(name: &str) -> bool {
    let t = name.trim().to_ascii_lowercase();
    t == "master yi"
        || t == "masteryi"
        || t.contains("master yi")
        || t.contains("usta yi")
        ||     t.contains("maestro yi")
        || (t.contains("yi") && t.contains("master"))
        || t.contains("maître yi")
}

/// Her slot `id`; Miss Fortune modülündeki gibi (`championName` boş / yerelleştirme uyumsuz).
fn abilities_suggest_master_yi(json: &Value) -> bool {
    for key in ["Q", "W", "E", "R"] {
        let Some(id) = ability_block(json, key)
            .and_then(|b| b.get("id"))
            .and_then(|v| v.as_str())
            .map(str::trim)
        else {
            continue;
        };
        let low = id.to_ascii_lowercase();
        if low.contains("masteryi") {
            return true;
        }
        if YI_ABILITY_SPELL_IDS
            .iter()
            .any(|needle| id.eq_ignore_ascii_case(needle))
        {
            return true;
        }
    }
    false
}

pub fn is_master_yi(json: &Value) -> bool {
    if let Some(name) = active_player_champion_name(json) {
        if champion_name_suggests_master_yi(name) {
            return true;
        }
    }
    abilities_suggest_master_yi(json)
}

pub fn has_wuju_style_e(json: &Value) -> bool {
    ability_block(json, "E")
        .and_then(|e| e.get("id"))
        .and_then(|v| v.as_str())
        .is_some_and(|id| id.eq_ignore_ascii_case("WujuStyle"))
}

/// Swiftplay’de `championName` boş olabiliyor; yetenek `id` ile doğrulanır.
pub fn is_master_yi_for_mana_infer(json: &Value) -> bool {
    is_master_yi(json)
}

/// Aktif olarak Master Yi (NeoPixel teması **`Y*` satırları**).
pub fn active_player_is_master_yi(json: &Value) -> bool {
    is_master_yi(json)
}

pub fn yi_q_mana_cost(level: u64) -> Option<f64> {
    if level == 0 {
        return None;
    }
    let idx = (level as usize).saturating_sub(1).min(4);
    Some([50_f64, 55., 60., 65., 70.][idx])
}

/// Meditate (W) ve Wuju (E) aynı ~50 mana — API tek başına ayırt edemez.
#[inline]
pub fn yi_near_meditate_or_wuju_cost(mana: f64) -> bool {
    (mana - 50.0).abs() <= 16.0
}

/// W kullanımı: hazır→CD veya Q/W/E tipik sıçrama.
#[must_use]
pub fn yi_w_cd_spiked(prev_w: f64, now_w: f64) -> bool {
    const EPS: f64 = 0.08;
    if prev_w <= EPS && now_w > EPS {
        return true;
    }
    prev_w <= 1.6 && (now_w - prev_w) >= 0.18 && now_w >= 0.28
}

#[inline]
pub fn yi_w_on_cooldown(cd_w: f64) -> bool {
    cd_w > 0.12
}

fn yi_slot_tie_priority(slot: usize, levels: &[u64; 4], mana_lost: f64) -> i32 {
    let near50 = yi_near_meditate_or_wuju_cost(mana_lost);
    if levels[0] == 1 && near50 {
        return match slot {
            0 => 0,
            1 => 1,
            2 => 2,
            _ => 9,
        };
    }
    if near50 {
        return match slot {
            1 => 0,
            2 => 1,
            0 => 2,
            3 => 3,
            _ => 9,
        };
    }
    match slot {
        0 => 0,
        2 => 1,
        1 => 2,
        3 => 3,
        _ => 9,
    }
}

/// CD okunamadığında Yi için mana düşümü + bilinen maliyetler.
pub fn yi_infer_mana_spell_slot(mana_lost: f64, levels: &[u64; 4]) -> Option<usize> {
    if mana_lost < 4.0 {
        return None;
    }
    #[derive(Clone, Copy)]
    struct Hit {
        slot: usize,
        cost: f64,
    }
    let mut hits: Vec<Hit> = Vec::new();
    if levels[3] > 0 {
        let c = 100.0;
        if (mana_lost - c).abs() <= 12.0 {
            hits.push(Hit { slot: 3, cost: c });
        }
    }
    if let Some(c) = yi_q_mana_cost(levels[0]) {
        let tol = if levels[0] == 1 { 7.0 } else { 4.0 };
        if (mana_lost - c).abs() <= tol {
            hits.push(Hit { slot: 0, cost: c });
        }
    }
    if levels[1] > 0 && (mana_lost - 50.0).abs() <= 14.0 {
        hits.push(Hit { slot: 1, cost: 50.0 });
    }
    if levels[2] > 0 && (mana_lost - 50.0).abs() <= 14.0 {
        hits.push(Hit { slot: 2, cost: 50.0 });
    }
    if hits.is_empty() {
        return None;
    }
    hits.sort_by(|a, b| {
        let da = (mana_lost - a.cost).abs();
        let db = (mana_lost - b.cost).abs();
        da.partial_cmp(&db)
            .unwrap()
            .then_with(|| {
                yi_slot_tie_priority(a.slot, levels, mana_lost)
                    .cmp(&yi_slot_tie_priority(b.slot, levels, mana_lost))
            })
    });
    Some(hits[0].slot)
}

/// ~50 mana: W CD sıçraması veya meditate sırasında can artışı → Meditate (W), Wuju (E) değil.
#[must_use]
pub fn yi_infer_mana_spell_slot_ex(
    mana_lost: f64,
    levels: &[u64; 4],
    w_cd_spiked: bool,
    hp_healing: bool,
    w_on_cd: bool,
) -> Option<usize> {
    if levels[1] > 0 && yi_near_meditate_or_wuju_cost(mana_lost) && (w_cd_spiked || hp_healing) {
        return Some(1);
    }
    if w_on_cd && mana_lost < 80.0 {
        return None;
    }
    yi_infer_mana_spell_slot(mana_lost, levels)
}

pub fn yi_wuju_e_mana_fallback(mana: f64, levels: &[u64; 4]) -> Option<usize> {
    if levels[2] == 0 {
        return None;
    }
    if mana < 24.0 || mana > 72.0 {
        return None;
    }
    if levels[3] > 0 && (mana - 100.0).abs() <= 22.0 {
        return None;
    }
    if let Some(qc) = yi_q_mana_cost(levels[0]) {
        if levels[0] >= 2 && (mana - qc).abs() <= 8.0 {
            return None;
        }
    }
    Some(2)
}

/// Wuju yedeği: meditate kanalı / ~50 mana kümesinde E sanma.
#[must_use]
pub fn yi_wuju_e_mana_fallback_ex(
    mana: f64,
    levels: &[u64; 4],
    w_on_cd: bool,
    hp_healing: bool,
) -> Option<usize> {
    if w_on_cd || hp_healing || yi_near_meditate_or_wuju_cost(mana) {
        return None;
    }
    yi_wuju_e_mana_fallback(mana, levels)
}
