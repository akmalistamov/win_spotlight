# Запускает программу, проверяет, что она жива, и замеряет память.
param([string]$Exe)
$ErrorActionPreference = 'Stop'
function Report($p, $label) {
  $p.Refresh()
  if ($p.HasExited) { throw "$label : программа завершилась, код $($p.ExitCode)" }
  $c = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)"
  Write-Host ("::notice title=memory::{0}: private WS {1:N1} MB, working set {2:N1} MB, CPU {3:N2} s" -f $label, ($c.WorkingSetPrivate / 1MB), ($p.WorkingSet64 / 1MB), $p.TotalProcessorTime.TotalSeconds)
}
Add-Type -AssemblyName System.Windows.Forms
$p = Start-Process $Exe -PassThru
Start-Sleep 5
Report $p 'после запуска'
# наводим мышь на островок, чтобы он раскрылся, и копируем текст
$w = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Width
[System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point ([int]($w / 2)), 10
Set-Clipboard 'проверка буфера'
Start-Sleep 3
Report $p 'раскрыт'
[System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point 10, 500
Start-Sleep 30
Report $p 'через 30 секунд'
Stop-Process $p
