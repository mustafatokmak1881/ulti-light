npm run tauri build -- --target i686-pc-windows-msvc

 Ulti Light (Tauri desktop)

Installable desktop build of the LoL LED bridge: one-click setup, system tray, launch at Windows login.

## Requirements

- Rust (same as the rest of the repo)
- [Node.js](https://nodejs.org/) (for the Tauri CLI)
- Windows: [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) (usually preinstalled on Win10/11)

## Development

```bash
cd ultilight
npm install
npm run tauri dev
```

## Installer (.exe / .msi)

```bash
cd ultilight
npm run tauri build
```

Output: NSIS installer under `ultilight/src-tauri/target/release/bundle/`.

After setup the user clicks **Install and run in background**; the app moves to the tray and the LED bridge starts. Later Windows sessions start silently with `--background` (Tauri autostart only — no separate console app).

## CLI (developers)

The console build still lives in `desktop/`:

```bash
cd desktop
cargo run --release
```

## Layout

- `desktop/` — `ulti_light` library (LCU + Live Client + serial)
- `ultilight/` — Tauri shell (setup UI, tray, autostart)
