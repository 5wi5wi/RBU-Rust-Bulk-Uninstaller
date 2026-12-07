# Regenerates assets/bcu.ico and assets/bcu-256.png from assets/bcu-icon.svg.
# Needs Node.js and npm on PATH. sharp is installed under target/icon-tools on first run.
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$assets = Join-Path $root 'assets'
$svg = Join-Path $assets 'bcu-icon.svg'
if (-not (Test-Path $svg)) { throw "Missing $svg" }

$node = Get-Command node -ErrorAction SilentlyContinue
$npm = Get-Command npm -ErrorAction SilentlyContinue
if (-not $node -or -not $npm) { throw 'Icon regeneration needs Node.js and npm on PATH.' }

$tools = Join-Path $root 'target\icon-tools'
$sharp = Join-Path $tools 'node_modules\sharp'
if (-not (Test-Path $sharp)) {
    New-Item -ItemType Directory -Force -Path $tools | Out-Null
    & npm install --prefix $tools sharp --no-audit --no-fund --silent
    if ($LASTEXITCODE -ne 0) { throw 'npm install sharp failed' }
}
if (-not (Test-Path $sharp)) { throw "sharp not found at $sharp" }

$out = Join-Path $root 'target\icon-sizes'
New-Item -ItemType Directory -Force -Path $out | Out-Null

$env:RBUI_SHARP = $sharp
$env:RBUI_SVG = $svg
$env:RBUI_OUT = $out
$env:RBUI_PNG = Join-Path $assets 'bcu-256.png'
@'
const path = require('path');
const sharp = require(process.env.RBUI_SHARP);
const sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
(async () => {
    for (const size of sizes) {
        await sharp(process.env.RBUI_SVG, { density: 96 })
            .resize(size, size)
            .png()
            .toFile(path.join(process.env.RBUI_OUT, size + '.png'));
    }
    await sharp(process.env.RBUI_SVG, { density: 96 })
        .resize(256, 256)
        .png()
        .toFile(process.env.RBUI_PNG);
})().catch((error) => {
    console.error(error);
    process.exit(1);
});
'@ | node -
if ($LASTEXITCODE -ne 0) { throw 'SVG rasterization failed' }

$images = @()
foreach ($size in 16, 20, 24, 32, 40, 48, 64, 128, 256) {
    $images += ,@($size, [System.IO.File]::ReadAllBytes((Join-Path $out "$size.png")))
}

$ico = New-Object System.IO.MemoryStream
$writer = New-Object System.IO.BinaryWriter($ico)
try {
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$images.Count)
    $offset = 6 + (16 * $images.Count)
    foreach ($image in $images) {
        $size = [int]$image[0]
        $data = [byte[]]$image[1]
        $dimension = if ($size -ge 256) { 0 } else { $size }
        $writer.Write([byte]$dimension)
        $writer.Write([byte]$dimension)
        $writer.Write([byte]0)
        $writer.Write([byte]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([uint32]$data.Length)
        $writer.Write([uint32]$offset)
        $offset += $data.Length
    }
    foreach ($image in $images) {
        $writer.Write([byte[]]$image[1])
    }
    $writer.Flush()
    [System.IO.File]::WriteAllBytes((Join-Path $assets 'bcu.ico'), $ico.ToArray())
} finally {
    $writer.Dispose()
    $ico.Dispose()
}

Write-Host "Wrote assets/bcu.ico ($($images.Count) sizes) and assets/bcu-256.png"
