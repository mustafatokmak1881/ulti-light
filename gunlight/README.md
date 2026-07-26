# Gun Light (Tauri desktop)

npm run tauri build -- --target i686-pc-windows-msvc

Installable desktop build of the CS2 LED + gun aim bridge: one-click setup, system tray, launch at Windows login, automatic ESP32 firmware update.

## Requirements

- Rust (same as the rest of the repo)
- [Node.js](https://nodejs.org/) (for the Tauri CLI)
- Windows: [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) (usually preinstalled on Win10/11)

## Development

```bash
cd gunlight
npm install
npm run tauri dev
```

## Installer (.exe / .msi)

```bash
cd gunlight
# Embed latest gunlight ESP firmware (required for customer auto-flash)
bash ./scripts/copy-firmware.sh
# or: pwsh ./scripts/copy-firmware.ps1
npm run tauri build
```

On startup the app compares the bundled firmware SHA-256 to the last successful flash.
If they differ and an Espressif USB device is present, it updates the ESP32-C3 automatically
before opening the serial bridge.

Output: NSIS installer under `gunlight/src-tauri/target/release/bundle/`.

### Bundled firmware

Source crate: `rust-mpu6050/gunlight`  
Bundled path: `gunlight/src-tauri/resources/firmware/gunlight`

Without this file the app skips the flash step (useful for UI-only development).

## CLI (developers)

```bash
cd desktop
cargo run --release
```

## Layout

- `desktop/` — `ulti_light` library (CS2 + serial/BLE + MPU mouse)
- `rust-mpu6050/gunlight/` — ESP32-C3 firmware
- `gunlight/` — Tauri shell (setup UI, tray, autostart, espflash)
