[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Version,

    [string]$TargetDir = 'F:\dev-cache\nestdesk-target',

    [switch]$SkipTests,

    [switch]$SkipResourceCheck,

    [int]$MeasureWarmupSeconds = 90,

    [int]$MeasureSeconds = 120
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$nativeRoot = Join-Path $repoRoot 'nestdesk-native'
$releaseRoot = Join-Path $repoRoot 'release'
$packageDir = Join-Path $releaseRoot $Version
$zipPath = Join-Path $releaseRoot "$Version.zip"
$hashPath = Join-Path $releaseRoot "$Version.zip.sha256"

if ($Version -notmatch '^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$') {
    throw 'Version must be a safe directory name.'
}
if (Test-Path -LiteralPath $packageDir) {
    throw "Release directory already exists: $packageDir"
}
if (Test-Path -LiteralPath $zipPath) {
    throw "Release archive already exists: $zipPath"
}
if (Test-Path -LiteralPath $hashPath) {
    throw "Release hash file already exists: $hashPath"
}

$env:CARGO_TARGET_DIR = $TargetDir
$env:CARGO_BUILD_JOBS = '1'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_PROFILE_RELEASE_DEBUG = '0'
$env:RUST_MIN_STACK = '33554432'

function Invoke-Checked {
    param([string]$Exe, [string[]]$Arguments)
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Exe failed with exit code $LASTEXITCODE"
    }
}

Invoke-Checked cargo @('fmt', '--all', '--manifest-path', (Join-Path $nativeRoot 'Cargo.toml'), '--', '--check')
if (-not $SkipTests) {
    Invoke-Checked cargo @('test', '--offline', '--all-targets', '--manifest-path', (Join-Path $nativeRoot 'Cargo.toml'), '--', '--test-threads=1')
    Invoke-Checked cargo @('clippy', '--offline', '--all-targets', '--manifest-path', (Join-Path $nativeRoot 'Cargo.toml'), '--', '-D', 'warnings')
}
Invoke-Checked cargo @('build', '--offline', '--release', '--manifest-path', (Join-Path $nativeRoot 'Cargo.toml'))

$exe = Join-Path $TargetDir 'release\nestdesk-native.exe'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    throw "Release executable not found: $exe"
}

Invoke-Checked powershell.exe @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $repoRoot 'tools\check-forbidden-apis.ps1'))
Invoke-Checked powershell.exe @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $repoRoot 'tools\check-licenses.ps1'))
Invoke-Checked powershell.exe @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $repoRoot 'tools\test-s5-cli.ps1'), '-Exe', $exe, '-SkipBuild')
Invoke-Checked powershell.exe @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $repoRoot 'tools\test-measure-native.ps1'))

$measureEvidence = $null
if (-not $SkipResourceCheck) {
    $measureEvidence = Join-Path ([System.IO.Path]::GetTempPath()) ("nestdesk-$Version-measure-" + [guid]::NewGuid().ToString('N') + '.json')
    $measureMetrics = Join-Path ([System.IO.Path]::GetTempPath()) ("nestdesk-$Version-metrics-" + [guid]::NewGuid().ToString('N') + '.json')
    Invoke-Checked powershell.exe @(
        '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $repoRoot 'tools\measure-native.ps1'),
        '-Exe', $exe, '-Seconds', [string]$MeasureSeconds, '-WarmupSeconds', [string]$MeasureWarmupSeconds,
        '-Out', $measureEvidence, '-Metrics', $measureMetrics
    )
}

New-Item -ItemType Directory -Path $packageDir | Out-Null
Copy-Item -LiteralPath $exe -Destination (Join-Path $packageDir 'nestdesk-native.exe')
if ($null -ne $measureEvidence) {
    Copy-Item -LiteralPath $measureEvidence -Destination (Join-Path $packageDir 'measure.json')
    Remove-Item -LiteralPath $measureEvidence -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $measureMetrics -Force -ErrorAction SilentlyContinue
}
Copy-Item -LiteralPath (Join-Path $repoRoot 'LICENSE') -Destination (Join-Path $packageDir 'LICENSE')
Copy-Item -LiteralPath (Join-Path $repoRoot 'NOTICE') -Destination (Join-Path $packageDir 'NOTICE')
Copy-Item -LiteralPath (Join-Path $repoRoot 'THIRD-PARTY.md') -Destination (Join-Path $packageDir 'THIRD-PARTY.md')
Copy-Item -LiteralPath (Join-Path $repoRoot 'THIRD_PARTY_LICENSES') -Destination (Join-Path $packageDir 'THIRD_PARTY_LICENSES') -Recurse
$releaseNotes = Join-Path $repoRoot "RELEASE-$Version.md"
if (Test-Path -LiteralPath $releaseNotes -PathType Leaf) {
    Copy-Item -LiteralPath $releaseNotes -Destination (Join-Path $packageDir 'RELEASE-NOTES.md')
}

$files = Get-ChildItem -LiteralPath $packageDir -Recurse -File | ForEach-Object {
    [PSCustomObject]@{
        path = $_.FullName.Substring($packageDir.Length).TrimStart('\', '/').Replace('\', '/')
        bytes = $_.Length
        sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    }
} | Sort-Object path

$exeHash = (Get-FileHash -LiteralPath (Join-Path $packageDir 'nestdesk-native.exe') -Algorithm SHA256).Hash.ToLowerInvariant()
$manifest = [PSCustomObject]@{
    schema_version = 1
    product = 'NestDesk Native'
    version = $Version
    built_at_utc = [DateTimeOffset]::UtcNow.ToString('o')
    executable = 'nestdesk-native.exe'
    executable_sha256 = $exeHash
    files = @($files)
}
$manifestPath = Join-Path $packageDir 'manifest.json'
$manifest | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $manifestPath -Encoding UTF8

Compress-Archive -LiteralPath $packageDir -DestinationPath $zipPath -CompressionLevel Optimal
$zipHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content -LiteralPath $hashPath -Value "$zipHash  $Version.zip" -Encoding ASCII

[PSCustomObject]@{
    ok = $true
    version = $Version
    package_dir = $packageDir
    archive = $zipPath
    executable_sha256 = $exeHash
    archive_sha256 = $zipHash
} | ConvertTo-Json
