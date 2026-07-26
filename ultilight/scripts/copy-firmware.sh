#!/usr/bin/env bash
# Build rust-mpu6050/gunlight and copy the release ELF into Tauri resources.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
FW_CRATE="$ROOT/rust-mpu6050/gunlight"
OUT="$ROOT/ultilight/src-tauri/resources/firmware/gunlight"
ELF="$FW_CRATE/target/riscv32imc-unknown-none-elf/release/gunlight"

mkdir -p "$(dirname "$OUT")"
(
  cd "$FW_CRATE"
  cargo build --release
)
cp -f "$ELF" "$OUT"
echo "Copied firmware ELF -> $OUT"
sha256sum "$OUT" 2>/dev/null || shasum -a 256 "$OUT"
