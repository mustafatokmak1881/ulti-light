# Build esp32c3-neopixel (if needed) and copy the release ELF into the Tauri bundle resources.
$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$FwCrate = Join-Path $Root "esp32c3-neopixel"
$Out = Join-Path $Root "ultilight\src-tauri\resources\firmware\esp32c3-neopixel"
$Elf = Join-Path $FwCrate "target\riscv32imc-unknown-none-elf\release\esp32c3-serial"

New-Item -ItemType Directory -Force -Path (Split-Path $Out) | Out-Null
Push-Location $FwCrate
try {
  cargo build --release
} finally {
  Pop-Location
}
Copy-Item -Force $Elf $Out
Write-Host "Copied firmware ELF -> $Out"
Get-FileHash -Algorithm SHA256 $Out | Format-List
