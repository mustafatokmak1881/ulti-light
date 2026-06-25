//! Karma detection.
use serde_json::Value;

use super::helpers::champion_detected;

pub fn active_player_is_karma(json: &Value) -> bool {
    champion_detected(json, &["karma"], &["karmaq", "karmaw", "karmae", "karmar"])
}
