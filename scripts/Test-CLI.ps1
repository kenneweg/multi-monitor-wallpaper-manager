# Read-only executable integration checks: no wallpaper, focus, input or startup change.
param([Parameter(Mandatory=$true)][string]$ExecutablePath)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $ExecutablePath).Path
$scratch = Join-Path ([IO.Path]::GetTempPath()) ('stillshift-build\cli-tests-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $scratch -Force | Out-Null
function Invoke-Report([string[]]$Arguments, [string]$Report, [int]$ExpectedCode) {
    $p = Start-Process -FilePath $exe -ArgumentList @($Arguments + @('--report',('"' + $Report + '"'))) -PassThru
    if (!$p.WaitForExit(15000)) { $p.Kill(); throw 'Diagnostic hung or opened a modal error dialog' }
    $p.Refresh()
    if ($p.ExitCode -ne $ExpectedCode) { throw 'Unexpected diagnostic exit status' }
    if (!(Test-Path -LiteralPath $Report)) { throw 'Diagnostic report missing' }
    [IO.File]::ReadAllText($Report)
}
try {
    $badFlag = Invoke-Report -Arguments @('--not-a-real-flag') -Report (Join-Path $scratch 'bad-flag.txt') -ExpectedCode 1
    if (!$badFlag.StartsWith('error=')) { throw 'Malformed-flag error report missing' }
    $badInterval = Invoke-Report -Arguments @('--interval-minutes','0') -Report (Join-Path $scratch 'bad-interval.txt') -ExpectedCode 1
    if (!$badInterval.StartsWith('error=')) { throw 'Malformed-interval error report missing' }
    $full = Invoke-Report -Arguments @('--check-fullscreen') -Report (Join-Path $scratch 'fullscreen.txt') -ExpectedCode 0
    if ($full -notmatch '(?m)^notification_state=(\d+|unavailable)\r?$' -or $full -notmatch '(?m)^fullscreen=(true|false)\r?$') { throw 'Fullscreen diagnostic protocol invalid' }
    'CLI reports and error exits verified without desktop interaction.'
} finally {
    Remove-Item -LiteralPath $scratch -Recurse -Force
}
