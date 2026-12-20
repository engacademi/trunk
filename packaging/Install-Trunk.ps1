[CmdletBinding()]
param(
    [string] $InstallDirectory,
    [ValidateSet('User','Process')] [string] $PathScope = 'User'
)
$ErrorActionPreference = 'Stop'
$source = [IO.Path]::GetFullPath($PSScriptRoot).TrimEnd('\')
$executables = 'trunk.exe', 'trunk-gui.exe'
foreach ($name in $executables) {
    if (!(Test-Path -LiteralPath (Join-Path $source $name) -PathType Leaf)) {
        throw "Extract the complete Trunk archive before running this installer."
    }
}
$version = [Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $source 'trunk.exe')).ProductVersion
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Cannot identify the Trunk version.' }
$programs = Join-Path $env:LOCALAPPDATA 'Programs\Eng Academi\Trunk'
if (!$InstallDirectory) { $InstallDirectory = Join-Path $programs $version }
$destination = [IO.Path]::GetFullPath($InstallDirectory).TrimEnd('\')
$existingCommand = Get-Command trunk -ErrorAction SilentlyContinue | Select-Object -First 1
if ($existingCommand -and $existingCommand.Source -notin ((Join-Path $destination 'trunk.exe'), (Join-Path $source 'trunk.exe'))) {
    $info = if ($existingCommand.CommandType -eq 'Application') { [Diagnostics.FileVersionInfo]::GetVersionInfo($existingCommand.Source) }
    if (!$info -or $info.CompanyName -ne 'Eng Academi' -or $info.ProductName -ne 'Trunk') {
        throw "The name trunk is already in use by $($existingCommand.Source). Use the extracted executable by its full path, or resolve the PATH conflict first."
    }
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
        $from = Join-Path $source $name
        $to = Join-Path $destination $name
        if (!(Test-Path -LiteralPath $to) -or (Get-FileHash -LiteralPath $from).Hash -ne (Get-FileHash -LiteralPath $to).Hash) {
            Copy-Item -LiteralPath $from -Destination $to -Force
        }
    }
    $sampleName = 'Mounting flange 0.4'
    $example = Join-Path (Join-Path $source 'examples') $sampleName
    $installedExamples = Join-Path $destination 'examples'
    if ((Test-Path -LiteralPath $example) -and !(Test-Path -LiteralPath (Join-Path $installedExamples $sampleName))) {
        New-Item -Path $installedExamples -ItemType Directory -Force | Out-Null
        Copy-Item -LiteralPath $example -Destination $installedExamples -Recurse -Force
    }
}
function Add-TrunkToPath([string]$CurrentPath) {
    $entries = @($CurrentPath -split ';' | Where-Object { $_ -and $_.TrimEnd('\') -ine $destination })
    return (@($destination) + $entries) -join ';'
}
if ($PathScope -eq 'User') {
    $startMenu = [Environment]::GetFolderPath('Programs')
    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $startMenu 'Eng Academi Trunk.lnk'))
    $shortcut.TargetPath = Join-Path $destination 'trunk-gui.exe'
    $shortcut.WorkingDirectory = $destination
    $shortcut.IconLocation = (Join-Path $destination 'trunk-gui.exe') + ',0'
    $shortcut.Save()
    $current = [Environment]::GetEnvironmentVariable('Path','User')
    [Environment]::SetEnvironmentVariable('Path',(Add-TrunkToPath $current),'User')
}
$env:Path = Add-TrunkToPath $env:Path
& (Join-Path $destination 'trunk.exe') --version
if ($LASTEXITCODE) { throw 'Trunk failed its startup check.' }
Write-Output "Installed in $destination"
if ($PathScope -eq 'User') { Write-Output 'Open a new terminal and run trunk auth login.' }
