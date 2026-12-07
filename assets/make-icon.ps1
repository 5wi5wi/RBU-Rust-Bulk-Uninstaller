# Regenerates assets/bcu.ico and assets/bcu-256.png from the DESIGN.md palette.
# Windows PowerShell 5.1+ / PowerShell 7 with System.Drawing.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$root = Split-Path -Parent $PSScriptRoot
$assets = Join-Path $root 'assets'
New-Item -ItemType Directory -Force -Path $assets | Out-Null

$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$slate = [System.Drawing.ColorTranslator]::FromHtml('#1A2029')
$white = [System.Drawing.ColorTranslator]::FromHtml('#E6EAF0')
$blue = [System.Drawing.ColorTranslator]::FromHtml('#2D6CB5')

function New-RoundedPath([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $path.AddArc($x, $y, $d, $d, 180, 90)
    $path.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $path.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $path.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    return $path
}

function New-IconPng([int]$size) {
    $bitmap = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.Clear([System.Drawing.Color]::Transparent)
        $graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $graphics.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
        $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic

        $margin = [Math]::Max(0.0, $size * 0.02)
        $side = $size - ($margin * 2)
        $radius = $size * 0.18
        $background = New-RoundedPath $margin $margin $side $side $radius
        try {
            $brush = New-Object System.Drawing.SolidBrush($slate)
            try { $graphics.FillPath($brush, $background) } finally { $brush.Dispose() }
        } finally { $background.Dispose() }

        $fontSize = [Math]::Max(7.0, $size * 0.60)
        $font = New-Object System.Drawing.Font('Segoe UI', $fontSize, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
        try {
            $format = New-Object System.Drawing.StringFormat
            try {
                $format.Alignment = [System.Drawing.StringAlignment]::Center
                $format.LineAlignment = [System.Drawing.StringAlignment]::Center
                $format.FormatFlags = [System.Drawing.StringFormatFlags]::NoClip
                $textBrush = New-Object System.Drawing.SolidBrush($white)
                try {
                    $box = New-Object System.Drawing.RectangleF(0, -($size * 0.05), $size, $size)
                    $graphics.DrawString('B', $font, $textBrush, $box, $format)
                } finally { $textBrush.Dispose() }
            } finally { $format.Dispose() }
        } finally { $font.Dispose() }

        $barWidth = $size * 0.34
        $barHeight = [Math]::Max(1.5, $size * 0.065)
        $barX = ($size - $barWidth) / 2
        $barY = $size * 0.76
        $bar = New-RoundedPath $barX $barY $barWidth $barHeight ($barHeight / 2)
        try {
            $barBrush = New-Object System.Drawing.SolidBrush($blue)
            try { $graphics.FillPath($barBrush, $bar) } finally { $barBrush.Dispose() }
        } finally { $bar.Dispose() }

        $stream = New-Object System.IO.MemoryStream
        try {
            $bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
            return ,$stream.ToArray()
        } finally { $stream.Dispose() }
    } finally {
        $graphics.Dispose()
        $bitmap.Dispose()
    }
}

$images = @()
foreach ($size in $sizes) {
    $images += ,@($size, (New-IconPng $size))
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

[System.IO.File]::WriteAllBytes((Join-Path $assets 'bcu-256.png'), [byte[]]$images[-1][1])
Write-Host "Wrote assets/bcu.ico ($($images.Count) sizes) and assets/bcu-256.png"
