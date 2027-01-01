# Uses Flow the way a person would, on a real Windows desktop, and takes a picture of every step.
# Only on the test branch. It says what went wrong; looking at the pictures is up to a person.
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class M {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool r);
  public static void To(int x, int y) { SetCursorPos(x, y); mouse_event(1, 0, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(60); }
  public static void Down() { mouse_event(2, 0, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(60); }
  public static void Up() { mouse_event(4, 0, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(60); }
  public static void Click(int x, int y) { To(x, y); Down(); Up(); }
  public static void Right(int x, int y) { To(x, y); mouse_event(8, 0, 0, 0, UIntPtr.Zero); mouse_event(16, 0, 0, 0, UIntPtr.Zero); }
  [DllImport("user32.dll")] static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
  public static void Ctrl(bool down) { keybd_event(0x11, 0x1d, down ? 0u : 2u, UIntPtr.Zero); System.Threading.Thread.Sleep(300); }
  public static void Hold(int x, int y, int a, int b) {
    To(x, y); Down();
    for (int i = 1; i <= 30; i++) { SetCursorPos(x + (a - x) * i / 30, y + (b - y) * i / 30); mouse_event(1, 0, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(40); }
    System.Threading.Thread.Sleep(600);
  }
  public static void Drag(int x, int y, int a, int b) {
    To(x, y); Down();
    for (int i = 1; i <= 30; i++) { SetCursorPos(x + (a - x) * i / 30, y + (b - y) * i / 30); mouse_event(1, 0, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(40); }
    System.Threading.Thread.Sleep(400); Up();
  }
}
'@
New-Item -ItemType Directory -Force shots | Out-Null
$script:bad = 0
function Shot($n) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($i).CopyFromScreen(0, 0, 0, 0, $i.Size)
  $i.Save("$pwd\shots\$n.png")
}
function Keys($k, $ms = 700) { [System.Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds $ms }
function Check($what, $ok) { if ($ok) { "ok    $what" } else { "WRONG $what"; $script:bad++ } }

$d = 'C:\flowtry'; Remove-Item -Recurse -Force $d -ErrorAction Ignore
New-Item -ItemType Directory "$d\in", "$d\out", 'C:\flowdata\Flow' | Out-Null
'new' | Set-Content "$d\a.txt"; 'b' | Set-Content "$d\b.txt"; 'c' | Set-Content "$d\c.txt"; 'older' | Set-Content "$d\in\a.txt"; 'e' | Set-Content "$d\out\e.txt"
'{"preview":false,"window":{"x":0,"y":0,"w":660,"h":640}}' | Set-Content C:\flowdata\Flow\settings.json
$env:FLOW_DATA = 'C:\flowdata'
$env:FLOW_NOTES = "$env:TEMP\notes.txt"
$p = Start-Process target\release\Flow.exe -ArgumentList $d -PassThru
Start-Sleep 6
$p.Refresh(); [M]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
function Row($n) { 172 + 38 * $n }   # in, out, a, b, c

[M]::Right(340, (Row 2)); Start-Sleep 1; Shot '01-menu'
Keys '{UP}'; Keys '{ENTER}' 3500; Shot '02-windows-menu'; Keys '{ESC}'; Keys '{ESC}'
[M]::Click(340, (Row 2)); Keys '^c'; [M]::Click(340, (Row 0)); Keys '{ENTER}'; Keys '^v' 3000; Shot '03-already-there'
Keys '{ESC}' 1500; Check 'saying no leaves the file' ((Get-Content "$d\in\a.txt") -eq 'older'); Shot '04-after-no'
[M]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
Keys '%{UP}' 1000; [M]::Click(340, (Row 3)); Keys '%{ENTER}' 3500; Shot '05-properties'; Keys '{ESC}' 1000
[M]::SetForegroundWindow($p.MainWindowHandle) | Out-Null; Start-Sleep 1
[M]::Click(340, (Row 3)); Keys '{F2}'; Keys 'renamed'; Shot '06-rename'; Keys '{ENTER}' 1500
Check 'rename' (Test-Path "$d\renamed.txt"); Keys '^z' 1500; Check 'undo rename' (Test-Path "$d\b.txt")
[M]::Click(340, (Row 4)); Keys '{DEL}' 2500; Shot '07-deleted'; Check 'delete' (-not (Test-Path "$d\c.txt"))
Keys '^z' 2500; Check 'undo delete' (Test-Path "$d\c.txt")
Keys '^l'; Keys '{%}windir{%}\sys' 1500 ; Shot '08-path'; Keys '{ESC}'
Keys '^+n' 1500; Keys 'made'; Keys '{ENTER}' 1500; Check 'new folder' (Test-Path "$d\made"); Keys '^z' 1500; Keys '^z' 1500; Check 'undo new folder' (-not (Test-Path "$d\made"))

# Between Flow and Explorer.
explorer.exe "$d\out"; Start-Sleep 6
$shell = New-Object -ComObject Shell.Application
$w = @($shell.Windows()) | Where-Object { $_.LocationURL -like '*flowtry/out*' } | Select-Object -First 1
if ($w) { [M]::MoveWindow([IntPtr]$w.HWND, 670, 0, 354, 640, $true) | Out-Null }
[M]::SetForegroundWindow($p.MainWindowHandle) | Out-Null; Start-Sleep 1; Shot '09-side-by-side'
[M]::Drag(310, (Row 2), 860, 520); Start-Sleep 3; Shot '10-dragged-out'
Check 'drag to Explorer' (Test-Path "$d\out\a.txt")
Keys '{ESC}'
if ($w) { [M]::SetForegroundWindow([IntPtr]$w.HWND) | Out-Null; $w.Document.SelectItem($w.Document.Folder.ParseName('e.txt'), 1 -bor 4 -bor 8 -bor 16); Start-Sleep 1
  Keys '^c'; [M]::Click(450, 560); Keys '^v' 2500; Check 'paste from Explorer' (Test-Path "$d\e.txt"); Shot '11-pasted' }
'---- explorer' | Add-Content $env:FLOW_NOTES
# What Explorer says while it drags over Flow, and what Flow then does. The same drive, so: move.
[M]::Hold(872, 206, 450, 540); Shot '12-from-explorer'
[M]::Ctrl($true); [M]::To(452, 541); Start-Sleep 1; Shot '13-with-ctrl'; [M]::Ctrl($false); [M]::To(450, 540); Start-Sleep 1
[M]::Up(); Start-Sleep 3; Shot '14-dropped'
Check 'move from Explorer' ((Test-Path "$d\a.txt") -and -not (Test-Path "$d\out\a.txt"))
'---- notes'; Get-Content $env:FLOW_NOTES | Get-Unique | Select-Object -Last 60; '---- end of notes'
# In Flow: a box over the files, and the label of its own drag.
[M]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
[M]::Hold(560, 250, 500, 560); Shot '15-box'; [M]::Up(); Keys '^c'
$n = [System.Windows.Forms.Clipboard]::GetFileDropList().Count; "selected by the box: $n"; Check 'box' ($n -eq 4)
[M]::Click(450, 560); [M]::Hold(300, (Row 2), 300, (Row 0)); Shot '16-own-drag'; [M]::Ctrl($true); Shot '17-own-drag-ctrl'; [M]::Ctrl($false); [M]::To(450, 560); [M]::Up()
Start-Sleep 1; Shot '18-end'
$p.Refresh(); Check 'still running' (-not $p.HasExited); if ($p.HasExited) { "exit code $($p.ExitCode)" } else { "Memory: {0:N0} MB" -f ($p.WorkingSet64 / 1MB); Stop-Process $p }
Get-ChildItem -Recurse $d | ForEach-Object FullName
if ($script:bad) { throw "$script:bad checks went wrong" }
