//! Jhin detection.
use serde_json::Value;

use super::helpers::champion_detected;

pub fn active_player_is_jhin(json: &Value) -> bool {
    champion_detected(json, &["jhin"], &["jhinq", "jhinw", "jhine", "jhinr"])
}
