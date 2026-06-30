//! CS2 → ESP32 serial lines (`C` + slot letter namespace, except `F` = gunshot).

/// Gunshot — single char for minimum latency.
pub const LINE_GUNSHOT: &str = "F";

pub const LINE_KILL: &str = "CK";
pub const LINE_HEADSHOT: &str = "CH";
pub const LINE_HIT: &str = "CI";
pub const LINE_DEATH: &str = "CX";
pub const LINE_HURT: &str = "CV";
pub const LINE_ASSIST: &str = "CA";
pub const LINE_ROUND_LIVE: &str = "CR";
pub const LINE_ROUND_WON: &str = "CW";
pub const LINE_ROUND_LOST: &str = "CL";
pub const LINE_BOMB_TICKER_ON: &str = "CB";
pub const LINE_BOMB_TICKER_OFF: &str = "CB0";
pub const LINE_BOMB_DEFUSED: &str = "CD";
pub const LINE_SMOKE_THROWN: &str = "CM";
pub const LINE_FLASH_THROWN: &str = "CJ";
pub const LINE_HE_THROWN: &str = "CE";
pub const LINE_SMOKED_OFF: &str = "CU000";

pub fn wire_smoked_level(level: u8) -> String {
    format!("CU{level:03}")
}

pub fn wire_flashed_level(level: u8) -> String {
    format!("CF{level:03}")
}

pub fn wire_bomb_ticker(active: bool, tenths: Option<u16>) -> String {
    if !active {
        return "CB0".to_string();
    }
    if let Some(t) = tenths.filter(|t| *t > 0) {
        format!("CB{t:03}")
    } else {
        "CB".to_string()
    }
}

pub fn line_for_event(ev: &super::Cs2Event) -> &'static str {
    match ev {
        super::Cs2Event::WeaponFired { .. } => LINE_GUNSHOT,
        super::Cs2Event::Kill { .. } => LINE_KILL,
        super::Cs2Event::HeadshotKill { .. } => LINE_HEADSHOT,
        super::Cs2Event::Hit { .. } => LINE_HIT,
        super::Cs2Event::Died { .. } => LINE_DEATH,
        super::Cs2Event::Hurt { .. } => LINE_HURT,
        super::Cs2Event::Assist => LINE_ASSIST,
        super::Cs2Event::RoundLive => LINE_ROUND_LIVE,
        super::Cs2Event::RoundWon => LINE_ROUND_WON,
        super::Cs2Event::RoundLost => LINE_ROUND_LOST,
        super::Cs2Event::BombTicker { active: false, .. } => LINE_BOMB_TICKER_OFF,
        super::Cs2Event::BombTicker { active: true, .. } => LINE_BOMB_TICKER_ON,
        super::Cs2Event::BombDefused => LINE_BOMB_DEFUSED,
        super::Cs2Event::SmokeThrown => LINE_SMOKE_THROWN,
        super::Cs2Event::FlashThrown => LINE_FLASH_THROWN,
        super::Cs2Event::HeGrenadeThrown => LINE_HE_THROWN,
        super::Cs2Event::SmokedOverlay { .. } => LINE_SMOKED_OFF,
        super::Cs2Event::FlashedOverlay { .. } => "CF000",
    }
}
