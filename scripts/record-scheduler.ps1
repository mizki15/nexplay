# Run only the recording in an elevated PowerShell. Run the browser separately
# from a normal terminal. Stop only our own named WPR instance.
param([ValidateRange(10,360)][int]$Seconds = 90)
$ErrorActionPreference = 'Stop'
$recorder = Join-Path $env:SystemRoot 'System32\wpr.exe'
$profilePath = Join-Path $PSScriptRoot 'Nexplay.wprp'
$outDir = Join-Path (Split-Path $PSScriptRoot) 'results'
$null = New-Item -ItemType Directory -Force -Path $outDir
$instance = "Nexplay-$PID"
$target = Join-Path $outDir ("scheduler-" + (Get-Date -Format 'yyyyMMdd-HHmmss') + ".etl")
& $recorder -start "$profilePath!Nexplay" -filemode -instancename $instance
if ($LASTEXITCODE) { throw "WPR start failed ($LASTEXITCODE)" }
try {
    Write-Output "Recording CSwitch and ReadyThread for $Seconds seconds."
    Start-Sleep -Seconds $Seconds
} finally {
    & $recorder -stop $target -instancename $instance
    if ($LASTEXITCODE) { throw "WPR stop failed ($LASTEXITCODE), instance $instance" }
    Write-Output $target
}
