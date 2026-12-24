# 위젯을 띄우고 실제 마우스 클릭으로 버튼과 트레이가 동작하는지 확인한다.
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W {
  public struct RECT { public int L, T, R, B; }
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
function Check($what, [scriptblock]$ok) {
  foreach ($i in 1..40) { if (& $ok) { Write-Host "OK    $what"; return }; Start-Sleep -Milliseconds 250 }
  Shot "failed"; throw "실패: $what"
}
# 둥근 모서리 바깥이 흰색으로 남지 않고 뒤의 화면이 보여야 한다.
function CornersClear {
  $r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null
  $dot = New-Object System.Drawing.Bitmap 1, 1
  $g = [System.Drawing.Graphics]::FromImage($dot)
  foreach ($x in ($r.L + 1), ($r.R - 2)) {
    $g.CopyFromScreen($x, $r.T + 1, 0, 0, $dot.Size); $c = $dot.GetPixel(0, 0)
    if ($c.R -gt 240 -and $c.G -gt 240 -and $c.B -gt 240) { return $false }
  }
  $true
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
# 설정의 '화면 테마'에서 고른다. (AI가 두 개일 때의 위치)
function PickTheme($x, $want) {
  $r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null
  $s = [W]::GetDpiForWindow($h) / 96
  ClickAt ([int]($r.L + $x * $s)) ([int]($r.T + 192 * $s))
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
PickTheme 235 "light"; Check "라이트는 밝다" { (Brightness) -gt 150 }; Shot "6-light"
PickTheme 283 "dark"; Check "다크는 어둡다" { (Brightness) -lt 110 }; Shot "7-dark"
ClickButton 3

ClickButton 5; Check "아주 작게 바뀐다" { (Mini) -and (Size).H -lt 40 -and (Size).W -lt 180 }
Start-Sleep 2; Shot "5-mini"
$c = Size; ClickAt $c.X $c.Y
Check "누르면 원래 크기로 돌아온다" { -not (Mini) -and (Size).H -gt 200 }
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
Check "트레이 메뉴의 '크게 보기'가 동작한다" { -not (Mini) -and (Size).H -gt 200 }
Start-Sleep 1
ClickButton 1; Check "종료 전에 숨는다" { -not (Shown) }
foreach ($id in 1002, 1003) { [W]::PostMessage($tray, 0x111, [IntPtr]$id, [IntPtr]::Zero) | Out-Null }
Check "숨은 상태에서 '종료'가 동작한다" { $p.HasExited }
Get-Content smoke\widget.log
