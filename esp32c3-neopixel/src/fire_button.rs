//! Trigger button on GPIO0 → host fire events (`UFIR:0` / `UFIR:1`).

use esp_hal::gpio::{Input, InputConfig, InputPin, Pull};

/// Stable samples required before reporting a press/release (~40–60 ms @ 20 ms tick).
const DEBOUNCE_SAMPLES: u8 = 3;

pub struct FireButton<'d> {
    pin: Input<'d>,
    /// Debounced pressed state (active-low button to GND).
    pressed: bool,
    last_raw: bool,
    stable_count: u8,
}

impl<'d> FireButton<'d> {
    pub fn new(pin: impl InputPin + 'd) -> Self {
        let pin = Input::new(pin, InputConfig::default().with_pull(Pull::Up));
        let raw = pin.is_low();
        Self {
            pin,
            pressed: false,
            last_raw: raw,
            stable_count: 0,
        }
    }

    /// Returns `Some(true)` on press, `Some(false)` on release, `None` if unchanged.
    pub fn poll(&mut self) -> Option<bool> {
        let raw = self.pin.is_low();
        if raw == self.last_raw {
            self.stable_count = self.stable_count.saturating_add(1);
        } else {
            self.last_raw = raw;
            self.stable_count = 1;
        }

        if self.stable_count < DEBOUNCE_SAMPLES {
            return None;
        }

        if raw != self.pressed {
            self.pressed = raw;
            Some(raw)
        } else {
            None
        }
    }
}
