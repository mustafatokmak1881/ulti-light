//! Reply path: USB serial + BLE NUS TX (when connected).

use embedded_io::{ErrorType, Write};

pub struct MuxTx<'a, U> {
    usb: &'a mut U,
}

impl<'a, U> MuxTx<'a, U> {
    pub fn new(usb: &'a mut U) -> Self {
        Self { usb }
    }
}

impl<U> ErrorType for MuxTx<'_, U>
where
    U: ErrorType,
{
    type Error = U::Error;
}

impl<U> Write for MuxTx<'_, U>
where
    U: Write,
{
    fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
        let n = self.usb.write(buf)?;
        crate::ble_nus::queue_tx(buf);
        Ok(n)
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        self.usb.flush()
    }
}
