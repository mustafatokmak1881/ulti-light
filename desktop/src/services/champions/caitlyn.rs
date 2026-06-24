//! Caitlyn detection.
use serde_json::Value;
use super::helpers::{ability_block, active_player_champion_name};

pub fn active_player_is_caitlyn(json: &Value) -> bool {
    if let Some(n) = active_player_champion_name(json) {
        let t = n.trim().to_ascii_lowercase();
        if t == "caitlyn" || t.contains("caitlyn") {
            return true;
        }
    }
    for key in ["Q", "W", "E", "R"] {
        if let Some(id) = ability_block(json, key).and_then(|b| b.get("id")).and_then(|v| v.as_str()) {
            if id.to_ascii_lowercase().contains("caitlyn") {
                return true;
            }
        }
    }
    false
}
