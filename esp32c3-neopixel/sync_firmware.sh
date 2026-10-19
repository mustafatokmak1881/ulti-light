#!/usr/bin/env bash
# After: cargo build --release  (in esp32c3-neopixel)
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
SRC="$ROOT/target/riscv32imc-unknown-none-elf/release/esp32c3-serial"
DST="$ROOT/../ultilight/src-tauri/firmware/esp32c3-serial"
if [[ ! -f "$SRC" ]]; then
  echo "missing $SRC — run: cargo build --release"
  exit 1
fi
mkdir -p "$(dirname "$DST")"
cp -f "$SRC" "$DST"
echo "synced $(wc -c < "$SRC") bytes → $DST"
