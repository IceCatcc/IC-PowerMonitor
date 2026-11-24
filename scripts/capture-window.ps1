Add-Type -AssemblyName System.Drawing
Add-Type -Namespace E -Name W -MemberDefinition @'
public delegate bool EnumProc(IntPtr h, IntPtr l);
[DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
public struct RECT { public int Left, Top, Right, Bottom; }
'@

$target = (Get-Process power-monitor -ErrorAction SilentlyContinue | Select-Object -First 1).Id
"pid=$target"
$best = $null
$cb = [E.W+EnumProc]{
  param($h, $l)
  $procId = [uint32]0
  [void][E.W]::GetWindowThreadProcessId($h, [ref]$procId)
  if ($procId -eq $target) {
    $r = New-Object E.W+RECT
    [void][E.W]::GetWindowRect($h, [ref]$r)
    $wd = $r.Right - $r.Left; $ht = $r.Bottom - $r.Top
    if ($wd -gt 300 -and $ht -gt 300 -and [E.W]::IsWindowVisible($h)) {
      $area = $wd * $ht
      if (-not $script:best -or $area -gt $script:best.Area) {
        $script:best = @{ H = $h; W = $wd; Ht = $ht; L = $r.Left; T = $r.Top; Area = $area }
      }
    }
  }
  return $true
}
[void][E.W]::EnumWindows($cb, [IntPtr]::Zero)

if (-not $best) { "no big window"; exit 1 }
"main $($best.W)x$($best.Ht) at($($best.L),$($best.T)) hwnd=$($best.H)"

$bmp = New-Object System.Drawing.Bitmap $best.W, $best.Ht
$g = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $g.GetHdc()
$ok = [E.W]::PrintWindow($best.H, $hdc, 2)
$g.ReleaseHdc($hdc)
$g.Dispose()
$bmp.Save((Join-Path $env:TEMP "win.png"), [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
"PrintWindow=$ok"
