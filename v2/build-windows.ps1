[CmdletBinding()]
param([string]$DuckDbArchive)
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
Push-Location -LiteralPath $root
try {
    $resource = Join-Path $root '.cache/duckdb/1.4.4'
    [void](New-Item -ItemType Directory -Path $resource -Force)
    if (!$DuckDbArchive) {
        $DuckDbArchive = Join-Path $resource 'libduckdb-windows-amd64.zip'
        if (!(Test-Path -LiteralPath $DuckDbArchive)) {
            Invoke-WebRequest -UseBasicParsing -Uri 'https://github.com/duckdb/duckdb/releases/download/v1.4.4/libduckdb-windows-amd64.zip' -OutFile $DuckDbArchive
        }
    }
    $expected = '18184f2d73bf962cb78eeefb17196d112fcd18b9411b16a3b47cd718693e004c'
    if ((Get-FileHash -LiteralPath $DuckDbArchive -Algorithm SHA256).Hash -ne $expected) { throw 'DuckDB 1.4.4 archive checksum mismatch.' }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $DuckDbArchive).Path)
    try {
        foreach ($name in 'duckdb.dll','duckdb.h') {
            $entry = $archive.GetEntry($name)
            if (!$entry) { throw "Missing archive entry: $name" }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,(Join-Path $resource $name),$true)
        }
    } finally { $archive.Dispose() }
    & pnpm install --frozen-lockfile --ignore-scripts
    if ($LASTEXITCODE) { throw 'Frontend dependency installation failed.' }
    & pnpm build
    if ($LASTEXITCODE) { throw 'Frontend build failed.' }
    & cargo build --locked --release --jobs 2 -p kocak-desktop --bin kocak-desktop --features custom-protocol,acceptance-checks
    if ($LASTEXITCODE) { throw 'Native desktop build failed.' }
} finally { Pop-Location }


