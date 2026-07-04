//! Ambilight / film mode — captures primary screen and drives NeoPixel ring.

mod analyze;
mod capture;
mod wire;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::serial_link::AutoSerialPort;

pub use wire::{wire_film_color, wire_film_off};

const TICK_MS: u64 = 100;

pub struct FilmControl {
    enabled: AtomicBool,
}

impl FilmControl {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            enabled: AtomicBool::new(false),
        })
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }
}

pub fn spawn(serial: AutoSerialPort, control: Arc<FilmControl>) {
    thread::Builder::new()
        .name("ulti-film".into())
        .spawn(move || film_loop(serial, control))
        .ok();
}

fn film_loop(serial: AutoSerialPort, control: Arc<FilmControl>) {
    let mut was_on = false;
    loop {
        if !control.is_enabled() {
            if was_on {
                let _ = serial.send_line(wire_film_off());
                was_on = false;
            }
            thread::sleep(Duration::from_millis(250));
            continue;
        }
        was_on = true;
        if let Some((r, g, b)) = capture::sample_average_rgb() {
            let line = wire_film_color(r, g, b);
            let _ = serial.send_line(&line);
        }
        thread::sleep(Duration::from_millis(TICK_MS));
    }
}
