param(
    [Parameter(Mandatory)]
    [ValidateSet('x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc')]
    [string]$Target,
    [string]$Version,
    [Parameter(Mandatory)]
    [string]$SourceDir,
    [string]$OutputDir = 'dist'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$signScript = (Join-Path $PSScriptRoot 'sign-release.ps1')
$requireSignature = ($env:REQUIRE_SIGNATURE -eq 'true')
$canSign = [bool]($env:RBU_SIGNING_PFX -and $env:RUNNER_ENVIRONMENT -eq 'github-hosted' -and $env:GITHUB_REF_TYPE -eq 'tag')
if ($requireSignature -and -not $canSign) {
    if (-not $env:RBU_SIGNING_PFX) {
        throw 'Missing required code signing certificate (REQUIRE_SIGNATURE=true)'
    }
    throw 'REQUIRE_SIGNATURE=true requires a github-hosted tag build to sign the installer'
}

Push-Location $root
try {
    . (Join-Path $PSScriptRoot 'package-common.ps1')
    $Version = Get-RbuVersion $Version
    $sourcePath = (Resolve-Path -LiteralPath $SourceDir).ProviderPath
    Assert-RbuBinaries $sourcePath $Target $Version

    $out = if ([System.IO.Path]::IsPathRooted($OutputDir)) {
        $OutputDir
    } else {
        Join-Path $root $OutputDir
    }
    New-Item -ItemType Directory -Force -Path $out | Out-Null

    $archName = if ($Target -eq 'x86_64-pc-windows-msvc') { 'x86_64' } else { 'aarch64' }
    $innoArch = if ($Target -eq 'x86_64-pc-windows-msvc') { 'x64' } else { 'arm64' }
    $baseName = "rbu-$Version-$archName-setup"

    $tools = $null
    try {
        # Pinned against https://raw.githubusercontent.com/microsoft/winget-pkgs/master/manifests/j/JRSoftware/InnoSetup/6.7.1/JRSoftware.InnoSetup.installer.yaml
        $tools = Join-Path $env:TEMP ('rbu-inno-' + [guid]::NewGuid().ToString('N'))
        [void][IO.Directory]::CreateDirectory($tools)
        $setup = Join-Path $tools 'innosetup-6.7.1.exe'
        $portable = Join-Path $tools 'compiler'
        curl.exe --fail --silent --show-error --location --proto '=https' --output $setup 'https://github.com/jrsoftware/issrc/releases/download/is-6_7_1/innosetup-6.7.1.exe'
        if ($LASTEXITCODE -or (Get-FileHash -LiteralPath $setup).Hash -ne '4D11E8050B6185E0D49BD9E8CC661A7A59F44959A621D31D11033124C4E8A7B0') {
            throw 'Cannot verify Inno Setup 6.7.1'
        }
        $process = Start-Process $setup -Wait -PassThru -ArgumentList @('/PORTABLE=1','/CURRENTUSER','/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/NOICONS',('/DIR="' + $portable + '"'))
        $iscc = Join-Path $portable 'ISCC.exe'
        if ($process.ExitCode -or !(Test-Path -LiteralPath $iscc -PathType Leaf)) { throw 'Inno Setup extraction failed' }
        $isccArgs = @(
            "/DAppVersion=$Version",
            "/DArch=$innoArch",
            "/DSourceDir=$sourcePath",
            "/DOutputDir=$out",
            "/DOutputBaseFilename=$baseName"
        )
        if ($canSign) {
            $isccArgs += '/DSignTool=rbu'
            $isccArgs += "/Srbu=pwsh -NoProfile -File `$q$signScript`$q -Files `$f"
        }
        $isccArgs += (Join-Path $root 'installer\rbu.iss')
        & $iscc @isccArgs
        if ($LASTEXITCODE -ne 0) { throw "Inno Setup compiler failed with exit code $LASTEXITCODE." }
    } finally {
        if ($tools) { Remove-Item -LiteralPath $tools -Recurse -Force -ErrorAction SilentlyContinue }
    }

    $installer = Join-Path $out "$baseName.exe"
    if (-not (Test-Path -LiteralPath $installer)) {
        throw "Expected installer was not created: $installer"
    }
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($installer)
    if ((@($info.FileMajorPart,$info.FileMinorPart,$info.FileBuildPart,$info.FilePrivatePart) -join '.') -ne "$Version.0") {
        throw "Incorrect setup version for $installer"
    }
    if ($canSign) {
        & $signScript -VerifyOnly -Files @($installer)
    }
    Write-Host "Wrote $installer"
} finally {
    Pop-Location
}
