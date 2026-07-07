//! WS2812 on RMT — v1-publish `SmartLedsAdapter` pulse timings (esp-hal-smartled 0.17).
//!
//! `esp-hal-smartled2` multiplies pulse lengths by 2 for esp-hal 1.1; on our ESP32-C3 strip
//! that over-corrects and every bit reads as `1` → solid white. This module keeps the
//! proven v1 math on the esp-hal 1.1 RMT API.

use esp_println::println;
use esp_hal::{
    clock::Clocks,
    gpio::{interconnect::PeripheralOutput, Level},
    rmt::{Channel, Error as RmtError, PulseCode, Tx, TxChannelConfig, TxChannelCreator},
    Blocking,
};
use rgb::Grb;
use smart_leds::SmartLedsWrite;

const RMT_RAM_ONE_LED: usize = 3 * 8;

const SK68XX_CODE_PERIOD: u32 = 1250;
const SK68XX_T0H_NS: u32 = 400;
const SK68XX_T0L_NS: u32 = SK68XX_CODE_PERIOD - SK68XX_T0H_NS;
const SK68XX_T1H_NS: u32 = 850;
const SK68XX_T1L_NS: u32 = SK68XX_CODE_PERIOD - SK68XX_T1H_NS;

/// RMT pulse slots for `num_leds` GRB pixels + end marker.
pub const fn buffer_size(num_leds: usize) -> usize {
    num_leds * RMT_RAM_ONE_LED + 1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedError {
    BufferSizeExceeded,
    TransmissionError,
}

impl From<RmtError> for LedError {
    fn from(_: RmtError) -> Self {
        Self::TransmissionError
    }
}

pub struct Ws2812Strip<'ch, const BUFFER_SIZE: usize> {
    channel: Option<Channel<'ch, Blocking, Tx>>,
    rmt_buffer: [PulseCode; BUFFER_SIZE],
    pulses: (PulseCode, PulseCode),
}

impl<'ch, const BUFFER_SIZE: usize> Ws2812Strip<'ch, BUFFER_SIZE> {
    pub fn new<C, P>(channel: C, pin: P) -> Result<Self, esp_hal::rmt::ConfigError>
    where
        C: TxChannelCreator<'ch, Blocking>,
        P: PeripheralOutput<'ch>,
    {
        let config = TxChannelConfig::default()
            .with_clk_divider(1)
            .with_idle_output_level(Level::Low)
            .with_carrier_modulation(false)
            .with_idle_output(true);

        let channel = channel.configure_tx(&config)?.with_pin(pin);
        let src_clock = Clocks::get().apb_clock.as_mhz();
        let pulses = led_pulses_for_clock(src_clock);
        let mut rmt_buffer = [pulses.0; BUFFER_SIZE];
        rmt_buffer[BUFFER_SIZE - 1] = PulseCode::end_marker();

        Ok(Self {
            channel: Some(channel),
            rmt_buffer,
            pulses,
        })
    }
}

fn led_pulses_for_clock(src_clock: u32) -> (PulseCode, PulseCode) {
    (
        PulseCode::new(
            Level::High,
            ((SK68XX_T0H_NS * src_clock) / 1000) as u16,
            Level::Low,
            ((SK68XX_T0L_NS * src_clock) / 1000) as u16,
        ),
        PulseCode::new(
            Level::High,
            ((SK68XX_T1H_NS * src_clock) / 1000) as u16,
            Level::Low,
            ((SK68XX_T1L_NS * src_clock) / 1000) as u16,
        ),
    )
}

fn convert_channel_to_pulses<'a>(
    channel_value: u8,
    mut_iter: &mut impl Iterator<Item = &'a mut PulseCode>,
    pulses: (PulseCode, PulseCode),
) -> Result<(), LedError> {
    for position in [128, 64, 32, 16, 8, 4, 2, 1] {
        *mut_iter.next().ok_or(LedError::BufferSizeExceeded)? = match channel_value & position {
            0 => pulses.0,
            _ => pulses.1,
        };
    }
    Ok(())
}

fn convert_to_pulses<'a>(
    value: &[u8],
    mut_iter: &mut impl Iterator<Item = &'a mut PulseCode>,
    pulses: (PulseCode, PulseCode),
) -> Result<(), LedError> {
    for v in value {
        convert_channel_to_pulses(*v, mut_iter, pulses)?;
    }
    Ok(())
}

impl<'ch, const BUFFER_SIZE: usize> SmartLedsWrite for Ws2812Strip<'ch, BUFFER_SIZE> {
    type Error = LedError;
    type Color = Grb<u8>;

    fn write<T, I>(&mut self, iterator: T) -> Result<(), Self::Error>
    where
        T: IntoIterator<Item = I>,
        I: Into<Self::Color>,
    {
        let mut seq_iter = self.rmt_buffer.iter_mut();
        for item in iterator {
            let px: Grb<u8> = item.into();
            convert_to_pulses(&[px.g, px.r, px.b], &mut seq_iter, self.pulses)?;
        }
        *seq_iter
            .next()
            .ok_or(LedError::BufferSizeExceeded)? = PulseCode::end_marker();

        let channel = self.channel.take().unwrap();
        match channel.transmit(&self.rmt_buffer) {
            Ok(tx) => match tx.wait() {
                Ok(chan) => {
                    self.channel = Some(chan);
                    Ok(())
                }
                Err((e, chan)) => {
                    self.channel = Some(chan);
                    println!("[neopixel][rmt_err] wait: {:?}", e);
                    Err(LedError::TransmissionError)
                }
            },
            Err((e, chan)) => {
                self.channel = Some(chan);
                println!("[neopixel][rmt_err] transmit: {:?}", e);
                Err(LedError::TransmissionError)
            }
        }
    }
}
