//! BLE NUS stub — pure ESP-NOW build does not start a BLE stack.
//! `queue_tx` is a no-op so USB probe replies still work via MuxTx USB path.

pub fn queue_tx(_data: &[u8]) {}

#[inline]
pub fn ble_connected() -> bool {
    false
}
