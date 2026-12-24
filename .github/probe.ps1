$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public static class W {
  public struct RECT { public int L, T, R, B; }
  public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  public static string Cls(IntPtr h) { var s = new StringBuilder(200); GetClassName(h, s, 200); return s.ToString(); }
}
"@
[W]::SetProcessDPIAware() | Out-Null
New-Item -ItemType Directory -Force probe | Out-Null
function Shot($n) { $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height; [System.Drawing.Graphics]::FromImage($i).CopyFromScreen(0,0,0,0,$i.Size); $i.Save("$PWD\probe\$n.png") }
function Click($x, $y) { [W]::SetCursorPos($x-3,$y)|Out-Null; Start-Sleep -m 150; [W]::SetCursorPos($x,$y)|Out-Null; Start-Sleep -m 200; [W]::mouse_event(2,0,0,0,[UIntPtr]::Zero); Start-Sleep -m 80; [W]::mouse_event(4,0,0,0,[UIntPtr]::Zero); Start-Sleep 1 }
function State($what) {
  $r = New-Object W+RECT; [W]::GetWindowRect($h,[ref]$r)|Out-Null
  $p = New-Object W+POINT; $p.X = [int](($r.L+$r.R)/2); $p.Y = [int](($r.T+$r.B)/2)
  $top = [W]::GetAncestor([W]::WindowFromPoint($p), 2)
  Write-Host ("{0,-34} rect={1},{2},{3},{4} seen={5} over={6} iconic={7} visible={8} topmost={9} fg={10}" -f $what,$r.L,$r.T,$r.R,$r.B,($top -eq $h),[W]::Cls($top),[W]::IsIconic($h),[W]::IsWindowVisible($h),(([W]::GetWindowLong($h,-20) -band 8) -ne 0),[W]::Cls([W]::GetForegroundWindow()))
}
$dir = "$env:LOCALAPPDATA\ai-usage-widget"; New-Item -ItemType Directory -Force $dir | Out-Null
$shell = New-Object -ComObject Shell.Application
$scr = [System.Windows.Forms.Screen]::PrimaryScreen
Write-Host "screen $($scr.Bounds) work $($scr.WorkingArea)"
foreach ($pin in $true, $false) {
  Write-Host "=== always_on_top=$pin"
  "{`"always_on_top`": $("$pin".ToLower()), `"mini`": true}" | Set-Content "$dir\config.json"
  $p = Start-Process (Get-ChildItem old -Recurse -Filter ai-usage-widget.exe).FullName -PassThru; Start-Sleep 10; $p.Refresh(); $h = $p.MainWindowHandle
  State "start"
  $y = $scr.WorkingArea.Bottom + 6
  [W]::SetWindowPos($h,[IntPtr]::Zero,500,$y,0,0,0x15)|Out-Null; Start-Sleep 1; State "on the taskbar"; Shot "$pin-1"
  Click 460 ($scr.Bounds.Bottom - 8); State "taskbar clicked"; Shot "$pin-2"
  [System.Windows.Forms.SendKeys]::SendWait("{ESC}"); Start-Sleep 1
  [W]::SetWindowPos($h,[IntPtr]::Zero,500,300,0,0,0x15)|Out-Null; Start-Sleep 1; State "moved to the middle"
  $shell.ToggleDesktop(); Start-Sleep 2; State "show desktop"; Shot "$pin-3"
  $shell.ToggleDesktop(); Start-Sleep 2; State "show desktop again"
  $n = Start-Process notepad -PassThru -WindowStyle Maximized; Start-Sleep 4; State "notepad maximized"; Shot "$pin-4"
  Get-Process notepad* | Stop-Process -Force
  Start-Process msedge "--no-first-run --start-maximized about:blank"; Start-Sleep 8; State "edge maximized"; Shot "$pin-5"
  Get-Process msedge* | Stop-Process -Force
  $p | Stop-Process -Force; Start-Sleep 2
}
