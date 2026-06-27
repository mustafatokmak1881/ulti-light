//! Teemo detection — `championName` or Riot internal ability `id` fields.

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
