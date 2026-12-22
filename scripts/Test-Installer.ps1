# This integration test changes installation/startup state. Run only on a clean CI runner.
param(
    [Parameter(Mandatory=$true)][string]$InstallerPath,
    [Parameter(Mandatory=$true)][string]$ExecutablePath
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows') { throw 'Installer lifecycle tests require a disposable Windows GitHub Actions runner' }
$installer = (Resolve-Path -LiteralPath $InstallerPath).Path
$portable = (Resolve-Path -LiteralPath $ExecutablePath).Path
$app = Join-Path $env:LOCALAPPDATA 'Programs\Stillshift'
$exe = Join-Path $app 'stillshift.exe'
$prefs = Join-Path $env:LOCALAPPDATA 'Stillshift'
$config = Join-Path $prefs 'settings.conf'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Stillshift.lnk'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{03C38EC2-450D-4AA2-9CEE-5D138A760CB0}_is1'
if ((Test-Path $app) -or (Test-Path $prefs) -or (Test-Path $link) -or (Get-Process stillshift -ErrorAction SilentlyContinue)) { throw 'Runner already contains Stillshift; refusing to change it' }
if (Get-ItemProperty $run -Name Stillshift -ErrorAction SilentlyContinue) { throw 'Runner already contains a Stillshift startup entry' }
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class InstallerTestWindow {
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string name, IntPtr title);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
}
'@
function Wait-Resident([int]$PreviousPid = 0) {
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        $window = [InstallerTestWindow]::FindWindow('Stillshift.EventWindow.v1',[IntPtr]::Zero)
        [uint32]$residentPid = 0
        if ($window -ne [IntPtr]::Zero) { [void][InstallerTestWindow]::GetWindowThreadProcessId($window,[ref]$residentPid) }
        if ($residentPid -ne 0 -and $residentPid -ne $PreviousPid) { return $residentPid }
        Start-Sleep -Milliseconds 100
    } while ([DateTime]::UtcNow -lt $deadline)
    throw 'Expected resident did not start'
}
function Install([string[]]$Options = @()) {
    $process = Start-Process $installer -ArgumentList (@('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART') + $Options) -PassThru
    if (!$process.WaitForExit(60000)) { throw 'Installer timed out' }
    if ($process.ExitCode -ne 0) { throw 'Silent install failed' }
}
$scratch = Join-Path ([IO.Path]::GetTempPath()) ('stillshift-installer-test-'+[Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $scratch | Out-Null
try {
    # Recreate a manual install in the same location, using old-format preferences.
    New-Item -ItemType Directory -Force $app,$prefs | Out-Null
    Copy-Item $portable $exe
    $text = "folder=$scratch`nminutes=60`nfullscreen_pause=false`npaused=true`n"
    [IO.File]::WriteAllText($config,$text)
    New-Item -Path $run -Force | Out-Null
    Set-ItemProperty $run -Name Stillshift -Value ('"'+$exe+'"')
    Start-Process $exe | Out-Null
    $manualPid = Wait-Resident
    Install '/TASKS="startup"'
    $installedPid = Wait-Resident $manualPid
    if (Get-Process -Id $manualPid -ErrorAction SilentlyContinue) { throw 'Manual resident survived install' }
    if (!(Test-Path $exe) -or !(Test-Path (Join-Path $app 'unins000.exe'))) { throw 'Installed program or uninstaller missing' }
    if ((Get-FileHash $exe).Hash -ne (Get-FileHash $portable).Hash) { throw 'Installed executable differs from portable build' }
    if ((Get-Item $exe).VersionInfo.ProductVersion -ne '1.0.0') { throw 'Executable version resource is incorrect' }
    if (!(Test-Path $link)) { throw 'Start menu shortcut missing' }
    $shell = New-Object -ComObject WScript.Shell
    if ($shell.CreateShortcut($link).TargetPath -ne $exe) { throw 'Start menu shortcut target is incorrect' }
    $entry = Get-ItemProperty $uninstall
    if ($entry.DisplayVersion -ne '1.0.0' -or $entry.DisplayIcon -notlike '*stillshift.exe*') { throw 'Apps registration is incorrect' }
    if ((Get-ItemProperty $run).Stillshift -ne ('"'+$exe+'"')) { throw 'Startup registration is incorrect' }
    if ([IO.File]::ReadAllText($config) -ne $text) { throw 'Manual preferences changed during install' }
    if (@(Get-Process stillshift).Count -ne 1) { throw 'Install left multiple residents' }
    # Upgrade an already installed, running copy and disable startup.
    Install '/TASKS=""'
    $upgradedPid = Wait-Resident $installedPid
    if (Get-Process -Id $installedPid -ErrorAction SilentlyContinue) { throw 'Previous resident survived upgrade' }
    if (@(Get-Process stillshift).Count -ne 1) { throw 'Upgrade left multiple residents' }
    if (Get-ItemProperty $run -Name Stillshift -ErrorAction SilentlyContinue) { throw 'Deselected startup entry survived upgrade' }
    if ([IO.File]::ReadAllText($config) -ne $text) { throw 'Upgrade changed preferences' }
    # Without /TASKS an upgrade keeps the choice made in the app since the last install.
    Set-ItemProperty $run -Name Stillshift -Value ('"'+$exe+'"')
    Install
    $enabledPid = Wait-Resident $upgradedPid
    if ((Get-ItemProperty $run).Stillshift -ne ('"'+$exe+'"')) { throw 'Default upgrade lost startup enabled in the app' }
    Remove-ItemProperty $run -Name Stillshift
    Install
    $disabledPid = Wait-Resident $enabledPid
    if (Get-ItemProperty $run -Name Stillshift -ErrorAction SilentlyContinue) { throw 'Default upgrade restored startup disabled in the app' }
    # Upgrade again with startup, then verify a running-copy uninstall removes it.
    Install '/TASKS="startup"'
    [void](Wait-Resident $disabledPid)
    $process = Start-Process (Join-Path $app 'unins000.exe') -ArgumentList @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART') -PassThru
    if (!$process.WaitForExit(60000) -or $process.ExitCode -ne 0) { throw 'Silent uninstall failed' }
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    while ((Test-Path (Join-Path $app 'unins000.exe')) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 100 }
    if ((Test-Path $exe) -or (Test-Path (Join-Path $app 'unins000.exe')) -or (Test-Path $link) -or (Test-Path $uninstall)) { throw 'Uninstall left program files or integration entries' }
    if (Get-Process stillshift -ErrorAction SilentlyContinue) { throw 'Uninstall left a running app' }
    if (Get-ItemProperty $run -Name Stillshift -ErrorAction SilentlyContinue) { throw 'Uninstall left a startup entry' }
    if ([IO.File]::ReadAllText($config) -ne $text) { throw 'Silent uninstall did not preserve preferences' }
    'Manual-install takeover, running upgrades, startup, Apps, Start menu and uninstall checks passed.'
} finally {
    # All locations belong to this disposable test. Never use this script on a real PC.
    if ((Test-Path $exe) -and (Get-Process stillshift -ErrorAction SilentlyContinue)) {
        $cleanup = Start-Process $exe -ArgumentList '--exit' -PassThru
        if (!$cleanup.WaitForExit(15000)) { $cleanup.Kill() }
    }
    Remove-Item $scratch -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item $prefs -Recurse -Force -ErrorAction SilentlyContinue
}
