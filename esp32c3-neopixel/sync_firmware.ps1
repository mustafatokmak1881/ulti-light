# After: cargo build --release  (in esp32c3-neopixel)
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$Src = Join-Path $Root "target\riscv32imc-unknown-none-elf\release\esp32c3-serial"
$DstDir = Join-Path $Root "..\ultilight\src-tauri\firmware"
$Dst = Join-Path $DstDir "esp32c3-serial"
if (-not (Test-Path $Src)) {
  Write-Error "missing $Src — run: cargo build --release"
  exit 1
}
New-Item -ItemType Directory -Force -Path $DstDir | Out-Null
Copy-Item -Force $Src $Dst
Write-Host "synced $((Get-Item $Src).Length) bytes → $Dst"
