# Samples Windows performance counters without elevation or target-process changes.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string[]]$ProcessName,
    [ValidateRange(1,86400)][int]$DurationSeconds = 1200,
    [ValidateRange(1,3600)][int]$IntervalSeconds = 5,
    [Parameter(Mandatory=$true)][string]$OutputDirectory,
    [switch]$IncludeContextSwitches
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $OutputDirectory | Out-Null
$names = @($ProcessName | ForEach-Object { $_ -replace '\.exe$','' })
$started = [DateTime]::UtcNow
$clock = [Diagnostics.Stopwatch]::StartNew()
$csv = Join-Path $OutputDirectory 'samples.csv'
if (Test-Path $csv) { throw "Refusing to overwrite $csv" }
$metadata = [ordered]@{
    StartedUtc=$started.ToString('o'); ProcessNames=$names; DurationSeconds=$DurationSeconds
    IntervalSeconds=$IntervalSeconds; IncludeContextSwitches=[bool]$IncludeContextSwitches
    CpuTimeSource='Win32_PerfRawData_PerfProc_Process.PercentProcessorTime / 10000000 (cumulative seconds, all cores)'
    PrivateWorkingSetSource='Win32_PerfRawData_PerfProc_Process.WorkingSetPrivate'
    CpuPercentFormula='100 * delta CpuSeconds / delta ElapsedSeconds; one fully busy logical core = 100%'
    ContextSwitchSource='Optional sum of raw thread ContextSwitchesPersec (cumulative); null when not requested/unavailable'
    PowerShellVersion=$PSVersionTable.PSVersion.ToString(); LogicalProcessors=[Environment]::ProcessorCount
}
$metadata | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $OutputDirectory 'metadata.json') -Encoding UTF8
$sequence = 0
try {
    while ($true) {
        $elapsed = $clock.Elapsed.TotalSeconds
        $utc = [DateTime]::UtcNow.ToString('o')
        $queryClock = [Diagnostics.Stopwatch]::StartNew()
        $all = @(Get-CimInstance Win32_PerfRawData_PerfProc_Process)
        $selected = @($all | Where-Object { ($_.Name -replace '#\d+$','') -in $names })
        $threadCounters = @()
        if ($IncludeContextSwitches) {
            try { $threadCounters = @(Get-CimInstance Win32_PerfRawData_PerfProc_Thread) }
            catch { Add-Content (Join-Path $OutputDirectory 'errors.txt') "${utc}: thread counters: $_" }
        }
        $cost = $queryClock.Elapsed.TotalMilliseconds
        foreach ($item in $selected) {
            $context = $null
            if ($IncludeContextSwitches -and $threadCounters.Count) {
                $matching = @($threadCounters | Where-Object { $_.IDProcess -eq $item.IDProcess })
                if ($matching.Count) { $context = ($matching | Measure-Object ContextSwitchesPersec -Sum).Sum }
            }
            [pscustomobject][ordered]@{
                Sequence=$sequence; Utc=$utc; ElapsedSeconds=$elapsed
                ProcessName=($item.Name -replace '#\d+$',''); Pid=$item.IDProcess
                PrivateBytes=$item.PrivateBytes; PrivateWorkingSetBytes=$item.WorkingSetPrivate
                WorkingSetBytes=$item.WorkingSet; CpuSeconds=([double]$item.PercentProcessorTime / 10000000)
                Handles=$item.HandleCount; Threads=$item.ThreadCount; ContextSwitches=$context
                CounterTimestamp=$item.Timestamp_Sys100NS; CounterQueryMilliseconds=$cost
            } | Export-Csv $csv -NoTypeInformation -Append -Encoding UTF8
        }
        $missing = @($names | Where-Object { $_ -notin @($selected | ForEach-Object { $_.Name -replace '#\d+$','' }) })
        if ($missing.Count) { Add-Content (Join-Path $OutputDirectory 'errors.txt') "${utc}: absent processes: $($missing -join ', ')" }
        $sequence++
        if ($elapsed -ge $DurationSeconds) { break }
        $next = [Math]::Min($sequence * $IntervalSeconds, $DurationSeconds)
        $delay = $next - $clock.Elapsed.TotalSeconds
        if ($delay -gt 0) { Start-Sleep -Milliseconds ([int]($delay * 1000)) }
    }
} finally {
    [ordered]@{ FinishedUtc=[DateTime]::UtcNow.ToString('o'); ActualDurationSeconds=$clock.Elapsed.TotalSeconds; Samples=$sequence } |
        ConvertTo-Json | Set-Content (Join-Path $OutputDirectory 'completion.json') -Encoding UTF8
}
