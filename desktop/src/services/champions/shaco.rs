//! Shaco detection — via `championName` or ability `id` fields.
//!
//! In the Live Client API, ability `id` fields use Riot's internal names
//! (locale-independent), so detection works even when `championName` is empty or localized.

use serde_json::Value;

use super::helpers::{ability_block, active_player_champion_name};

/// Riot internal Shaco spell ids (recent League versions).
const SHACO_ABILITY_SPELL_IDS: &[&str] = &[
    "Deceive",
    "JackInTheBox",
    "TwoShivPoison",
    "HallucinateFull",
];

fn champion_name_suggests_shaco(name: &str) -> bool {
    let t = name.trim().to_ascii_lowercase();
    t == "shaco" || t.contains("shaco")
}

/// Tries the `id` field in each slot; works when `championName` is empty or localized.
fn abilities_suggest_shaco(json: &Value) -> bool {
    for key in ["Q", "W", "E", "R"] {
        let Some(id) = ability_block(json, key)
            .and_then(|b| b.get("id"))
            .and_then(|v| v.as_str())
            .map(str::trim)
        else {
            continue;
        };
        let low = id.to_ascii_lowercase();
        if low.contains("shaco") {
            return true;
        }
        if SHACO_ABILITY_SPELL_IDS
            .iter()
            .any(|needle| id.eq_ignore_ascii_case(needle))
        {
            return true;
        }
    }
    false
}

/// Is the active player Shaco? (NeoPixel theme **`S*` lines**).
pub fn active_player_is_shaco(json: &Value) -> bool {
    if let Some(name) = active_player_champion_name(json) {
        if champion_name_suggests_shaco(name) {
            return true;
        }
    }
    abilities_suggest_shaco(json)
}
