Ulti Light ESP firmware (ELF) for one-shot espflash on first app launch.

Source (after cargo build --release in esp32c3-neopixel):
  ../../esp32c3-neopixel/target/riscv32imc-unknown-none-elf/release/esp32c3-serial

Copy here as:
  esp32c3-serial

Windows (from repo root ulti-light):
  copy esp32c3-neopixel\target\riscv32imc-unknown-none-elf\release\esp32c3-serial ultilight\src-tauri\firmware\esp32c3-serial

Linux/macOS:
  cp esp32c3-neopixel/target/riscv32imc-unknown-none-elf/release/esp32c3-serial ultilight/src-tauri/firmware/esp32c3-serial

Optional: set ULTILIGHT_FIRMWARE to a full path to override.
