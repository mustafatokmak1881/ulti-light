//! `[EFFECT] esp START/END …` — short host event traces.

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
