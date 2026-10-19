//! Ulti Light desktop bridge — LoL + CS2 → ESP32-C3 NeoPixel (WiFi runtime, BLE provision).
//! Also drives idle themes from system audio (music reactivity).
mod bridge;
mod diag_log;
mod lcu_led_effects;
mod led;
pub mod led_mirror;
mod led_preempt;
pub mod games;
pub mod idle_theme;
pub mod led_brightness;
pub mod ble_link;
pub mod link_hub;
pub mod serial_link;
pub mod services;
pub mod music_react;
pub mod wifi_link;
#[cfg(windows)]
mod win_bluetooth;

pub use bridge::{run_bridge, MirrorHook};
pub use music_react::{get_mode as get_led_mode, set_mode as set_led_mode, LedMode, idle_suppress_wire_line, game_allowed, idle_ambient_allowed};
pub use diag_log::{
    clear as clear_diag_log, desktop_export_path, entries as diag_entries, export_text as diag_export_text,
    log_app, log_bridge_started, log_cs2_event, log_cs2_fire, log_esp_link, log_esp_send,
    log_gsi_cfg_failed, log_gsi_cfg_installed, log_gsi_invalid_json, log_gsi_no_player_yet,
    log_gsi_post, log_gsi_server, log_lol_milestone, set_listener as set_diag_listener, status as diag_status,
    DiagEntry, DiagStatus,
};
