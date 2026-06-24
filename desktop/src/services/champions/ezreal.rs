//! Ezreal detection — when `championName` or ability `id` fields contain "ezreal".

use serde_json::Value;

use super::helpers::{ability_block, active_player_champion_name};

fn name_suggests(name: &str) -> bool {
    let t = name.trim().to_ascii_lowercase();
    t == "ezreal" || t.contains("ezreal")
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
        if id.to_ascii_lowercase().contains("ezreal") {
            return true;
        }
    }
    false
}

/// Is the active player Ezreal? (NeoPixel theme **`X*` lines** — avoids clash with single-char E).
pub fn active_player_is_ezreal(json: &Value) -> bool {
    if let Some(name) = active_player_champion_name(json) {
        if name_suggests(name) {
            return true;
        }
    }
    abilities_suggest(json)
}
