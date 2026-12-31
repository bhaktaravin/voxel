# Plays the game for a moment with real keys and takes pictures of the screen.
param([string]$Game, [string]$Backend, [string]$Out)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Native -Name Input -MemberDefinition @'
[DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
[DllImport("user32.dll")] public static extern uint MapVirtualKey(uint key, uint kind);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
public struct Rect { public int Left, Top, Right, Bottom; }
'@
$zero = [UIntPtr]::Zero
function Key([byte]$key, [int]$hold = 80) {
    $scan = [byte][Native.Input]::MapVirtualKey($key, 0)
    [Native.Input]::keybd_event($key, $scan, 0, $zero); Start-Sleep -Milliseconds $hold
    [Native.Input]::keybd_event($key, $scan, 2, $zero); Start-Sleep -Milliseconds 300
}
function Click([uint32]$down) {
    [Native.Input]::mouse_event($down, 0, 0, 0, $zero); Start-Sleep -Milliseconds 80
    [Native.Input]::mouse_event($down * 2, 0, 0, 0, $zero); Start-Sleep -Milliseconds 500
}
function Shot([string]$name) {
    $size = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = New-Object System.Drawing.Bitmap $size.Width, $size.Height
    [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen(0, 0, 0, 0, $picture.Size)
    $picture.Save("$Out/$name.png")
}
$env:RUST_LOG = "info"
$env:WGPU_BACKEND = $Backend
$env:APPDATA = "$Out/data"
New-Item -ItemType Directory -Force $env:APPDATA | Out-Null
$run = Start-Process $Game -PassThru -RedirectStandardError "$Out/log.txt" -RedirectStandardOutput "$Out/out.txt"
Start-Sleep 12
$run.Refresh()
Write-Output "running: $(-not $run.HasExited), window: '$($run.MainWindowTitle)'"
Shot "1-start"
$rect = New-Object Native.Input+Rect
[void][Native.Input]::SetForegroundWindow($run.MainWindowHandle)
[void][Native.Input]::GetWindowRect($run.MainWindowHandle, [ref]$rect)
[void][Native.Input]::SetCursorPos(($rect.Left + $rect.Right) / 2, ($rect.Top + $rect.Bottom) / 2)
Start-Sleep 1
Click 2
foreach ($i in 1..12) { [Native.Input]::mouse_event(1, 0, 20, 0, $zero); Start-Sleep -Milliseconds 60 }
Key 0x43 # C, to build freely
Key 0x08 # Backspace, for a door
Key 0x53 500 # S, to step back
Start-Sleep 1
Click 8
Shot "2-door"
Click 8
Shot "3-open"
[Native.Input]::mouse_event(0x800, 0, 0, 120, $zero) # one notch of the wheel
Start-Sleep 1
Shot "4-wheel"
Key 0x1B # Esc
Start-Sleep 1
Shot "5-menu"
Get-ChildItem -Recurse -File $env:APPDATA | ForEach-Object { Write-Output "== $($_.Name)"; Get-Content $_.FullName | Select-Object -First 12 }
$run.Refresh()
$alive = -not $run.HasExited
if ($alive) { Stop-Process -Id $run.Id }
Start-Sleep 1
Write-Output "== log"; Get-Content "$Out/log.txt"
if (-not $alive) { throw "the game ended by itself with $($run.ExitCode)" }
