//! Yasuo detection (wind resource — rely on CD edges, not mana hints).
use serde_json::Value;

use super::helpers::champion_detected;

pub fn active_player_is_yasuo(json: &Value) -> bool {
    champion_detected(
        json,
        &["yasuo"],
        &["yasuoq", "yasuow", "yasuoe", "yasuor"],
    )
}
