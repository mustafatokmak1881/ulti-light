//! Per-champion validation + Miss Fortune complex selection (2999 polling).
//!
//! Custom (hand-tuned) effects: MF (`Q…R`), Master Yi (`YQ…YR`), Shaco (`SQ…SR`),
//! Lux (`LQ…LR`), Jinx (`JQ…JR`), Ahri (`HQ…HR`), Ezreal (`XQ…XR`), Thresh (`TQ…TR`),
//! Yasuo (`AQ…AR`), Zed (`ZdQ…ZdR`), Teemo (`TmQ…TmR`), Anivia (`NvQ…NvR`).
//!
//! Themed (shared palette, 2-char wire): Annie, Brand, Ashe, Janna, Veigar, Vayne,
//! Morgana, Caitlyn, Sona, Karma, Diana, Lulu, Garen, Darius, Jhin, Warwick.
//!
//! All other champions: auto-generated registry (`XXQ…XXR`, 3-char wire).

use std::time::Duration;

use serde_json::Value;

pub mod ahri;
pub mod anivia;
pub mod annie;
pub mod ashe;
pub mod brand;
pub mod caitlyn;
pub mod common;
pub mod cooldown;
pub mod diana;
pub mod darius;
pub mod ezreal;
pub mod garen;
pub mod helpers;
pub mod janna;
pub mod jhin;
pub mod jinx;
pub mod karma;
pub mod lulu;
pub mod lux;
pub mod master_yi;
pub mod miss_fortune;
pub mod morgana;
pub mod registry_generated;
pub mod shaco;
pub mod sona;
pub mod teemo;
pub mod themed_qwe;
pub mod thresh;
pub mod vayne;
pub mod veigar;
pub mod warwick;
pub mod yasuo;
pub mod zed;

use ahri::active_player_is_ahri;
use anivia::active_player_is_anivia;
use annie::active_player_is_annie;
use ashe::active_player_is_ashe;
use brand::active_player_is_brand;
use caitlyn::active_player_is_caitlyn;
use diana::active_player_is_diana;
use darius::active_player_is_darius;
use ezreal::active_player_is_ezreal;
use garen::active_player_is_garen;
use janna::active_player_is_janna;
use jhin::active_player_is_jhin;
use jinx::active_player_is_jinx;
use karma::active_player_is_karma;
use lulu::active_player_is_lulu;
use lux::active_player_is_lux;
use miss_fortune::active_player_is_miss_fortune;
use morgana::active_player_is_morgana;
use registry_generated::CHAMPION_REGISTRY;
use shaco::active_player_is_shaco;
use sona::active_player_is_sona;
use teemo::active_player_is_teemo;
use thresh::active_player_is_thresh;
use vayne::active_player_is_vayne;
use veigar::active_player_is_veigar;
use warwick::active_player_is_warwick;
use yasuo::active_player_is_yasuo;
use zed::active_player_is_zed;
pub use master_yi::*;

use helpers::champion_detected;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChampionLedVisual {
    None,
    // Hand-tuned custom effects
    MissFortune,
    MasterYi,
    Shaco,
    Lux,
    Jinx,
    Ahri,
    Ezreal,
    Thresh,
    Yasuo,
    Zed,
    Teemo,
    Anivia,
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
    Karma,
    // Themed palette: MYSTIC
    Diana,
    Lulu,
    // Themed palette: DEMACIA / NOXUS
    Garen,
    Darius,
    // Themed palette: HUNTER
    Jhin,
    Warwick,
    /// Index into `CHAMPION_REGISTRY` (3-char wire codes).
    Registry(u16),
}

pub const THEMED_POST_ABILITY_STRIKE_SUPPRESS: Duration = Duration::from_millis(480);

fn registry_champion_led(json: &Value) -> Option<ChampionLedVisual> {
    for (i, entry) in CHAMPION_REGISTRY.iter().enumerate() {
        if champion_detected(json, entry.needles, entry.needles) {
            return Some(ChampionLedVisual::Registry(i as u16));
        }
    }
    None
}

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
    } else if active_player_is_yasuo(json) {
        ChampionLedVisual::Yasuo
    } else if active_player_is_zed(json) {
        ChampionLedVisual::Zed
    } else if active_player_is_teemo(json) {
        ChampionLedVisual::Teemo
    } else if active_player_is_anivia(json) {
        ChampionLedVisual::Anivia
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
    } else if active_player_is_karma(json) {
        ChampionLedVisual::Karma
    } else if active_player_is_diana(json) {
        ChampionLedVisual::Diana
    } else if active_player_is_lulu(json) {
        ChampionLedVisual::Lulu
    } else if active_player_is_garen(json) {
        ChampionLedVisual::Garen
    } else if active_player_is_darius(json) {
        ChampionLedVisual::Darius
    } else if active_player_is_jhin(json) {
        ChampionLedVisual::Jhin
    } else if active_player_is_warwick(json) {
        ChampionLedVisual::Warwick
    } else if let Some(led) = registry_champion_led(json) {
        led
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
        ChampionLedVisual::MissFortune => Some(["Q", "W", "E", "R"][ix]),
        ChampionLedVisual::MasterYi => Some(["YQ", "YW", "YE", "YR"][ix]),
        ChampionLedVisual::Shaco => Some(["SQ", "SW", "SE", "SR"][ix]),
        ChampionLedVisual::Lux => Some(["LQ", "LW", "LE", "LR"][ix]),
        ChampionLedVisual::Jinx => Some(["JQ", "JW", "JE", "JR"][ix]),
        ChampionLedVisual::Ahri => Some(["HQ", "HW", "HE", "HR"][ix]),
        ChampionLedVisual::Ezreal => Some(["XQ", "XW", "XE", "XR"][ix]),
        ChampionLedVisual::Thresh => Some(["TQ", "TW", "TE", "TR"][ix]),
        ChampionLedVisual::Yasuo => Some(["AQ", "AW", "AE", "AR"][ix]),
        ChampionLedVisual::Zed => Some(["ZdQ", "ZdW", "ZdE", "ZdR"][ix]),
        ChampionLedVisual::Teemo => Some(["TmQ", "TmW", "TmE", "TmR"][ix]),
        ChampionLedVisual::Anivia => Some(["NvQ", "NvW", "NvE", "NvR"][ix]),
        ChampionLedVisual::Annie => Some(["NQ", "NW", "NE", "NR"][ix]),
        ChampionLedVisual::Brand => Some(["OQ", "OW", "OE", "OR"][ix]),
        ChampionLedVisual::Ashe => Some(["FQ", "FW", "FE", "FR"][ix]),
        ChampionLedVisual::Janna => Some(["IQ", "IW", "IE", "IR"][ix]),
        ChampionLedVisual::Veigar => Some(["GQ", "GW", "GE", "GR"][ix]),
        ChampionLedVisual::Vayne => Some(["VQ", "VW", "VE", "VR"][ix]),
        ChampionLedVisual::Morgana => Some(["PQ", "PW", "PE", "PR"][ix]),
        ChampionLedVisual::Caitlyn => Some(["KQ", "KW", "KE", "KR"][ix]),
        ChampionLedVisual::Sona => Some(["UQ", "UW", "UE", "UR"][ix]),
        ChampionLedVisual::Karma => Some(["BQ", "BW", "BE", "BR"][ix]),
        ChampionLedVisual::Diana => Some(["MQ", "MW", "ME", "MR"][ix]),
        ChampionLedVisual::Lulu => Some(["ZQ", "ZW", "ZE", "ZR"][ix]),
        ChampionLedVisual::Garen => Some(["CQ", "CW", "CE", "CR"][ix]),
        ChampionLedVisual::Darius => Some(["DQ", "DW", "DE", "DR"][ix]),
        ChampionLedVisual::Jhin => Some(["RQ", "RW", "RE", "RR"][ix]),
        ChampionLedVisual::Warwick => Some(["WQ", "WW", "WE", "WR"][ix]),
        ChampionLedVisual::Registry(i) => CHAMPION_REGISTRY
            .get(i as usize)
            .map(|entry| entry.wires[ix]),
    }
}
