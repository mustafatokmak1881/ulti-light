//! Windows: request Bluetooth radio ON; open Settings as fallback.

use std::sync::atomic::{AtomicBool, Ordering};

static OPENED_SETTINGS: AtomicBool = AtomicBool::new(false);

/// Best-effort: turn Bluetooth radio on, then open Settings once if still needed.
#[cfg(windows)]
pub fn ensure_bluetooth_ready() {
    match try_enable_bluetooth_radio() {
        Ok(RadioEnableResult::AlreadyOn) => {}
        Ok(RadioEnableResult::TurnedOn) => {
            eprintln!("[ble] Bluetooth was off — requested ON via Windows Radio API");
        }
        Ok(RadioEnableResult::NoBluetoothRadio) => {
            eprintln!("[ble] No Bluetooth radio reported by Windows");
            open_bluetooth_settings_once();
        }
        Ok(RadioEnableResult::Denied) => {
            eprintln!("[ble] Bluetooth ON denied by user/system — opening Settings");
            open_bluetooth_settings_once();
        }
        Err(e) => {
            eprintln!("[ble] Could not request Bluetooth ON: {e}");
            open_bluetooth_settings_once();
        }
    }
}

#[cfg(not(windows))]
pub fn ensure_bluetooth_ready() {}

#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RadioEnableResult {
    AlreadyOn,
    TurnedOn,
    NoBluetoothRadio,
    Denied,
}

#[cfg(windows)]
fn try_enable_bluetooth_radio() -> Result<RadioEnableResult, String> {
    use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    // WinRT radio APIs need COM on this thread.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let access = Radio::RequestAccessAsync()
        .map_err(|e| format!("RequestAccessAsync: {e}"))?
        .get()
        .map_err(|e| format!("RequestAccessAsync wait: {e}"))?;

    if access != RadioAccessStatus::Allowed {
        return Ok(RadioEnableResult::Denied);
    }

    let radios = Radio::GetRadiosAsync()
        .map_err(|e| format!("GetRadiosAsync: {e}"))?
        .get()
        .map_err(|e| format!("GetRadiosAsync wait: {e}"))?;

    let n = radios.Size().map_err(|e| format!("Size: {e}"))?;
    let mut saw_bt = false;
    let mut turned_on = false;

    for i in 0..n {
        let radio = radios.GetAt(i).map_err(|e| format!("GetAt({i}): {e}"))?;
        let kind = radio.Kind().map_err(|e| format!("Kind: {e}"))?;
        if kind != RadioKind::Bluetooth {
            continue;
        }
        saw_bt = true;
        let state = radio.State().map_err(|e| format!("State: {e}"))?;
        if state == RadioState::On {
            continue;
        }
        let status = radio
            .SetStateAsync(RadioState::On)
            .map_err(|e| format!("SetStateAsync: {e}"))?
            .get()
            .map_err(|e| format!("SetStateAsync wait: {e}"))?;
        match status {
            RadioAccessStatus::Allowed => turned_on = true,
            _ => return Ok(RadioEnableResult::Denied),
        }
    }

    if !saw_bt {
        return Ok(RadioEnableResult::NoBluetoothRadio);
    }
    if turned_on {
        Ok(RadioEnableResult::TurnedOn)
    } else {
        Ok(RadioEnableResult::AlreadyOn)
    }
}

#[cfg(windows)]
fn open_bluetooth_settings_once() {
    if OPENED_SETTINGS.swap(true, Ordering::Relaxed) {
        return;
    }
    // `explorer` handles ms-settings: URIs reliably on Win10/11.
    match std::process::Command::new("explorer")
        .arg("ms-settings:bluetooth")
        .spawn()
    {
        Ok(_) => eprintln!("[ble] Opened Windows Bluetooth settings"),
        Err(e) => eprintln!("[ble] Failed to open Bluetooth settings: {e}"),
    }
}
