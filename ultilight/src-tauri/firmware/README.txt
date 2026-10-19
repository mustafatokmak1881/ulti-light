esp32c3-serial — auto-synced ELF for one-shot / every-launch espflash.

Sources (newer wins when building Tauri):
  ../../esp32c3-neopixel/target/riscv32imc-unknown-none-elf/release/esp32c3-serial

Auto sync:
  • Tauri `build.rs` copies this file when the ESP release binary is newer.
  • After ESP build you can also run:
      esp32c3-neopixel/sync_firmware.ps1   (Windows)
      esp32c3-neopixel/sync_firmware.sh    (Linux/macOS)

Manual:
  copy /Y esp32c3-neopixel\target\riscv32imc-unknown-none-elf\release\esp32c3-serial ultilight\src-tauri\firmware\esp32c3-serial
