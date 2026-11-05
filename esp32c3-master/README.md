# ESP32-C3 Master Dongle — full ESP-NOW bridge

PC talks **USB Serial-JTAG** to this dongle only. Every command and music frame is broadcast via **ESP-NOW** to all UltiLight LED slaves.

No WiFi credentials, no BLE, no AP — pure peer-to-peer on fixed channel **1**.

## USB → ESP-NOW

| USB (from desktop) | ESP-NOW payload |
|--------------------|-----------------|
| `[0xAA][b][m][t][0x55]` | `[0x55][0x4C]['M'][b][m][t][seq]` |
| `[0x02][0x4D][seq16][6 packed]` | `[0x55][0x4C]['S'][seq16][6b][seq8]` |
| ASCII line + `\n` (e.g. `Q`, `i3`, `Bi50`) | `[0x55][0x4C]['C'][len][bytes…][seq]` |
| `ULTI-LIGHT:PROBE` | USB reply only: `ULTI-LIGHT:OK` |

## Build / flash

```bash
cd esp32c3-master
cargo build --release
# flash with espflash / probe-rs
```

Slaves (`esp32c3-neopixel`) must run the pure ESP-NOW firmware on the same channel.
