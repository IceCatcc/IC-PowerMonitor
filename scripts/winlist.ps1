Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class WEnum {
  public delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lParam);
  [DllImport("user32.dll")] public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern int GetWindowLongW(IntPtr h, int idx);
  [DllImport("user32.dll")] public static extern IntPtr GetParent(IntPtr h);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
}
"@

$target = (Get-Process power-monitor -ErrorAction SilentlyContinue | Select-Object -First 1)
if (-not $target) { Write-Output "NO_PROCESS"; exit 1 }
$pid_ = $target.Id

$results = New-Object System.Collections.ArrayList
$cb = [WEnum+EnumProc]{
    param($h, $l)
    $p = 0
    [void][WEnum]::GetWindowThreadProcessId($h, [ref]$p)
    if ($p -eq $pid_) {
        $t = New-Object System.Text.StringBuilder 256
        [void][WEnum]::GetWindowTextW($h, $t, 256)
        $c = New-Object System.Text.StringBuilder 256
        [void][WEnum]::GetClassNameW($h, $c, 256)
        $r = New-Object WEnum+RECT
        [void][WEnum]::GetWindowRect($h, [ref]$r)
        $vis = [WEnum]::IsWindowVisible($h)
        $ex = [WEnum]::GetWindowLongW($h, -20)
        $par = [WEnum]::GetParent($h)
        $pc = New-Object System.Text.StringBuilder 256
        if ($par -ne [IntPtr]::Zero) { [void][WEnum]::GetClassNameW($par, $pc, 256) }
        [void]$results.Add(("hwnd=0x{0:X} vis={1} ex=0x{2:X} rect=({3},{4})-({5},{6}) class={7} parent='{9}' title='{8}'" -f [int64]$h, $vis, $ex, $r.L, $r.T, $r.R, $r.B, $c.ToString(), $t.ToString(), $pc.ToString()))
    }
    return $true
}
[void][WEnum]::EnumWindows($cb, [IntPtr]::Zero)
$results | ForEach-Object { Write-Output $_ }
