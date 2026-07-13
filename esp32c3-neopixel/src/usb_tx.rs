//! USB Serial/JTAG TX that must not block when no USB host is attached.
//!
//! `UsbSerialJtag::write` / `flush_tx` wait forever for the FIFO to drain. A wall
//! adapter only provides 5V — no USB host — so those calls hang before BLE starts.

use esp_hal::usb_serial_jtag::{UsbSerialJtag, UsbSerialJtagTx};
use esp_hal::Blocking;

/// Spins waiting for FIFO space; give up so BLE/LED keep running on power-only USB.
const USB_TX_SPINS: u32 = 20_000;

pub fn write_nb(tx: &mut UsbSerialJtagTx<'_, Blocking>, data: &[u8]) -> usize {
    let mut written = 0;
    for &b in data {
        let mut spins = 0u32;
        loop {
            match tx.write_byte_nb(b) {
                Ok(()) => {
                    written += 1;
                    break;
                }
                Err(nb::Error::WouldBlock) => {
                    spins = spins.saturating_add(1);
                    if spins >= USB_TX_SPINS {
                        let _ = tx.flush_tx_nb();
                        return written;
                    }
                }
                Err(nb::Error::Other(_)) => {
                    let _ = tx.flush_tx_nb();
                    return written;
                }
            }
        }
    }
    let _ = tx.flush_tx_nb();
    written
}

pub fn write_boot_banner(serial: &mut UsbSerialJtag<'_, Blocking>) {
    // Prefer the split TX API after split; before split use write_byte_nb on the whole device.
    let msg = b"\r\n[neopixel] ready\r\n";
    for &b in msg {
        let mut spins = 0u32;
        loop {
            match serial.write_byte_nb(b) {
                Ok(()) => break,
                Err(nb::Error::WouldBlock) => {
                    spins = spins.saturating_add(1);
                    if spins >= USB_TX_SPINS {
                        let _ = serial.flush_tx_nb();
                        return;
                    }
                }
                Err(nb::Error::Other(_)) => {
                    let _ = serial.flush_tx_nb();
                    return;
                }
            }
        }
    }
    let _ = serial.flush_tx_nb();
}
