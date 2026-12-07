Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public class PW {
 [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
 public delegate bool EnumProc(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
 [DllImport("user32.dll")] public static extern IntPtr GetWindowDC(IntPtr h);
 [DllImport("gdi32.dll")] public static extern IntPtr CreateCompatibleDC(IntPtr hdc);
 [DllImport("gdi32.dll")] public static extern IntPtr CreateDIBSection(IntPtr hdc, ref BITMAPINFO bmi, uint usage, out IntPtr bits, IntPtr section, uint offset);
 [DllImport("gdi32.dll")] public static extern IntPtr SelectObject(IntPtr hdc, IntPtr obj);
 [DllImport("gdi32.dll")] public static extern bool DeleteObject(IntPtr obj);
 [DllImport("gdi32.dll")] public static extern bool DeleteDC(IntPtr hdc);
 [DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr hwnd, IntPtr hdc);
 [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
 [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L,T,R,B; }
 [StructLayout(LayoutKind.Sequential)] public struct BITMAPINFOHEADER { public uint biSize; public int biWidth,biHeight; public ushort biPlanes,biBitCount; public uint biCompression,biSizeImage; public int biXPelsPerMeter,biYPelsPerMeter; public uint biClrUsed,biClrImportant; }
 [StructLayout(LayoutKind.Sequential)] public struct RGBQUAD { public byte b,g,r,a; }
 [StructLayout(LayoutKind.Sequential)] public struct BITMAPINFO { public BITMAPINFOHEADER hdr; public RGBQUAD colors; }
 public static IntPtr Find(uint pid) {
  IntPtr found=IntPtr.Zero;
  EnumWindows((h,l)=>{ uint p; GetWindowThreadProcessId(h,out p); RECT r; GetWindowRect(h,out r); int w=r.R-r.L,ht=r.B-r.T; if(p==pid&&IsWindowVisible(h)&&w>=700&&w<=820&&ht>=500&&ht<=620) found=h; return true; },IntPtr.Zero);
  return found;
 }
}
'@
[void][PW]::SetProcessDpiAwarenessContext([IntPtr](-4))
$p = Get-Process nestdesk-native -ErrorAction Stop | Select-Object -First 1
$h = [PW]::Find($p.Id)
if ($h -eq [IntPtr]::Zero) { throw 'overlay not found' }
$r = New-Object PW+RECT
[void][PW]::GetWindowRect($h, [ref]$r)
$w=$r.R-$r.L; $ht=$r.B-$r.T
$screenDC=[PW]::GetWindowDC($h)
$memDC=[PW]::CreateCompatibleDC($screenDC)
$bmi=New-Object PW+BITMAPINFO
$bmi.hdr.biSize=40
$bmi.hdr.biWidth=$w; $bmi.hdr.biHeight=-$ht; $bmi.hdr.biPlanes=1; $bmi.hdr.biBitCount=32; $bmi.hdr.biCompression=0
$bits=[IntPtr]::Zero
$bmp=[PW]::CreateDIBSection($memDC,[ref]$bmi,0,[ref]$bits,[IntPtr]::Zero,0)
$old=[PW]::SelectObject($memDC,$bmp)
$ok=[PW]::PrintWindow($h,$memDC,2)
if (-not $ok) { throw "PrintWindow failed" }
$bmpOut=New-Object System.Drawing.Bitmap($w,$ht,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
$data=$bmpOut.LockBits((New-Object Drawing.Rectangle(0,0,$w,$ht)),[Drawing.Imaging.ImageLockMode]::WriteOnly,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
[Runtime.InteropServices.Marshal]::Copy($bits,0,$data.Scan0,$w*$ht*4)
$bmpOut.UnlockBits($data)
$out=$args[0]
$bmpOut.Save($out,[Drawing.Imaging.ImageFormat]::Png)
$bmpOut.Dispose()
[void][PW]::SelectObject($memDC,$old)
[void][PW]::DeleteObject($bmp)
[void][PW]::DeleteDC($memDC)
[void][PW]::ReleaseDC($h,$screenDC)
"SAVED $out ${w}x${ht}"
