[CmdletBinding()]
param(
    [string]$RepoRoot,
    [string]$SourceRoot,
    [string]$LicenseFile,
    [string]$AttributionFile
)

$ErrorActionPreference = 'Stop'

if ([string]::IsNullOrWhiteSpace($RepoRoot)) {
    $RepoRoot = Split-Path -Parent $PSScriptRoot
}
$RepoRoot = [System.IO.Path]::GetFullPath($RepoRoot)

if ([string]::IsNullOrWhiteSpace($SourceRoot)) {
    $nativeRoot = Join-Path $RepoRoot 'nestdesk-native'
    if (Test-Path (Join-Path $nativeRoot 'src')) {
        $SourceRoot = Join-Path $nativeRoot 'src'
    }
    elseif (Test-Path (Join-Path $RepoRoot 'src')) {
        $SourceRoot = Join-Path $RepoRoot 'src'
    }
    else {
        $SourceRoot = Join-Path $RepoRoot 'nestdesk-native\src'
    }
}
$SourceRoot = [System.IO.Path]::GetFullPath($SourceRoot)

if ([string]::IsNullOrWhiteSpace($LicenseFile)) {
    $LicenseFile = Join-Path $RepoRoot 'THIRD_PARTY_LICENSES\WinMac-MIT.txt'
}
if ([string]::IsNullOrWhiteSpace($AttributionFile)) {
    $AttributionFile = Join-Path $RepoRoot 'THIRD_PARTY_LICENSES\WINMAC-ATTRIBUTION.json'
}

$errors = New-Object 'System.Collections.Generic.List[string]'
$derived = New-Object 'System.Collections.Generic.List[object]'

function Get-NormalizedRelativePath {
    param([string]$Path)
    $normalized = $Path -replace '\\', '/'
    while ($normalized.StartsWith('./')) {
        $normalized = $normalized.Substring(2)
    }
    return $normalized
}

$expectedLicenseSha256 = '964b64c8e748531caddbd7e495edac3b0aa17d7193cc2d3388727a60ce105642'
$licenseExists = Test-Path -LiteralPath $LicenseFile -PathType Leaf
$licenseSha256 = $null
$licenseBytes = 0
if ($licenseExists) {
    $licenseInfo = Get-Item -LiteralPath $LicenseFile
    $licenseBytes = $licenseInfo.Length
    $licenseSha256 = (Get-FileHash -LiteralPath $LicenseFile -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($licenseBytes -eq 0) {
        $errors.Add("License file is empty: $LicenseFile")
    }
    if ($licenseSha256 -ne $expectedLicenseSha256) {
        $errors.Add("WinMac MIT license SHA256 mismatch: $licenseSha256")
    }
    $licenseText = Get-Content -LiteralPath $LicenseFile -Raw
    if ($licenseText -notmatch 'MIT License' -or $licenseText -notmatch 'Permission is hereby granted') {
        $errors.Add("WinMac license does not contain the MIT License grant: $LicenseFile")
    }
}
else {
    $errors.Add("Missing WinMac MIT license: $LicenseFile")
}

$ledger = @{}
$ledgerFileCount = 0
if (Test-Path -LiteralPath $AttributionFile -PathType Leaf) {
    try {
        $attribution = Get-Content -LiteralPath $AttributionFile -Raw | ConvertFrom-Json
        if ($attribution.schema_version -ne 1) {
            $errors.Add("Unsupported attribution schema_version: $($attribution.schema_version)")
        }
        if ($attribution.license -ne 'MIT' -or $attribution.adapted_from -ne 'WIN MAC') {
            $errors.Add('Attribution ledger must declare MIT and WIN MAC.')
        }
        if ($attribution.source_url -ne 'https://github.com/Maxodus126/WinMac') {
            $errors.Add('Attribution ledger source_url is incorrect.')
        }
        if ($attribution.revision -ne '6cdee93e4ad1eb1f50560cfdc4c7c3dbead86e0a') {
            $errors.Add('Attribution ledger revision is incorrect.')
        }
        if ($attribution.copyright -notmatch 'Jayson Christopher Lim') {
            $errors.Add('Attribution ledger copyright is incorrect.')
        }
        foreach ($entry in @($attribution.files)) {
            $key = Get-NormalizedRelativePath $entry.path
            if ($ledger.ContainsKey($key)) {
                $errors.Add("Duplicate attribution ledger path: $key")
                continue
            }
            if ($entry.spdx -ne 'MIT' -or $entry.adapted_from -ne 'WIN MAC') {
                $errors.Add("Invalid SPDX/WIN MAC attribution for: $key")
            }
            $fullPath = Join-Path $SourceRoot $key
            if (-not (Test-Path -LiteralPath $fullPath -PathType Leaf)) {
                $errors.Add("Attribution ledger file is missing: $fullPath")
            }
            $ledger[$key] = $entry
            $ledgerFileCount += 1
        }
    }
    catch {
        $errors.Add("Parse attribution ledger failed: $($_.Exception.Message)")
    }
}
else {
    $errors.Add("Missing WinMac attribution ledger: $AttributionFile")
}

$knownDerived = @(
    'main.rs',
    'window_host.rs',
    'app.rs',
    'store.rs',
    'render\primitives.rs',
    'render\glass.rs',
    'capture\backdrop.rs',
    'capture\wgc.rs',
    'ui\layout.rs',
    'ui\widgets.rs',
    'shell\app_catalog.rs',
    'shell\dock.rs',
    'shell\search.rs',
    'shell\control_center.rs',
    'shell\system_controls.rs',
    'text.rs',
    'native_window.rs'
)

$candidates = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)
foreach ($relative in $knownDerived) {
    [void]$candidates.Add((Get-NormalizedRelativePath $relative))
}
foreach ($key in $ledger.Keys) {
    [void]$candidates.Add($key)
}

if (Test-Path -LiteralPath $SourceRoot -PathType Container) {
    foreach ($file in Get-ChildItem -LiteralPath $SourceRoot -Recurse -File -Filter '*.rs') {
        $head = (Get-Content -LiteralPath $file.FullName -TotalCount 40) -join "`n"
        if ($head -match '(?i)Adapted\s+from\s+WIN\s+MAC|Derived\s+from\s+WinMac|Jayson\s+Christopher\s+Lim|Maxodus126/WinMac') {
            [void]$candidates.Add((Get-NormalizedRelativePath $file.FullName.Substring($SourceRoot.Length).TrimStart([char[]]@('\', '/'))))
        }
    }
}

foreach ($relative in @($candidates | Sort-Object)) {
    $fullPath = Join-Path $SourceRoot $relative
    if (-not (Test-Path -LiteralPath $fullPath -PathType Leaf)) {
        $errors.Add("Derived file is missing: $fullPath")
        continue
    }

    $head = (Get-Content -LiteralPath $fullPath -TotalCount 40) -join "`n"
    $spdx = $head -match '(?i)SPDX-License-Identifier:\s*MIT\b'
    $attributionInline = $head -match '(?i)Adapted\s+from\s+WIN\s+MAC|Derived\s+from\s+WinMac|Jayson\s+Christopher\s+Lim|Maxodus126/WinMac'
    $inlineOk = $spdx -and $attributionInline
    $ledgerOk = $false
    $attributionSource = 'none'
    if ($inlineOk) {
        $attributionSource = 'inline'
    }
    elseif ($ledger.ContainsKey($relative)) {
        $entry = $ledger[$relative]
        $ledgerOk = $entry.spdx -eq 'MIT' -and $entry.adapted_from -eq 'WIN MAC'
        if ($ledgerOk) {
            $attributionSource = 'ledger'
        }
    }

    $ok = $inlineOk -or $ledgerOk
    if (-not $ok) {
        $errors.Add("Derived file lacks MIT SPDX or WIN MAC attribution: $fullPath")
    }

    $derived.Add([PSCustomObject]@{
        file = $fullPath
        spdx_mit = [bool]($spdx -or $ledgerOk)
        attribution = [bool]($attributionInline -or $ledgerOk)
        attribution_source = $attributionSource
        ok = [bool]$ok
    })
}

$rootLicense = Join-Path $RepoRoot 'LICENSE'
if (-not (Test-Path -LiteralPath $rootLicense -PathType Leaf)) {
    $errors.Add("Missing root MIT LICENSE: $rootLicense")
}
else {
    $rootLicenseText = Get-Content -LiteralPath $rootLicense -Raw
    if ($rootLicenseText -notmatch 'MIT License' -or $rootLicenseText -notmatch 'Permission is hereby granted') {
        $errors.Add('Root LICENSE is not the MIT License text.')
    }
}

$notice = Join-Path $RepoRoot 'NOTICE'
if (-not (Test-Path -LiteralPath $notice -PathType Leaf)) {
    $errors.Add("Missing root NOTICE: $notice")
}
else {
    $noticeText = Get-Content -LiteralPath $notice -Raw
    foreach ($required in @('Jayson Christopher Lim', 'Maxodus126/WinMac', '6cdee93e4ad1eb1f50560cfdc4c7c3dbead86e0a')) {
        if (-not $noticeText.Contains($required)) {
            $errors.Add("NOTICE lacks required WinMac attribution text: $required")
        }
    }
}

$thirdParty = Join-Path $RepoRoot 'THIRD-PARTY.md'
if (-not (Test-Path -LiteralPath $thirdParty -PathType Leaf)) {
    $errors.Add("Missing root THIRD-PARTY.md: $thirdParty")
}
else {
    $thirdPartyText = Get-Content -LiteralPath $thirdParty -Raw
    foreach ($required in @('tiny-skia', 'BSD-3-Clause', 'windows', 'serde', 'serde_json', 'sha2', 'MIT', 'Apache-2.0')) {
        if (-not $thirdPartyText.Contains($required)) {
            $errors.Add("THIRD-PARTY.md lacks required dependency/license text: $required")
        }
    }
}

$ok = $errors.Count -eq 0
[PSCustomObject]@{
    ok = [bool]$ok
    repo_root = $RepoRoot
    source_root = $SourceRoot
    license_file = $LicenseFile
    license_exists = [bool]$licenseExists
    license_bytes = $licenseBytes
    license_sha256 = $licenseSha256
    attribution_file = $AttributionFile
    attribution_ledger_files = $ledgerFileCount
    derived_file_count = $derived.Count
    derived_files = @($derived.ToArray())
    errors = @($errors.ToArray())
} | ConvertTo-Json -Depth 8

if ($ok) {
    exit 0
}
exit 1
