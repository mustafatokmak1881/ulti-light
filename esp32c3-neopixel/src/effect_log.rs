//! `[EFFECT] esp START/END …` — firmware tarafında hangi NPX dalının çalıştığı ve sırada bitişi.
//! (Şimdilik her zaman açık; gerekirse sabit ile kapatılabilir.)

use esp_println::println;

const EFFECT_LOG_ENABLED: bool = true;

pub struct EffectTrace {
    tag: &'static str,
    log: bool,
}

impl EffectTrace {
    pub fn start(tag: &'static str) -> Self {
        let log = EFFECT_LOG_ENABLED;
        if log {
            println!("[EFFECT] esp START {tag}");
        }
        Self { tag, log }
    }
}

impl Drop for EffectTrace {
    fn drop(&mut self) {
        if self.log {
            println!("[EFFECT] esp END {}", self.tag);
        }
    }
}

/// `NPX:` sonrası ham argüman dilimi (ör. `CLEAR`, `SOLID:…`).
pub fn tag_for_npx_rest(rest: &str) -> &'static str {
    let b = rest.as_bytes();
    if b.is_empty() {
        return "npx_empty";
    }
    if rest.eq_ignore_ascii_case("CLEAR") {
        return "npx_clear";
    }
    if rest.len() >= 6 && rest[..6].eq_ignore_ascii_case("SOLID:") {
        return "npx_solid";
    }
    if rest.len() >= 6 && rest[..6].eq_ignore_ascii_case("FLASH:") {
        return "npx_flash";
    }
    if rest.len() >= 10 && rest[..10].eq_ignore_ascii_case("CHASESNPD:") {
        return "npx_chase_soft_duration";
    }
    if rest.len() >= 9 && rest[..9].eq_ignore_ascii_case("CHASESNP:") {
        return "npx_chase_soft_loops";
    }
    if rest.len() >= 10 && rest[..10].eq_ignore_ascii_case("BREATHENP:") {
        return "npx_breathe";
    }
    if rest.len() >= 6 && rest[..6].eq_ignore_ascii_case("CHASE:") {
        return "npx_chase";
    }
    if rest.len() >= 5 && rest[..5].eq_ignore_ascii_case("VOUT:") {
        return "npx_vout";
    }
    if rest.len() >= 7 && rest[..7].eq_ignore_ascii_case("RAINNP:") {
        return "npx_rain_no_preempt";
    }
    if rest.len() >= 5 && rest[..5].eq_ignore_ascii_case("RAIN:") {
        return "npx_rain";
    }
    if rest.len() >= 6 && rest[..6].eq_ignore_ascii_case("MFULT:") {
        return "npx_mfult_channel";
    }
    "npx_unknown"
}
