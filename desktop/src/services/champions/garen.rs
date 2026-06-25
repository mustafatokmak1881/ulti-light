//! Garen detection.
use serde_json::Value;

use super::helpers::champion_detected;

pub fn active_player_is_garen(json: &Value) -> bool {
    champion_detected(json, &["garen"], &["garenq", "garenw", "garene", "garenr"])
}
