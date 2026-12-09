# End-to-end check of Oval Next's real window on Windows: clicks and keys go
# through the OS like a user's. Settings and downloads live in a temp folder
# (OVAL_CONFIG_DIR), so the user's own Oval setup is never touched.
#
#   powershell -File next/tests/ui_e2e.ps1 -Exe next/oval/target/release/oval.exe -Out <dir>
param(
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [string] $Out,
  [string[]] $Steps = @('tabs', 'link', 'menu', 'fps', 'settings', 'channel', 'resize', 'clickthrough')
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -TypeDefinition @'
using System; using System.Text; using System.Runtime.InteropServices;
public class E2E {
  public delegate bool CB(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(CB cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int hh, uint f);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(long p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  public struct R { public int L, T, Rr, B; }
  public static IntPtr Find(uint pid, string title) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid) { var s = new StringBuilder(64); GetWindowText(h, s, 64); if (s.ToString() == title) { found = h; return false; } }
      return true; }, IntPtr.Zero);
    return found;
  }
}
'@

New-Item -ItemType Directory -Force $Out | Out-Null
$cfg = Join-Path $Out 'config'; $dl = Join-Path $Out 'downloads'
New-Item -ItemType Directory -Force $cfg, $dl | Out-Null
[IO.File]::WriteAllText((Join-Path $cfg 'settings.json'), (@{ concurrency = 2; folder = $dl } | ConvertTo-Json))
# Never let a test download leak into the user's folders.
$env:OVAL_CONFIG_DIR = $cfg
$env:OVAL_CONFIG_DIR = $cfg

if ($Steps -contains 'notice') {
  # 1080p preselected: the 240p test video then needs AI.
  [IO.File]::WriteAllText((Join-Path $cfg 'ui.json'), '{"q_video":"1080","ai_offered":true}')
}

$X0 = 300; $Y0 = 120
$results = [ordered]@{}
function Note($k, $v) { $results[$k] = $v; Write-Host "$k = $v" }

$sw = [Diagnostics.Stopwatch]::StartNew()
$proc = Start-Process $Exe -PassThru
$h = [IntPtr]::Zero
while ($h -eq [IntPtr]::Zero -and $sw.ElapsedMilliseconds -lt 20000) { Start-Sleep -m 20; $h = [E2E]::Find($proc.Id, 'Oval') }
Note 'window_ms' $sw.ElapsedMilliseconds
if ($h -eq [IntPtr]::Zero) { throw 'Oval window not found' }
Start-Sleep -m 900
[E2E]::SetWindowPos($h, [IntPtr](-1), $X0, $Y0, 700, 700, 0x40) | Out-Null
[E2E]::SetForegroundWindow($h) | Out-Null
Start-Sleep -m 600

# Stage coordinates (672-unit design) -> screen, for a 700x700 window.
function S([double]$x, [double]$y) { @([int]($X0 + 14 + $x), [int]($Y0 + 14 + $y)) }
function Click([double]$x, [double]$y, [int]$wait = 350) {
  $p = S $x $y; [E2E]::SetCursorPos($p[0], $p[1]) | Out-Null; Start-Sleep -m 120
  [E2E]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -m 40; [E2E]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
  Start-Sleep -m $wait
}
function Keys([string]$k, [int]$wait = 300) { [System.Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -m $wait }
function Shot([string]$name, [int]$w = 700, [int]$hh = 700) {
  $b = New-Object Drawing.Bitmap $w, $hh
  [Drawing.Graphics]::FromImage($b).CopyFromScreen($X0, $Y0, 0, 0, $b.Size)
  $f = Join-Path $Out "$name.png"; $b.Save($f); $b.Dispose(); $f
}
function Type-Url([string]$u) {
  [System.Windows.Forms.Clipboard]::SetText($u); Keys '^a'; Keys '^v'
}

Shot '01-home' | Out-Null

if ($Steps -contains 'tabs') {
  Click 336 101 600; Shot '02-tab-canal' | Out-Null
  Click 434 101 600; Shot '03-tab-directo' | Out-Null
  Click 238 101 600; Shot '04-tab-enlace' | Out-Null
}

if ($Steps -contains 'link') {
  Click 300 164; Type-Url 'https://www.youtube.com/watch?v=jNQXAC9IVRw'; Keys '{ENTER}' 1500
  Shot '05-link-started' | Out-Null
  $t = [Diagnostics.Stopwatch]::StartNew()
  while ($t.Elapsed.TotalSeconds -lt 60 -and -not (Get-ChildItem $dl -Filter '*.mp4' -ErrorAction SilentlyContinue)) { Start-Sleep -m 500 }
  Start-Sleep 1.5
  Shot '06-link-done' | Out-Null
  $f = Get-ChildItem $dl -Filter '*.mp4' | Select-Object -First 1
  Note 'link_download' $(if ($f) { "ok $($f.Name) $($f.Length) bytes in $([int]$t.Elapsed.TotalSeconds)s" } else { 'FAIL' })
}

if ($Steps -contains 'menu') {
  Click 388 220 500; Shot '07-quality-menu' | Out-Null
  Keys '{ESC}' 400; Shot '08-menu-closed' | Out-Null
}

if ($Steps -contains 'fps') {
  Shot '07b-header' 700 140 | Out-Null
  Click 300 164; Type-Url 'https://www.youtube.com/watch?v=jNQXAC9IVRw'; Start-Sleep 9
  Click 470 220 900; Shot '07d-fps-menu' | Out-Null; Keys '{ESC}' 600; Shot '07d2-after-esc' | Out-Null
  Click 412 220 700; Shot '07c-quality-ia' | Out-Null; Keys '{ESC}' 300
  Keys '^a' 100; Keys '{DEL}' 300
}

if ($Steps -contains 'notice') {
  Click 300 164; Type-Url 'https://www.youtube.com/watch?v=jNQXAC9IVRw'; Start-Sleep 9
  Keys '{ENTER}' 1500; Shot '07f-ai-notice' | Out-Null
  Keys '{ESC}' 600; Shot '07g-notice-closed' | Out-Null
  Keys '^a' 100; Keys '{DEL}' 300
}

if ($Steps -contains 'settings') {
  $gx = [Environment]::GetEnvironmentVariable('OVAL_GEAR_X'); if (-not $gx) { $gx = 232 }
  Click 350 400 300; Click ([double]$gx) 611 900; Shot '07e-settings' | Out-Null
  Keys '{ESC}' 200; Click 20 600 400
}

if ($Steps -contains 'channel') {
  Click 336 101 500
  Click 300 164; Type-Url 'https://www.youtube.com/@BlenderStudio/videos'; Keys '{ENTER}' 500
  $t = [Diagnostics.Stopwatch]::StartNew(); Start-Sleep 12
  Shot '09-channel-grid' | Out-Null
  # scroll the grid a lot: virtualization must keep up
  $p = S 336 380; [E2E]::SetCursorPos($p[0], $p[1]) | Out-Null
  for ($i = 0; $i -lt 25; $i++) { [E2E]::mouse_event(0x0800, 0, 0, [uint32]4294967176, [IntPtr]::Zero); Start-Sleep -m 60 }
  Start-Sleep 3; Shot '10-channel-scrolled' | Out-Null
  Click 150 300 400; Shot '11-tile-off' | Out-Null
  Click 238 101 500
}

if ($Steps -contains 'resize') {
  # A wide window must draw an ellipse, not a circle.
  [E2E]::SetWindowPos($h, [IntPtr](-1), $X0, $Y0, 1000, 600, 0x40) | Out-Null; Start-Sleep 1
  Shot '12-wide-ellipse' 1000 600 | Out-Null
  # double-click on the brand restores 700x700
  $p = @([int]($X0 + 500), [int]($Y0 + 14 + 51 * (572 / 672) + (600 - 28 - 572) / 2))
  $r = New-Object E2E+R; [E2E]::GetWindowRect($h, [ref]$r) | Out-Null
  $sc = [Math]::Min($r.Rr - $r.L - 28, $r.B - $r.T - 28) / 672
  $bx = [int](($r.L + $r.Rr) / 2); $by = [int]($r.T + ($r.B - $r.T) / 2 - 336 * $sc + 51 * $sc)
  [E2E]::SetCursorPos($bx, $by) | Out-Null; Start-Sleep -m 150
  1..2 | ForEach-Object { [E2E]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); [E2E]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -m 60 }
  Start-Sleep 1; [E2E]::GetWindowRect($h, [ref]$r) | Out-Null
  Note 'double_click_reset' "$($r.Rr - $r.L)x$($r.B - $r.T)"
  [E2E]::SetWindowPos($h, [IntPtr](-1), $X0, $Y0, 700, 700, 0x40) | Out-Null; Start-Sleep -m 500
}

if ($Steps -contains 'sizes') {
  foreach ($sz in @(@(460, 460), @(520, 900), @(1400, 560))) {
    [E2E]::SetWindowPos($h, [IntPtr](-1), $X0, $Y0, $sz[0], $sz[1], 0x40) | Out-Null; Start-Sleep -m 900
    Shot ("13-size-{0}x{1}" -f $sz[0], $sz[1]) $sz[0] $sz[1] | Out-Null
  }
  [E2E]::SetWindowPos($h, [IntPtr](-1), $X0, $Y0, 700, 700, 0x40) | Out-Null; Start-Sleep -m 500
}

if ($Steps -contains 'clickthrough') {
  function Owner($x, $y) { [E2E]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -m 400
    $t = [E2E]::GetAncestor([E2E]::WindowFromPoint(([long]$y -shl 32) -bor $x), 2); if ($t -eq $h) { 'oval' } else { 'behind' } }
  Note 'ct_center' (Owner ($X0 + 350) ($Y0 + 350))
  Note 'ct_corner' (Owner ($X0 + 20) ($Y0 + 20))
  Note 'ct_edge_inside' (Owner ($X0 + 30) ($Y0 + 350))
}

# Minimize, close and reopen: the saved size must stay usable (0.5.x bug).
[E2E]::SetWindowPos($h, [IntPtr](-2), 0, 0, 0, 0, 0x43) | Out-Null
Start-Sleep 2
$proc.CloseMainWindow() | Out-Null
Stop-Process -Id $proc.Id -ErrorAction SilentlyContinue
Start-Sleep 1
$ui = Get-Content (Join-Path $cfg 'ui.json') -Raw -ErrorAction SilentlyContinue
Note 'ui_json' (($ui -replace '\s+', ' ').Trim())
$results | ConvertTo-Json | Set-Content (Join-Path $Out 'results.json')
