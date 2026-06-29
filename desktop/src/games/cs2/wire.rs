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
pub const LINE_BOMB_PLANTED: &str = "CB";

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
        super::Cs2Event::BombPlanted => LINE_BOMB_PLANTED,
    }
}
