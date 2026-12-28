param([Parameter(Mandatory)][string]$Work)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$process = Start-Process -FilePath "$PSScriptRoot/../target/release/Nexplay.Launcher.exe" -PassThru
function Find-MediaControl([string]$Id) {
    $filter = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::AutomationIdProperty,$Id)
    $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$filter)
}
function Wait-MediaState([scriptblock]$Ready) {
    for ($i=0; $i -lt 100; $i++) {
        if (& $Ready) { return }
        Start-Sleep -Milliseconds 150
    }
    throw "Timeout waiting for $Ready"
}
function Invoke-MediaButton([string]$Id) {
    (Find-MediaControl $Id).GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Test-MediaLaunch {
    Invoke-MediaButton Play
    Wait-MediaState {
        $script:hostWindow = Get-CimInstance Win32_Process -Filter "ParentProcessId = $($process.Id) AND Name = 'nexplay.exe'" |
            ForEach-Object { Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue } |
            Where-Object { $_.MainWindowTitle -eq 'NEXPLAY / [signed] NEXPLAY Media Probe' } | Select-Object -First 1
        $null -ne $script:hostWindow
    }
    Start-Sleep -Milliseconds 950
    if (!$script:hostWindow.CloseMainWindow()) {throw 'No active media window'}
    Wait-MediaState { (Find-MediaControl Play).Current.IsEnabled -and (Find-MediaControl Heading).Current.Name -eq 'NEXPLAY Media Probe' }
}
try {
    Wait-MediaState { $process.Refresh(); $process.MainWindowHandle -ne 0 }
    $window = [System.Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
    Wait-MediaState { (Find-MediaControl Heading).Current.Name -eq '127.0.0.1' }
    Test-MediaLaunch
    New-Item -ItemType File -Path "$Work/first-done" | Out-Null
    Wait-MediaState { Test-Path -LiteralPath "$Work/published" }
    Invoke-MediaButton Refresh
    Wait-MediaState { (Find-MediaControl Undo).Current.Name -like '*1.0.0*' -and (Find-MediaControl Play).Current.IsEnabled }
    Test-MediaLaunch
} finally {
    if (!$process.HasExited) {
        $process.CloseMainWindow() | Out-Null
        $process.WaitForExit(3000) | Out-Null
    }
}
