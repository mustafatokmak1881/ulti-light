//! `[EFFECT] desk START/END …` — hangi görsel efektin ne zaman bittiğini görmek için.
//! Kapatmak: `ULTI_LIGHT_EFFECT_LOG=0` veya `false`.

use std::sync::OnceLock;

fn logging_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        match std::env::var("ULTI_LIGHT_EFFECT_LOG") {
            Ok(v) if v == "0" || v.eq_ignore_ascii_case("false") => false,
            _ => true,
        }
    })
}

pub struct EffectSpan {
    name: String,
    log: bool,
}

impl EffectSpan {
    pub fn begin(name: impl Into<String>) -> Self {
        let log = logging_enabled();
        let name = if log {
            let n = name.into();
            println!("[EFFECT] desk START {n}");
            n
        } else {
            String::new()
        };
        Self { name, log }
    }
}

impl Drop for EffectSpan {
    fn drop(&mut self) {
        if self.log {
            println!("[EFFECT] desk END {}", self.name);
        }
    }
}
