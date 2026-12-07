[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Exe,

    [Parameter(Mandatory = $true)]
    [string]$OutDir
)

$ErrorActionPreference = 'Stop'
$exePath = (Resolve-Path -LiteralPath $Exe -ErrorAction Stop).Path
$outPath = [System.IO.Path]::GetFullPath($OutDir)
if (Test-Path -LiteralPath $outPath) {
    throw "Output directory already exists: $outPath"
}
if (Get-Process nestdesk-native -ErrorAction SilentlyContinue) {
    throw 'Stop other nestdesk-native instances before capturing transaction evidence.'
}

Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public class TR {
 [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
 [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
 [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 public struct RECT { public int L,T,R,B; }
 public static void Click(IntPtr h, int x, int y) {
  IntPtr lp = new IntPtr((y << 16) | (x & 0xFFFF));
  PostMessageW(h,0x0200,IntPtr.Zero,lp);
  PostMessageW(h,0x0201,IntPtr.Zero,lp);
  PostMessageW(h,0x0202,IntPtr.Zero,lp);
 }
}
'@
[void][TR]::SetProcessDpiAwarenessContext([IntPtr](-4))

[void][System.IO.Directory]::CreateDirectory($outPath)
$profile = Join-Path $outPath 'profile'
$data = Join-Path $profile 'NestDesk'
$sample = Join-Path $outPath 'sample'
$archived = Join-Path $sample 'inbox\文档\acceptance-report.txt'
$source = Join-Path $sample 'desktop\acceptance-report.txt'
[void][System.IO.Directory]::CreateDirectory($data)
$safeSettings = '{"groups":[{"name":"图片","exts":["png"]}],"alpha":{"shelf":254},"auto_watch":false,"radar":{"enabled":false,"interval_min":60,"feeds":[],"keywords":[]},"ai":{"base_url":"http://127.0.0.1:3065","api_key":"","model":"gpt-4o-mini"}}'
[System.IO.File]::WriteAllText((Join-Path $data 'settings.json'), $safeSettings, (New-Object System.Text.UTF8Encoding($false)))
[void][System.IO.Directory]::CreateDirectory((Split-Path -Parent $archived))
[void][System.IO.Directory]::CreateDirectory((Split-Path -Parent $source))
[System.IO.File]::WriteAllText($archived, "NestDesk transaction report acceptance`r`n", (New-Object System.Text.UTF8Encoding($false)))
$entry = [PSCustomObject]@{
    batch = 'acceptance-batch'
    old = $source
    new = $archived
    ts = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
}
[System.IO.File]::WriteAllText((Join-Path $data 'journal.jsonl'), (($entry | ConvertTo-Json -Compress) + "`n"), (New-Object System.Text.UTF8Encoding($false)))

$env:APPDATA = $profile
$process = Start-Process -NoNewWindow -FilePath $exePath -ArgumentList @('--ui', '--route', 'settings', '--smoke-exit-after-ms', '30000') -PassThru
$hwnd = [IntPtr]::Zero
try {
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    while ($hwnd -eq [IntPtr]::Zero -and [DateTime]::UtcNow -lt $deadline) {
        Start-Sleep -Milliseconds 250
        $process.Refresh()
        if (-not $process.HasExited -and $process.MainWindowHandle -ne [IntPtr]::Zero) {
            $hwnd = $process.MainWindowHandle
        }
    }
    if ($hwnd -eq [IntPtr]::Zero) {
        throw 'Overlay window was not created before the deadline.'
    }

    Start-Sleep -Milliseconds 12000
    $rect = New-Object TR+RECT
    [void][TR]::GetWindowRect($hwnd, [ref]$rect)
    $width = $rect.R - $rect.L
    $height = $rect.B - $rect.T
    $scaleX = $width / 760.0
    $scaleY = $height / 560.0
    [void][TR]::BringWindowToTop($hwnd)
    [void][TR]::SetForegroundWindow($hwnd)
    Start-Sleep -Milliseconds 700

    # Desktop tab -> second action row -> "撤销上批".
    $undoX = [int][math]::Round(378.0 * $scaleX)
    $undoY = [int][math]::Round(275.0 * $scaleY)
    [TR]::Click($hwnd, $undoX, $undoY)
    Start-Sleep -Milliseconds 1500

    $afterUndo = Join-Path $outPath 'desktop-after-undo.png'
    $afterUndoImage = New-Object System.Drawing.Bitmap($width, $height)
    $afterUndoGraphics = [System.Drawing.Graphics]::FromImage($afterUndoImage)
    $afterUndoGraphics.CopyFromScreen($rect.L, $rect.T, 0, 0, (New-Object System.Drawing.Size($width, $height)))
    $afterUndoGraphics.Dispose()
    $afterUndoImage.Save($afterUndo, [System.Drawing.Imaging.ImageFormat]::Png)
    $afterUndoImage.Dispose()

    # Third top tab -> "事务".
    $clickX = [int][math]::Round(378.0 * $scaleX)
    $clickY = [int][math]::Round(81.0 * $scaleY)
    [TR]::Click($hwnd, $clickX, $clickY)
    Start-Sleep -Milliseconds 1200

    $image = New-Object System.Drawing.Bitmap($width, $height)
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($rect.L, $rect.T, 0, 0, (New-Object System.Drawing.Size($width, $height)))
    $graphics.Dispose()
    $screenshot = Join-Path $outPath 'transactions.png'
    $image.Save($screenshot, [System.Drawing.Imaging.ImageFormat]::Png)
    $image.Dispose()

    $journalLines = @(Get-Content -LiteralPath (Join-Path $data 'journal.jsonl') | Where-Object { $_.Trim().Length -gt 0 }).Count
    $result = [PSCustomObject]@{
        ok = $true
        pid = $process.Id
        hwnd = $hwnd.ToString('X')
        rect = "$($rect.L),$($rect.T),$($rect.R),$($rect.B)"
        screenshot = $screenshot
        source_restored = Test-Path -LiteralPath $source -PathType Leaf
        archived_removed = -not (Test-Path -LiteralPath $archived)
        journal_lines = $journalLines
    }
    $result | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $outPath 'result.json') -Encoding UTF8
    $result | ConvertTo-Json
    if (-not $result.source_restored -or -not $result.archived_removed -or $journalLines -ne 0) {
        throw 'Transaction undo evidence did not match the expected file state.'
    }
}
finally {
    Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
    Wait-Process -Id $process.Id -Timeout 5 -ErrorAction SilentlyContinue
}
