[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$measure = Join-Path $repoRoot 'tools\measure-native.ps1'
$root = Join-Path ([System.IO.Path]::GetTempPath()) ("nestdesk-measure-test-" + [guid]::NewGuid().ToString('N'))
[void][System.IO.Directory]::CreateDirectory($root)

$script:passed = 0
$script:failed = 0

function Assert-True {
    param([bool]$Condition, [string]$Message)
    if ($Condition) {
        $script:passed += 1
        Write-Host "PASS $Message"
    }
    else {
        $script:failed += 1
        Write-Host "FAIL $Message"
    }
}

function New-SampleFile {
    param(
        [string]$Path,
        [int64]$PrivateBytes,
        [int64]$WorkingSetBytes,
        [double]$CpuSeconds,
        [int]$Threads,
        [int]$Handles,
        [bool]$MonotonicHandles,
        [double]$CpuStep = 0.01
    )
    $samples = @()
    for ($i = 0; $i -lt 6; $i++) {
        $samples += [PSCustomObject]@{
            at_ms = 1000 + ($i * 1000)
            private_bytes = $PrivateBytes
            working_set_bytes = $WorkingSetBytes
            cpu_seconds = $CpuSeconds + ($i * $CpuStep)
            threads = $Threads
            handles = if ($MonotonicHandles) { 100 + $i } else { 100 }
        }
    }
    $samples | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $Path -Encoding UTF8
}

try {
    $dummyExe = Join-Path $root 'dummy.exe'
    [System.IO.File]::WriteAllBytes($dummyExe, (New-Object byte[] 1024))

    $passSamples = Join-Path $root 'pass-samples.json'
    New-SampleFile -Path $passSamples -PrivateBytes 100MB -WorkingSetBytes 120MB -CpuSeconds 1.0 -Threads 10 -Handles 100 -MonotonicHandles $false -CpuStep 0.001
    $passMetrics = Join-Path $root 'pass-metrics.json'
    [System.IO.File]::WriteAllText($passMetrics, '{"first_frame_ms":500}', (New-Object System.Text.UTF8Encoding($false)))
    $passOut = Join-Path $root 'pass-out.json'
    $passOutput = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $measure -Exe $dummyExe -Seconds 10 -WarmupSeconds 2 -SamplesFile $passSamples -Metrics $passMetrics -Out $passOut 2>&1 | Out-String
    $passExit = $LASTEXITCODE
    $passJson = Get-Content -LiteralPath $passOut -Raw | ConvertFrom-Json
    if ($passExit -ne 0 -or $passJson.ok -ne $true) {
        Write-Host "PASS SAMPLE OUTPUT:`n$passOutput`nJSON:`n$(Get-Content -LiteralPath $passOut -Raw)"
    }
    Assert-True ($passExit -eq 0) 'within-budget synthetic sample exits zero'
    Assert-True ($passJson.ok -eq $true) 'within-budget synthetic sample reports ok=true'
    Assert-True ($passJson.samples.Count -eq 6) 'raw samples are preserved'

    $failExe = Join-Path $root 'fail.exe'
    [System.IO.File]::WriteAllBytes($failExe, (New-Object byte[] (10MB)))
    $failSamples = Join-Path $root 'fail-samples.json'
    New-SampleFile -Path $failSamples -PrivateBytes 120MB -WorkingSetBytes 140MB -CpuSeconds 1.0 -Threads 13 -Handles 100 -MonotonicHandles $true
    $failMetrics = Join-Path $root 'fail-metrics.json'
    [System.IO.File]::WriteAllText($failMetrics, '{"first_frame_ms":800}', (New-Object System.Text.UTF8Encoding($false)))
    $failOut = Join-Path $root 'fail-out.json'
    $failOutput = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $measure -Exe $failExe -Seconds 10 -WarmupSeconds 2 -SamplesFile $failSamples -Metrics $failMetrics -Out $failOut 2>&1 | Out-String
    $failExit = $LASTEXITCODE
    $failJson = Get-Content -LiteralPath $failOut -Raw | ConvertFrom-Json
    if ($failExit -eq 0 -or $failJson.ok -ne $false) {
        Write-Host "FAIL SAMPLE OUTPUT:`n$failOutput`nJSON:`n$(Get-Content -LiteralPath $failOut -Raw)"
    }
    Assert-True ($failExit -ne 0) 'over-budget synthetic sample exits nonzero'
    Assert-True ($failJson.ok -eq $false) 'over-budget synthetic sample reports ok=false'
    Assert-True ($failJson.samples.Count -eq 6) 'over-budget raw samples are preserved'
    Assert-True (($failJson.checks | Where-Object { -not $_.ok }).Count -ge 7) 'all seven budget gates are evaluated'
}
finally {
    Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host "RESULT $script:passed passed / $script:failed failed"
if ($script:failed -gt 0 -or $script:passed -eq 0) {
    exit 1
}
exit 0
