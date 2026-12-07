Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public class OW {
 [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
 public delegate bool EnumProc(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
 [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a,int x,int y,int cx,int cy,uint f);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
 [DllImport("user32.dll")] public static extern IntPtr SetActiveWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern IntPtr SetFocus(IntPtr h);
 public struct RECT { public int L,T,R,B; }
 public static IntPtr Find(uint pid) {
  IntPtr found = IntPtr.Zero;
  EnumWindows((h,l) => {
   uint p; GetWindowThreadProcessId(h,out p);
   RECT r; GetWindowRect(h,out r);
   int w=r.R-r.L, ht=r.B-r.T;
   if (p==pid && IsWindowVisible(h) && w>=700 && w<=820 && ht>=500 && ht<=620) found=h;
   return true;
  }, IntPtr.Zero);
  return found;
 }
}
'@
[void][OW]::SetProcessDpiAwarenessContext([IntPtr](-4))
$p = Get-Process nestdesk-native -ErrorAction Stop | Select-Object -First 1
$h = [OW]::Find($p.Id)
if ($h -eq [IntPtr]::Zero) { throw 'overlay window not found' }
$r = New-Object OW+RECT
[void][OW]::GetWindowRect($h, [ref]$r)
[void][OW]::SetWindowPos($h, [IntPtr](-1), 0,0,0,0, 0x13)
[void][OW]::BringWindowToTop($h)
[void][OW]::SetForegroundWindow($h)
[void][OW]::SetActiveWindow($h)
[void][OW]::SetFocus($h)
Start-Sleep -Milliseconds 600
$w=$r.R-$r.L; $ht=$r.B-$r.T
$bmp = New-Object System.Drawing.Bitmap($w,$ht)
$g=[System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($r.L,$r.T,0,0,(New-Object System.Drawing.Size($w,$ht)))
$g.Dispose()
$out=$args[0]
$bmp.Save($out,[System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
"SAVED $out ${w}x${ht}"
