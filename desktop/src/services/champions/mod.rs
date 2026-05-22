//! Şampiyon başına doğrulama + Miss Fortune karmaşık seçimi (2999 polling).
//!
//! NeoPixel tema: MF **`Q`**…**`R`**; Master Yi **`YQ`**…**`YR`**; Shaco **`SQ`**…**`SR`**.

use std::time::Duration;

use serde_json::Value;

pub mod common;
pub mod cooldown;
pub mod helpers;
pub mod master_yi;
pub mod miss_fortune;
pub mod shaco;

use miss_fortune::active_player_is_miss_fortune;
use shaco::active_player_is_shaco;
pub use master_yi::*;
/// Themali NeoPixel (**seri uyum**) + **`ChampionStrike`** bastırma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChampionLedVisual {
    None,
    MissFortune,
    MasterYi,
    Shaco,
}

/// Themali yetenekten sonra kılıç bastırması (poll gecikmesi).
pub const THEMED_POST_ABILITY_STRIKE_SUPPRESS: Duration =
    Duration::from_millis(480);

#[must_use]
pub fn champion_led_for_active(json: &Value) -> ChampionLedVisual {
    if active_player_is_miss_fortune(json) {
        ChampionLedVisual::MissFortune
    } else if active_player_is_master_yi(json) {
        ChampionLedVisual::MasterYi
    } else if active_player_is_shaco(json) {
        ChampionLedVisual::Shaco
    } else {
        ChampionLedVisual::None
    }
}

#[must_use]
pub fn champions_needs_led_theme(led: ChampionLedVisual) -> bool {
    matches!(
        led,
        ChampionLedVisual::MissFortune | ChampionLedVisual::MasterYi | ChampionLedVisual::Shaco
    )
}

/// Seriye gönderilecek satır:
/// - MF: `Q` `W` `E` `R` (saf, geriye uyumlu)
/// - Master Yi: `YQ` `YW` `YE` `YR`
/// - Shaco: `SQ` `SW` `SE` `SR`
#[must_use]
pub fn themed_ability_wire_line(led: ChampionLedVisual, slot_index: usize) -> Option<&'static str> {
    if !champions_needs_led_theme(led) {
        return None;
    }
    let ix = slot_index.min(3);
    match led {
        ChampionLedVisual::MissFortune => Some(["Q", "W", "E", "R"][ix]),
        ChampionLedVisual::MasterYi => Some(["YQ", "YW", "YE", "YR"][ix]),
        ChampionLedVisual::Shaco => Some(["SQ", "SW", "SE", "SR"][ix]),
        ChampionLedVisual::None => None,
    }
}
