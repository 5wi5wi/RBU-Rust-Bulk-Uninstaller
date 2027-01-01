# Run only on a fresh hosted runner. The uninstaller also cleans per-user caches.
param(
    [Parameter(Mandatory)][string]$Target,
    [Parameter(Mandatory)][string]$SourceDir
)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'Installer lifecycle tests require a disposable hosted Windows runner'
}
. (Join-Path $PSScriptRoot 'package-common.ps1')
$version = Get-RbuVersion
$arch = $Target.Split('-')[0]
$setup = (Resolve-Path "dist/rbu-$version-$arch-setup.exe").ProviderPath
$app = Join-Path $env:RUNNER_TEMP ('RBU smoke ' + [guid]::NewGuid().ToString('N'))
$quiet = @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART')
function Invoke-Checked([string]$Path, [string[]]$Switches) {
    $result = Start-Process -FilePath $Path -ArgumentList $Switches -Wait -PassThru
    if ($result.ExitCode) { throw "$Path failed with exit code $($result.ExitCode)" }
}
foreach ($phase in 'install','update') {
    if ($phase -eq 'update') {
        # A stale CLI must be replaced on the second, in-place installation.
        [IO.File]::WriteAllText((Join-Path $app 'rbu.exe'), 'stale')
    }
    Invoke-Checked $setup ($quiet + @('/CURRENTUSER','/NOICONS','/TASKS=""',('/DIR="' + $app + '"')))
    Assert-RbuBinaries $app $Target $version
    if ($env:REQUIRE_SIGNATURE -eq 'true') {
        & (Join-Path $PSScriptRoot 'sign-release.ps1') -VerifyOnly -Files @(
            (Join-Path $app 'rbu.exe'),
            (Join-Path $app 'rbu-gui.exe'),
            (Join-Path $app 'unins000.exe')
        )
    }
    foreach ($name in 'rbu.exe','rbu-gui.exe','README.md','LICENSE-MIT','LICENSE-APACHE') {
        $base = if ($name.EndsWith('.exe')) { $SourceDir } else { (Split-Path $PSScriptRoot) }
        $digest = (Get-FileHash -LiteralPath (Join-Path $base $name)).Hash
        if ((Get-FileHash -LiteralPath (Join-Path $app $name)).Hash -ne $digest) { throw "$phase mismatch for $name" }
    }
    & (Join-Path $app 'rbu.exe') --version
    if ($LASTEXITCODE) { throw "CLI failed after $phase" }
}
# /CURRENTUSER selects the installation scope, but a hosted runner can still
# have an elevated token. Such an uninstaller must leave the profile untouched.
$principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
$elevated = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
Write-Host "Testing current-user uninstall (elevated token: $elevated)"
$hkcu = [Microsoft.Win32.Registry]::CurrentUser
$owned = 'Software\Classes\Directory\shell\RBUUninstall'
$foreign = 'Software\Classes\lnkfile\shell\RBUUninstall'
$other = "$app other"
$otherCommand = '"' + $other + '\rbu-gui.exe" --target-path "%1"'
$settings = Join-Path $env:APPDATA 'rbu\gui-state.json'
$backup = Join-Path $env:LOCALAPPDATA 'rbu\backups\test.reg'
$quarantine = Join-Path $env:LOCALAPPDATA 'rbu\quarantine\batch\payload.bin'
$cache = Join-Path $env:LOCALAPPDATA 'rbu\storage-cache.json.tmp'
foreach ($file in $settings,$backup,$quarantine,$cache) {
    [IO.Directory]::CreateDirectory((Split-Path $file)) | Out-Null
    [IO.File]::WriteAllText($file, 'sentinel')
}
function Set-FixtureValue([string]$Path, [string]$Name, [string]$Value) {
    $key = $hkcu.CreateSubKey($Path)
    try { $key.SetValue($Name, $Value) } finally { $key.Dispose() }
}
$ownedCommand = ('"' + $app + '\rbu-gui.exe" --target-path "%1"')
Set-FixtureValue "$owned\command" '' $ownedCommand
Set-FixtureValue "$foreign\command" '' $otherCommand
Set-FixtureValue 'Software\RBU' 'OwnedPathEntry' $other
$pathBefore = [Environment]::GetEnvironmentVariable('Path', 'User')
Invoke-Checked (Join-Path $app 'unins000.exe') ($quiet + '/PURGEDATA')
if ($elevated) {
    if ($hkcu.OpenSubKey("$owned\command").GetValue('') -ne $ownedCommand) {
        throw 'Elevated uninstall changed the user Explorer command'
    }
    $hkcu.DeleteSubKeyTree($owned)
} elseif ($hkcu.OpenSubKey($owned)) {
    throw 'Owned Explorer command survived unelevated uninstall'
}
if ($hkcu.OpenSubKey("$foreign\command").GetValue('') -ne $otherCommand) { throw 'Foreign command changed' }
if ($hkcu.OpenSubKey('Software\RBU').GetValue('OwnedPathEntry') -ne $other -or
    [Environment]::GetEnvironmentVariable('Path', 'User') -ne $pathBefore) { throw 'Foreign PATH ownership changed' }
foreach ($file in $settings,$backup,$quarantine,$cache) {
    if ([IO.File]::ReadAllText($file) -ne 'sentinel') { throw "Shared data changed at $file" }
}

# Only an unelevated uninstall can clean the profile, even with /PURGEDATA.
$hkcu.DeleteSubKeyTree($foreign)
$hkcu.OpenSubKey('Software\RBU', $true).DeleteValue('OwnedPathEntry')
foreach ($purge in $false,$true) {
    Invoke-Checked $setup ($quiet + @('/CURRENTUSER','/NOICONS','/TASKS=""',('/DIR="' + $app + '"')))
    $flags = $quiet
    if ($purge) { $flags += '/PURGEDATA' }
    Invoke-Checked (Join-Path $app 'unins000.exe') $flags
    foreach ($file in $settings,$backup,$quarantine,$cache) {
        $shouldRemove = -not $elevated -and ($purge -or $file -eq $cache)
        if ($shouldRemove) {
            if (Test-Path -LiteralPath $file) { throw "Unexpected retained file at $file" }
        } elseif ([IO.File]::ReadAllText($file) -ne 'sentinel') {
            throw "Unexpected profile change at $file"
        }
    }
}
foreach ($name in 'rbu.exe','rbu-gui.exe','README.md','LICENSE-MIT','LICENSE-APACHE') {
    if (Test-Path -LiteralPath (Join-Path $app $name)) { throw "Uninstall left $name behind" }
}
