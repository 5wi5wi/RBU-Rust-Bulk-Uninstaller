# Regenerates assets/rbu.ico, assets/rbu-512.png, assets/rbu-256.png, and assets/rbu-64.png from assets/rbu-icon.svg.
# Needs Node.js and npm on PATH. sharp is installed under target/icon-tools on first run.
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$assets = Join-Path $root 'assets'
$svg = Join-Path $assets 'rbu-icon.svg'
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
$env:RBUI_PNG = Join-Path $assets 'rbu-256.png'
$env:RBUI_PNG_512 = Join-Path $assets 'rbu-512.png'
$env:RBUI_PNG_64 = Join-Path $assets 'rbu-64.png'
@'
const path = require('path');
const sharp = require(process.env.RBUI_SHARP);
const sizes = [16, 24, 32, 48, 64, 128, 256];
(async () => {
    for (const size of sizes) {
        await sharp(process.env.RBUI_SVG, { density: 96 })
            .resize(size, size)
            .png()
            .toFile(path.join(process.env.RBUI_OUT, size + '.png'));
    }
    await sharp(process.env.RBUI_SVG, { density: 96 })
        .resize(512, 512)
        .png()
        .toFile(process.env.RBUI_PNG_512);
    await sharp(process.env.RBUI_SVG, { density: 96 })
        .resize(256, 256)
        .png()
        .toFile(process.env.RBUI_PNG);
    const master = await sharp(process.env.RBUI_SVG, { density: 96 })
        .resize(512, 512)
        .png()
        .toBuffer();
    await sharp(master)
        .resize(60, 60, { kernel: 'lanczos3' })
        .extend({
            top: 2,
            bottom: 2,
            left: 2,
            right: 2,
            background: { r: 0, g: 0, b: 0, alpha: 0 },
        })
        .png()
        .toFile(process.env.RBUI_PNG_64);
})().catch((error) => {
    console.error(error);
    process.exit(1);
});
'@ | node -
if ($LASTEXITCODE -ne 0) { throw 'SVG rasterization failed' }

$images = @()
foreach ($size in 16, 24, 32, 48, 64, 128, 256) {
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
    [System.IO.File]::WriteAllBytes((Join-Path $assets 'rbu.ico'), $ico.ToArray())
} finally {
    $writer.Dispose()
    $ico.Dispose()
}

Write-Host "Wrote assets/rbu.ico ($($images.Count) sizes), assets/rbu-512.png, assets/rbu-256.png, and assets/rbu-64.png"
