use serde_json::Value;
use std::error::Error;

/// Hazır sayılma eşiği (saniye); `== 0.0` yerine API gürültüsü için.
pub const ABILITY_CD_READY: f64 = 0.08;

#[inline]
fn nonneg_f64(v: Option<f64>) -> Option<f64> {
    let x = v?;
    if x.is_finite() && x >= 0.0 {
        Some(x)
    } else {
        None
    }
}

#[inline]
fn normalize_raw_cooldown(v: f64) -> f64 {
    if v > 500.0 {
        v / 1000.0
    } else {
        v
    }
}

/// Kalan bekleme süresi (saniye).
///
/// İstemci farklı slotlarda `cooldown`, `cooldownRemaining`, `cooldownRawValue` birlikte dönebiliyor;
/// biri sürekli 0 iken diğeri gerçek süreyi taşıyabiliyor (Miss Fortune vb.). Bu yüzden **tüm adayların
/// maksimumu** alınır (kalan süre sinyali genelde en büyük tutarlı değerdir).
pub fn ability_remaining_sec(ability: &Value) -> f64 {
    let mut best = 0.0f64;
    for key in ["cooldown", "cooldownRemaining", "cooldownRemainingTime"] {
        if let Some(x) = nonneg_f64(ability.get(key).and_then(|j| j.as_f64())) {
            best = best.max(x);
        }
    }
    if let Some(v) = nonneg_f64(ability.get("cooldownRawValue").and_then(|j| j.as_f64())) {
        best = best.max(normalize_raw_cooldown(v));
    }
    best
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
