Add-Type -AssemblyName System.Drawing

$outDir = Join-Path (Split-Path $PSScriptRoot -Parent) "src-tauri\icons"
if (!(Test-Path $outDir)) { New-Item -ItemType Directory -Path $outDir | Out-Null }

function New-RoundedRect($x, $y, $w, $h, $r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function New-AppIcon([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap($size, $size)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.Clear([System.Drawing.Color]::Transparent)

    $pad = [Math]::Max(1, [int]($size * 0.04))
    $side = $size - $pad * 2
    $r = [Math]::Max(2, [int]($size * 0.22))
    $bg = New-RoundedRect $pad $pad $side $side $r
    $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        (New-Object System.Drawing.Point(0, 0)),
        (New-Object System.Drawing.Point($size, $size)),
        [System.Drawing.Color]::FromArgb(255, 24, 30, 44),
        [System.Drawing.Color]::FromArgb(255, 12, 16, 26))
    $g.FillPath($brush, $bg)

    # battery body
    $bw = [int]($side * 0.52)
    $bh = [int]($side * 0.34)
    $bx = [int](($size - $bw) / 2)
    $by = [int](($size - $bh) / 2)
    $radius = [Math]::Max(1, [int]($bh * 0.28))
    $body = New-RoundedRect $bx $by $bw $bh $radius
    $penW = [Math]::Max(1.0, $size * 0.055)
    $pen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 74, 222, 128), $penW)
    $g.DrawPath($pen, $body)

    # battery cap
    $capW = [Math]::Max(1, [int]($bw * 0.09))
    $capH = [int]($bh * 0.42)
    $capBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 74, 222, 128))
    $capX = $bx + $bw + [Math]::Max(1, [int]($size * 0.018))
    $capY = $by + [int](($bh - $capH) / 2)
    $g.FillRectangle($capBrush, $capX, $capY, $capW, $capH)

    # fill bars
    $innerPad = [Math]::Max(1, [int]($bw * 0.1))
    $barCount = 3
    $gap = [Math]::Max(1, [int]($bw * 0.06))
    $barW = [int](($bw - $innerPad * 2 - $gap * ($barCount - 1)) / $barCount)
    $barH = $bh - $innerPad * 2
    $fillBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 74, 222, 128))
    for ($i = 0; $i -lt $barCount; $i++) {
        $x = $bx + $innerPad + $i * ($barW + $gap)
        $g.FillRectangle($fillBrush, $x, ($by + $innerPad), $barW, $barH)
    }

    $g.Dispose()
    return $bmp
}

foreach ($s in 32, 64, 128, 256, 512) {
    $bmp = New-AppIcon $s
    $name = switch ($s) {
        32 { "32x32.png" }
        128 { "128x128.png" }
        256 { "128x128@2x.png" }
        512 { "icon.png" }
        default { "64x64.png" }
    }
    $bmp.Save((Join-Path $outDir $name), [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
}

# Build multi-size ICO (PNG-encoded entries, Vista+)
$sizes = 16, 24, 32, 48, 64, 128, 256
$pngs = @()
foreach ($s in $sizes) {
    $bmp = New-AppIcon $s
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $pngs += , $ms.ToArray()
    $bmp.Dispose()
    $ms.Dispose()
}

$icoPath = Join-Path $outDir "icon.ico"
$fs = [System.IO.File]::Create($icoPath)
$bw = New-Object System.IO.BinaryWriter($fs)
$bw.Write([UInt16]0)            # reserved
$bw.Write([UInt16]1)            # type = icon
$bw.Write([UInt16]$sizes.Count) # count
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]
    $dim = if ($s -ge 256) { 0 } else { $s }
    $bw.Write([Byte]$dim)
    $bw.Write([Byte]$dim)
    $bw.Write([Byte]0)
    $bw.Write([Byte]0)
    $bw.Write([UInt16]1)
    $bw.Write([UInt16]32)
    $bw.Write([UInt32]$pngs[$i].Length)
    $bw.Write([UInt32]$offset)
    $offset += $pngs[$i].Length
}
foreach ($p in $pngs) { $bw.Write($p) }
$bw.Flush()
$bw.Close()
$fs.Close()

Get-ChildItem $outDir | Select-Object Name, Length
