[CmdletBinding()]
param(
    [string]$Exe,
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$nativeRoot = Join-Path $repoRoot 'nestdesk-native'

if ([string]::IsNullOrWhiteSpace($Exe)) {
    $Exe = Join-Path $nativeRoot 'target\debug\nestdesk-native.exe'
}
if (-not $SkipBuild) {
    $env:CARGO_BUILD_JOBS = '2'
    $env:CARGO_PROFILE_DEV_DEBUG = '0'
    & cargo build --offline --manifest-path (Join-Path $nativeRoot 'Cargo.toml') --bin nestdesk-native
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }
}
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) {
    throw "Native executable not found: $Exe"
}
$Exe = (Resolve-Path -LiteralPath $Exe).Path

$script:passed = 0
$script:failed = 0

function Assert-True {
    param(
        [bool]$Condition,
        [string]$Message
    )
    if ($Condition) {
        $script:passed += 1
        Write-Host "PASS $Message"
    }
    else {
        $script:failed += 1
        Write-Host "FAIL $Message"
    }
}

function Invoke-Native {
    param([string[]]$Arguments)
    $previousPreference = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $output = & $Exe @Arguments 2>&1 | Out-String
        $exitCode = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $previousPreference
    }
    return [PSCustomObject]@{
        exit_code = $exitCode
        output = $output
    }
}

function Get-Sha256 {
    param([string]$Path)
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

$root = Join-Path ([System.IO.Path]::GetTempPath()) ("nestdesk-s5-cli-" + [guid]::NewGuid().ToString('N'))
[void][System.IO.Directory]::CreateDirectory($root)

try {
    $data = Join-Path $root 'data'
    [void][System.IO.Directory]::CreateDirectory($data)
    $settings = Join-Path $data 'settings.json'
    $v09 = '{"groups":[{"name":"图片","exts":["png"]}],"alpha":{"shelf":254},"auto_watch":false,"radar":{"enabled":false,"interval_min":60,"feeds":[],"keywords":[]},"ai":{"base_url":"http://127.0.0.1:3065","api_key":"","model":"gpt-4o-mini"}}'
    [System.IO.File]::WriteAllText($settings, $v09, (New-Object System.Text.UTF8Encoding($false)))
    $settingsHash = Get-Sha256 $settings
    $settingsMtime = (Get-Item -LiteralPath $settings).LastWriteTimeUtc

    $readonly = Invoke-Native @('--compat-readonly', '--data-dir', $data)
    Assert-True ($readonly.exit_code -eq 0) '--compat-readonly exits zero'
    Assert-True ($readonly.output -match [regex]::Escape($settings)) '--compat-readonly honors --data-dir'
    Assert-True ((Get-Sha256 $settings) -eq $settingsHash) '--compat-readonly preserves settings hash'
    Assert-True (((Get-Item -LiteralPath $settings).LastWriteTimeUtc) -eq $settingsMtime) '--compat-readonly preserves settings mtime'

    $compat = Invoke-Native @('--compat-selftest')
    Assert-True ($compat.exit_code -eq 0) '--compat-selftest exits zero'
    Assert-True ($compat.output -match '\d+ passed') '--compat-selftest reports passed tests'

    $doctorBefore = @(Get-ChildItem -LiteralPath $data -Force).Count
    $doctor = Invoke-Native @('--doctor', '--data-dir', $data)
    $doctorJson = $null
    try { $doctorJson = $doctor.output | ConvertFrom-Json } catch {}
    Assert-True ($doctor.exit_code -eq 0) '--doctor exits zero for valid data'
    Assert-True ($null -ne $doctorJson -and $doctorJson.ok -eq $true) '--doctor reports ok=true'
    Assert-True ($null -ne $doctorJson -and $doctorJson.read_only -eq $true) '--doctor declares read_only=true'
    Assert-True ((@(Get-ChildItem -LiteralPath $data -Force).Count) -eq $doctorBefore) '--doctor does not create or rotate files'

    $bundle = Join-Path $root 'bundle'
    $export = Invoke-Native @('--export-bundle', $bundle, '--data-dir', $data)
    Assert-True ($export.exit_code -eq 0) '--export-bundle exits zero'
    Assert-True (Test-Path -LiteralPath (Join-Path $bundle 'manifest.json') -PathType Leaf) '--export-bundle writes manifest.json'

    $importData = Join-Path $root 'import-data'
    $import = Invoke-Native @('--import-bundle', $bundle, '--data-dir', $importData)
    Assert-True ($import.exit_code -eq 0) '--import-bundle exits zero'
    Assert-True ((Get-Sha256 (Join-Path $importData 'settings.json')) -eq $settingsHash) '--import-bundle restores settings bytes'
    $backupDirs = @(Get-ChildItem -LiteralPath $importData -Directory -Filter 'backup-*')
    Assert-True ($backupDirs.Count -eq 1) '--import-bundle creates a pre-import backup directory'

    $autoParent = Join-Path $root 'auto-parent'
    [void][System.IO.Directory]::CreateDirectory($autoParent)
    $autoExport = Invoke-Native @('--export-bundle', $autoParent, '--data-dir', $data)
    $autoDirs = @(Get-ChildItem -LiteralPath $autoParent -Directory -Filter 'nestdesk-export-*')
    Assert-True ($autoExport.exit_code -eq 0) 'automatic export exits zero'
    Assert-True ($autoDirs.Count -eq 1) 'automatic export creates one timestamped directory'
    Assert-True (($autoDirs.Count -eq 1) -and ($autoDirs[0].Name -match '^nestdesk-export-\d{8}-\d{6}(-\d+)?$')) 'automatic export directory matches nestdesk-export-YYYYMMDD-HHMMSS'

    $badBundle = Join-Path $root 'bad-bundle'
    Copy-Item -LiteralPath $bundle -Destination $badBundle -Recurse
    [System.IO.File]::WriteAllText((Join-Path $badBundle 'settings.json'), '{"broken":', (New-Object System.Text.UTF8Encoding($false)))
    $badImportData = Join-Path $root 'bad-import-data'
    [void][System.IO.Directory]::CreateDirectory($badImportData)
    $sentinel = Join-Path $badImportData 'settings.json'
    [System.IO.File]::WriteAllText($sentinel, $v09, (New-Object System.Text.UTF8Encoding($false)))
    $sentinelHash = Get-Sha256 $sentinel
    $badImport = Invoke-Native @('--import-bundle', $badBundle, '--data-dir', $badImportData)
    Assert-True ($badImport.exit_code -ne 0) 'corrupt bundle is rejected'
    Assert-True ((Get-Sha256 $sentinel) -eq $sentinelHash) 'corrupt bundle leaves current data unchanged'

    $missingLegacy = Invoke-Native @('--launch-legacy', '--legacy-exe', (Join-Path $root 'missing-legacy.exe'))
    Assert-True ($missingLegacy.exit_code -ne 0) 'missing legacy executable fails'
    Assert-True ($missingLegacy.output -match 'legacy|Legacy|路径|找不到') 'missing legacy executable prints guidance'
}
finally {
    Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host "RESULT $script:passed passed / $script:failed failed"
if ($script:failed -gt 0 -or $script:passed -eq 0) {
    exit 1
}
exit 0
