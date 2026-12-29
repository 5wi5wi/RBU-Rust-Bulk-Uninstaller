# Regenerates production RBU icons from assets/rbu-icon.svg and assets/rbu-icon-16.svg.
# Needs Python with Pillow and Microsoft Edge installed.
$ErrorActionPreference = 'Stop'

& python (Join-Path $PSScriptRoot 'export-icons.py')
if ($LASTEXITCODE -ne 0) { throw 'Icon export failed.' }
