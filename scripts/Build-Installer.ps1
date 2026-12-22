# Build tooling only; this script does not install or launch Stillshift.
param(
    [string]$ExecutablePath = (Join-Path $PSScriptRoot '..\target\x86_64-pc-windows-msvc\release\stillshift.exe'),
    [string]$OutputDirectory = (Join-Path $PSScriptRoot '..\dist')
)
$ErrorActionPreference = 'Stop'
$version = '6.4.3'
$expectedHash = 'f3c42116542c4cc57263c5ba6c4feabfc49fe771f2f98a79d2f7628b8762723b'
$tools = Join-Path ([IO.Path]::GetTempPath()) 'stillshift-inno-6.4.3'
New-Item -ItemType Directory -Force $tools | Out-Null
$package = Join-Path $tools 'innosetup.exe'
if (!(Test-Path -LiteralPath $package) -or (Get-FileHash $package -Algorithm SHA256).Hash.ToLowerInvariant() -ne $expectedHash) {
    Invoke-WebRequest -Uri "https://github.com/jrsoftware/issrc/releases/download/is-6_4_3/innosetup-$version.exe" -OutFile $package
}
if ((Get-FileHash $package -Algorithm SHA256).Hash.ToLowerInvariant() -ne $expectedHash) { throw 'Inno Setup package checksum mismatch' }
$compiler = Join-Path $tools 'compiler\ISCC.exe'
if (!(Test-Path -LiteralPath $compiler)) {
    $install = Start-Process $package -ArgumentList @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CURRENTUSER',('/DIR="'+(Join-Path $tools 'compiler')+'"'),'/NOICONS') -Wait -PassThru
    if ($install.ExitCode -ne 0) { throw 'Installing the pinned compiler failed' }
}
$exe = (Resolve-Path -LiteralPath $ExecutablePath).Path
& $compiler /Qp ("/O$OutputDirectory") ("/DAppExe=$exe") (Join-Path $PSScriptRoot '..\installer\stillshift.iss')
if ($LASTEXITCODE -ne 0) { throw 'Installer compilation failed' }
