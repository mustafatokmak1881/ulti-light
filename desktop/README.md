# ulti-light (desktop)

Bridge for **League of Legends** (Live Client + LCU) and **Counter-Strike 2** (GSI) → ESP32-C3 NeoPixel over USB-serial or BLE.

Also drives the selected idle theme from **system audio** (music reactivity).

## Music reactivity

When the bridge is running, the desktop captures the default output mix (WASAPI loopback) and sends intensity packets:

| Line | Meaning |
|------|---------|
| `m0` … `m255` | Audio level (0 = silence / return to normal idle pulse) |

ESP keeps the last level for ~280 ms. While music is active the idle theme pulse follows the audio instead of the slow heartbeat. Game effects (R, gunshots, etc.) still fully preempt.

## Protocol notes (selected)

- Handshake: `ULTI-LIGHT:PROBE` → `ULTI-LIGHT:OK`
- Idle theme: `i0` … `i9`
- Brightness: `Bi0`…`Bi100` (idle), `Bf0`…`Bf100` (FX)
- Music: `m0`…`m255`
