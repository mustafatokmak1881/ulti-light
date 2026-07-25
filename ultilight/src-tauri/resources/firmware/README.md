# Bundled ESP32-C3 firmware (ELF)

Copy the release ELF here before `npm run tauri build`:

```bash
cd ../../esp32c3-neopixel
cargo build --release
cp target/riscv32imc-unknown-none-elf/release/esp32c3-serial \
../ultilight/src-tauri/resources/firmware/esp32c3-neopixel
```

Or from repo root:

```bash
./ultilight/scripts/copy-firmware.sh
```

The Tauri app flashes this file on startup when its SHA-256 differs from the last successful flash stored in the local DB.
