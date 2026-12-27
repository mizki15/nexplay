# Called by launcher.py with an isolated library, cache and signed test release.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$process = Start-Process -FilePath "$PSScriptRoot/../target/release/Nexplay.Launcher.exe" -PassThru
function Find-LauncherControl([string]$id) {
    $condition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::AutomationIdProperty,$id)
    return $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$condition)
}
function Wait-LauncherState([scriptblock]$Ready) {
    for ($i=0; $i -lt 80; $i++) {
        if (& $Ready) { return }
        Start-Sleep -Milliseconds 150
    }
    throw "Timeout waiting for $Ready"
}
function Invoke-LauncherButton([string]$id) {
    $button=Find-LauncherControl $id
    $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
try {
    Wait-LauncherState { $process.Refresh(); $process.MainWindowHandle -ne 0 }
    $window = [System.Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
    Wait-LauncherState { (Find-LauncherControl Heading).Current.Name -eq 'NEXPLAY Wave / 64' }
    $edit=(Find-LauncherControl Search).GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
    $edit.SetValue('Cube')
    Wait-LauncherState { (Find-LauncherControl Heading).Current.Name -eq 'Cube Field' }
    $edit.SetValue('Wave')
    Wait-LauncherState { (Find-LauncherControl Heading).Current.Name -eq 'NEXPLAY Wave / 64' }
    Invoke-LauncherButton Refresh
    Wait-LauncherState { (Find-LauncherControl Undo).Current.Name -like '*0.1.0*' -and (Find-LauncherControl Play).Current.IsEnabled }
    Invoke-LauncherButton Offline
    Wait-LauncherState { (Find-LauncherControl Play).Current.IsEnabled -eq $false }
    Wait-LauncherState {
        $script:game = Get-CimInstance Win32_Process -Filter "ParentProcessId = $($process.Id) AND Name = 'nexplay.exe'" |
            ForEach-Object { Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue } |
            Where-Object { $_.MainWindowTitle -eq 'NEXPLAY / [signed] NEXPLAY Wave / 64' } | Select-Object -First 1
        $null -ne $script:game
    }
    $script:game.CloseMainWindow() | Out-Null
    Wait-LauncherState { (Find-LauncherControl Play).Current.IsEnabled }
} finally {
    if (!$process.HasExited) {
        $process.CloseMainWindow() | Out-Null
        $process.WaitForExit(3000) | Out-Null
    }
}
