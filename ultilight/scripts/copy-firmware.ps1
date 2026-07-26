# Build rust-mpu6050/gunlight and copy the release ELF into Tauri resources.
$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$FwCrate = Join-Path $Root "rust-mpu6050\gunlight"
$Out = Join-Path $Root "ultilight\src-tauri\resources\firmware\gunlight"
$Elf = Join-Path $FwCrate "target\riscv32imc-unknown-none-elf\release\gunlight"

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
