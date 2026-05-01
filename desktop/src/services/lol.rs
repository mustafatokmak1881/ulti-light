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

/// `cooldown` / `cooldownRemaining` / `cooldownRemainingTime` arasında maksimum (aynı anda tutarsız
/// olabiliyorlar). `cooldownRawValue` **buna karıştırılmaz**: hazır ultide bile taban süre gibi büyük
/// kalabiliyor; `max(0, 90)` R’yi hiç hazır göstermez, LED ultiyi keser.
///
/// Bu üç alan hiçbiri yoksa (veya hepsi `null`) yedek olarak `cooldownRawValue` kullanılır.
pub fn ability_remaining_sec(ability: &Value) -> f64 {
    let mut explicit_best = 0.0f64;
    let mut have_explicit = false;
    for key in ["cooldown", "cooldownRemaining", "cooldownRemainingTime"] {
        match ability.get(key) {
            Some(v) if !v.is_null() => {
                have_explicit = true;
                if let Some(x) = nonneg_f64(v.as_f64()) {
                    explicit_best = explicit_best.max(x);
                }
            }
            _ => {}
        }
    }

    if have_explicit {
        return explicit_best;
    }

    if let Some(v) = nonneg_f64(ability.get("cooldownRawValue").and_then(|j| j.as_f64())) {
        return normalize_raw_cooldown(v);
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
