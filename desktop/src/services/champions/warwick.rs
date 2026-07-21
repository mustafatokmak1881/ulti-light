//! Warwick detection.
use serde_json::Value;

use super::helpers::champion_detected;

pub fn active_player_is_warwick(json: &Value) -> bool {
    champion_detected(
        json,
        &["warwick"],
        &["warwickq", "warwickw", "warwicke", "warwickr"],
    )
}
