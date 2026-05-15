//! Maç içi MF / Master Yi: çerçeve ve süre masaüstünde; ESP’ye `F:…` + `W:ms` + `c` gider (gecikme satırı, `thread::sleep` yok).

use std::time::Duration;

use super::ChampionLedVisual;

use crate::host_led::{
    blip_timeline, rain_timeline, timeline_poll_hold, wire_script_flat, yi_alpha_timeline,
    yi_meditate_timeline,
};

/// Eski `esp32c3-neopixel` sabitleri ile aynı.
mod p {
    pub const MF_E_RAIN_MS: u32 = 2000;
    pub const MF_R_RAIN_MS: u32 = 3000;
    pub const YI_E_RAIN_MS: u32 = 1900;
    pub const YI_R_RAIN_MS: u32 = 2800;
    pub const YI_W_MEDITATE_MS: u32 = 4200;
}

pub struct ThemedScript {
    pub lines: Vec<String>,
    pub poll_hold: Duration,
}

/// Oyun poll’unun LED ile çakışmaması için kabaca süre.
#[must_use]
pub fn themed_ability_script(
    led: ChampionLedVisual,
    slot_index: usize,
) -> Option<ThemedScript> {
    if !super::champions_needs_led_theme(led) {
        return None;
    }
    let ix = slot_index.min(3);
    let steps = match led {
        ChampionLedVisual::MissFortune => match ix {
            0 => blip_timeline(0, 255, 40, 255, 8),
            1 => blip_timeline(0, 90, 255, 255, 8),
            2 => rain_timeline(
                p::MF_E_RAIN_MS,
                218,
                14,
                32,
                false,
                4,
            ),
            _ => rain_timeline(
                p::MF_R_RAIN_MS,
                242,
                11,
                26,
                true,
                0,
            ),
        },
        ChampionLedVisual::MasterYi => match ix {
            0 => yi_alpha_timeline(),
            1 => yi_meditate_timeline(p::YI_W_MEDITATE_MS),
            2 => rain_timeline(
                p::YI_E_RAIN_MS,
                208,
                14,
                55,
                false,
                30,
            ),
            _ => rain_timeline(
                p::YI_R_RAIN_MS,
                246,
                28,
                102,
                false,
                31,
            ),
        },
        ChampionLedVisual::None => return None,
    };
    let poll_hold = timeline_poll_hold(&steps);
    let lines = wire_script_flat(&steps);
    Some(ThemedScript { lines, poll_hold })
}
