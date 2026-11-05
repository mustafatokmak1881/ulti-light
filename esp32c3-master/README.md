# ESP32-C3 Master Dongle (ESP-NOW) — Music only

This dongle exists **only for music-reactive lighting**.

- Game effects (LoL / CS2 LCU events)
- Idle themes
- Brightness / theme commands

…continue to use the existing USB / BLE paths. They do **not** go through this dongle.

## What it does

1. PC bridge captures system audio → FFT → Bass / Mid / Treble
2. Sends compact packets over USB Serial-JTAG to this Master
3. Master broadcasts them via **ESP-NOW** to all LED slaves
4. Slaves feed the values into the existing music-reactive LED path

No WiFi SSID / password required.

## Packet (PC → this dongle)

```
[0xAA] [bass:u8] [mid:u8] [treble:u8] [0x55]
```

## ESP-NOW payload (this dongle → slaves)

```
[0x55] [0x4C] ['M'] [bass] [mid] [treble] [seq]
```

- Magic: `0x55 0x4C` ("UL")
- Type: `'M'` = music frame only
- seq: rolling counter (slave can drop duplicates / reorder)

## Build

```bash
cd esp32c3-master
cargo build --release
# flash with espflash / probe-rs
```

## Notes

- Broadcast address is used (all slaves receive).
- Encryption disabled for simplicity.
- `esp-radio` 0.18 ESP-NOW API may need small adjustments on first build.
