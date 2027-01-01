# Uses Flow the way a person would, on a real Windows desktop, and takes a picture of every step.
# Only on the test branch. It says what went wrong; looking at the pictures is up to a person.
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class M {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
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
# What Explorer says while it drags over Flow, and what Flow then does. The same drive, so: move.
[M]::Hold(872, 206, 450, 540); Shot '12-from-explorer'
[M]::Ctrl($true); [M]::To(452, 541); Start-Sleep 1; Shot '13-with-ctrl'; [M]::Ctrl($false); [M]::To(450, 540); Start-Sleep 1
[M]::Up(); Start-Sleep 3; Shot '14-dropped'
Check 'move from Explorer' ((Test-Path "$d\a.txt") -and -not (Test-Path "$d\out\a.txt"))
# In Flow: a box over the files, and the label of its own drag.
[M]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
[M]::Hold(560, 250, 500, 560); Shot '15-box'; [M]::Up(); Keys '^c'
$n = [System.Windows.Forms.Clipboard]::GetFileDropList().Count; "selected by the box: $n"; Check 'box' ($n -eq 4)
[M]::Click(450, 560); [M]::Hold(300, (Row 2), 300, (Row 0)); Shot '16-own-drag'; [M]::Ctrl($true); Shot '17-own-drag-ctrl'; [M]::Ctrl($false); [M]::To(450, 560); [M]::Up()
Start-Sleep 1; Shot '18-end'
$p.Refresh(); Check 'still running' (-not $p.HasExited); if ($p.HasExited) { "exit code $($p.ExitCode)" } else { "Memory: {0:N0} MB" -f ($p.WorkingSet64 / 1MB); Stop-Process $p }
Get-ChildItem -Recurse $d | ForEach-Object FullName

# The preview: everything it can show, from a folder of its own.
$v = 'C:\flowshow'; Remove-Item -Recurse -Force $v -ErrorAction Ignore; New-Item -ItemType Directory $v | Out-Null
ffmpeg -v error -y -f lavfi -i testsrc2=s=1920x1080:r=60:d=30 -f lavfi -i sine=440:d=30 -c:v libx264 -preset ultrafast -pix_fmt yuv420p "$v\b.mp4"
ffmpeg -v error -y -f lavfi -i color=orange:s=500x500 -frames:v 1 "$v\cover.jpg"
ffmpeg -v error -y -f lavfi -i sine=330:d=60 -i "$v\cover.jpg" -map 0 -map 1 -c:v copy -disposition:v attached_pic -metadata title=Tone -metadata artist=Nobody "$v\c.mp3"
Remove-Item "$v\cover.jpg"
ffmpeg -v error -y -f lavfi -i testsrc2=s=3000x2000 -frames:v 1 "$v\d.jpg"
ffmpeg -v error -y -f lavfi -i testsrc2=s=640x480:r=30:d=10 -c:v libvpx-vp9 "$v\e.webm"
Copy-Item C:\Windows\explorer.exe "$v\f.exe"
$lines = (0..30 | ForEach-Object { "BT /F1 14 Tf 60 $(700 - 20 * $_) Td (Line $_ of a page in a PDF) Tj ET" }) -join "`n"
$parts = @('<</Type/Catalog/Pages 2 0 R>>', '<</Type/Pages/Kids[5 0 R 6 0 R 7 0 R 8 0 R 9 0 R]/Count 5>>', '<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>', "<</Length $($lines.Length)>>`nstream`n$lines`nendstream")
1..5 | ForEach-Object { $parts += '<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</Font<</F1 3 0 R>>>>/Contents 4 0 R>>' }
$pdf = "%PDF-1.4`n"; $table = "xref`n0 10`n0000000000 65535 f `n"; $n = 0
foreach ($part in $parts) { $n++; $table += "{0:d10} 00000 n `n" -f $pdf.Length; $pdf += "$n 0 obj`n$part`nendobj`n" }
[IO.File]::WriteAllText("$v\a.pdf", $pdf + $table + "trailer`n<</Size 10/Root 1 0 R>>`nstartxref`n$($pdf.Length)`n%%EOF`n")
Get-ChildItem $v | ForEach-Object { "$($_.Name) $($_.Length)" }
'{"view":"grid","restore_tabs":false,"window":{"x":0,"y":0,"w":1010,"h":720}}' | Set-Content C:\flowdata\Flow\settings.json
$p = Start-Process target\release\Flow.exe -ArgumentList $v -PassThru; Start-Sleep 9
$p.Refresh(); [M]::SetForegroundWindow($p.MainWindowHandle) | Out-Null; [M]::To(400, 600)
Shot '20-thumbs'
Keys '{HOME}' 2500; Shot '21-pdf'; Keys ' ' 2500; Shot '22-pdf-large'; Keys '{PGDN}' ; Keys '{PGDN}' 1500; Shot '23-pdf-further'
Keys '{RIGHT}' 3000; Shot '24-video'
Keys 'p' 2000
$cpu = $p.TotalProcessorTime; Start-Sleep 4; $p.Refresh(); "Playing 1080p60: {0:N0}% of one core, {1:N0} MB" -f ((($p.TotalProcessorTime - $cpu).TotalSeconds) / 4 * 100), ($p.WorkingSet64 / 1MB)
Shot '25-playing'; Keys '+{RIGHT}' 1000; Shot '26-skipped'; Keys ' ' 1000; Shot '27-beside'; Keys ' ' 800
Keys '{RIGHT}' 2500; Keys 'p' 2500; Shot '28-sound'; Keys '{RIGHT}' 2500; Shot '29-photo'; Keys '{RIGHT}' 2500; Keys 'p' 2500; Shot '30-webm'; Keys '{RIGHT}' 1500; Shot '31-program'
Keys '{ESC}'; Keys '{HOME}' 2500; Keys '{DEL}' 2500; Check 'delete a PDF while it is shown' (-not (Test-Path "$v\a.pdf"))
Keys '{HOME}' 2000; Keys ' ' 1500; Keys 'p' 2000; Keys ' ' 1000; Keys '{DEL}' 2500; Check 'delete a video while it plays' (-not (Test-Path "$v\b.mp4")); Shot '32-after'
$p.Refresh(); Check 'still running after the previews' (-not $p.HasExited); if (-not $p.HasExited) { "Memory: {0:N0} MB" -f ($p.WorkingSet64 / 1MB); Stop-Process $p }

# An update: an older Flow, and a place on this computer that has a newer one.
$web = 'C:\flowweb'; $app = 'C:\flowapp'
New-Item -ItemType Directory "$web\latest\download", "$web\download\v9.0.0", $app -Force | Out-Null
Copy-Item target\release\Flow.exe "$app\Flow.exe"
# The same program, with something behind it that it does not mind.
[IO.File]::WriteAllBytes("$web\download\v9.0.0\Flow.exe", [IO.File]::ReadAllBytes("$app\Flow.exe") + [byte[]](1, 2, 3))
$sum = (Get-FileHash "$web\download\v9.0.0\Flow.exe").Hash
"{`"version`":`"9.0.0`",`"sha256`":`"$('0' * 64)`"}" | Set-Content "$web\latest\download\latest.json"
$server = Start-Process python -ArgumentList '-m', 'http.server', '8123', '--bind', '127.0.0.1', '--directory', $web -PassThru -WindowStyle Hidden
'{"restore_tabs":false,"seen":"0.2.1","window":{"x":0,"y":0,"w":1010,"h":720}}' | Set-Content C:\flowdata\Flow\settings.json
$env:FLOW_PRETEND = '0.3.0'; $env:FLOW_UPDATES = 'http://127.0.0.1:8123'
$p = Start-Process "$app\Flow.exe" -ArgumentList $v -PassThru; Start-Sleep 4; $p.Refresh(); [M]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
Shot '40-news'; Keys '{ESC}'; Keys '^t' 9000
Check 'a wrong sum changes nothing' ((Get-FileHash "$app\Flow.exe").Hash -ne $sum -and (Get-ChildItem $app).Count -eq 1)
"{`"version`":`"9.0.0`",`"sha256`":`"$sum`"}" | Set-Content "$web\latest\download\latest.json"
Stop-Process $p; Start-Sleep 1
$p = Start-Process "$app\Flow.exe" -ArgumentList $v -PassThru; Start-Sleep 3; $p.Refresh(); [M]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
Keys '^t' 15000; Keys '^,' 800; Shot '41-settings'; Keys '{ESC}'; Shot '42-ready'
Check 'the new one is in its place' ((Get-FileHash "$app\Flow.exe").Hash -eq $sum -and (Get-ChildItem $app).Count -eq 1)
[M]::Click(604, 688); Start-Sleep 10
$now = @(Get-Process Flow -ErrorAction Ignore)
Check 'restarted as the new one' ($p.HasExited -and $now.Count -eq 1 -and $now[0].Path -eq "$app\Flow.exe")
Check 'restarted in front' ([M]::GetForegroundWindow() -eq $now[0].MainWindowHandle)
Shot '43-restarted'
Check 'the old one is cleaned up' (-not (Get-ChildItem C:\flowdata\Flow\update -ErrorAction Ignore))
$now | Stop-Process; Stop-Process $server; Remove-Item Env:FLOW_UPDATES

# And the real one: from GitHub, as everybody gets it.
$real = (Invoke-WebRequest 'https://github.com/LordxHobo/Flow/releases/latest/download/latest.json' -UseBasicParsing).Content
if ($real -is [byte[]]) { $real = [Text.Encoding]::UTF8.GetString($real) }
$real = $real | ConvertFrom-Json; "The newest release is $($real.version)"
$p = Start-Process "$app\Flow.exe" -PassThru; Start-Sleep 25; Shot '44-from-github'
Check 'the release from GitHub is in its place' ((Get-FileHash "$app\Flow.exe").Hash -eq $real.sha256)
Stop-Process $p; Remove-Item Env:FLOW_PRETEND

# Installing, opening a folder from elsewhere, updating what was installed, and taking it off again.
Get-Process Flow -ErrorAction Ignore | Stop-Process; Remove-Item Env:FLOW_DATA -ErrorAction Ignore
$at = "$env:LOCALAPPDATA\Programs\Flow"; $cl = 'HKCU:\Software\Classes'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{7C1B0E5A-3F5D-4F0B-9E0B-F10E8C1A2D27}_is1'
$w = Start-Process target\installer\Flow-Setup.exe -PassThru; $since = Get-Date
do { Start-Sleep -Milliseconds 300; $win = Get-Process Flow-Setup* -ErrorAction Ignore | Where-Object MainWindowTitle } until ($win -or ((Get-Date) - $since).TotalSeconds -gt 90)
"The window of the installer came after {0:N1} s; exited: {1}" -f ((Get-Date) - $since).TotalSeconds, $w.HasExited
Check 'the installer shows itself' ([bool]$win)
if ($win) { Start-Sleep 2; [M]::SetForegroundWindow(@($win)[0].MainWindowHandle) | Out-Null; Start-Sleep 1 }
Shot '50-setup'; [System.Windows.Forms.SendKeys]::SendWait('{ENTER}'); Start-Sleep 12; Shot '52-setup-done'
Check 'the window installs it' (Test-Path "$at\Flow.exe")
Get-Process Flow-Setup* -ErrorAction Ignore | Stop-Process -Force; Start-Sleep 1
Start-Process target\installer\Flow-Setup.exe -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/TASKS=explorer,desktop' -Wait
Check 'installed' ((Test-Path "$at\Flow.exe") -and (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Flow.lnk") -and (Test-Path "$([Environment]::GetFolderPath('Desktop'))\Flow.lnk"))
Get-ItemProperty $key | Select-Object DisplayName, DisplayVersion, InstallLocation, Publisher, DisplayIcon | Format-List
New-Item -ItemType Directory "$env:APPDATA\Flow" -Force | Out-Null
'{"window":{"x":0,"y":0,"w":1010,"h":720}}' | Set-Content "$env:APPDATA\Flow\settings.json"
Set-ItemProperty $key DisplayVersion '0.0.1'
$p = Start-Process "$at\Flow.exe" -PassThru; Start-Sleep 5
Check 'the list of apps knows the version' ((Get-ItemProperty $key).DisplayVersion -eq (Get-Item "$at\Flow.exe").VersionInfo.ProductVersion)
# As Explorer does it: through the word in the registry, with something else in front.
Start-Process notepad; Start-Sleep 3
$sh = New-Object -ComObject Shell.Application
$folder = $sh.Namespace('C:\').ParseName('flowshow')
"In the menu: $(($folder.Verbs() | ForEach-Object Name) -join ', ')"
$folder.InvokeVerb('Flow'); Start-Sleep 4
$all = @(Get-Process Flow -ErrorAction Ignore); $p.Refresh()
Check 'a folder from Explorer comes to the same window' ($all.Count -eq 1 -and $all[0].Id -eq $p.Id)
Check 'and that is in front' ([M]::GetForegroundWindow() -eq $p.MainWindowHandle)
$sh.Namespace(17).ParseName('D:\').InvokeVerb('Flow'); Start-Sleep 4; Shot '51-from-explorer'
Start-Sleep 1; Check 'so does a drive' ((Get-Content "$env:APPDATA\Flow\settings.json" -Raw | ConvertFrom-Json).tabs -contains 'D:\')
Get-Process notepad -ErrorAction Ignore | Stop-Process
# While it is open, uninstalling stops: nobody is there to close it.
$un = "$at\unins000.exe"
Start-Process $un -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -Wait; Start-Sleep 3
Check 'not uninstalled while it is open' (Test-Path "$at\Flow.exe")
# Installing over it closes it by itself.
Start-Process target\installer\Flow-Setup.exe -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/TASKS=' -Wait
Check 'installed again over an open one' ($p.HasExited -and (Test-Path "$at\Flow.exe"))
Check 'this time without the menu' (-not (Test-Path "$cl\Directory\shell\Flow") -and -not (Test-Path "$cl\Drive\shell\Flow"))
Start-Process target\installer\Flow-Setup.exe -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/TASKS=explorer' -Wait
Get-Process Flow -ErrorAction Ignore | Stop-Process; Start-Sleep 1
Start-Process $un -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -Wait; Start-Sleep 4
Check 'uninstalled without a trace' (-not (Test-Path $at) -and -not (Test-Path $key) -and -not (Test-Path "$cl\Directory\shell\Flow") -and -not (Test-Path "$cl\Directory\Background\shell\Flow") -and -not (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Flow.lnk"))
Check 'but the settings stayed' (Test-Path "$env:APPDATA\Flow\settings.json")
if ($script:bad) { throw "$script:bad checks went wrong" }
