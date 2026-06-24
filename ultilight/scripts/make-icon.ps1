Add-Type -AssemblyName System.Drawing
$src = Join-Path $PSScriptRoot "..\..\desktop\assets\icon.png"
$dst = Join-Path $PSScriptRoot "..\src-tauri\icons\icon.ico"
$bmp = [System.Drawing.Bitmap]::FromFile($src)
$icon = [System.Drawing.Icon]::FromHandle($bmp.GetHicon())
$fs = [System.IO.File]::Create($dst)
$icon.Save($fs)
$fs.Close()
$bmp.Dispose()
Write-Host "Wrote $dst"
