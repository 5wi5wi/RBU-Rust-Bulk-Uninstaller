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
    foreach ($name in 'rbu.exe','rbu-gui.exe','README.md','LICENSE-MIT','LICENSE-APACHE') {
        $base = if ($name.EndsWith('.exe')) { $SourceDir } else { (Split-Path $PSScriptRoot) }
        $digest = (Get-FileHash -LiteralPath (Join-Path $base $name)).Hash
        if ((Get-FileHash -LiteralPath (Join-Path $app $name)).Hash -ne $digest) { throw "$phase mismatch for $name" }
    }
    & (Join-Path $app 'rbu.exe') --version
    if ($LASTEXITCODE) { throw "CLI failed after $phase" }
}
Invoke-Checked (Join-Path $app 'unins000.exe') $quiet
foreach ($name in 'rbu.exe','rbu-gui.exe','README.md','LICENSE-MIT','LICENSE-APACHE') {
    if (Test-Path -LiteralPath (Join-Path $app $name)) { throw "Uninstall left $name behind" }
}
