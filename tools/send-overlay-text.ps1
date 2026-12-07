Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public class SW {
 [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
 public delegate bool EnumProc(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
 [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
 public struct RECT { public int L,T,R,B; }
 public static IntPtr Find(uint pid) {
  IntPtr found=IntPtr.Zero;
  EnumWindows((h,l)=>{ uint p; GetWindowThreadProcessId(h,out p); RECT r; GetWindowRect(h,out r); int w=r.R-r.L,ht=r.B-r.T; if(p==pid&&IsWindowVisible(h)&&w>=700&&w<=820&&ht>=500&&ht<=620) found=h; return true; },IntPtr.Zero);
  return found;
 }
}
'@
[void][SW]::SetProcessDpiAwarenessContext([IntPtr](-4))
$p = Get-Process nestdesk-native -ErrorAction Stop | Select-Object -First 1
$h = [SW]::Find($p.Id)
if ($h -eq [IntPtr]::Zero) { throw 'overlay not found' }
$text = $args[0]
foreach ($ch in $text.ToCharArray()) {
  [void][SW]::PostMessageW($h, 0x0102, [IntPtr]([int][char]$ch), [IntPtr]::Zero)
  Start-Sleep -Milliseconds 40
}
"SENT $($text.Length) chars to 0x$($h.ToString('X'))"
