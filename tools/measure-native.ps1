[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Exe,

    [int]$Seconds = 10,

    [string]$Out,

    [string]$Metrics,

    [int]$SampleIntervalMs = 5000,

    [int]$StartupSamples = 5,

    [int]$ProbeTimeoutMs = 20000,

    [int]$FallbackSeconds = 5,

    [int]$WarmupSeconds = 60,

    [string]$SamplesFile
)

$ErrorActionPreference = 'Stop'

$script:ExeLimitBytes = 10MB
$script:PrivateLimitBytes = 120MB
$script:WorkingSetLimitBytes = 140MB
$script:FirstFrameLimitMs = 800.0
$script:CpuLimitPercent = 1.0
$script:ThreadLimit = 12

function Get-Median {
    param([double[]]$Values)

    if ($null -eq $Values -or $Values.Count -eq 0) {
        return $null
    }
    $sorted = @($Values | Sort-Object)
    $middle = [int][math]::Floor($sorted.Count / 2)
    if (($sorted.Count % 2) -eq 1) {
        return [double]$sorted[$middle]
    }
    return ([double]$sorted[$middle - 1] + [double]$sorted[$middle]) / 2.0
}

function Get-ProcessSample {
    param([System.Diagnostics.Process]$Process)

    try {
        if ($Process.HasExited) {
            return $null
        }
        $Process.Refresh()
        return [PSCustomObject]@{
            at_ms = [int64]([datetimeoffset]::UtcNow.ToUnixTimeMilliseconds())
            private_bytes = [int64]$Process.PrivateMemorySize64
            working_set_bytes = [int64]$Process.WorkingSet64
            cpu_seconds = [double]$Process.TotalProcessorTime.TotalSeconds
            threads = [int]$Process.Threads.Count
            handles = [int]$Process.HandleCount
        }
    }
    catch {
        return $null
    }
}

function Read-FirstFrameMs {
    param([string]$Path)

    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        return $null
    }
    try {
        $metrics = Get-Content -LiteralPath $Path -Raw | ConvertFrom-Json
        if ($null -ne $metrics -and $null -ne $metrics.first_frame_ms) {
            return [double]$metrics.first_frame_ms
        }
    }
    catch {
        return $null
    }
    return $null
}

function Test-MonotonicHandleGrowth {
    param([object[]]$Values)

    if ($null -eq $Values -or $Values.Count -lt 3) {
        return $false
    }
    $first = [int]$Values[0].handles
    $last = [int]$Values[$Values.Count - 1].handles
    if ($last -le $first) {
        return $false
    }
    for ($index = 1; $index -lt $Values.Count; $index++) {
        if ([int]$Values[$index].handles -lt [int]$Values[$index - 1].handles) {
            return $false
        }
    }
    return $true
}

function Get-Check {
    param(
        [string]$Name,
        [bool]$Ok,
        [object]$Value,
        [object]$Limit,
        [string]$Comparator
    )
    return [PSCustomObject]@{
        name = $Name
        ok = [bool]$Ok
        value = $Value
        limit = $Limit
        comparator = $Comparator
    }
}

try {
    if ($Seconds -le 0) {
        throw 'Seconds must be greater than zero.'
    }
    if ($SampleIntervalMs -le 0) {
        throw 'SampleIntervalMs must be greater than zero.'
    }
    if ($StartupSamples -le 0) {
        throw 'StartupSamples must be greater than zero.'
    }
    if ($FallbackSeconds -le 0) {
        throw 'FallbackSeconds must be greater than zero.'
    }
    if ($WarmupSeconds -lt 0) {
        throw 'WarmupSeconds cannot be negative.'
    }
    if ($Seconds -le $WarmupSeconds) {
        throw 'Seconds must be greater than WarmupSeconds so a stable window remains.'
    }

    $exePath = (Resolve-Path -LiteralPath $Exe -ErrorAction Stop).Path
    $exeBytes = (Get-Item -LiteralPath $exePath).Length
    $repoRoot = Split-Path -Parent $PSScriptRoot
    $nativeRoot = Join-Path $repoRoot 'nestdesk-native'
    $defaultTarget = if (Test-Path -LiteralPath $nativeRoot -PathType Container) {
        Join-Path $nativeRoot 'target'
    }
    else {
        Join-Path $repoRoot 'target'
    }

    if ([string]::IsNullOrWhiteSpace($Out)) {
        $Out = Join-Path $defaultTarget 'measure-native.json'
    }
    if ([string]::IsNullOrWhiteSpace($Metrics)) {
        $Metrics = [System.IO.Path]::ChangeExtension($Out, '.metrics.json')
    }

    $Out = [System.IO.Path]::GetFullPath($Out)
    $Metrics = [System.IO.Path]::GetFullPath($Metrics)
    $outDir = Split-Path -Parent $Out
    if (-not [string]::IsNullOrWhiteSpace($outDir)) {
        [void][System.IO.Directory]::CreateDirectory($outDir)
    }
    $metricsDir = Split-Path -Parent $Metrics
    if (-not [string]::IsNullOrWhiteSpace($metricsDir)) {
        [void][System.IO.Directory]::CreateDirectory($metricsDir)
    }

    $samples = New-Object 'System.Collections.Generic.List[object]'
    $startupFrameSamples = New-Object 'System.Collections.Generic.List[double]'
    $startedAt = [datetimeoffset]::UtcNow
    $endedAt = $startedAt
    $process = $null
    $probeExitCode = $null
    $smokeExitSupported = $false
    $forcedKill = $false
    $script:MeasureProfile = Join-Path ([System.IO.Path]::GetTempPath()) ("nestdesk-measure-" + [guid]::NewGuid().ToString('N'))
    $measureData = Join-Path $script:MeasureProfile 'NestDesk'
    [void][System.IO.Directory]::CreateDirectory($measureData)
    $safeSettings = '{"groups":[{"name":"图片","exts":["png"]}],"alpha":{"shelf":254},"auto_watch":false,"radar":{"enabled":false,"interval_min":60,"feeds":[],"keywords":[]},"ai":{"base_url":"http://127.0.0.1:3065","api_key":"","model":"gpt-4o-mini"}}'
    $safeNativeSettings = '{"schema_version":2,"onboarding_done":true,"focus_mode":false,"accent":null,"wallpaper":{"preset":"system","custom_path":null}}'
    [System.IO.File]::WriteAllText((Join-Path $measureData 'settings.json'), $safeSettings, (New-Object System.Text.UTF8Encoding($false)))
    [System.IO.File]::WriteAllText((Join-Path $measureData 'native-settings.json'), $safeNativeSettings, (New-Object System.Text.UTF8Encoding($false)))

    function Start-NativeMeasurementProcess {
        param([string[]]$Arguments)
        $previousAppData = $env:APPDATA
        try {
            $env:APPDATA = $script:MeasureProfile
            return Start-Process -NoNewWindow -FilePath $exePath -ArgumentList $Arguments -PassThru
        }
        finally {
            $env:APPDATA = $previousAppData
        }
    }

    if (-not [string]::IsNullOrWhiteSpace($SamplesFile)) {
        $samplePath = (Resolve-Path -LiteralPath $SamplesFile -ErrorAction Stop).Path
        $loadedSamples = Get-Content -LiteralPath $samplePath -Raw | ConvertFrom-Json
        foreach ($sample in $loadedSamples) {
            $samples.Add($sample)
        }
        if ($samples.Count -gt 0) {
            $startedAt = [datetimeoffset]::FromUnixTimeMilliseconds([int64]$samples[0].at_ms)
            $endedAt = [datetimeoffset]::FromUnixTimeMilliseconds([int64]$samples[$samples.Count - 1].at_ms)
        }
    }
    else {
        if (Test-Path -LiteralPath $Metrics) {
            Remove-Item -LiteralPath $Metrics -Force
        }

        # Probe smoke-exit support without touching the real metrics output.
        # The elapsed probe time is also the best available estimate of native
        # startup cost on this machine; the measured run needs that full margin
        # before its own smoke deadline starts.
        $probeArgs = @('--ui', '--smoke-exit-after-ms', '300')
        $probeStartedAt = [datetimeoffset]::UtcNow
        $probe = Start-NativeMeasurementProcess -Arguments $probeArgs
        $probeExited = $probe.WaitForExit($ProbeTimeoutMs)
        $probeElapsedSeconds = ([datetimeoffset]::UtcNow - $probeStartedAt).TotalSeconds
        if ($probeExited) {
            $probeExitCode = $probe.ExitCode
        }
        else {
            try { Stop-Process -Id $probe.Id -Force -ErrorAction Stop } catch {}
            try { $probe.WaitForExit() } catch {}
        }
        $smokeExitSupported = [bool]$probeExited

        if ($smokeExitSupported) {
            for ($sampleIndex = 1; $sampleIndex -lt $StartupSamples; $sampleIndex++) {
                $startupMetrics = Join-Path ([System.IO.Path]::GetTempPath()) ("nestdesk-startup-" + [guid]::NewGuid().ToString('N') + '.json')
                $startupArgs = @('--ui', '--smoke-exit-after-ms', '5000', '--metrics', $startupMetrics)
                $startupProcess = Start-NativeMeasurementProcess -Arguments $startupArgs
                $startupExited = $startupProcess.WaitForExit($ProbeTimeoutMs)
                if (-not $startupExited) {
                    try { Stop-Process -Id $startupProcess.Id -Force -ErrorAction Stop } catch {}
                    try { $startupProcess.WaitForExit() } catch {}
                }
                $startupFrame = Read-FirstFrameMs -Path $startupMetrics
                if ($null -ne $startupFrame) {
                    $startupFrameSamples.Add([double]$startupFrame)
                }
                Remove-Item -LiteralPath $startupMetrics -Force -ErrorAction SilentlyContinue
            }
        }

        $actualArgs = @('--ui')
        if ($smokeExitSupported) {
            $actualArgs += @('--smoke-exit-after-ms', [string]($Seconds * 1000))
            $actualArgs += @('--metrics', $Metrics)
        }

        $startedAt = [datetimeoffset]::UtcNow
        $process = Start-NativeMeasurementProcess -Arguments $actualArgs
        $initial = Get-ProcessSample -Process $process
        if ($null -ne $initial) {
            $samples.Add($initial)
        }

        $deadline = $startedAt.AddSeconds($Seconds)
        if ($smokeExitSupported) {
            # The application's smoke timer starts after process creation and
            # renderer initialization. Use the probe's real startup cost plus
            # a small grace period instead of a fixed two-second allowance.
            $startupMarginSeconds = [math]::Max(2.0, [math]::Ceiling($probeElapsedSeconds + 2.0))
            $deadline = $deadline.AddSeconds($startupMarginSeconds)
        }
        else {
            $deadline = $startedAt.AddSeconds($FallbackSeconds)
        }

        while (-not $process.HasExited) {
            $now = [datetimeoffset]::UtcNow
            if ($now -ge $deadline) {
                break
            }
            $remainingMs = [int](($deadline - $now).TotalMilliseconds)
            $sleepMs = [math]::Min($SampleIntervalMs, [math]::Max(1, $remainingMs))
            Start-Sleep -Milliseconds $sleepMs

            $sample = Get-ProcessSample -Process $process
            if ($null -ne $sample) {
                $samples.Add($sample)
            }
        }

        if (-not $process.HasExited) {
            $lastBeforeKill = Get-ProcessSample -Process $process
            if ($null -ne $lastBeforeKill) {
                $samples.Add($lastBeforeKill)
            }
            try { Stop-Process -Id $process.Id -Force -ErrorAction Stop } catch {}
            try { $process.WaitForExit() } catch {}
            $forcedKill = $true
        }
        $endedAt = [datetimeoffset]::UtcNow
    }
    Remove-Item -LiteralPath $script:MeasureProfile -Recurse -Force -ErrorAction SilentlyContinue

    $sampleArray = @($samples.ToArray())
    $initial = if ($sampleArray.Count -gt 0) { $sampleArray[0] } else { $null }
    $finalSample = if ($sampleArray.Count -gt 0) { $sampleArray[$sampleArray.Count - 1] } else { $null }
    $initialAtMs = if ($null -ne $initial) { [int64]$initial.at_ms } else { 0L }
    $warmupCutoffMs = $initialAtMs + [int64]($WarmupSeconds * 1000)
    $stableSamples = @($sampleArray | Where-Object { [int64]$_.at_ms -ge $warmupCutoffMs })
    if ($stableSamples.Count -eq 0) {
        $stableSamples = @($sampleArray)
    }

    $privateValues = @($sampleArray | ForEach-Object { [double]$_.private_bytes })
    $workingSetValues = @($sampleArray | ForEach-Object { [double]$_.working_set_bytes })
    $threadValues = @($sampleArray | ForEach-Object { [double]$_.threads })
    $handleValues = @($sampleArray | ForEach-Object { [double]$_.handles })
    $stablePrivateValues = @($stableSamples | ForEach-Object { [double]$_.private_bytes })
    $stableWorkingSetValues = @($stableSamples | ForEach-Object { [double]$_.working_set_bytes })
    $stableThreadValues = @($stableSamples | ForEach-Object { [double]$_.threads })
    $stablePrivateMedian = Get-Median -Values $stablePrivateValues
    $stableWorkingSetMedian = Get-Median -Values $stableWorkingSetValues
    $stableThreadMax = if ($stableThreadValues.Count -gt 0) { [int](($stableThreadValues | Measure-Object -Maximum).Maximum) } else { $null }

    $cpuDeltaSeconds = 0.0
    $cpuPercentSingleCore = 0.0
    $cpuWallSeconds = 0.0
    $cpuWindowAvailable = $false
    if ($stableSamples.Count -ge 2) {
        $cpuFirst = $stableSamples[0]
        $cpuLast = $stableSamples[$stableSamples.Count - 1]
        $cpuDeltaSeconds = [math]::Max(0.0, [double]$cpuLast.cpu_seconds - [double]$cpuFirst.cpu_seconds)
        $cpuWallSeconds = [math]::Max(0.001, ([int64]$cpuLast.at_ms - [int64]$cpuFirst.at_ms) / 1000.0)
        $cpuPercentSingleCore = ($cpuDeltaSeconds / $cpuWallSeconds) * 100.0
        $cpuWindowAvailable = $true
    }

    $wallSeconds = [math]::Max(0.001, ($endedAt - $startedAt).TotalSeconds)
    $measuredFirstFrame = Read-FirstFrameMs -Path $Metrics
    if ($null -ne $measuredFirstFrame) {
        $startupFrameSamples.Add([double]$measuredFirstFrame)
    }
    $firstFrameMs = if ($startupFrameSamples.Count -gt 0) {
        Get-Median -Values @($startupFrameSamples.ToArray())
    } else {
        $null
    }
    $handleMonotonicGrowth = Test-MonotonicHandleGrowth -Values $stableSamples

    $checks = @(
        (Get-Check -Name 'exe_lt_10mb' -Ok ($exeBytes -lt $script:ExeLimitBytes) -Value $exeBytes -Limit $script:ExeLimitBytes -Comparator '<'),
        (Get-Check -Name 'first_frame_lt_800ms' -Ok ($null -ne $firstFrameMs -and $firstFrameMs -lt $script:FirstFrameLimitMs) -Value $firstFrameMs -Limit $script:FirstFrameLimitMs -Comparator '<'),
        (Get-Check -Name 'stable_private_lt_120mb' -Ok ($null -ne $stablePrivateMedian -and $stablePrivateMedian -lt $script:PrivateLimitBytes) -Value $stablePrivateMedian -Limit $script:PrivateLimitBytes -Comparator '<'),
        (Get-Check -Name 'stable_working_set_lt_140mb' -Ok ($null -ne $stableWorkingSetMedian -and $stableWorkingSetMedian -lt $script:WorkingSetLimitBytes) -Value $stableWorkingSetMedian -Limit $script:WorkingSetLimitBytes -Comparator '<'),
        (Get-Check -Name 'stable_cpu_lt_1pct_single_core' -Ok ($cpuWindowAvailable -and $cpuPercentSingleCore -lt $script:CpuLimitPercent) -Value $cpuPercentSingleCore -Limit $script:CpuLimitPercent -Comparator '<'),
        (Get-Check -Name 'stable_threads_le_12' -Ok ($null -ne $stableThreadMax -and $stableThreadMax -le $script:ThreadLimit) -Value $stableThreadMax -Limit $script:ThreadLimit -Comparator '<='),
        (Get-Check -Name 'handles_no_monotonic_growth' -Ok (-not $handleMonotonicGrowth) -Value $handleMonotonicGrowth -Limit $false -Comparator '=='),
        (Get-Check -Name 'stable_window_available' -Ok ($stableSamples.Count -ge 2) -Value $stableSamples.Count -Limit 2 -Comparator '>=')
    )
    $ok = @($checks | Where-Object { -not $_.ok }).Count -eq 0

    $result = [PSCustomObject]@{
        ok = [bool]$ok
        exe = $exePath
        exe_bytes = [int64]$exeBytes
        profile_isolated = $true
        auto_watch = $false
        pid = if ($null -ne $process) { $process.Id } else { $null }
        started_at_utc = $startedAt.ToString('o')
        ended_at_utc = $endedAt.ToString('o')
        duration_seconds = [math]::Round($wallSeconds, 3)
        warmup_seconds = $WarmupSeconds
        stable_sample_count = $stableSamples.Count
        smoke_exit_supported = [bool]$smokeExitSupported
        probe_exit_code = $probeExitCode
        forced_kill = [bool]$forcedKill
        private_bytes = [PSCustomObject]@{
            initial = if ($privateValues.Count -gt 0) { [int64]$privateValues[0] } else { $null }
            max = if ($privateValues.Count -gt 0) { [int64](($privateValues | Measure-Object -Maximum).Maximum) } else { $null }
            final = if ($null -ne $finalSample) { [int64]$finalSample.private_bytes } else { $null }
            median_after_warmup = $stablePrivateMedian
        }
        working_set_bytes = [PSCustomObject]@{
            initial = if ($workingSetValues.Count -gt 0) { [int64]$workingSetValues[0] } else { $null }
            max = if ($workingSetValues.Count -gt 0) { [int64](($workingSetValues | Measure-Object -Maximum).Maximum) } else { $null }
            final = if ($null -ne $finalSample) { [int64]$finalSample.working_set_bytes } else { $null }
            median_after_warmup = $stableWorkingSetMedian
        }
        cpu_window = [PSCustomObject]@{
            available = [bool]$cpuWindowAvailable
            seconds = [math]::Round($cpuWallSeconds, 6)
            cpu_seconds_delta = [math]::Round($cpuDeltaSeconds, 6)
            percent_single_core = [math]::Round($cpuPercentSingleCore, 4)
        }
        threads = [PSCustomObject]@{
            initial = if ($threadValues.Count -gt 0) { [int]$threadValues[0] } else { $null }
            max = if ($threadValues.Count -gt 0) { [int](($threadValues | Measure-Object -Maximum).Maximum) } else { $null }
            final = if ($null -ne $finalSample) { [int]$finalSample.threads } else { $null }
            stable_max = $stableThreadMax
        }
        handles = [PSCustomObject]@{
            initial = if ($handleValues.Count -gt 0) { [int]$handleValues[0] } else { $null }
            max = if ($handleValues.Count -gt 0) { [int](($handleValues | Measure-Object -Maximum).Maximum) } else { $null }
            final = if ($null -ne $finalSample) { [int]$finalSample.handles } else { $null }
            stable_monotonic_growth = [bool]$handleMonotonicGrowth
        }
        first_frame_ms = $firstFrameMs
        first_frame_samples = @($startupFrameSamples.ToArray())
        metrics_file = if (Test-Path -LiteralPath $Metrics -PathType Leaf) { $Metrics } else { $null }
        checks = @($checks)
        samples = $sampleArray
    }

    $json = $result | ConvertTo-Json -Depth 10
    [System.IO.File]::WriteAllText($Out, $json, (New-Object System.Text.UTF8Encoding($false)))
    $json
    if ($ok) {
        exit 0
    }
    exit 1
}
catch {
    $failure = [PSCustomObject]@{
        ok = $false
        exe = $Exe
        error = $_.Exception.Message
    } | ConvertTo-Json -Depth 4
    if (-not [string]::IsNullOrWhiteSpace($Out)) {
        try {
            $failureDir = Split-Path -Parent ([System.IO.Path]::GetFullPath($Out))
            if (-not [string]::IsNullOrWhiteSpace($failureDir)) {
                [void][System.IO.Directory]::CreateDirectory($failureDir)
            }
            [System.IO.File]::WriteAllText([System.IO.Path]::GetFullPath($Out), $failure, (New-Object System.Text.UTF8Encoding($false)))
        }
        catch {
            # Preserve the original measurement error.
        }
    }
    $failure
    exit 2
}
