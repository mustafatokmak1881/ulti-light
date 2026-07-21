//! Miss Fortune detection/selection logic + identity (not LCU — 2999 `activePlayer`).
use serde_json::Value;

use super::common::OTHER_SLOT_CD_STABLE_EPS;
use super::cooldown::slot_cd_not_spiking;
use super::helpers::{ability_block, active_player_champion_name};

const ABILITY_KEYS: [&str; 4] = ["Q", "W", "E", "R"];

pub const MF_MISS_FORTUNE_R_MANA_DROP_MIN: f64 = 98.0;
pub const MF_R_CD_PREV_READY_MAX: f64 = 1.8;
pub const MF_R_CD_DELTA_MIN: f64 = 2.0;

pub fn mf_pick_best_qwe_candidate(
    cands: &[(usize, f64, bool)],
    mana_lost: f64,
    use_mana_for_tie: bool,
) -> Option<(usize, f64, bool)> {
    if cands.is_empty() {
        return None;
    }
    const HINT_COST: [f64; 3] = [55.0, 38.0, 88.0];
    const UNIQUE_MAX_GAP: f64 = 0.02;
    let edged: Vec<(usize, f64, bool)> = cands.iter().filter(|c| c.2).copied().collect();
    let pool: &[(usize, f64, bool)] = if !edged.is_empty() {
        edged.as_slice()
    } else {
        cands
    };
    if pool.len() == 1 {
        return Some(pool[0]);
    }
    let undominated: Vec<(usize, f64, bool)> = pool
        .iter()
        .copied()
        .filter(|&c| {
            !pool.iter().any(|&o| {
                o != c && mf_qwe_strictly_prefers(o, c, mana_lost, use_mana_for_tie, &HINT_COST)
            })
        })
        .collect();
    if undominated.len() == 1 {
        return Some(undominated[0]);
    }
    let edge_only: Vec<(usize, f64, bool)> = undominated.iter().filter(|c| c.2).copied().collect();
    if edge_only.len() == 1 {
        return Some(edge_only[0]);
    }
    let mut sorted = undominated;
    sorted.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });
    if sorted.len() >= 2 && sorted[0].1 > sorted[1].1 + UNIQUE_MAX_GAP {
        return Some(sorted[0]);
    }
    None
}

pub fn mf_qwe_strictly_prefers(
    a: (usize, f64, bool),
    b: (usize, f64, bool),
    mana_lost: f64,
    use_mana_for_tie: bool,
    cost: &[f64; 3],
) -> bool {
    const D_EPS: f64 = 1e-3;
    const M_MATCH: f64 = 12.0;
    if a.1 > b.1 + D_EPS {
        return true;
    }
    if b.1 > a.1 + D_EPS {
        return false;
    }
    if use_mana_for_tie && mana_lost >= 15.0 {
        let (Some(&ca), Some(&cb)) = (cost.get(a.0), cost.get(b.0)) else {
            return false;
        };
        let ea = (mana_lost - ca).abs();
        let eb = (mana_lost - cb).abs();
        if (ea - eb).abs() > M_MATCH {
            return ea < eb;
        }
    }
    false
}

pub fn slot_r_neighbor_stable_for_mf_qwe(last_cd: &[f64; 4], cds: &[f64; 4]) -> bool {
    let d = cds[3] - last_cd[3];
    d < MF_R_CD_DELTA_MIN || slot_cd_not_spiking(3, last_cd, cds, OTHER_SLOT_CD_STABLE_EPS)
}

pub fn other_slots_stable_for_mf_qwe(slot: usize, last_cd: &[f64; 4], cds: &[f64; 4]) -> bool {
    let eps = OTHER_SLOT_CD_STABLE_EPS;
    match slot {
        0 => {
            slot_cd_not_spiking(1, last_cd, cds, eps)
                && slot_cd_not_spiking(2, last_cd, cds, eps)
                && slot_r_neighbor_stable_for_mf_qwe(last_cd, cds)
        }
        1 => {
            slot_cd_not_spiking(0, last_cd, cds, eps)
                && slot_cd_not_spiking(2, last_cd, cds, eps)
                && slot_r_neighbor_stable_for_mf_qwe(last_cd, cds)
        }
        2 => {
            slot_cd_not_spiking(0, last_cd, cds, eps)
                && slot_cd_not_spiking(1, last_cd, cds, eps)
                && slot_r_neighbor_stable_for_mf_qwe(last_cd, cds)
        }
        _ => false,
    }
}

fn is_miss_fortune_champion_name(name: &str) -> bool {
    let t = name.trim().to_ascii_lowercase();
    t == "miss fortune"
        || t == "missfortune"
        || t.contains("miss fortune")
        || t.contains("missfortune")
        || (t.contains("miss") && t.contains("fortune"))
}

const MF_ABILITY_IDS: [&str; 6] = [
    "MissFortuneRicochetShot",
    "MissFortuneDoubleUp",
    "MissFortuneViciousStrikes",
    "MissFortuneImpureShots",
    "MissFortuneScatterShot",
    "MissFortuneBulletTime",
];

fn abilities_suggest_miss_fortune(json: &Value) -> bool {
    for key in ABILITY_KEYS {
        let Some(id) = ability_block(json, key)
            .and_then(|b| b.get("id"))
            .and_then(|v| v.as_str())
        else {
            continue;
        };
        if MF_ABILITY_IDS.iter().any(|m| id.eq_ignore_ascii_case(m)) {
            return true;
        }
    }
    false
}

/// Also validated via ability `id` because Live Client `championName` may be empty.
pub fn active_player_is_miss_fortune(json: &Value) -> bool {
    if let Some(n) = active_player_champion_name(json) {
        if is_miss_fortune_champion_name(n) {
            return true;
        }
    }
    abilities_suggest_miss_fortune(json)
}
