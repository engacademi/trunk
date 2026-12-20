[CmdletBinding()]
param(
    [string] $InstallDirectory = (Join-Path $env:LOCALAPPDATA 'Programs\Eng Academi\Trunk'),
    [ValidateSet('User','Process')] [string] $PathScope = 'User'
)
$ErrorActionPreference = 'Stop'
$destination = [IO.Path]::GetFullPath($InstallDirectory).TrimEnd('\')
$source = [IO.Path]::GetFullPath($PSScriptRoot).TrimEnd('\')
$executables = 'trunk.exe', 'trunk-gui.exe'
foreach ($name in $executables) {
    if (!(Test-Path -LiteralPath (Join-Path $source $name) -PathType Leaf)) {
        throw "Extract the complete Trunk archive before running this installer."
    }
}
$existingCommand = Get-Command trunk -ErrorAction SilentlyContinue | Select-Object -First 1
if ($existingCommand -and $existingCommand.Source -notin ((Join-Path $destination 'trunk.exe'), (Join-Path $source 'trunk.exe'))) {
    throw "The name trunk is already in use by $($existingCommand.Source). Use the extracted executable by its full path, or resolve the PATH conflict first."
}
if ($destination -ine $source) {
    New-Item -Path $destination -ItemType Directory -Force | Out-Null
    foreach ($name in $executables) {
        $target = Join-Path $destination $name
        if ((Test-Path -LiteralPath $target) -and ([Diagnostics.FileVersionInfo]::GetVersionInfo($target).CompanyName -ne 'Eng Academi')) {
            throw "The destination already contains a different application at $target."
        }
    }
    foreach ($name in $executables) {
        Copy-Item -LiteralPath (Join-Path $source $name) -Destination (Join-Path $destination $name) -Force
    }
    $example = Join-Path $source 'examples\Mounting flange'
    $installedExamples = Join-Path $destination 'examples'
    if ((Test-Path -LiteralPath $example) -and !(Test-Path -LiteralPath (Join-Path $installedExamples 'Mounting flange'))) {
        New-Item -Path $installedExamples -ItemType Directory -Force | Out-Null
        Copy-Item -LiteralPath $example -Destination $installedExamples -Recurse -Force
    }
}
function Add-TrunkToPath([string]$CurrentPath) {
    $entries = @($CurrentPath -split ';' | Where-Object { $_ -and $_.TrimEnd('\') -ine $destination })
    return (@($destination) + $entries) -join ';'
}
if ($PathScope -eq 'User') {
    $current = [Environment]::GetEnvironmentVariable('Path','User')
    [Environment]::SetEnvironmentVariable('Path',(Add-TrunkToPath $current),'User')
}
$env:Path = Add-TrunkToPath $env:Path
& (Join-Path $destination 'trunk.exe') --version
if ($LASTEXITCODE) { throw 'Trunk failed its startup check.' }
Write-Output "Installed in $destination"
if ($PathScope -eq 'User') { Write-Output 'Open a new terminal and run trunk auth login.' }
