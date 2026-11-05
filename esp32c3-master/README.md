# ESP32-C3 Master Dongle (ESP-NOW)

Receives FFT packets from the PC bridge over USB Serial-JTAG and broadcasts them via **ESP-NOW** to all UltiLight LED slaves.

No WiFi SSID / password required.

## Packet (PC → this dongle)

```
[0xAA] [bass] [mid] [treble] [0x55]
```

## ESP-NOW payload (this dongle → slaves)

```
[0x55] [0x4C] ['M'] [bass] [mid] [treble] [seq]
```

- Magic: `0x55 0x4C` ("UL")
- Type: `'M'` = music frame
- seq: rolling counter (for optional dedup on slave)

## Build

Same toolchain as the rest of the UltiLight ESP projects:

```bash
cd esp32c3-master
cargo build --release
# flash with your usual espflash / probe-rs flow
```

## Notes

- Broadcast address is used (all slaves receive).
- Encryption is disabled for simplicity; add LMK later if needed.
- The exact `esp-radio` ESP-NOW API surface can change between 0.18.x point releases — if `EspNow::new` or `PeerInfo` fails to compile, adjust the imports according to the crate docs of the locked version.
