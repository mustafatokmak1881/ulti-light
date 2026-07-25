#!/usr/bin/env bash
# Build esp32c3-neopixel (if needed) and copy the release ELF into the Tauri bundle resources.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
FW_CRATE="$ROOT/esp32c3-neopixel"
OUT="$ROOT/ultilight/src-tauri/resources/firmware/esp32c3-neopixel"
ELF="$FW_CRATE/target/riscv32imc-unknown-none-elf/release/esp32c3-serial"

mkdir -p "$(dirname "$OUT")"
(
  cd "$FW_CRATE"
  cargo build --release
)
cp -f "$ELF" "$OUT"
echo "Copied firmware ELF -> $OUT"
sha256sum "$OUT" 2>/dev/null || shasum -a 256 "$OUT"
