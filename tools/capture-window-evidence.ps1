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
    throw 'Stop other nestdesk-native instances before capturing window evidence.'
}

[void][System.IO.Directory]::CreateDirectory($outPath)
$profile = Join-Path $outPath 'profile'
$data = Join-Path $profile 'NestDesk'
[void][System.IO.Directory]::CreateDirectory($data)
$safeSettings = '{"groups":[{"name":"图片","exts":["png"]}],"alpha":{"shelf":254},"auto_watch":false,"radar":{"enabled":false,"interval_min":60,"feeds":[],"keywords":[]},"ai":{"base_url":"http://127.0.0.1:3065","api_key":"","model":"gpt-4o-mini"}}'
[System.IO.File]::WriteAllText((Join-Path $data 'settings.json'), $safeSettings, (New-Object System.Text.UTF8Encoding($false)))
$env:APPDATA = $profile
$screenshot = Join-Path $outPath 'settings.png'
$process = Start-Process -NoNewWindow -FilePath $exePath -ArgumentList @(
    '--ui',
    '--route',
    'settings',
    '--smoke-exit-after-ms',
    '20000',
    '--screenshot',
    $screenshot,
    '--screenshot-after-ms',
    '3000'
) -PassThru
try {
    Start-Sleep -Seconds 8
    if ($process.HasExited) {
        throw "Native process exited before window inspection (exit $($process.ExitCode))."
    }
    $evidencePath = Join-Path $outPath 'windows.json'
    & (Join-Path $PSScriptRoot 'inspect-native-windows.ps1') -ProcessId $process.Id -Json |
        Set-Content -LiteralPath $evidencePath -Encoding UTF8
    $windows = Get-Content -LiteralPath $evidencePath -Raw | ConvertFrom-Json
    $visible = @($windows | Where-Object { $_.Visible -and $_.Class -eq 'NestDeskWindowHostV2' })
    if ($visible.Count -ne 3) {
        throw "Expected three visible NestDesk windows, found $($visible.Count)."
    }
    $taskbarJson = & (Join-Path $PSScriptRoot 'assert-taskbar-visible.ps1')
    if ($LASTEXITCODE -ne 0) {
        throw "Taskbar probe failed: $taskbarJson"
    }
    $taskbar = $taskbarJson | ConvertFrom-Json
    $result = [PSCustomObject]@{
        ok = $true
        pid = $process.Id
        screenshot = $screenshot
        evidence = $evidencePath
        visible_windows = $visible.Count
        taskbar_visible = $taskbar.taskbar_visible
    }
    $result | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $outPath 'result.json') -Encoding UTF8
    $result | ConvertTo-Json
}
finally {
    Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
    Wait-Process -Id $process.Id -Timeout 5 -ErrorAction SilentlyContinue
}
