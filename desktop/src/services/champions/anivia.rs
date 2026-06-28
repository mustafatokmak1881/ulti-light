//! Anivia detection — `championName` or Riot internal ability `id` fields.

use serde_json::Value;

use super::helpers::{ability_block, active_player_champion_name};

const ANIVIA_ABILITY_SPELL_IDS: &[&str] = &[
    "AniviaQ",
    "AniviaW",
    "AniviaE",
    "AniviaR",
    "FlashFrost",
    "Crystallize",
    "Frostbite",
    "GlacialStorm",
];

fn champion_name_suggests_anivia(name: &str) -> bool {
    let t = name.trim().to_ascii_lowercase();
    t == "anivia" || t.contains("anivia")
}

fn abilities_suggest_anivia(json: &Value) -> bool {
    for key in ["Q", "W", "E", "R"] {
        let Some(id) = ability_block(json, key)
            .and_then(|b| b.get("id"))
            .and_then(|v| v.as_str())
            .map(str::trim)
        else {
            continue;
        };
        let low = id.to_ascii_lowercase();
        if low.contains("anivia") {
            return true;
        }
        if ANIVIA_ABILITY_SPELL_IDS
            .iter()
            .any(|needle| id.eq_ignore_ascii_case(needle))
        {
            return true;
        }
    }
    false
}

/// Is the active player Anivia? (NeoPixel theme **`Nv*` lines**).
pub fn active_player_is_anivia(json: &Value) -> bool {
    if let Some(name) = active_player_champion_name(json) {
        if champion_name_suggests_anivia(name) {
            return true;
        }
    }
    abilities_suggest_anivia(json)
}
