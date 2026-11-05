# UltiLight PC Audio Bridge

Captures system audio (WASAPI loopback / Stereo Mix), runs FFT, extracts Bass / Mid / Treble and sends compact packets over USB Serial to the ESP32-C3 Master Dongle.

## Packet format (PC → Master)

```
[0xAA] [bass:u8] [mid:u8] [treble:u8] [0x55]
```

## Build & Run

```bash
cd pc-bridge
cargo run --release -- --port COM3
# or auto-detect:
cargo run --release
```

On Windows enable **Stereo Mix** (or use a virtual cable) as the default input device so system audio is captured.

## Dependencies

- cpal
- rustfft
- serialport
- clap
