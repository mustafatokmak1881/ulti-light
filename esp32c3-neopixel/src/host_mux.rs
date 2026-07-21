//! Reply path: USB serial (non-blocking) + BLE NUS TX (when connected).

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

    pub fn send(&mut self, buf: &[u8]) {
        // BLE first so wall-powered + phone still gets replies if USB FIFO stalls.
        crate::ble_nus::queue_tx(buf);
        let _ = usb_tx::write_nb(self.usb, buf);
    }
}

impl ErrorType for MuxTx<'_, '_> {
    type Error = core::convert::Infallible;
}

impl Write for MuxTx<'_, '_> {
    fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
        self.send(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        let _ = self.usb.flush_tx_nb();
        Ok(())
    }
}
