Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public class TBQ {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
}
'@
$h = [TBQ]::FindWindowW('Shell_TrayWnd', $null)
"TRAY=0x{0:X} VISIBLE={1}" -f $h.ToInt64(), [TBQ]::IsWindowVisible($h)
