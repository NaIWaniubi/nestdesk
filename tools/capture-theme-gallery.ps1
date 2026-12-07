[CmdletBinding()]
param(
    [string]$Exe = 'F:\dev-cache\nestdesk-target\release\nestdesk-native.exe',
    [string]$OutDir = 'F:\dev-cache\nestdesk-target\theme-gallery'
)

$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) {
    throw "Executable not found: $Exe"
}
if (Test-Path -LiteralPath $OutDir) {
    throw "Output directory already exists: $OutDir"
}
$profile = Join-Path $OutDir 'profile\NestDesk'
[void][System.IO.Directory]::CreateDirectory($profile)
$safeSettings = '{"groups":[{"name":"图片","exts":["png"]}],"alpha":{"shelf":254},"auto_watch":false,"radar":{"enabled":false,"interval_min":60,"feeds":[],"keywords":[]},"ai":{"base_url":"http://127.0.0.1:3065","api_key":"","model":"gpt-4o-mini"}}'
[System.IO.File]::WriteAllText((Join-Path $profile 'settings.json'), $safeSettings, (New-Object System.Text.UTF8Encoding($false)))
$themes = @('glass', 'glassdark', 'night', 'aurora', 'cyber', 'sunset', 'contrast', 'mist')
foreach ($theme in $themes) {
    $config = @{ theme = $theme } | ConvertTo-Json -Compress
    [System.IO.File]::WriteAllText((Join-Path $profile 'config.json'), $config, (New-Object System.Text.UTF8Encoding($false)))
    $screenshot = Join-Path $OutDir "$theme.png"
    $env:APPDATA = Split-Path -Parent $profile
    & $Exe --ui --route settings --smoke-exit-after-ms 2200 --screenshot $screenshot --screenshot-after-ms 1500
    if ($LASTEXITCODE -ne 0) {
        throw "Theme capture failed for $theme with exit code $LASTEXITCODE"
    }
    if (-not (Test-Path -LiteralPath $screenshot -PathType Leaf)) {
        throw "Theme screenshot missing for $theme"
    }
    Write-Host "PASS $theme"
}
Write-Host "Theme gallery: $OutDir"
