$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'This system-confirmation helper is only for isolated hosted Windows tests'
}
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Windows.Forms,System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SoDeckTestPointer {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr info);
  public static void Click(int x, int y) { SetCursorPos(x,y); mouse_event(2,0,0,0,UIntPtr.Zero); mouse_event(4,0,0,0,UIntPtr.Zero); }
}
'@
function Click-TestElement($Element) {
    $rect = $Element.Current.BoundingRectangle
    if ($rect.IsEmpty -or $rect.Width -le 0 -or $rect.Height -le 0) { throw 'System confirmation control is not visible' }
    [SoDeckTestPointer]::Click([int]($rect.X + $rect.Width / 2), [int]($rect.Y + $rect.Height / 2))
}
$expected = @()
foreach ($file in @('selection.json', 'baseline/selection.json')) {
    $selection = Get-Content -LiteralPath (Join-Path $env:SODECK_WINGET_OUTPUT $file) -Raw | ConvertFrom-Json
    $installer = $selection.installers | Where-Object { $_.architecture -eq $env:SODECK_WINGET_ARCHITECTURE }
    $expected += [pscustomobject]@{ Name = $installer.name; Hash = $installer.sha256; Path = Join-Path $env:TEMP "WinGet/BgaSol.SoDeck.$($selection.version)/$($installer.name)" }
}
$directory = $env:SODECK_WINGET_DIAGNOSTICS
$deadline = (Get-Date).AddSeconds(110)
while ((Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 500
    $clients = @(Get-CimInstance Win32_Process -Filter "Name='winget.exe'" | Where-Object { $_.ParentProcessId -eq [int]$env:SODECK_WINGET_PARENT_PID })
    foreach ($client in $clients) {
        $windows = [System.Windows.Automation.AutomationElement]::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)
        $windows | ForEach-Object { @{ name = $_.Current.Name; processId = $_.Current.ProcessId; class = $_.Current.ClassName } } | ConvertTo-Json | Out-File -LiteralPath (Join-Path $directory 'desktop-windows.json') -Encoding utf8
        $screenProcesses = @(Get-CimInstance Win32_Process -Filter "Name='CHXSmartScreen.exe'")
        $allowedPids = @([int]$client.ProcessId) + @($screenProcesses | ForEach-Object { [int]$_.ProcessId })
        $window = @($windows | Where-Object { $allowedPids -contains $_.Current.ProcessId -and $_.Current.Name -ne '' } | Select-Object -First 1)
        if ($window.Count -eq 1) { $window = $window[0] } else { continue }
        if (-not $window) { continue }
        try {
            $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object { $_.Current.Name } | Out-File -LiteralPath (Join-Path $directory 'observed-controls.txt') -Encoding utf8
            $moreCondition = New-Object System.Windows.Automation.PropertyCondition ([System.Windows.Automation.AutomationElement]::NameProperty),'More info'
            $more = $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $moreCondition)
            if ($more) { Click-TestElement $more; Start-Sleep -Milliseconds 500 }
            $elements = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
            $names = @($elements | ForEach-Object { $_.Current.Name })
            $names | Out-File -LiteralPath (Join-Path $directory 'expanded-controls.txt') -Encoding utf8
            $text = $names -join "`n"
            $candidate = @($expected | Where-Object { $text.Contains($_.Name) })
            if ($candidate.Count -ne 1 -or -not (Test-Path -LiteralPath $candidate[0].Path)) { continue }
            $hash = (Get-FileHash -LiteralPath $candidate[0].Path -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($hash -ne $candidate[0].Hash) { throw 'Refusing system confirmation: installer SHA-256 differs' }
            $runCondition = New-Object System.Windows.Automation.PropertyCondition ([System.Windows.Automation.AutomationElement]::NameProperty),'Run anyway'
            $button = $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $runCondition)
            if (-not $button) { continue }
            Click-TestElement $button
            @{ installer = $candidate[0].Name; sha256 = $hash; systemConfirmation = 'SmartScreen Run anyway'; installerUnattended = 'verified separately'; time = (Get-Date).ToUniversalTime().ToString('o') } | ConvertTo-Json | Out-File -LiteralPath (Join-Path $directory "$($client.ProcessId).json") -Encoding utf8
            exit 0
        } catch [System.Windows.Automation.ElementNotAvailableException] { continue }
    }
}
# Keep a usable scene when a changed system dialog cannot be recognized safely.
Get-CimInstance Win32_Process | Where-Object { $_.Name -match 'winget|sodeck|webview2setup|consent|smartscreen|explorer' } | Select-Object Name,ProcessId,ParentProcessId,CommandLine | ConvertTo-Json | Out-File -LiteralPath (Join-Path $directory 'processes.json') -Encoding utf8
try {
    $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bitmap = New-Object System.Drawing.Bitmap $bounds.Width,$bounds.Height
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($bounds.Location,[System.Drawing.Point]::Empty,$bounds.Size)
    $bitmap.Save((Join-Path $directory 'screen.png'))
    $graphics.Dispose(); $bitmap.Dispose()
} catch { $_ | Out-File -LiteralPath (Join-Path $directory 'screen-error.txt') }
