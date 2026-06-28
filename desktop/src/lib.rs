//! Ulti Light desktop bridge — LoL + CS2 → ESP32-C3 NeoPixel (USB-serial).
mod bridge;
mod lcu_led_effects;
mod led;
mod led_preempt;
pub mod games;
pub mod idle_theme;
pub mod launch_at_login;
pub mod led_brightness;
pub mod serial_link;
pub mod services;

pub use bridge::run_bridge;
