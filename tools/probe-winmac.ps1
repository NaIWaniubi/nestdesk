$ErrorActionPreference = 'Stop'
$p = Get-Process winmac
[PSCustomObject]@{
    WorkingSetMB = [math]::Round($p.WorkingSet64/1MB,1)
    PrivateMB    = [math]::Round($p.PrivateMemorySize64/1MB,1)
    CPUSec       = [math]::Round($p.TotalProcessorTime.TotalSeconds,2)
    Threads      = $p.Threads.Count
    Handles      = $p.HandleCount
} | Format-List
"UP_SECONDS=$([math]::Round(((Get-Date) - $p.StartTime).TotalSeconds,1))"
