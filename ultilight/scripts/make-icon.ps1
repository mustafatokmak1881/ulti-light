# Regenerates icons/icon.png (1024²) then icons/icon.ico for quick Windows packaging.
# Multi-size .ico is also rebuilt automatically by `cargo build` (see src-tauri/build.rs).
& (Join-Path $PSScriptRoot "render-icon.ps1")

Add-Type -AssemblyName System.Drawing
$src = Join-Path $PSScriptRoot "..\src-tauri\icons\icon.png"
$dst = Join-Path $PSScriptRoot "..\src-tauri\icons\icon.ico"
$bmp = [System.Drawing.Bitmap]::FromFile($src)
$icon = [System.Drawing.Icon]::FromHandle($bmp.GetHicon())
$fs = [System.IO.File]::Create($dst)
$icon.Save($fs)
$fs.Close()
$bmp.Dispose()
Write-Host "Wrote $dst"
