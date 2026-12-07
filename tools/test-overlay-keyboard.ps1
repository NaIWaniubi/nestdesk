$ErrorActionPreference = 'Stop'
$exe = 'E:\myzcode\.zcode\workspace\draft-25440958-6335-442d-aea5-4f4a4f0cfe02\nestdesk\nestdesk-native\target\debug\nestdesk-native.exe'
$metrics = 'E:\myzcode\.zcode\workspace\draft-25440958-6335-442d-aea5-4f4a4f0cfe02\nestdesk\nestdesk-native\target\keyboard-metrics.json'
$stdout = 'E:\myzcode\.zcode\workspace\draft-25440958-6335-442d-aea5-4f4a4f0cfe02\nestdesk\nestdesk-native\target\keyboard-stdout.log'
$stderr = 'E:\myzcode\.zcode\workspace\draft-25440958-6335-442d-aea5-4f4a4f0cfe02\nestdesk\nestdesk-native\target\keyboard-stderr.log'
foreach ($path in @($metrics, $stdout, $stderr)) { if (Test-Path $path) { Remove-Item $path } }
$launchBefore = Get-Date
$p = Start-Process -FilePath $exe -ArgumentList @('--ui','--route','search','--smoke-exit-after-ms','30000','--metrics',$metrics) -PassThru -RedirectStandardOutput $stdout -RedirectStandardError $stderr
$launchAfter = Get-Date
Write-Host ("launch_ms={0} pid={1} process_start={2:O} at {3:O}" -f ($launchAfter-$launchBefore).TotalMilliseconds, $p.Id, $p.StartTime, $launchAfter)
Start-Sleep -Seconds 2
Add-Type -TypeDefinition @'
using System; using System.Text; using System.Runtime.InteropServices;
public class SW {
 [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
 public delegate bool EnumProc(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
 [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
 public struct RECT { public int L,T,R,B; }
 public static IntPtr FindOverlay(uint pid) {
  IntPtr found=IntPtr.Zero;
  EnumWindows((h,l)=>{
   uint p; GetWindowThreadProcessId(h,out p); if(p!=pid||!IsWindowVisible(h)) return true;
   RECT r; GetWindowRect(h,out r); int w=r.R-r.L,ht=r.B-r.T;
   StringBuilder cls=new StringBuilder(256); GetClassNameW(h,cls,cls.Capacity);
   if(cls.ToString()=="NestDeskWindowHostV2" && w==760 && ht==560) found=h;
   return true;
  },IntPtr.Zero);
  return found;
 }
}
'@
[void][SW]::SetProcessDpiAwarenessContext([IntPtr](-4))
$h = [SW]::FindOverlay($p.Id)
if ($h -eq [IntPtr]::Zero) { throw 'overlay not found' }
$r = New-Object SW+RECT
[void][SW]::GetWindowRect($h, [ref]$r)
Write-Host ("overlay hwnd=0x{0:X} rect={1},{2},{3},{4} at {5:O}" -f $h.ToInt64(), $r.L, $r.T, $r.R, $r.B, (Get-Date))
foreach ($ch in 'hello'.ToCharArray()) {
  $ok = [SW]::PostMessageW($h, 0x0102, [IntPtr]([int][char]$ch), [IntPtr]::Zero)
  if (-not $ok) { throw "PostMessageW failed for $ch" }
  Write-Host ("posted {0} at {1:O}" -f $ch, (Get-Date))
  Start-Sleep -Milliseconds 80
}
Wait-Process -Id $p.Id -Timeout 40
Write-Host '--- stderr ---'
Get-Content $stderr -Raw
Write-Host '--- metrics ---'
Get-Content $metrics -Raw
