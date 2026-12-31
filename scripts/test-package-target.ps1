param(
    [Parameter(Mandatory)][string]$Target,
    [Parameter(Mandatory)][string]$SourceDir
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'package-common.ps1')
$version = Get-RbuVersion
$source = (Resolve-Path -LiteralPath $SourceDir).ProviderPath
Assert-RbuBinaries $source $Target $version
$other = if ($Target -eq 'x86_64-pc-windows-msvc') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
$out = Join-Path $env:TEMP ('rbu-invalid-' + [guid]::NewGuid().ToString('N'))
foreach ($script in 'package.ps1', 'build-installer.ps1') {
    try {
        & (Join-Path $PSScriptRoot $script) -Target $other -SourceDir $source -OutputDir $out
        throw "$script accepted the wrong architecture"
    } catch {
        if ($_.Exception.Message -notlike 'Wrong PE architecture*') { throw }
    }
    if (Test-Path -LiteralPath $out) { throw 'Output created for mismatched architecture' }
}
try {
    Assert-RbuBinaries $source $Target '999.99.99'
    throw 'Accepted the wrong version'
} catch {
    if ($_.Exception.Message -notlike 'Wrong binary identity*') { throw }
}
Write-Host "Rejected wrong target and version for $Target"
