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
    $badInterval = Invoke-Report -Arguments @('--interval-minutes','0') -Report (Join-Path $scratch 'bad-interval.txt') -ExpectedCode 1
    if (!$badInterval.StartsWith('error=')) { throw 'Malformed-interval error report missing' }
    $conflict = Invoke-Report -Arguments @('--self-check','--inspect') -Report (Join-Path $scratch 'conflict.txt') -ExpectedCode 1
    if (!$conflict.StartsWith('error=')) { throw 'Conflicting diagnostic modes did not fail' }
    $selfCheck = Invoke-Report -Arguments @('--self-check') -Report (Join-Path $scratch 'self-check.txt') -ExpectedCode 0
    $values = ConvertFrom-StringData $selfCheck
    if ($values.version -ne '1.0.0' -or $values.icons -ne '17' -or $values.dpi -ne 'per-monitor-v2') { throw 'Version, icon or DPI self-check failed' }
    'CLI reports, resource icons, DPI and version verified without desktop interaction.'
} finally {
    Remove-Item -LiteralPath $scratch -Recurse -Force
}
