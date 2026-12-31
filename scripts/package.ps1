param(
    [Parameter(Mandatory)]
    [ValidateSet('x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc')]
    [string]$Target,
    [Parameter(Mandatory)]
    [string]$SourceDir,
    [string]$Version,
    [string]$OutputDir = 'dist'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$stage = $pending = $null
Push-Location $root
try {
    . (Join-Path $PSScriptRoot 'package-common.ps1')
    $Version = Get-RbuVersion $Version
    $sourcePath = (Resolve-Path -LiteralPath $SourceDir).ProviderPath
    Assert-RbuBinaries $sourcePath $Target $Version

    $gui = Join-Path $sourcePath 'rbu-gui.exe'
    $cli = Join-Path $sourcePath 'rbu.exe'

    $out = if ([System.IO.Path]::IsPathRooted($OutputDir)) {
        $OutputDir
    } else {
        Join-Path $root $OutputDir
    }
    New-Item -ItemType Directory -Force -Path $out | Out-Null

    $name = "rbu-$Version-$Target"
    $stage = Join-Path $out ([guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $stage | Out-Null

    $files = @(
        @{ Source = $gui; Name = 'rbu-gui.exe' },
        @{ Source = $cli; Name = 'rbu.exe' },
        @{ Source = (Join-Path $root 'README.md'); Name = 'README.md' },
        @{ Source = (Join-Path $root 'LICENSE-MIT'); Name = 'LICENSE-MIT' },
        @{ Source = (Join-Path $root 'LICENSE-APACHE'); Name = 'LICENSE-APACHE' }
    )
    foreach ($file in $files) {
        if (-not (Test-Path $file.Source)) {
            throw "Missing package file: $($file.Source)"
        }
        Copy-Item -LiteralPath $file.Source -Destination (Join-Path $stage $file.Name)
    }

    Assert-RbuBinaries $stage $Target $Version
    $checksums = foreach ($file in $files) {
        $path = Join-Path $stage $file.Name
        $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $($file.Name)"
    }
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText(
        (Join-Path $stage 'SHA256SUMS.txt'),
        (($checksums -join "`n") + "`n"),
        $utf8
    )

    $zip = Join-Path $out "$name.zip"
    $pending = "$stage.zip"
    Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $pending -CompressionLevel Optimal
    Assert-RbuZip $pending $stage
    Move-Item -LiteralPath $pending -Destination $zip -Force
    Write-Host "Wrote $zip"
} finally {
    if ($stage) { Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue }
    if ($pending) { Remove-Item -LiteralPath $pending -Force -ErrorAction SilentlyContinue }
    Pop-Location
}
