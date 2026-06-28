//! Teemo detection — `championName` or Riot internal ability `id` fields.
//!
//! Ability inference in `live_game` uses `themed_qwe` (CD edges + single QWE winner).

use serde_json::Value;

use super::helpers::{ability_block, active_player_champion_name};

const TEEMO_ABILITY_SPELL_IDS: &[&str] = &[
    "TeemoQ",
    "TeemoW",
    "TeemoE",
    "TeemoR",
    "BlindingDart",
    "MoveQuick",
    "ToxicShot",
    "NoxiousTrap",
];

/// R mana hint floor (rank-1 mushroom ~75).
pub const TEEMO_R_MANA_DROP_MIN: f64 = 68.0;
/// Q may use mana-only hint up to this (Blinding Dart ~70).
pub const TEEMO_Q_MANA_HINT_MAX: f64 = 72.0;
/// R may use mana-only hint from this upward (avoids stealing Q at ~70).
pub const TEEMO_R_MANA_HINT_MIN: f64 = 74.0;

fn champion_name_suggests_teemo(name: &str) -> bool {
    let t = name.trim().to_ascii_lowercase();
    t == "teemo" || t.contains("teemo")
}

fn abilities_suggest_teemo(json: &Value) -> bool {
    for key in ["Q", "W", "E", "R"] {
        let Some(id) = ability_block(json, key)
            .and_then(|b| b.get("id"))
            .and_then(|v| v.as_str())
            .map(str::trim)
        else {
            continue;
        };
        let low = id.to_ascii_lowercase();
        if low.contains("teemo") {
            return true;
        }
        if TEEMO_ABILITY_SPELL_IDS
            .iter()
            .any(|needle| id.eq_ignore_ascii_case(needle))
        {
            return true;
        }
    }
    false
}

/// Is the active player Teemo? (NeoPixel theme **`Tm*` lines**).
pub fn active_player_is_teemo(json: &Value) -> bool {
    if let Some(name) = active_player_champion_name(json) {
        if champion_name_suggests_teemo(name) {
            return true;
        }
    }
    abilities_suggest_teemo(json)
}
