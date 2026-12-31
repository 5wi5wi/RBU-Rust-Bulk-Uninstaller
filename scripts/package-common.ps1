# Shared by the portable and Inno packagers. Always validate before creating output.
function Get-RbuVersion([string]$Expected) {
    $metadata = cargo metadata --no-deps --format-version 1 --locked | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'cargo metadata failed' }
    $gui = ($metadata.packages | Where-Object name -eq 'rbu-gui').version
    $cli = ($metadata.packages | Where-Object name -eq 'rbu-cli').version
    if ($gui -notmatch '^\d+\.\d+\.\d+$' -or $cli -ne $gui -or ($Expected -and $Expected -ne $gui)) {
        throw "Version mismatch (GUI $gui, CLI $cli, requested $Expected)"
    }
    return $gui
}

function Assert-RbuBinaries([string]$Directory, [string]$Target, [string]$Version) {
    $machine = switch ($Target) {
        'x86_64-pc-windows-msvc' { 0x8664 }
        'aarch64-pc-windows-msvc' { 0xAA64 }
        default { throw "Unsupported target $Target" }
    }
    foreach ($name in 'rbu-gui.exe', 'rbu.exe') {
        $path = Join-Path $Directory $name
        if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing release binary: $path" }
        $file = [IO.File]::OpenRead($path)
        try {
            $reader = [IO.BinaryReader]::new($file)
            if ($reader.ReadUInt16() -ne 0x5A4D) { throw "Invalid MZ header in $path" }
            $file.Position = 60
            $file.Position = $reader.ReadUInt32()
            if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne $machine) {
                throw "Wrong PE architecture for $Target in $path"
            }
            $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($path)
            $actual = @($info.FileMajorPart,$info.FileMinorPart,$info.FileBuildPart,$info.FilePrivatePart) -join '.'
            if ($actual -ne "$Version.0" -or $info.OriginalFilename -ne $name) {
                throw "Wrong binary identity in $path ($actual, $($info.OriginalFilename))"
            }
        } finally { $file.Dispose() }
    }
}

function Assert-RbuZip([string]$Zip, [string]$Stage) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead($Zip)
    try {
        $names = @('rbu.exe','rbu-gui.exe','LICENSE-MIT','LICENSE-APACHE','README.md','SHA256SUMS.txt')
        if ($archive.Entries.Count -ne $names.Count) { throw 'Unexpected ZIP contents' }
        foreach ($name in $names) {
            $entry = $archive.GetEntry($name)
            if (!$entry) { throw "Missing ZIP entry $name" }
            $stream = $entry.Open()
            try { $hash = (Get-FileHash -InputStream $stream).Hash } finally { $stream.Dispose() }
            if ($hash -ne (Get-FileHash -LiteralPath (Join-Path $Stage $name)).Hash) { throw "ZIP mismatch for $name" }
        }
    } finally { $archive.Dispose() }
}
