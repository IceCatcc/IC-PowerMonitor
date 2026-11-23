Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Win {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern IntPtr FindWindow(string cls, string title);
}
"@

$p = Get-Process power-monitor -ErrorAction SilentlyContinue
$h = [IntPtr]::Zero
if ($p -and $p.MainWindowHandle -ne 0) { $h = $p.MainWindowHandle }
if ($h -eq [IntPtr]::Zero) { $h = [Win]::FindWindow($null, "电量监控") }

if ($h -ne [IntPtr]::Zero) {
    [void][Win]::ShowWindow($h, 9)   # SW_RESTORE
    [void][Win]::SetForegroundWindow($h)
    Write-Output "foreground ok"
} else {
    Write-Output "window not found"
}
