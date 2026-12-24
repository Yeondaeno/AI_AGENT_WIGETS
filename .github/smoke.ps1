# 위젯을 띄우고 실제 마우스 클릭으로 버튼과 트레이가 동작하는지 확인한다.
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W {
  public struct RECT { public int L, T, R, B; }
  public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
}
"@
[W]::SetProcessDPIAware() | Out-Null
New-Item -ItemType Directory -Force smoke | Out-Null
$exe = "target\release\ai-usage-widget.exe"
$config = "$env:LOCALAPPDATA\ai-usage-widget\config.json"

$dir = "$HOME\.codex\sessions"
New-Item -ItemType Directory -Force $dir | Out-Null
"{}" | Set-Content "$HOME\.codex\auth.json"   # 로그인한 상태로 보이게
$ts = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
$u = '{"input_tokens":1234567,"cached_input_tokens":1000000,"output_tokens":4567}'
$line = '{"timestamp":"' + $ts + '","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":' + $u + ',"last_token_usage":' + $u + '},"rate_limits":{"primary":{"used_percent":80,"window_minutes":300,"resets_at":4102444800}}}}'
[IO.File]::WriteAllText("$dir\rollout-1.jsonl", $line + "`n")

function Shot($name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $img = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($img).CopyFromScreen(0, 0, 0, 0, $img.Size)
  $img.Save("$PWD\smoke\$name.png")
}
$failed = @()
function Check($what, [scriptblock]$ok) {
  foreach ($i in 1..40) { if (& $ok) { Write-Host "OK    $what"; return }; Start-Sleep -Milliseconds 250 }
  # 뒤의 항목도 한 번에 볼 수 있도록 끝까지 검사하고, 실패는 마지막에 모아 알린다.
  $script:failed += $what; Shot "failed-$($failed.Count)"; Write-Host "실패  $what"
}
# 둥근 모서리 바깥이 흰색으로 남지 않고 뒤의 화면이 보여야 한다.
function CornersClear {
  $r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null
  $dot = New-Object System.Drawing.Bitmap 1, 1
  $g = [System.Drawing.Graphics]::FromImage($dot)
  foreach ($x in ($r.L + 1), ($r.R - 2)) {
    $g.CopyFromScreen($x, ($r.T + 1), 0, 0, $dot.Size); $c = $dot.GetPixel(0, 0)
    if ($c.R -gt 240 -and $c.G -gt 240 -and $c.B -gt 240) { return $false }
  }
  $true
}
# 흰 창 위에 겹쳤을 때 모서리 안쪽과 창 바로 바깥이 모두 흰색 그대로여야 한다.
# (Windows가 네모난 그림자나 제목 표시줄 색의 선을 그리면 달라진다)
function NothingAround($name) {
  $white = New-Object System.Windows.Forms.Form
  $white.FormBorderStyle = "None"; $white.BackColor = "White"; $white.WindowState = "Maximized"
  $white.Show(); foreach ($i in 1..20) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 50 }
  $r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null
  $x = [int](($r.L + $r.R) / 2); $y = [int](($r.T + $r.B) / 2)
  $img = New-Object System.Drawing.Bitmap ($r.R - $r.L + 40), ($r.B - $r.T + 40)
  [System.Drawing.Graphics]::FromImage($img).CopyFromScreen($r.L - 20, $r.T - 20, 0, 0, $img.Size)
  $img.Save("$PWD\smoke\$name.png")
  $white.Close()
  $points = @(($r.L, $r.T), (($r.L + 1), ($r.T + 1)), (($r.R - 1), $r.T), (($r.R - 2), ($r.T + 1)), ($r.L, ($r.B - 1)), (($r.R - 1), ($r.B - 1)),
    (($r.L - 2), $y), (($r.R + 1), $y), ($x, ($r.T - 2)), ($x, ($r.B + 1)))
  # 창이 화면 끝에 닿으면 그 바깥은 찍히지 않아 검게 나온다. 화면 안에 있는 점만 본다.
  $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $seen = @($points | Where-Object { $screen.Contains([int]$_[0], [int]$_[1]) })
  if ($seen.Count -lt 8) { throw "실패: 창이 화면 밖으로 나감 ($name): $($seen.Count)개 점만 보임" }
  $bad = $seen | ForEach-Object {
    $c = $img.GetPixel($_[0] - $r.L + 20, $_[1] - $r.T + 20)
    if ($c.R -lt 254 -or $c.G -lt 254 -or $c.B -lt 254) { "($($_[0] - $r.L),$($_[1] - $r.T))=$($c.R),$($c.G),$($c.B)" }
  }
  if ($bad) { throw "실패: 창 둘레에 무언가 그려짐 ($name): $bad" }
  Write-Host "OK    흰 창 위에서 창 둘레가 깨끗하다 ($name)"
}
# 창 오른쪽 위 모서리에서 n번째 버튼을 누른다. (1 = 닫기)
function ClickButton($n) {
  $r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null
  $s = [W]::GetDpiForWindow($h) / 96
  ClickAt ([int]($r.R - (28 + 26 * ($n - 1)) * $s)) ([int]($r.T + 26 * $s))
}
function ClickAt($x, $y) {
  [W]::SetCursorPos($x - 3, $y) | Out-Null; Start-Sleep -Milliseconds 150
  [W]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 250
  [W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 80
  [W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 700
}
# 창 왼쪽 여백의 밝기(0~255)
function Brightness {
  $r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null
  $s = [W]::GetDpiForWindow($h) / 96
  $dot = New-Object System.Drawing.Bitmap 1, 1
  [System.Drawing.Graphics]::FromImage($dot).CopyFromScreen([int]($r.L + 6 * $s), [int]($r.T + 150 * $s), 0, 0, $dot.Size)
  $c = $dot.GetPixel(0, 0); ($c.R + $c.G + $c.B) / 3
}
# 설정의 '화면 테마'에서 고른다.
function PickTheme($x, $want) {
  $r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null
  $s = [W]::GetDpiForWindow($h) / 96
  ClickAt ([int]($r.L + $x * $s)) ([int]($r.T + 116 * $s))
  Check "테마를 $want(으)로 바꾼다" { (Get-Content $config -Raw | ConvertFrom-Json).theme -eq $want }
}
function Compact { (Test-Path $config) -and (Get-Content $config -Raw | ConvertFrom-Json).compact }
function Mini { (Test-Path $config) -and (Get-Content $config -Raw | ConvertFrom-Json).mini }
# 창 크기(논리 픽셀)
function Size {
  $r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null
  $s = [W]::GetDpiForWindow($h) / 96
  @{ W = ($r.R - $r.L) / $s; H = ($r.B - $r.T) / $s; X = [int](($r.L + $r.R) / 2); Y = [int](($r.T + $r.B) / 2) }
}
function Shown { [W]::IsWindowVisible($h) }

$p = Start-Process $exe -PassThru -RedirectStandardError smoke\widget.log
Start-Sleep 12
Check "창이 뜬다" { $p.Refresh(); $p.MainWindowTitle -eq "AI 사용량" }
$h = $p.MainWindowHandle
Shot "1-list"

foreach ($i in 1..2) {
  ClickButton 4; Check "도넛 보기로 바뀐다 ($i)" { Compact }
  if ($i -eq 1) { Start-Sleep 2; Shot "2-donut" }
  ClickButton 3; Check "자세히 보기로 돌아온다 ($i)" { -not (Compact) }
}
ClickButton 3; Start-Sleep 1; Shot "3-settings"; Check "크기를 바꿔도 모서리가 투명하다" { CornersClear }
PickTheme 231 "light"; Check "라이트는 밝다" { (Brightness) -gt 150 }; Shot "6-light"
NothingAround "8-over-white-light"
PickTheme 280 "dark"; Check "다크는 어둡다" { (Brightness) -lt 110 }; Shot "7-dark"
NothingAround "9-over-white-dark"
ClickButton 3; Start-Sleep 1

# 아래쪽 'AI 연결하기'로 목록을 열고 Claude를 끊었다가 다시 연결한다.
function ClickIn($x, $y) {
  $r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null
  $s = [W]::GetDpiForWindow($h) / 96
  ClickAt ([int]($r.L + $x * $s)) ([int]($r.T + $y * $s))
}
function Connected { @((Get-Content $config -Raw | ConvertFrom-Json).connected) -join "," }
Check "처음에는 쓰고 있는 AI만 연결된다" { (Connected) -eq "claude,codex" }
function Top { $r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null; $r.T }
$top = Top
ClickIn 164 ((Size).H - 23); Check "연결 목록이 열린다" { (Size).H -gt 600 }
Check "목록이 작업 표시줄 위까지만 온다" {
  $r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null
  $r.B -le [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea.Bottom -and $r.T -ge 0
}
Start-Sleep 1; ClickIn 287 168; Check "Claude 연결을 끊는다" { (Connected) -eq "codex" }
Shot "10-connect"
ClickIn 287 168; Check "Claude를 다시 연결한다" { (Connected) -eq "codex,claude" }
ClickIn 284 76; Check "연결 목록이 닫힌다" { (Size).H -lt 600 }
Check "닫으면 원래 자리로 돌아온다" { [Math]::Abs((Top) - $top) -le 1 }
Start-Sleep 1

ClickButton 5; Check "아주 작게 바뀐다" { (Mini) -and (Size).H -lt 40 -and (Size).W -lt 180 }
Start-Sleep 2; Shot "5-mini"
$c = Size; ClickAt $c.X $c.Y
Check "누르면 원래 크기로 돌아온다" { -not (Mini) -and (Size).H -gt 150 }
Start-Sleep 1

ClickButton 1; Check "닫으면 창이 숨는다" { -not (Shown) }
Start-Sleep 2
Check "닫아도 프로그램은 남아 있다" { -not $p.HasExited }
$second = Start-Process $exe -PassThru -Wait
Check "다시 실행하면 숨은 창이 나타난다" { (Shown) -and $second.ExitCode -eq 0 }

ClickButton 1; Check "다시 숨는다" { -not (Shown) }
$tray = [W]::FindWindow("tray_icon_app", $null)
[W]::PostMessage($tray, 6002, [IntPtr]::Zero, [IntPtr]0x202) | Out-Null   # 트레이 아이콘 왼쪽 클릭
Check "트레이 아이콘을 누르면 나타난다" { Shown }
Start-Sleep 1; Shot "4-tray"
Check "다시 열어도 모서리가 투명하다" { CornersClear }

ClickButton 1; Check "또 숨는다" { -not (Shown) }
# 메뉴 항목 번호는 1000(위젯 열기)부터 차례로 붙는다.
[W]::PostMessage($tray, 0x111, [IntPtr]1000, [IntPtr]::Zero) | Out-Null
Check "트레이 메뉴의 '위젯 열기'가 동작한다" { Shown }
ClickButton 5; Check "다시 아주 작게 바뀐다" { Mini }
[W]::PostMessage($tray, 0x111, [IntPtr]1001, [IntPtr]::Zero) | Out-Null
Check "트레이 메뉴의 '크게 보기'가 동작한다" { -not (Mini) -and (Size).H -gt 150 }
Start-Sleep 1

# 작업 표시줄과 다른 프로그램 사이에서 창이 놓이는 자리
$bar = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea.Bottom
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$shell = New-Object -ComObject Shell.Application
$empty = 770   # 하단 바에서 아이콘과 시계 사이의 빈 곳
function Rect { $r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null; $r }
function MoveTo($x, $y) { [W]::SetWindowPos($h, [IntPtr]::Zero, $x, $y, 0, 0, 0x15) | Out-Null; Start-Sleep -Milliseconds 500 }
# 창 가운데에서 실제로 보이는 창이 위젯인지
function Seen {
  $r = Rect; $p = New-Object W+POINT; $p.X = [int](($r.L + $r.R) / 2); $p.Y = [int](($r.T + $r.B) / 2)
  -not [W]::IsIconic($h) -and [W]::GetAncestor([W]::WindowFromPoint($p), 2) -eq $h
}
function Pinned { (Get-Content $config -Raw | ConvertFrom-Json).always_on_top }
MoveTo 300 ($bar + 6); Check "작업 표시줄에 놓으면 바로 위로 올라온다" { (Rect).B -eq $bar }
MoveTo 300 100; Check "표시줄과 떨어지면 놓은 자리에 있다" { (Rect).T -eq 100 }
$r = Rect; $x = $r.L + 90; $y = $r.T + 8
[W]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 300; [W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
foreach ($i in 1..30) { [W]::SetCursorPos($x, $y + $i * ($screen.Bottom - 5 - $y) / 30) | Out-Null; Start-Sleep -Milliseconds 40 }
[W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
Check "마우스로 끌어도 표시줄 바로 위에서 멈춘다" { (Rect).B -eq $bar }
ClickAt $empty ($screen.Bottom - 8); Check "고정하면 표시줄을 눌러도 보인다" { Seen }; Shot "11-taskbar"
[System.Windows.Forms.SendKeys]::SendWait("{ESC}"); Start-Sleep 1
$shell.ToggleDesktop(); Start-Sleep 2; Check "고정하면 바탕 화면 보기에서도 보인다" { Seen }; Shot "12-desktop"
$shell.ToggleDesktop(); Start-Sleep 2; Check "바탕 화면 보기를 끝내도 보인다" { Seen }
Start-Process notepad -WindowStyle Maximized; Start-Sleep 4; Check "고정하면 다른 프로그램 위에 보인다" { Seen }

ClickButton 6; Check "고정을 끈다" { -not (Pinned) }
Get-Process notepad* | Stop-Process -Force; Start-Sleep 1
Start-Process notepad -WindowStyle Maximized; Start-Sleep 4; Check "고정을 끄면 다른 프로그램에 가려진다" { -not (Seen) }; Shot "13-notepad"
Start-Process msedge "--no-first-run --start-maximized about:blank"; Start-Sleep 6
Check "브라우저를 쓸 때는 보인다" { Seen }; Shot "14-browser"
Get-Process msedge* | Stop-Process -Force; Start-Sleep 2
Get-Process notepad* | Stop-Process -Force; Start-Sleep 2
$shell.ToggleDesktop(); Start-Sleep 2; Check "바탕 화면에서는 보인다" { Seen }
$shell.ToggleDesktop(); Start-Sleep 2
ClickAt $empty ($screen.Bottom - 8); [System.Windows.Forms.SendKeys]::SendWait("{ESC}"); Check "고정을 꺼도 표시줄에 가려지지 않는다" { Seen }
ClickButton 6; Check "다시 고정한다" { Pinned }
ClickButton 2; Check "최소화 버튼이 동작한다" { [W]::IsIconic($h) }
Start-Process $exe -Wait; Check "최소화한 창이 다시 열린다" { Seen }
Start-Sleep 1
ClickButton 1; Check "종료 전에 숨는다" { -not (Shown) }
foreach ($id in 1002, 1003) { [W]::PostMessage($tray, 0x111, [IntPtr]$id, [IntPtr]::Zero) | Out-Null }
Check "숨은 상태에서 '종료'가 동작한다" { $p.HasExited }
Get-Content smoke\widget.log
if ($failed) { throw "실패 $($failed.Count)개: $($failed -join ', ')" }
