//! JSON içinden yetenek / şampiyon satırı (şampiyon modülleri ortak kullanır).
use serde_json::Value;

pub(crate) fn live_player_row_matches_active(pl: &Value, ap: &Value) -> bool {
    let me_keys = [
        ap.get("riotIdGameName").and_then(|v| v.as_str()),
        ap.get("summonerName").and_then(|v| v.as_str()),
        ap.get("riotId").and_then(|v| v.as_str()),
    ];
    let pl_keys = [
        pl.get("riotIdGameName").and_then(|v| v.as_str()),
        pl.get("summonerName").and_then(|v| v.as_str()),
        pl.get("riotId").and_then(|v| v.as_str()),
    ];
    for mk in me_keys.iter().flatten() {
        for pk in pl_keys.iter().flatten() {
            if mk == pk {
                return true;
            }
        }
    }
    false
}

pub fn active_player_champion_name<'a>(json: &'a Value) -> Option<&'a str> {
    let ap = json.get("activePlayer")?;
    if let Some(n) = ap.get("championName").and_then(|v| v.as_str()) {
        if !n.trim().is_empty() {
            return Some(n);
        }
    }
    let arr = json.get("allPlayers")?.as_array()?;
    for pl in arr {
        if live_player_row_matches_active(pl, ap) {
            return pl.get("championName").and_then(|c| c.as_str());
        }
    }
    None
}

pub fn ability_block<'a>(json: &'a Value, slot: &str) -> Option<&'a Value> {
    let m = json.get("activePlayer")?.get("abilities")?.as_object()?;
    m.get(slot).or_else(|| m.get(&slot.to_ascii_lowercase()))
}
