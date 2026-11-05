//! What the LED ring is doing right now (reported in ULTI-HERE + HTTP).

#![allow(dead_code)]
use core::sync::atomic::{AtomicU8, Ordering};

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    Idle = 0,
    Music = 1,
    Game = 2,
}

static ACTIVITY: AtomicU8 = AtomicU8::new(0);

pub fn set(a: Activity) {
    ACTIVITY.store(a as u8, Ordering::Relaxed);
}

pub fn get() -> Activity {
    match ACTIVITY.load(Ordering::Relaxed) {
        1 => Activity::Music,
        2 => Activity::Game,
        _ => Activity::Idle,
    }
}

pub fn name() -> &'static str {
    match get() {
        Activity::Idle => "idle",
        Activity::Music => "music",
        Activity::Game => "game",
    }
}
