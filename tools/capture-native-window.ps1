Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public class NDW {
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr ctx);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x,int y,int cx,int cy,uint flags);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
    public struct RECT { public int L,T,R,B; }
}
'@
[void][NDW]::SetProcessDpiAwarenessContext([IntPtr](-4))
$h = [NDW]::FindWindowW('NestDeskNativeWindow', $null)
if ($h -eq [IntPtr]::Zero) { throw 'NestDesk native window not found' }
$r = New-Object NDW+RECT
if (-not [NDW]::GetWindowRect($h, [ref]$r)) { throw 'GetWindowRect failed' }
# 临时置顶以便截图，拍完立刻恢复 HWND_BOTTOM
$HWND_TOPMOST = [IntPtr](-1); $HWND_BOTTOM = [IntPtr]1
[void][NDW]::SetWindowPos($h, $HWND_TOPMOST, 0,0,0,0, 0x13)
Start-Sleep -Milliseconds 250
$w = $r.R - $r.L; $ht = $r.B - $r.T
$bmp = New-Object System.Drawing.Bitmap($w, $ht)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($r.L, $r.T, 0, 0, (New-Object System.Drawing.Size($w,$ht)))
$g.Dispose()
[void][NDW]::SetWindowPos($h, $HWND_BOTTOM, 0,0,0,0, 0x13)
$out = 'E:\myzcode\.zcode\workspace\draft-25440958-6335-442d-aea5-4f4a4f0cfe02\nestdesk\tools\native-s2-first-frame.png'
$bmp.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
"SAVED $out ${w}x${ht}"
