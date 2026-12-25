# Запускает обе версии, открывает поиск, делает скриншоты и замеряет память.
param([string]$NewExe, [string]$OldExe, [string]$Out)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Native {
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr process, uint flags);
}
"@
[Native]::SetProcessDPIAware() | Out-Null
New-Item -ItemType Directory -Force $Out | Out-Null

function Key([byte]$vk, [switch]$Alt) {
  if ($Alt) { [Native]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero) }
  [Native]::keybd_event($vk, 0, 0, [UIntPtr]::Zero)
  [Native]::keybd_event($vk, 0, 2, [UIntPtr]::Zero)
  if ($Alt) { [Native]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero) }
  Start-Sleep -Milliseconds 120
}
function Shot($name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen(0, 0, 0, 0, $bmp.Size)
  $bmp.Save((Join-Path $Out "$name.png"))
  $g.Dispose(); $bmp.Dispose()
}
function Mem($p, $label) {
  $p.Refresh()
  if ($p.HasExited) { throw "$label : программа завершилась, код $($p.ExitCode)" }
  # как в диспетчере задач: частный рабочий набор
  $c = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)"
  $line = "{0}: private WS {1:N1} MB, working set {2:N1} MB, CPU {3:N2} s, GDI objects {4}" -f $label, ($c.WorkingSetPrivate / 1MB), ($p.WorkingSet64 / 1MB), $p.TotalProcessorTime.TotalSeconds, [Native]::GetGuiResources($p.Handle, 0)
  $line | Add-Content (Join-Path $Out memory.txt)
  # заметка в отчёте сборки
  Write-Host "::notice title=memory::$line"
}

foreach ($run in @(@('old', $OldExe), @('new', $NewExe))) {
  $tag, $exe = $run
  $p = Start-Process $exe -PassThru
  Start-Sleep 4
  Mem $p "$tag после запуска"
  Key 0x20 -Alt; Start-Sleep 1
  Shot "$tag-1-empty"
  # "p", "o" есть в названиях многих программ
  Key 0x50; Key 0x4F; Start-Sleep 1
  Shot "$tag-2-results"
  Mem $p "$tag поиск открыт"
  Key 0x27; Key 0x28; Start-Sleep 1
  Shot "$tag-3-second-row"
  Key 0x1B; Start-Sleep 1
  Shot "$tag-4-closed"
  for ($i = 0; $i -lt 30; $i++) { Key 0x20 -Alt; Start-Sleep -Milliseconds 300; Key 0x1B; Start-Sleep -Milliseconds 200 }
  Start-Sleep 3
  Mem $p "$tag после 30 открытий"
  Stop-Process $p
  Start-Sleep 2
}
