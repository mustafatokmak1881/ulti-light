//! Ulti Light desktop bridge — LoL + CS2 → ESP32-C3 NeoPixel (USB-serial).
mod bridge;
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
#[cfg(windows)]
mod win_bluetooth;

pub use bridge::{run_bridge, MirrorHook};
