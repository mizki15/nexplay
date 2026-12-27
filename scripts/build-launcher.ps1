$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot/.."
$env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'
$env:DOTNET_NOLOGO = '1'
dotnet build launcher/Nexplay.Launcher.csproj -c Release --artifacts-path "$PWD/target/launcher" -o "$PWD/target/release"
if ($LASTEXITCODE) { throw "Launcher build failed" }
