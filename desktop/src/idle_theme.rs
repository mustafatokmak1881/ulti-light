//! Idle ambient themes (`i0`…`i15`) — must match ESP firmware.

use std::sync::atomic::{AtomicU8, Ordering};

pub const IDLE_THEME_COUNT: u8 = 16;
/// Colorful = independent vivid spectrum (product default).
pub const DEFAULT_IDLE_THEME: u8 = 10;

static THEME: AtomicU8 = AtomicU8::new(DEFAULT_IDLE_THEME);

#[derive(Clone, Copy, Debug)]
pub struct IdleThemeMeta {
    pub id: u8,
    pub name: &'static str,
    pub preview_hex: &'static str,
}

pub const IDLE_THEMES: [IdleThemeMeta; 16] = [
    IdleThemeMeta { id: 0, name: "Twilight", preview_hex: "#3a7590" },
    IdleThemeMeta { id: 1, name: "Amber", preview_hex: "#c46e1a" },
    IdleThemeMeta { id: 2, name: "Sunset", preview_hex: "#c44a28" },
    IdleThemeMeta { id: 3, name: "Honey", preview_hex: "#c9a030" },
    IdleThemeMeta { id: 4, name: "Moss", preview_hex: "#3d8a45" },
    IdleThemeMeta { id: 5, name: "Orchid", preview_hex: "#8a4a9a" },
    IdleThemeMeta { id: 6, name: "Rose", preview_hex: "#b84a62" },
    IdleThemeMeta { id: 7, name: "Ice", preview_hex: "#5a98b0" },
    IdleThemeMeta { id: 8, name: "Lavender", preview_hex: "#7a68a8" },
    IdleThemeMeta { id: 9, name: "Coral", preview_hex: "#c87050" },
    IdleThemeMeta { id: 10, name: "Colorful", preview_hex: "#ff2a6a" },
    IdleThemeMeta { id: 11, name: "Neon Pulse", preview_hex: "#ff00aa" },
    IdleThemeMeta { id: 12, name: "Ocean Drift", preview_hex: "#1a6b8a" },
    IdleThemeMeta { id: 13, name: "Ember Storm", preview_hex: "#c42818" },
    IdleThemeMeta { id: 14, name: "Aurora Soft", preview_hex: "#4a9a7a" },
    IdleThemeMeta { id: 15, name: "Voltage", preview_hex: "#00e5ff" },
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
