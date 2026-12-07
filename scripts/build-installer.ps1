param(
    [ValidateSet('x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc')]
    [string]$Target = 'x86_64-pc-windows-msvc',
    [string]$Version,
    [string]$SourceDir,
    [string]$OutputDir = 'dist'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if (-not $Version) {
        $metadata = cargo metadata --no-deps --format-version 1 --locked | ConvertFrom-Json
        $Version = ($metadata.packages | Where-Object { $_.name -eq 'rbu-gui' }).version
    }
    if (-not $Version) {
        throw 'Could not determine the workspace version.'
    }

    if (-not $SourceDir) {
        $targetDir = Join-Path $root "target\$Target\release"
        if (-not (Test-Path (Join-Path $targetDir 'rbu-gui.exe'))) {
            $targetDir = Join-Path $root 'target\release'
        }
        $SourceDir = $targetDir
    }
    $sourcePath = if ([System.IO.Path]::IsPathRooted($SourceDir)) {
        $SourceDir
    } else {
        Join-Path $root $SourceDir
    }
    if ($sourcePath.Length -gt 3) {
        $sourcePath = $sourcePath.TrimEnd('\')
    }
    foreach ($binary in @('rbu-gui.exe', 'rbu.exe')) {
        $path = Join-Path $sourcePath $binary
        if (-not (Test-Path -LiteralPath $path)) {
            throw "Missing release binary: $path"
        }
    }

    $out = if ([System.IO.Path]::IsPathRooted($OutputDir)) {
        $OutputDir
    } else {
        Join-Path $root $OutputDir
    }
    New-Item -ItemType Directory -Force -Path $out | Out-Null

    $candidates = @()
    if (${env:ProgramFiles(x86)}) {
        $candidates += Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'
    }
    if ($env:ProgramFiles) {
        $candidates += Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe'
    }
    if ($env:LOCALAPPDATA) {
        $candidates += Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'
    }
    $iscc = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if (-not $iscc) {
        $isccCommand = Get-Command ISCC.exe -ErrorAction SilentlyContinue
        $iscc = if ($isccCommand) { $isccCommand.Source } else { $null }
    }
    if (-not $iscc) {
        throw 'Inno Setup 6.3 or newer was not found. Install it from https://jrsoftware.org/isdl.php or run: winget install JRSoftware.InnoSetup'
    }

    # Some Inno Setup 6.3+ builds report FileVersion 0.0.0.0, so probe several sources.
    $parseVersion = {
        param($text)
        if (-not $text) { return $null }
        $match = [regex]::Match([string]$text, '\d+\.\d+(?:\.\d+)?')
        if (-not $match.Success) { return $null }
        $parsed = $null
        if ([version]::TryParse($match.Value, [ref]$parsed) -and $parsed -gt [version]'0.0.0.0') {
            return $parsed
        }
        return $null
    }

    $resolvedVersion = $null
    $versionOutput = try { (& $iscc --version 2>&1 | Out-String) } catch { '' }
    $resolvedVersion = & $parseVersion $versionOutput

    if (-not $resolvedVersion) {
        $isccDir = Split-Path -Parent $iscc
        foreach ($name in @('Compil32.exe', 'ISCmplr.dll')) {
            $path = Join-Path $isccDir $name
            if (-not (Test-Path -LiteralPath $path)) { continue }
            $info = (Get-Item -LiteralPath $path).VersionInfo
            foreach ($value in @($info.ProductVersion, $info.FileVersion)) {
                $resolvedVersion = & $parseVersion $value
                if ($resolvedVersion) { break }
            }
            if ($resolvedVersion) { break }
        }
    }

    if (-not $resolvedVersion) {
        $info = (Get-Item -LiteralPath $iscc).VersionInfo
        foreach ($value in @($info.ProductVersion, $info.FileVersion)) {
            $resolvedVersion = & $parseVersion $value
            if ($resolvedVersion) { break }
        }
    }

    if (-not $resolvedVersion) {
        throw "Could not determine the Inno Setup version for $iscc; Inno Setup 6.3 or newer is required."
    }
    if ($resolvedVersion -lt [version]'6.3') {
        throw "Inno Setup 6.3 or newer is required; found $resolvedVersion at $iscc."
    }

    $archName = if ($Target -eq 'x86_64-pc-windows-msvc') { 'x86_64' } else { 'aarch64' }
    $innoArch = if ($Target -eq 'x86_64-pc-windows-msvc') { 'x64' } else { 'arm64' }
    $baseName = "rbu-$Version-$archName-setup"

    & $iscc "/DAppVersion=$Version" "/DArch=$innoArch" "/DSourceDir=$sourcePath" "/DOutputDir=$out" "/DOutputBaseFilename=$baseName" (Join-Path $root 'installer\rbu.iss')
    if ($LASTEXITCODE -ne 0) {
        throw "Inno Setup compiler failed with exit code $LASTEXITCODE."
    }

    $installer = Join-Path $out "$baseName.exe"
    if (-not (Test-Path -LiteralPath $installer)) {
        throw "Expected installer was not created: $installer"
    }
    Write-Host "Wrote $installer"
} finally {
    Pop-Location
}
