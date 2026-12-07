[CmdletBinding()]
param(
    [int]$ProcessId,
    [switch]$Json
)

Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public class WI {
 public delegate bool EnumProc(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
 [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
 [DllImport("user32.dll")] public static extern int GetWindowLongW(IntPtr h, int i);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, System.Text.StringBuilder s, int n);
 [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint cmd);
 [DllImport("user32.dll")] public static extern bool GetLayeredWindowAttributes(IntPtr h, out uint key, out byte alpha, out uint flags);
 public struct RECT { public int L,T,R,B; }
}
'@
[void][WI]::SetProcessDpiAwarenessContext([IntPtr](-4))
if ($ProcessId -gt 0) {
    $p = Get-Process -Id $ProcessId -ErrorAction Stop
}
else {
    $p = Get-Process nestdesk-native -ErrorAction Stop | Select-Object -First 1
}
$list = [System.Collections.Generic.List[object]]::new()
[void][WI]::EnumWindows({
 param($h,$l)
 $pid2=0; [void][WI]::GetWindowThreadProcessId($h,[ref]$pid2)
 if ($pid2 -eq $p.Id) {
  $r=New-Object WI+RECT; [void][WI]::GetWindowRect($h,[ref]$r)
  $cls=New-Object System.Text.StringBuilder(256); [void][WI]::GetClassNameW($h,$cls,256)
  $ttl=New-Object System.Text.StringBuilder(256); [void][WI]::GetWindowTextW($h,$ttl,256)
  $key=0; $alpha=0; $flags=0; [void][WI]::GetLayeredWindowAttributes($h,[ref]$key,[ref]$alpha,[ref]$flags)
  $list.Add([PSCustomObject]@{ HWND=$h.ToString('X'); Title=$ttl.ToString(); Class=$cls.ToString(); Visible=[WI]::IsWindowVisible($h); Rect="$($r.L),$($r.T),$($r.R),$($r.B)"; ExStyle=('0x{0:X}' -f [WI]::GetWindowLongW($h,-20)); Style=('0x{0:X}' -f [WI]::GetWindowLongW($h,-16)); LayeredKey=$key; LayeredAlpha=$alpha; LayeredFlags=$flags; Top=([WI]::GetWindow($h,3) -eq $h) })
 }
 return $true
}, [IntPtr]::Zero)
if ($Json) {
    $list | ConvertTo-Json -Depth 4
}
else {
    $list | Format-List
}
