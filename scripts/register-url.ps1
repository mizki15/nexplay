# Install for the current Windows account only. Never replace another handler.
param([switch]$Uninstall)
$ErrorActionPreference = 'Stop'
$homeDir = Join-Path $env:LOCALAPPDATA 'NEXPLAY\bin'
$exe = Join-Path $homeDir 'nexplay.exe'
$command = '"{0}" open "%1"' -f $exe
$scheme = 'HKCU:\Software\Classes\nexplay'
$owner = 'Nexplay.Wasm.v1'
if (Test-Path -LiteralPath $scheme) {
    $key = Get-Item -LiteralPath $scheme
    if ($key.GetValue('NEXPLAY.Owner') -ne $owner -or
        (Get-Item -LiteralPath "$scheme\shell\open\command").GetValue('') -cne $command) {
        throw 'A different nexplay protocol handler is already installed.'
    }
} elseif (Test-Path -LiteralPath 'Registry::HKEY_CLASSES_ROOT\nexplay') {
    throw 'A system-wide nexplay handler is already installed.'
}
if ($Uninstall) {
    if (Test-Path -LiteralPath $scheme) {
        Remove-Item -LiteralPath 'HKCU:\Software\Classes\nexplay' -Recurse
    }
    return
}
$source = Join-Path $PSScriptRoot '..\target\release\nexplay.exe'
if (!(Test-Path -LiteralPath $source -PathType Leaf)) { throw 'Build the release binary first.' }
New-Item -ItemType Directory -Path $homeDir -Force | Out-Null
$launcherFiles = @('Nexplay.Launcher.exe', 'Nexplay.Launcher.dll', 'Nexplay.Launcher.deps.json', 'Nexplay.Launcher.runtimeconfig.json')
$releaseDir = Split-Path -Parent $source
if (Test-Path -LiteralPath (Join-Path $releaseDir $launcherFiles[0])) {
    foreach ($file in $launcherFiles) {
        Copy-Item -LiteralPath (Join-Path $releaseDir $file) -Destination $homeDir -Force
    }
}
Copy-Item -LiteralPath $source -Destination $exe -Force
if ((Get-FileHash -LiteralPath $source).Hash -ne (Get-FileHash -LiteralPath $exe).Hash) {
    throw 'Installed binary mismatch.'
}
if (!(Test-Path -LiteralPath $scheme)) {
    New-Item -Path $scheme -Value 'URL:NEXPLAY' | Out-Null
    New-ItemProperty -LiteralPath $scheme -Name 'NEXPLAY.Owner' -Value $owner | Out-Null
    New-Item -Path "$scheme\shell\open\command" -Value $command -Force | Out-Null
    New-ItemProperty -LiteralPath $scheme -Name 'URL Protocol' -Value '' | Out-Null
}
(Get-Item -LiteralPath "$scheme\shell\open\command").GetValue('')
