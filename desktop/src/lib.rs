//! Ulti Light desktop bridge — LoL + CS2 → ESP32-C3 NeoPixel (USB-serial).
pub mod ble_link;
mod bridge;
mod device_input;
pub mod games;
pub mod idle_theme;
mod lcu_led_effects;
mod led;
pub mod led_brightness;
mod led_preempt;
pub mod link_hub;
mod mpu_mouse;
pub mod serial_link;
pub mod services;
#[cfg(windows)]
mod win_bluetooth;

pub use bridge::run_bridge;
