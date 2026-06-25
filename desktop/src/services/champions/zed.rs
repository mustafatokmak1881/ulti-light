//! Zed detection — `championName` or Riot internal ability `id` fields.
//!
//! Live Client ability ids are locale-independent (`ZedQ`, `RazorShuriken`, …).

use serde_json::Value;

use super::helpers::{ability_block, active_player_champion_name};

const ZED_ABILITY_SPELL_IDS: &[&str] = &[
    "ZedQ",
    "ZedW",
    "ZedE",
    "ZedR",
    "RazorShuriken",
    "LivingShadow",
    "ShadowSlash",
    "DeathMark",
];

fn champion_name_suggests_zed(name: &str) -> bool {
    let t = name.trim().to_ascii_lowercase();
    t == "zed" || t.contains("zed")
}

fn abilities_suggest_zed(json: &Value) -> bool {
    for key in ["Q", "W", "E", "R"] {
        let Some(id) = ability_block(json, key)
            .and_then(|b| b.get("id"))
            .and_then(|v| v.as_str())
            .map(str::trim)
        else {
            continue;
        };
        let low = id.to_ascii_lowercase();
        if low.contains("zed") {
            return true;
        }
        if ZED_ABILITY_SPELL_IDS
            .iter()
            .any(|needle| id.eq_ignore_ascii_case(needle))
        {
            return true;
        }
    }
    false
}

/// Is the active player Zed? (NeoPixel theme **`Zd*` lines**).
pub fn active_player_is_zed(json: &Value) -> bool {
    if let Some(name) = active_player_champion_name(json) {
        if champion_name_suggests_zed(name) {
            return true;
        }
    }
    abilities_suggest_zed(json)
}
