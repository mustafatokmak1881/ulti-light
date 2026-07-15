//! BLE boot/advertise stages — always visible over USB serial (println).

use esp_println::println;

#[inline]
pub fn stage(msg: &str) {
    println!("[ble][stage] {msg}");
}

#[inline]
pub fn ok(msg: &str) {
    println!("[ble][ok] {msg}");
}

#[inline]
pub fn warn(msg: &str) {
    println!("[ble][warn] {msg}");
}

#[inline]
pub fn fail(msg: &str) {
    println!("[ble][fail] {msg}");
}
