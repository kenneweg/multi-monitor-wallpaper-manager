param(
    [switch]$AllowDesktopChanges,
    [ValidateRange(1,20)][int]$Rotations = 3,
    [ValidateRange(1,120)][int]$SettleSeconds = 5,
    [Parameter(Mandatory=$true)][string]$OutputPath
)
$ErrorActionPreference = 'Stop'
if (!$AllowDesktopChanges) { throw 'Rotation measurement changes wallpapers; pass -AllowDesktopChanges after backing up desktop state and closing fullscreen applications' }
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class StillshiftBench {
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c,IntPtr t);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h,StringBuilder s,int n);
 [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
}
'@
$window = [StillshiftBench]::FindWindow('Stillshift.EventWindow.v1',[IntPtr]::Zero)
if ($window -eq [IntPtr]::Zero) { throw 'Stillshift is not running' }
function Status {
    $s = New-Object Text.StringBuilder 4096
    [StillshiftBench]::GetWindowText($window,$s,4096) | Out-Null
    $s.ToString()
}
$results = @()
for ($i = 0; $i -lt $Rotations; $i++) {
    Start-Sleep -Seconds $SettleSeconds
    $before = Status
    $clock = [Diagnostics.Stopwatch]::StartNew()
    if (![StillshiftBench]::PostMessage($window,0x8002,[IntPtr]::Zero,[IntPtr]::Zero)) { throw 'Cannot queue rotation' }
    do {
        Start-Sleep -Milliseconds 50
        $after = Status
        if ($clock.Elapsed.TotalSeconds -gt 120) { throw 'Rotation did not complete; check the tray status' }
    } while ($after -eq $before -or $after -notmatch 'applied:')
    $fields = @{}
    foreach ($match in [regex]::Matches($after,'([a-z_]+)=([0-9,]+)')) { $fields[$match.Groups[1].Value] = $match.Groups[2].Value }
    $results += [pscustomobject]@{
        Rotation = $i + 1
        DispatchToObservedCompletionMs = $clock.Elapsed.TotalMilliseconds
        Status = $after
        CallCompletionMicroseconds = $fields.call_completion_us
        OperationCpuMicroseconds = $fields.operation_cpu_us
        ProcessLifetimePeakCommitBytes = $fields.process_peak_commit
        ProcessLifetimePeakWorkingSetBytes = $fields.process_peak_ws
    }
}
$results | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $OutputPath -Encoding UTF8
