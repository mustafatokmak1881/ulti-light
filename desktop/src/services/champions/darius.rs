//! Darius detection.
use serde_json::Value;

use super::helpers::champion_detected;

pub fn active_player_is_darius(json: &Value) -> bool {
    champion_detected(
        json,
        &["darius"],
        &["dariusq", "dariusw", "dariuse", "dariusr"],
    )
}
