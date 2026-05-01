use serde_json::Value;
use std::error::Error;

/// Hazır sayılma eşiği (saniye); `== 0.0` yerine API gürültüsü için.
pub const ABILITY_CD_READY: f64 = 0.08;

/// Kalan bekleme süresi (saniye). İstemci bazen `cooldown`, bazen `cooldownRawValue` (nadiren ms) döner.
pub fn ability_remaining_sec(ability: &Value) -> f64 {
    if let Some(v) = ability.get("cooldown").and_then(|x| x.as_f64()) {
        return v.max(0.0);
    }
    if let Some(v) = ability
        .get("cooldownRemaining")
        .and_then(|x| x.as_f64())
    {
        return v.max(0.0);
    }
    if let Some(v) = ability
        .get("cooldownRawValue")
        .and_then(|x| x.as_f64())
    {
        if v > 500.0 {
            return (v / 1000.0).max(0.0);
        }
        return v.max(0.0);
    }
    0.0
}

/// Önceki kare `prev_cd`, bu kare `cd`. `latch_ready`: hazırlandı mı (beklemede).
pub fn skill_just_cast(level: u64, prev_cd: f64, cd: f64, latch_ready: &mut bool) -> bool {
    if level == 0 {
        *latch_ready = false;
        return false;
    }
    if cd < ABILITY_CD_READY {
        *latch_ready = true;
    }
    let rising = prev_cd < ABILITY_CD_READY && cd > ABILITY_CD_READY;
    let from_latch = *latch_ready && cd > ABILITY_CD_READY;
    let cast = rising || from_latch;
    if cast {
        *latch_ready = false;
    }
    cast
}

pub async fn get_data() -> Result<Value, Box<dyn Error>> {
    const LOL_API_URL: &str = "https://127.0.0.1:2999/liveclientdata/allgamedata";

    let client = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .build()?;

    let response = client.get(LOL_API_URL).send().await?;
    let response_json: Value = response.json().await?;

    Ok(response_json)
}
