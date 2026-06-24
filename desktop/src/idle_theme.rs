//! Idle ambient tema (`i0`…`i9`) — ESP firmware ile eşleşmeli.

use std::sync::atomic::{AtomicU8, Ordering};

pub const IDLE_THEME_COUNT: u8 = 10;

static THEME: AtomicU8 = AtomicU8::new(0);

#[derive(Clone, Copy, Debug)]
pub struct IdleThemeMeta {
    pub id: u8,
    pub name: &'static str,
    /// Arayüz önizleme rengi (#RRGGBB).
    pub preview_hex: &'static str,
}

pub const IDLE_THEMES: [IdleThemeMeta; 10] = [
    IdleThemeMeta {
        id: 0,
        name: "Alacakaranlık",
        preview_hex: "#3a7590",
    },
    IdleThemeMeta {
        id: 1,
        name: "Kehribar",
        preview_hex: "#c46e1a",
    },
    IdleThemeMeta {
        id: 2,
        name: "Gün batımı",
        preview_hex: "#c44a28",
    },
    IdleThemeMeta {
        id: 3,
        name: "Bal",
        preview_hex: "#c9a030",
    },
    IdleThemeMeta {
        id: 4,
        name: "Yosun",
        preview_hex: "#3d8a45",
    },
    IdleThemeMeta {
        id: 5,
        name: "Orkide",
        preview_hex: "#8a4a9a",
    },
    IdleThemeMeta {
        id: 6,
        name: "Gül",
        preview_hex: "#b84a62",
    },
    IdleThemeMeta {
        id: 7,
        name: "Buz",
        preview_hex: "#5a98b0",
    },
    IdleThemeMeta {
        id: 8,
        name: "Lavanta",
        preview_hex: "#7a68a8",
    },
    IdleThemeMeta {
        id: 9,
        name: "Mercan",
        preview_hex: "#c87050",
    },
];

#[inline]
pub fn clamp_theme(id: u8) -> u8 {
    id.min(IDLE_THEME_COUNT - 1)
}

pub fn get() -> u8 {
    clamp_theme(THEME.load(Ordering::Relaxed))
}

pub fn set(id: u8) {
    THEME.store(clamp_theme(id), Ordering::Relaxed);
}

pub fn wire_line() -> String {
    format!("i{}", get())
}

pub fn wire_line_for(id: u8) -> String {
    format!("i{}", clamp_theme(id))
}
