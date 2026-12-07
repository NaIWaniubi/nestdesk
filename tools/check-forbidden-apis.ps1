[CmdletBinding()]
param(
    [string]$SourceRoot
)

$ErrorActionPreference = 'Stop'

if ([string]::IsNullOrWhiteSpace($SourceRoot)) {
    $repoRoot = Split-Path -Parent $PSScriptRoot
    $nativeRoot = Join-Path $repoRoot 'nestdesk-native'
    if (Test-Path (Join-Path $nativeRoot 'src')) {
        $SourceRoot = Join-Path $nativeRoot 'src'
    }
    elseif (Test-Path (Join-Path $repoRoot 'src')) {
        $SourceRoot = Join-Path $repoRoot 'src'
    }
    else {
        $SourceRoot = Join-Path $repoRoot 'nestdesk-native\src'
    }
}

function Remove-RustComments {
    param([string[]]$Lines)

    $result = New-Object 'System.Collections.Generic.List[string]'
    $blockDepth = 0

    foreach ($line in $Lines) {
        $chars = $line.ToCharArray()
        $out = [char[]]$chars.Clone()
        $length = $chars.Length
        $i = 0

        while ($i -lt $length) {
            if ($blockDepth -gt 0) {
                if ($i + 1 -lt $length -and $chars[$i] -eq '/' -and $chars[$i + 1] -eq '*') {
                    $out[$i] = ' '
                    $out[$i + 1] = ' '
                    $blockDepth++
                    $i += 2
                    continue
                }
                if ($i + 1 -lt $length -and $chars[$i] -eq '*' -and $chars[$i + 1] -eq '/') {
                    $out[$i] = ' '
                    $out[$i + 1] = ' '
                    $blockDepth--
                    $i += 2
                    continue
                }
                $out[$i] = ' '
                $i++
                continue
            }

            if ($i + 1 -lt $length -and $chars[$i] -eq '/' -and $chars[$i + 1] -eq '/') {
                while ($i -lt $length) {
                    $out[$i] = ' '
                    $i++
                }
                break
            }

            if ($i + 1 -lt $length -and $chars[$i] -eq '/' -and $chars[$i + 1] -eq '*') {
                $out[$i] = ' '
                $out[$i + 1] = ' '
                $blockDepth = 1
                $i += 2
                continue
            }

            if ($chars[$i] -eq '"') {
                $quote = $chars[$i]
                $i++
                while ($i -lt $length) {
                    if ($chars[$i] -eq '\') {
                        $i += 2
                        continue
                    }
                    if ($chars[$i] -eq $quote) {
                        $i++
                        break
                    }
                    $i++
                }
                continue
            }

            # Raw strings: r"...", r#"..."#, br#"..."#.
            $rawStart = $false
            $hashCount = 0
            if ($chars[$i] -eq 'r' -or ($chars[$i] -eq 'b' -and $i + 1 -lt $length -and $chars[$i + 1] -eq 'r')) {
                $cursor = $i
                if ($chars[$cursor] -eq 'b') { $cursor++ }
                if ($cursor -lt $length -and $chars[$cursor] -eq 'r') {
                    $cursor++
                    while ($cursor -lt $length -and $chars[$cursor] -eq '#') {
                        $hashCount++
                        $cursor++
                    }
                    if ($cursor -lt $length -and $chars[$cursor] -eq '"') {
                        $rawStart = $true
                        $i = $cursor + 1
                    }
                }
            }
            if ($rawStart) {
                $closed = $false
                while ($i -lt $length) {
                    if ($chars[$i] -eq '"') {
                        $end = $i + 1
                        $matched = $true
                        for ($h = 0; $h -lt $hashCount; $h++) {
                            if ($end + $h -ge $length -or $chars[$end + $h] -ne '#') {
                                $matched = $false
                                break
                            }
                        }
                        if ($matched) {
                            $i = $end + $hashCount
                            $closed = $true
                            break
                        }
                    }
                    $i++
                }
                if (-not $closed) {
                    $i = $length
                }
                continue
            }

            # Character literals only when a closing quote is nearby; lifetimes stay code.
            if ($chars[$i] -eq "'") {
                $cursor = $i + 1
                $escaped = $false
                $charClosed = $false
                while ($cursor -lt $length -and $cursor -le $i + 10) {
                    if (-not $escaped -and $chars[$cursor] -eq "'") {
                        $i = $cursor + 1
                        $charClosed = $true
                        break
                    }
                    if (-not $escaped -and $chars[$cursor] -eq '\') {
                        $escaped = $true
                    }
                    else {
                        $escaped = $false
                    }
                    $cursor++
                }
                if ($charClosed) {
                    continue
                }
            }

            $i++
        }

        $result.Add((-join $out))
    }

    return $result.ToArray()
}

function Add-Finding {
    param(
        [System.Collections.Generic.List[object]]$Findings,
        [string]$File,
        [int]$Line,
        [string]$Rule,
        [string]$Snippet
    )

    $Findings.Add([PSCustomObject]@{
        file = $File
        line = $Line
        rule = $Rule
        snippet = $Snippet.Trim()
    })
}

if (-not (Test-Path -LiteralPath $SourceRoot -PathType Container)) {
    [PSCustomObject]@{
        ok = $false
        source_root = $SourceRoot
        files_scanned = 0
        findings = @([PSCustomObject]@{
            file = $SourceRoot
            line = 0
            rule = 'source-root-missing'
            snippet = 'Rust source directory does not exist'
        })
    } | ConvertTo-Json -Depth 5
    exit 1
}

$files = @(Get-ChildItem -LiteralPath $SourceRoot -Recurse -File -Filter '*.rs' | Sort-Object FullName)
$findings = New-Object 'System.Collections.Generic.List[object]'
$mutators = '(?:ShowWindow|SetWindowPos|SetWindowLongW|SetWindowLongPtrW)'

foreach ($file in $files) {
    $lines = [System.IO.File]::ReadAllLines($file.FullName)
    $codeLines = @(Remove-RustComments -Lines $lines)
    $code = [string]::Join("`n", $codeLines)

    $rules = @(
        @{ Name = 'SHAppBarMessage'; Regex = '(?i)\bSHAppBarMessage[AW]?\b' },
        @{ Name = 'ABM_*'; Regex = '(?i)\bABM_[A-Z0-9_]+\b' },
        @{ Name = 'Explorer\Advanced'; Regex = '(?i)Explorer[\\/]+Advanced' }
    )

    foreach ($rule in $rules) {
        $matches = [regex]::Matches($code, $rule.Regex)
        foreach ($match in $matches) {
            $line = 1 + ([regex]::Matches($code.Substring(0, $match.Index), "`n")).Count
            Add-Finding -Findings $findings -File $file.FullName -Line $line -Rule $rule.Name -Snippet $codeLines[$line - 1]
        }
    }

    # Shell_TrayWnd is allowed only as a read-only mention. Flag direct mutation calls and
    # mutation through a handle returned by FindWindowW for the taskbar.
    $trayMutationRegexes = @(
        ('(?is)Shell_TrayWnd.{0,500}?\b' + $mutators + '\s*\('),
        ('(?is)\b' + $mutators + '\s*\([^;]{0,500}?Shell_TrayWnd')
    )
    foreach ($regex in $trayMutationRegexes) {
        $matches = [regex]::Matches($code, $regex)
        foreach ($match in $matches) {
            $line = 1 + ([regex]::Matches($code.Substring(0, $match.Index), "`n")).Count
            Add-Finding -Findings $findings -File $file.FullName -Line $line -Rule 'Shell_TrayWnd mutation' -Snippet $codeLines[$line - 1]
        }
    }

    $trayHandles = [regex]::Matches($code, '(?is)\b([A-Za-z_][A-Za-z0-9_]*)\s*=\s*FindWindow[AW]?\s*\([^;]{0,500}?Shell_TrayWnd')
    foreach ($handleMatch in $trayHandles) {
        $handle = $handleMatch.Groups[1].Value
        $mutation = [regex]::Match($code, ('(?is)\b' + $mutators + '\s*\(\s*' + [regex]::Escape($handle) + '\b'))
        if ($mutation.Success) {
            $line = 1 + ([regex]::Matches($code.Substring(0, $mutation.Index), "`n")).Count
            Add-Finding -Findings $findings -File $file.FullName -Line $line -Rule 'Shell_TrayWnd handle mutation' -Snippet $codeLines[$line - 1]
        }
    }

    if ($code -match '(?i)\bCreateProcess[AW]?\b' -and $code -match '(?i)(msedgewebview2|WebView2)') {
        $match = [regex]::Match($code, '(?i)\bCreateProcess[AW]?\b')
        $line = 1 + ([regex]::Matches($code.Substring(0, $match.Index), "`n")).Count
        Add-Finding -Findings $findings -File $file.FullName -Line $line -Rule 'CreateProcess WebView2 launch' -Snippet $codeLines[$line - 1]
    }

    if ($code -match '(?i)\bCommand\s*::\s*new\s*\([^;]{0,500}?(msedgewebview2|WebView2)') {
        $match = [regex]::Match($code, '(?i)\bCommand\s*::\s*new\s*\([^;]{0,500}?(msedgewebview2|WebView2)')
        $line = 1 + ([regex]::Matches($code.Substring(0, $match.Index), "`n")).Count
        Add-Finding -Findings $findings -File $file.FullName -Line $line -Rule 'WebView2 process launch' -Snippet $codeLines[$line - 1]
    }
}

$ok = $findings.Count -eq 0
[PSCustomObject]@{
    ok = [bool]$ok
    source_root = (Resolve-Path -LiteralPath $SourceRoot).Path
    files_scanned = $files.Count
    findings = @($findings.ToArray())
} | ConvertTo-Json -Depth 6

if ($ok) {
    exit 0
}
exit 1
