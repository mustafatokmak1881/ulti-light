//! Şampiyon başına doğrulama + Miss Fortune karmaşık seçimi (2999 polling).
//!
//! Özel (hand-tuned) efektler: MF (`Q…R`), Master Yi (`YQ…YR`), Shaco (`SQ…SR`),
//! Lux (`LQ…LR`), Jinx (`JQ…JR`), Ahri (`HQ…HR`), Ezreal (`XQ…XR`), Thresh (`TQ…TR`).
//!
//! Themed (paylaşılan palette efektleri):
//! - FIRE: Annie (`NQ…NR`), Brand (`OQ…OR`)
//! - ICE: Ashe (`FQ…FR`), Janna (`IQ…IR`)
//! - SHADOW: Veigar (`GQ…GR`), Vayne (`VQ…VR`), Morgana (`PQ…PR`)
//! - LIGHT: Caitlyn (`KQ…KR`), Sona (`UQ…UR`)
//! - MYSTIC: Diana (`MQ…MR`), Lulu (`ZQ…ZR`)

use std::time::Duration;

use serde_json::Value;

pub mod ahri;
pub mod annie;
pub mod ashe;
pub mod brand;
pub mod caitlyn;
pub mod common;
pub mod cooldown;
pub mod diana;
pub mod ezreal;
pub mod helpers;
pub mod janna;
pub mod jinx;
pub mod lulu;
pub mod lux;
pub mod master_yi;
pub mod miss_fortune;
pub mod morgana;
pub mod shaco;
pub mod sona;
pub mod thresh;
pub mod vayne;
pub mod veigar;

use ahri::active_player_is_ahri;
use annie::active_player_is_annie;
use ashe::active_player_is_ashe;
use brand::active_player_is_brand;
use caitlyn::active_player_is_caitlyn;
use diana::active_player_is_diana;
use ezreal::active_player_is_ezreal;
use janna::active_player_is_janna;
use jinx::active_player_is_jinx;
use lulu::active_player_is_lulu;
use lux::active_player_is_lux;
use miss_fortune::active_player_is_miss_fortune;
use morgana::active_player_is_morgana;
use shaco::active_player_is_shaco;
use sona::active_player_is_sona;
use thresh::active_player_is_thresh;
use vayne::active_player_is_vayne;
use veigar::active_player_is_veigar;
pub use master_yi::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChampionLedVisual {
    None,
    // Hand-tuned özel efektler
    MissFortune,
    MasterYi,
    Shaco,
    Lux,
    Jinx,
    Ahri,
    Ezreal,
    Thresh,
    // Themed palette: FIRE
    Annie,
    Brand,
    // Themed palette: ICE
    Ashe,
    Janna,
    // Themed palette: SHADOW
    Veigar,
    Vayne,
    Morgana,
    // Themed palette: LIGHT
    Caitlyn,
    Sona,
    // Themed palette: MYSTIC
    Diana,
    Lulu,
}

pub const THEMED_POST_ABILITY_STRIKE_SUPPRESS: Duration = Duration::from_millis(480);

#[must_use]
pub fn champion_led_for_active(json: &Value) -> ChampionLedVisual {
    if active_player_is_miss_fortune(json) {
        ChampionLedVisual::MissFortune
    } else if active_player_is_master_yi(json) {
        ChampionLedVisual::MasterYi
    } else if active_player_is_shaco(json) {
        ChampionLedVisual::Shaco
    } else if active_player_is_lux(json) {
        ChampionLedVisual::Lux
    } else if active_player_is_jinx(json) {
        ChampionLedVisual::Jinx
    } else if active_player_is_ahri(json) {
        ChampionLedVisual::Ahri
    } else if active_player_is_ezreal(json) {
        ChampionLedVisual::Ezreal
    } else if active_player_is_thresh(json) {
        ChampionLedVisual::Thresh
    } else if active_player_is_annie(json) {
        ChampionLedVisual::Annie
    } else if active_player_is_brand(json) {
        ChampionLedVisual::Brand
    } else if active_player_is_ashe(json) {
        ChampionLedVisual::Ashe
    } else if active_player_is_janna(json) {
        ChampionLedVisual::Janna
    } else if active_player_is_veigar(json) {
        ChampionLedVisual::Veigar
    } else if active_player_is_vayne(json) {
        ChampionLedVisual::Vayne
    } else if active_player_is_morgana(json) {
        ChampionLedVisual::Morgana
    } else if active_player_is_caitlyn(json) {
        ChampionLedVisual::Caitlyn
    } else if active_player_is_sona(json) {
        ChampionLedVisual::Sona
    } else if active_player_is_diana(json) {
        ChampionLedVisual::Diana
    } else if active_player_is_lulu(json) {
        ChampionLedVisual::Lulu
    } else {
        ChampionLedVisual::None
    }
}

#[must_use]
pub fn champions_needs_led_theme(led: ChampionLedVisual) -> bool {
    !matches!(led, ChampionLedVisual::None)
}

#[must_use]
pub fn themed_ability_wire_line(led: ChampionLedVisual, slot_index: usize) -> Option<&'static str> {
    if !champions_needs_led_theme(led) {
        return None;
    }
    let ix = slot_index.min(3);
    match led {
        ChampionLedVisual::None => None,
        // Hand-tuned özel efektler
        ChampionLedVisual::MissFortune => Some(["Q", "W", "E", "R"][ix]),
        ChampionLedVisual::MasterYi => Some(["YQ", "YW", "YE", "YR"][ix]),
        ChampionLedVisual::Shaco => Some(["SQ", "SW", "SE", "SR"][ix]),
        ChampionLedVisual::Lux => Some(["LQ", "LW", "LE", "LR"][ix]),
        ChampionLedVisual::Jinx => Some(["JQ", "JW", "JE", "JR"][ix]),
        ChampionLedVisual::Ahri => Some(["HQ", "HW", "HE", "HR"][ix]),
        ChampionLedVisual::Ezreal => Some(["XQ", "XW", "XE", "XR"][ix]),
        ChampionLedVisual::Thresh => Some(["TQ", "TW", "TE", "TR"][ix]),
        // FIRE
        ChampionLedVisual::Annie => Some(["NQ", "NW", "NE", "NR"][ix]),
        ChampionLedVisual::Brand => Some(["OQ", "OW", "OE", "OR"][ix]),
        // ICE
        ChampionLedVisual::Ashe => Some(["FQ", "FW", "FE", "FR"][ix]),
        ChampionLedVisual::Janna => Some(["IQ", "IW", "IE", "IR"][ix]),
        // SHADOW
        ChampionLedVisual::Veigar => Some(["GQ", "GW", "GE", "GR"][ix]),
        ChampionLedVisual::Vayne => Some(["VQ", "VW", "VE", "VR"][ix]),
        ChampionLedVisual::Morgana => Some(["PQ", "PW", "PE", "PR"][ix]),
        // LIGHT
        ChampionLedVisual::Caitlyn => Some(["KQ", "KW", "KE", "KR"][ix]),
        ChampionLedVisual::Sona => Some(["UQ", "UW", "UE", "UR"][ix]),
        // MYSTIC
        ChampionLedVisual::Diana => Some(["MQ", "MW", "ME", "MR"][ix]),
        ChampionLedVisual::Lulu => Some(["ZQ", "ZW", "ZE", "ZR"][ix]),
    }
}
