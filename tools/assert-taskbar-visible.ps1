[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'

try {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class NestDeskTaskbarProbe
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern IntPtr FindWindowW(string lpClassName, string lpWindowName);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool IsWindowVisible(IntPtr hWnd);
}
'@

    $hwnd = [NestDeskTaskbarProbe]::FindWindowW('Shell_TrayWnd', $null)
    $exists = $hwnd -ne [IntPtr]::Zero
    $visible = $exists -and [NestDeskTaskbarProbe]::IsWindowVisible($hwnd)

    [PSCustomObject]@{
        taskbar_visible = [bool]$visible
        hwnd = if ($exists) { ('0x{0:X}' -f $hwnd.ToInt64()) } else { $null }
    } | ConvertTo-Json -Compress

    if ($visible) {
        exit 0
    }

    exit 1
}
catch {
    [PSCustomObject]@{
        taskbar_visible = $false
        error = $_.Exception.Message
    } | ConvertTo-Json -Compress
    exit 1
}
