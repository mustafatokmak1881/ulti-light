//! Reply path: USB serial (non-blocking). ESP-NOW is RX-only on slaves.

use embedded_io::{ErrorType, Write};
use esp_hal::usb_serial_jtag::UsbSerialJtagTx;
use esp_hal::Blocking;

use crate::usb_tx;

pub struct MuxTx<'a, 'd> {
    usb: &'a mut UsbSerialJtagTx<'d, Blocking>,
}

impl<'a, 'd> MuxTx<'a, 'd> {
    pub fn new(usb: &'a mut UsbSerialJtagTx<'d, Blocking>) -> Self {
        Self { usb }
    }
}

impl ErrorType for MuxTx<'_, '_> {
    type Error = core::convert::Infallible;
}

impl Write for MuxTx<'_, '_> {
    fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
        let _ = usb_tx::write_nb(self.usb, buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        let _ = self.usb.flush_tx_nb();
        Ok(())
    }
}
