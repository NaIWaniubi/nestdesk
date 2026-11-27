$ErrorActionPreference = 'Continue'
$p = Get-Process winmac -ErrorAction SilentlyContinue
if ($p) {
    $null = $p.CloseMainWindow()
    Start-Sleep -Seconds 3
    $p.Refresh()
    if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force; "KILLED-FORCE" } else { "CLOSED-GRACEFULLY" }
} else { "NOT-RUNNING" }
Start-Sleep -Seconds 2
# 验证系统任务栏已恢复（Shell_TrayWnd 存在且可见）
Add-Type @"
using System;using System.Runtime.InteropServices;
public class TB { [DllImport("user32.dll")] public static extern IntPtr FindWindowW([MarshalAs(UnmanagedType.LPWStr)]string c, [MarshalAs(UnmanagedType.LPWStr)]string t);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h); }
"@
$h = [TB]::FindWindowW("Shell_TrayWnd", $null)
"Shell_TrayWnd=0x$($h.ToString('X')) Visible=$([TB]::IsWindowVisible($h))"
