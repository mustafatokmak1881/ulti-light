Add-Type -AssemblyName System.Drawing

$size = 1024
$bmp = New-Object System.Drawing.Bitmap $size, $size
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
$g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
$g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality

$path = New-Object System.Drawing.Drawing2D.GraphicsPath
$radius = 224
$rect = New-Object System.Drawing.RectangleF 0, 0, $size, $size
$path.AddArc($rect.X, $rect.Y, $radius * 2, $radius * 2, 180, 90)
$path.AddArc($rect.Right - $radius * 2, $rect.Y, $radius * 2, $radius * 2, 270, 90)
$path.AddArc($rect.Right - $radius * 2, $rect.Bottom - $radius * 2, $radius * 2, $radius * 2, 0, 90)
$path.AddArc($rect.X, $rect.Bottom - $radius * 2, $radius * 2, $radius * 2, 90, 90)
$path.CloseFigure()

$brush = New-Object System.Drawing.Drawing2D.PathGradientBrush $path
$brush.CenterColor = [System.Drawing.Color]::FromArgb(255, 30, 51, 84)
$brush.SurroundColors = @([System.Drawing.Color]::FromArgb(255, 10, 15, 26))
$brush.CenterPoint = New-Object System.Drawing.PointF ($size / 2), ($size * 0.38)
$g.FillPath($brush, $path)

$pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(90, 36, 53, 86)), 2
$g.DrawPath($pen, $path)

$halo = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(24, 61, 139, 255))
$g.FillEllipse($halo, 212, 212, 600, 600)

$cx = $size / 2
$cy = $size / 2
$ringR = 268
$ledCount = 24

for ($i = 0; $i -lt $ledCount; $i++) {
    $angle = ($i / $ledCount) * [Math]::PI * 2 - [Math]::PI / 2
    $lx = $cx + $ringR * [Math]::Cos($angle)
    $ly = $cy + $ringR * [Math]::Sin($angle)
    $t = $i / $ledCount
    $r = [int](139 + (47 - 139) * $t)
    $gch = [int](108 + (212 - 108) * $t)
    $b = [int](255 + (255 - 255) * $t)
    $core = [System.Drawing.Color]::FromArgb(255, $r, $gch, $b)

    $glow = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(48, $core))
    $g.FillEllipse($glow, $lx - 20, $ly - 20, 40, 40)
    $mid = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(120, $core))
    $g.FillEllipse($mid, $lx - 13, $ly - 13, 26, 26)

    $state = $g.Save()
    $g.TranslateTransform($lx, $ly)
    $g.RotateTransform([float]($angle * 180 / [Math]::PI + 90))
    $led = New-Object System.Drawing.SolidBrush $core
    $g.FillRectangle($led, -11, -11, 22, 22)
    $hot = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(230, 240, 248, 255))
    $g.FillEllipse($hot, -4.5, -4.5, 9, 9)
    $g.Restore($state)
}

$coreBrush = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(245, 10, 18, 32))
$g.FillEllipse($coreBrush, $cx - 118, $cy - 118, 236, 236)
$ringBrush = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(70, 61, 139, 255))
$g.FillEllipse($ringBrush, $cx - 72, $cy - 72, 144, 144)
$center = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(230, 232, 244, 255))
$g.FillEllipse($center, $cx - 34, $cy - 34, 68, 68)

$dstTauri = Join-Path $PSScriptRoot "..\src-tauri\icons\icon.png"
$dstDesktop = Join-Path $PSScriptRoot "..\..\desktop\assets\icon.png"
$bmp.Save($dstTauri, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Save($dstDesktop, [System.Drawing.Imaging.ImageFormat]::Png)

$g.Dispose()
$bmp.Dispose()

Write-Host "Wrote $dstTauri"
