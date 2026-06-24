//! Ahri detection — when `championName` or ability `id` fields contain "ahri".

use serde_json::Value;

use super::helpers::{ability_block, active_player_champion_name};

fn name_suggests(name: &str) -> bool {
    let t = name.trim().to_ascii_lowercase();
    t == "ahri" || t.contains("ahri")
}

fn abilities_suggest(json: &Value) -> bool {
    for key in ["Q", "W", "E", "R"] {
        let Some(id) = ability_block(json, key)
            .and_then(|b| b.get("id"))
            .and_then(|v| v.as_str())
            .map(str::trim)
        else {
            continue;
        };
        if id.to_ascii_lowercase().contains("ahri") {
            return true;
        }
    }
    false
}

/// Is the active player Ahri? (NeoPixel theme **`H*` lines** — avoids clash with single-char A).
pub fn active_player_is_ahri(json: &Value) -> bool {
    if let Some(name) = active_player_champion_name(json) {
        if name_suggests(name) {
            return true;
        }
    }
    abilities_suggest(json)
}
