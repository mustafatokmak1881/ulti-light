//! Şampiyon başına doğrulama + Miss Fortune karmaşık seçimi (2999 polling).
//!
//! NeoPixel tema: MF/Yi için masaüstünde üretilen **`F:`** + **`W:ms`** seri dizisi (`themed_ability_script`); ESP’de şampiyona özel mantık yok.

use std::time::Duration;

use serde_json::Value;

pub mod common;
pub mod cooldown;
pub mod esp_theme_wire;
pub mod helpers;
pub mod master_yi;
pub mod miss_fortune;

use miss_fortune::active_player_is_miss_fortune;
pub use master_yi::*;
/// Themali NeoPixel (**seri uyum**) + **`ChampionStrike`** bastırma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChampionLedVisual {
    None,
    MissFortune,
    MasterYi,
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
    } else {
        ChampionLedVisual::None
    }
}

#[must_use]
pub fn champions_needs_led_theme(led: ChampionLedVisual) -> bool {
    matches!(led, ChampionLedVisual::MissFortune | ChampionLedVisual::MasterYi)
}

pub use esp_theme_wire::themed_ability_script;
