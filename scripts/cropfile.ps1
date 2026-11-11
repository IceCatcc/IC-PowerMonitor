Add-Type -AssemblyName System.Drawing

# args: srcFile x y w h scale outFile
$src = $args[0]
$x = [int]$args[1]
$y = [int]$args[2]
$w = [int]$args[3]
$h = [int]$args[4]
$scale = [float]$args[5]
$out = $args[6]

$img = [System.Drawing.Image]::FromFile($src)
$iw = $img.Width
$ih = $img.Height
$rect = New-Object System.Drawing.Rectangle($x, $y, $w, $h)
$crop = New-Object System.Drawing.Bitmap($w, $h)
$g = [System.Drawing.Graphics]::FromImage($crop)
$g.DrawImage($img, (New-Object System.Drawing.Rectangle(0, 0, $w, $h)), $rect, [System.Drawing.GraphicsUnit]::Pixel)
$g.Dispose()
$img.Dispose()

$big = New-Object System.Drawing.Bitmap([int]($w * $scale), [int]($h * $scale))
$g2 = [System.Drawing.Graphics]::FromImage($big)
$g2.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::NearestNeighbor
$g2.DrawImage($crop, 0, 0, $big.Width, $big.Height)
$g2.Dispose()
$crop.Dispose()

$big.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
$big.Dispose()
Write-Output "src=${iw}x${ih} -> $out"
