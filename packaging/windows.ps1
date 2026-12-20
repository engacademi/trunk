[CmdletBinding()]
param([Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference = 'Stop'
$packageRoot = Split-Path -Parent $PSScriptRoot
$outputPath = [IO.Path]::GetFullPath($OutputDirectory)
Push-Location -LiteralPath $packageRoot
try {
    cargo build --locked --release --features desktop --bins --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE) { throw 'Windows client build failed.' }
    if (Get-Command py -ErrorAction SilentlyContinue) {
        py -3 (Join-Path $PSScriptRoot 'archive.py') $outputPath
    } else {
        python (Join-Path $PSScriptRoot 'archive.py') $outputPath
    }
    if ($LASTEXITCODE) { throw 'Archive verification failed.' }
} finally {
    Pop-Location
}
