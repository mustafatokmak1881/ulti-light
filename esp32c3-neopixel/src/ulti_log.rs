//! Boot / runtime stage log — always on USB serial (`println`).
//!
//! Watch the **last line before silence**: if the device reboots, the next
//! line will be the banner again. That pinpoints the crash stage.

use core::sync::atomic::{AtomicU32, Ordering};
use esp_println::println;

static SEQ: AtomicU32 = AtomicU32::new(0);

fn next() -> u32 {
    SEQ.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
}

#[inline]
pub fn stage(tag: &str, msg: &str) {
    let n = next();
    println!("[ulti][{n:04}][{tag}] {msg}");
}

#[inline]
pub fn ok(tag: &str, msg: &str) {
    let n = next();
    println!("[ulti][{n:04}][{tag}][ok] {msg}");
}

#[inline]
pub fn fail(tag: &str, msg: &str) {
    let n = next();
    println!("[ulti][{n:04}][{tag}][FAIL] {msg}");
}

#[inline]
pub fn warn(tag: &str, msg: &str) {
    let n = next();
    println!("[ulti][{n:04}][{tag}][warn] {msg}");
}
