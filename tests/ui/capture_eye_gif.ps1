param(
  [string]$OutDir = "screenshots\v3.1.0\eye-gif",
  [string]$OutFile = "",
  [int]$Port = 9341,
  [string]$Chrome = "C:\Program Files\Google\Chrome\Application\chrome.exe",
  [int]$Width = 720,
  [int]$Height = 232
)
# Animated Eclipse-eye demonstration for README.md (docs/images/gabara/wallet-eye.gif).
# Builds a local demo panel from the REAL app sources - dashboard/src/ui.css,
# dashboard/src/ui_icons.svg and dashboard/src/gabara-wallet-eye.js (the same component the
# dashboard mounts) - drives the real component through a closed -> open -> closed lock cycle
# with requestAnimationFrame/time stepped deterministically (the component's own 0.38 s open /
# 0.255 s close transitions), captures each rendered frame with headless Chrome over CDP and
# assembles an animated GIF. Synthetic artwork/state only: no wallet, device, network or token.
#
#   tests\ui\fixture_server.exe is NOT needed (the page is a local file, no API calls).
#   powershell -NoProfile -ExecutionPolicy Bypass -File tests\ui\capture_eye_gif.ps1
#   powershell -NoProfile -ExecutionPolicy Bypass -File tests\ui\capture_eye_gif.ps1 -OutFile docs\images\gabara\wallet-eye.gif
#
# Frames are saved under the local, git-ignored screenshots\ folder; only the GIF (when
# -OutFile is given) is published.
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing
# Local GIF89a writer: GDI+'s encoder applies one frame delay to every frame, so the frames are
# quantised to a shared 255-colour median-cut palette and written here with per-frame delays,
# changed-pixel transparency (frames only store what moved since the previous frame) and LZW.
if (-not ("EclipseGif" -as [type])) {
  $gifCs = @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;

public static class EclipseGif {
  class BitWriter {
    public List<byte> Out = new List<byte>(1 << 16);
    int buf = 0, cnt = 0;
    public void Write(int code, int size) {
      buf |= code << cnt; cnt += size;
      while (cnt >= 8) { Out.Add((byte)(buf & 0xFF)); buf >>= 8; cnt -= 8; }
    }
    public void Flush() { if (cnt > 0) { Out.Add((byte)(buf & 0xFF)); buf = 0; cnt = 0; } }
  }
  static byte[] Lzw(byte[] data) {
    // Classic GIF LZW (variable 9..12-bit codes): the code width is increased after writing a
    // code once the next free code no longer fits (maxcode), and a clear code is emitted at
    // 12 bits when the table reaches 4096 entries. This matches the GIF decoder's lag by one
    // code when it learns a new dictionary entry.
    BitWriter bw = new BitWriter();
    int clear = 256, eoi = 257, codeSize = 9, maxcode = (1 << 9) - 1, free_ent = 258;
    Dictionary<int, int> dict = new Dictionary<int, int>(5000);
    bw.Write(clear, codeSize);
    if (data.Length == 0) { bw.Write(eoi, codeSize); bw.Flush(); return bw.Out.ToArray(); }
    int ent = data[0];
    for (int i = 1; i < data.Length; i++) {
      int c = data[i];
      int key = (ent << 8) | c;
      int code;
      if (dict.TryGetValue(key, out code)) { ent = code; continue; }
      bw.Write(ent, codeSize);
      if (free_ent > maxcode) { codeSize++; maxcode = codeSize == 12 ? 4096 : (1 << codeSize) - 1; }
      if (free_ent < 4096) { dict[key] = free_ent; free_ent++; }
      else { dict.Clear(); free_ent = 258; bw.Write(clear, codeSize); codeSize = 9; maxcode = (1 << 9) - 1; }
      ent = c;
    }
    bw.Write(ent, codeSize);
    bw.Write(eoi, codeSize);
    bw.Flush();
    return bw.Out.ToArray();
  }
  static int Nearest(byte[] pal, int pc, int r, int g, int b) {
    int bi = 0, bd = int.MaxValue;
    for (int i = 0; i < pc; i++) {
      int dr = r - pal[i * 3], dg = g - pal[i * 3 + 1], db = b - pal[i * 3 + 2];
      int d = dr * dr + dg * dg + db * db;
      if (d < bd) { bd = d; bi = i; }
    }
    return bi;
  }
  static void W16(Stream s, int v) { s.WriteByte((byte)(v & 0xFF)); s.WriteByte((byte)((v >> 8) & 0xFF)); }
  static void Ascii(Stream s, string t) { byte[] b = System.Text.Encoding.ASCII.GetBytes(t); s.Write(b, 0, b.Length); }
  public static void Save(string path, string[] pngs, int[] delaysCs) {
    int n = pngs.Length, w = 0, h = 0;
    byte[][] fr = new byte[n][];
    using (Bitmap b0 = new Bitmap(pngs[0])) { w = b0.Width; h = b0.Height; }
    int[] hist = new int[32768];
    for (int f = 0; f < n; f++) {
      using (Bitmap bmp = new Bitmap(pngs[f])) {
        if (bmp.Width != w || bmp.Height != h) throw new Exception("frame size mismatch");
        BitmapData bd = bmp.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
        byte[] px = new byte[w * h * 4];
        for (int y = 0; y < h; y++) Marshal.Copy(new IntPtr(bd.Scan0.ToInt64() + (long)y * bd.Stride), px, y * w * 4, w * 4);
        bmp.UnlockBits(bd);
        fr[f] = px;
        int step = (f == 0) ? 1 : 2;
        for (int i = 0; i < w * h; i += step) {
          int b = px[i * 4], g = px[i * 4 + 1], r = px[i * 4 + 2];
          hist[((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3)]++;
        }
      }
    }
    List<int> ent = new List<int>();
    for (int k = 0; k < 32768; k++) if (hist[k] > 0) ent.Add(k);
    List<List<int>> boxes = new List<List<int>>(); boxes.Add(ent);
    while (boxes.Count < 255) {
      int best = -1, bestChan = 0, bestRange = 0; long bestCount = -1;
      for (int bi = 0; bi < boxes.Count; bi++) {
        List<int> bx = boxes[bi]; if (bx.Count < 2) continue;
        int rmin = 31, rmax = 0, gmin = 31, gmax = 0, bmin = 31, bmax = 0; long cnt = 0;
        for (int j = 0; j < bx.Count; j++) {
          int k = bx[j]; int r = (k >> 10) & 31, g = (k >> 5) & 31, b = k & 31;
          if (r < rmin) rmin = r; if (r > rmax) rmax = r;
          if (g < gmin) gmin = g; if (g > gmax) gmax = g;
          if (b < bmin) bmin = b; if (b > bmax) bmax = b;
          cnt += hist[k];
        }
        int rr = rmax - rmin, gg = gmax - gmin, bb = bmax - bmin;
        int range = Math.Max(rr, Math.Max(gg, bb));
        int chan = (rr >= gg && rr >= bb) ? 0 : (gg >= bb ? 1 : 2);
        if (range > 0 && (range > bestRange || (range == bestRange && cnt > bestCount))) { best = bi; bestChan = chan; bestRange = range; bestCount = cnt; }
      }
      if (best < 0) break;
      List<int> box = boxes[best];
      int shift = bestChan == 0 ? 10 : (bestChan == 1 ? 5 : 0);
      box.Sort(delegate(int x, int y) { return ((x >> shift) & 31).CompareTo((y >> shift) & 31); });
      long total = 0; for (int j = 0; j < box.Count; j++) total += hist[box[j]];
      long acc = 0; int cut = box.Count / 2;
      for (int j = 0; j < box.Count - 1; j++) { acc += hist[box[j]]; if (acc * 2 >= total) { cut = j + 1; break; } }
      if (cut < 1) cut = 1; if (cut >= box.Count) cut = box.Count - 1;
      boxes[best] = box.GetRange(0, cut);
      boxes.Add(box.GetRange(cut, box.Count - cut));
    }
    int pc = boxes.Count;
    byte[] pal = new byte[256 * 3];
    for (int i = 0; i < pc; i++) {
      long sr = 0, sg = 0, sb = 0, sw = 0; List<int> bx = boxes[i];
      for (int j = 0; j < bx.Count; j++) {
        int k = bx[j]; long wgt = hist[k]; int r = (k >> 10) & 31, g = (k >> 5) & 31, b = k & 31;
        sr += wgt * (r * 8 + 4); sg += wgt * (g * 8 + 4); sb += wgt * (b * 8 + 4); sw += wgt;
      }
      pal[i * 3] = (byte)(sr / sw); pal[i * 3 + 1] = (byte)(sg / sw); pal[i * 3 + 2] = (byte)(sb / sw);
    }
    int[] cache = new int[32768];
    for (int i = 0; i < 32768; i++) cache[i] = -1;
    using (FileStream fs = new FileStream(path, FileMode.Create)) {
      Ascii(fs, "GIF89a"); W16(fs, w); W16(fs, h);
      fs.WriteByte(0xF7); fs.WriteByte(0); fs.WriteByte(0);
      fs.Write(pal, 0, 768);
      byte[] loop = new byte[] { 0x21, 0xFF, 0x0B };
      fs.Write(loop, 0, 3); Ascii(fs, "NETSCAPE2.0");
      byte[] loopData = new byte[] { 0x03, 0x01, 0x00, 0x00, 0x00 };
      fs.Write(loopData, 0, 5);
      byte[] idx = new byte[w * h];
      for (int f = 0; f < n; f++) {
        byte[] px = fr[f]; byte[] prev = f > 0 ? fr[f - 1] : null;
        for (int i = 0; i < w * h; i++) {
          byte b = px[i * 4], g = px[i * 4 + 1], r = px[i * 4 + 2];
          if (prev != null && prev[i * 4] == b && prev[i * 4 + 1] == g && prev[i * 4 + 2] == r) { idx[i] = 255; continue; }
          int key = ((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3);
          int ci = cache[key]; if (ci < 0) { ci = Nearest(pal, pc, r, g, b); cache[key] = ci; }
          idx[i] = (byte)ci;
        }
        int d = delaysCs[f]; if (d < 2) d = 2;
        byte packed = (byte)(0x04 | (f > 0 ? 0x01 : 0x00));
        byte[] gce = new byte[] { 0x21, 0xF9, 0x04, packed, (byte)(d & 0xFF), (byte)((d >> 8) & 0xFF), (byte)(f > 0 ? 255 : 0), 0x00 };
        fs.Write(gce, 0, gce.Length);
        fs.WriteByte(0x2C); W16(fs, 0); W16(fs, 0); W16(fs, w); W16(fs, h); fs.WriteByte(0x00);
        fs.WriteByte(8);
        byte[] raw = Lzw(idx);
        for (int o = 0; o < raw.Length; o += 255) {
          int len = Math.Min(255, raw.Length - o);
          fs.WriteByte((byte)len); fs.Write(raw, o, len);
        }
        fs.WriteByte(0x00);
      }
      fs.WriteByte(0x3B);
    }
  }
}
'@
  Add-Type -TypeDefinition $gifCs -ReferencedAssemblies "System.Drawing"
}
$root = (Get-Location).Path
foreach ($rel in @("dashboard\src\ui.css", "dashboard\src\ui_icons.svg", "dashboard\src\gabara-wallet-eye.js")) {
  if (-not (Test-Path (Join-Path $root $rel))) { throw "run from the repository root (missing $rel)" }
}
$outPath = if ([System.IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $root $OutDir }
New-Item -ItemType Directory -Force -Path $outPath | Out-Null

$css = [System.IO.File]::ReadAllText((Join-Path $root "dashboard\src\ui.css"))
$sprite = [System.IO.File]::ReadAllText((Join-Path $root "dashboard\src\ui_icons.svg"))
$eyeJs = [System.IO.File]::ReadAllText((Join-Path $root "dashboard\src\gabara-wallet-eye.js"))
$extraCss = @"
html,body{margin:0;padding:0;width:${Width}px;height:${Height}px;overflow:hidden;background:var(--bg)}
#panel{width:${Width}px;height:${Height}px;box-sizing:border-box;padding:6px}
#panel .hero{width:100%;height:100%;box-sizing:border-box;display:flex;align-items:center}
#panel .hero-inner{width:100%}
#panel .hero-left{gap:24px}
#panel .eyebrow{font-size:13px;letter-spacing:.16em;text-transform:uppercase;color:#c7d6ef;font-weight:700}
#panel .hero-total{font-size:44px;margin:3px 0 6px}
#panel .status{display:flex;align-items:center;gap:10px;font-size:19px;font-weight:600;color:#b9c7dd;margin-top:2px;transition:none}
#panel .status .ic{width:21px;height:21px;stroke-width:2}
"@
$html = @"
<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Gabara Z0 - Eclipse eye demonstration</title>
<style>
$css
$extraCss
</style></head><body>
$sprite
<div id="panel"><div class="hero"><div class="hero-inner"><div class="hero-left">
<div class="hero-ring"><div class="inner" data-wallet-eye-host aria-hidden="true"></div></div>
<div><div class="eyebrow">Gabara Z0</div><div class="hero-total">Verified Holdings</div>
<div class="status"><svg class="ic" aria-hidden="true"><use id="lockUse" href="#i-lock"></use></svg><span id="statusText">Wallet locked</span></div></div>
</div></div></div></div>
<script>
$eyeJs
</script>
<script>
(function () {
  var host = document.querySelector('[data-wallet-eye-host]');
  var api = window.GabaraWalletEye.mount(host);
  window.__eye = api;
  // Deterministic stepping: the component keeps using requestAnimationFrame/time; the capture
  // driver only queues the callbacks and supplies the timestamps (one rendered frame each).
  window.__rafq = new Map(); window.__rafNext = 1;
  window.requestAnimationFrame = function (cb) { var id = window.__rafNext++; window.__rafq.set(id, cb); return id; };
  window.cancelAnimationFrame = function (id) { window.__rafq.delete(id); };
  window.__step = function (time) {
    var list = Array.from(window.__rafq.values()); window.__rafq.clear();
    for (var i = 0; i < list.length; i++) list[i](time);
    return list.length;
  };
  window.__setStatus = function (unlocked) {
    var t = document.getElementById('statusText'); var u = document.getElementById('lockUse');
    t.textContent = unlocked ? 'Wallet unlocked' : 'Wallet locked';
    t.style.color = unlocked ? '#65efdb' : '#b9c7dd';
    u.setAttribute('href', unlocked ? '#i-unlock' : '#i-lock');
  };
  api.setState('locked', false);   // closed resting state before the first captured frame
  window.__setStatus(false);
  window.__ready = true;
})();
</script></body></html>
"@

$tmpDir = Join-Path $env:TEMP ("z0-eye-gif-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
$htmlPath = Join-Path $tmpDir "eye-demo.html"
[System.IO.File]::WriteAllText($htmlPath, $html, (New-Object System.Text.UTF8Encoding($false)))
$fileUrl = ([Uri]$htmlPath).AbsoluteUri

$prof = Join-Path $env:TEMP ("z0-cdp-eye-" + [guid]::NewGuid().ToString("N"))
$cargs = @(
  "--headless=new", "--disable-gpu", "--no-proxy-server", "--no-first-run", "--no-default-browser-check",
  "--disable-extensions", "--hide-scrollbars", "--allow-file-access-from-files",
  "--window-size=$Width,$Height", "--remote-debugging-port=$Port", "--remote-allow-origins=*",
  "--user-data-dir=$prof", "about:blank"
)
$proc = Start-Process -FilePath $Chrome -ArgumentList $cargs -PassThru
try {
  $ok = $false
  for ($i = 0; $i -lt 40; $i++) {
    try {
      $v = Invoke-RestMethod -Uri "http://127.0.0.1:$Port/json/version" -TimeoutSec 2
      if ($v.webSocketDebuggerUrl) { $ok = $true; break }
    } catch { }
    Start-Sleep -Milliseconds 250
  }
  if (-not $ok) { throw "Chrome DevTools endpoint did not start on port $Port" }
  $t = Invoke-RestMethod -Method Put -Uri "http://127.0.0.1:$Port/json/new?about:blank"
  $ws = New-Object System.Net.WebSockets.ClientWebSocket
  $ct = [System.Threading.CancellationToken]::None
  $ws.ConnectAsync([Uri]$t.webSocketDebuggerUrl, $ct).Wait()
  $script:nextId = 1
  function Send-Cdp([string]$method, $params) {
    if ($null -eq $params) { $params = @{} }
    $id = $script:nextId
    $script:nextId++
    $msg = @{ id = $id; method = $method; params = $params } | ConvertTo-Json -Depth 30 -Compress
    $bytes = [Text.Encoding]::UTF8.GetBytes($msg)
    $seg = New-Object System.ArraySegment[byte] -ArgumentList @(, $bytes)
    $ws.SendAsync($seg, [System.Net.WebSockets.WebSocketMessageType]::Text, $true, $ct).Wait()
    while ($true) {
      $ms = New-Object System.IO.MemoryStream
      do {
        $buf = New-Object byte[] 1048576
        $r = $ws.ReceiveAsync((New-Object System.ArraySegment[byte] -ArgumentList @(, $buf)), $ct).Result
        $ms.Write($buf, 0, $r.Count)
      } while (-not $r.EndOfMessage)
      $txt = [Text.Encoding]::UTF8.GetString($ms.ToArray())
      $obj = $txt | ConvertFrom-Json
      if ($obj.id -eq $id) { return $obj }
    }
  }
  function Eval([string]$expr) {
    $r = Send-Cdp "Runtime.evaluate" @{ expression = $expr; returnByValue = $true; awaitPromise = $true }
    if ($r.result -and $r.result.exceptionDetails) { throw ("evaluate failed: " + ($r.result.exceptionDetails | ConvertTo-Json -Depth 6 -Compress)) }
    if ($r.result -and $r.result.result) { return $r.result.result.value }
    return $null
  }
  function Wait-Expr([string]$expr, [int]$secs) {
    $deadline = (Get-Date).AddSeconds($secs)
    while ((Get-Date) -lt $deadline) {
      $v = Eval ("try { !!(" + $expr + ") } catch(e) { false }")
      if ($v -eq $true) { return $true }
      Start-Sleep -Milliseconds 120
    }
    return $false
  }
  function Capture-Png() {
    $p = @{ format = "png"; clip = @{ x = 0; y = 0; width = $Width; height = $Height; scale = 1 }; captureBeyondViewport = $false }
    $shot = Send-Cdp "Page.captureScreenshot" $p
    if (-not $shot.result -or -not $shot.result.data) { throw "captureScreenshot failed" }
    return [Convert]::FromBase64String($shot.result.data)
  }
  Send-Cdp "Page.enable" $null | Out-Null
  Send-Cdp "Runtime.enable" $null | Out-Null
  Send-Cdp "Emulation.setDeviceMetricsOverride" @{ width = $Width; height = $Height; deviceScaleFactor = 1; mobile = $false } | Out-Null
  Send-Cdp "Page.navigate" @{ url = $fileUrl } | Out-Null
  if (-not (Wait-Expr "window.__ready === true && document.querySelector('canvas.gabara-iris')" 20)) { throw "eye demo page did not become ready" }
  Start-Sleep -Milliseconds 350

  $frames = New-Object System.Collections.ArrayList
  $index = 0
  function Add-Frame([byte[]]$png, [int]$delayCs, [string]$label) {
    $script:index++
    $file = Join-Path $outPath ("frame-{0:D2}-{1}.png" -f ($script:index - 1), $label)
    [System.IO.File]::WriteAllBytes($file, $png)
    [void]$script:frames.Add(@{ file = $file; delay = $delayCs; label = $label })
  }
  function Step-Frame([double]$at, [int]$delayCs, [string]$label) {
    Eval ("window.__step(" + $at.ToString([System.Globalization.CultureInfo]::InvariantCulture) + ")") | Out-Null
    Add-Frame (Capture-Png) $delayCs $label
  }
  $inv = [System.Globalization.CultureInfo]::InvariantCulture

  # 1. closed resting frame (held 1.24 s: start and end of the loop)
  Add-Frame (Capture-Png) 124 "closed"
  # 2. opening transition: the component's 380 ms opening animation, 10 rendered frames
  $t0 = Eval "window.__setStatus(true); window.__t0 = performance.now(); window.__eye.setState('unlocked', true); window.__t0"
  for ($k = 1; $k -le 9; $k++) {
    $at = [double]$t0 + $k * 38.0
    Step-Frame $at 4 ("open-" + $k)
  }
  Step-Frame ([double]$t0 + 420.0) 260 "open-final"
  # 3. closing transition: the component's 255 ms closing animation, 6 rendered frames
  $t1 = Eval "window.__setStatus(false); window.__t1 = performance.now(); window.__eye.setState('locked', true); window.__t1"
  for ($k = 1; $k -le 6; $k++) {
    $at = [double]$t1 + $k * (255.0 / 7.0)
    Step-Frame $at 4 ("close-" + $k)
  }
  # complete the closing animation (renders the closed state again = loop frame 0)
  Eval ("window.__step(" + ([double]$t1 + 320.0).ToString($inv) + ")") | Out-Null

  $gifPath = if ($OutFile) { if ([System.IO.Path]::IsPathRooted($OutFile)) { $OutFile } else { Join-Path $root $OutFile } } else { Join-Path $outPath "wallet-eye.gif" }
  $gifDir = Split-Path -Parent $gifPath
  if ($gifDir -and -not (Test-Path $gifDir)) { New-Item -ItemType Directory -Force -Path $gifDir | Out-Null }
  $pngPaths = [string[]]@($frames | ForEach-Object { $_.file })
  $delays = [int[]]@($frames | ForEach-Object { [int]$_.delay })
  [EclipseGif]::Save($gifPath, $pngPaths, $delays)

  $summary = @()
  $summary += ("frames captured: " + $frames.Count + "  size: ${Width}x${Height}")
  $summary += ("gif: " + $gifPath + "  bytes=" + (Get-Item $gifPath).Length)
  for ($i = 0; $i -lt $frames.Count; $i++) { $summary += ("frame {0:D2}  delay={1}cs  {2}" -f $i, $frames[$i].delay, $frames[$i].label) }
  $summary | Set-Content -Encoding UTF8 (Join-Path $outPath "gif-summary.txt")
  $summary | ForEach-Object { Write-Output $_ }
} finally {
  try { if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue } } catch { }
  try { Remove-Item -Recurse -Force $prof -ErrorAction SilentlyContinue } catch { }
  try { Remove-Item -Recurse -Force $tmpDir -ErrorAction SilentlyContinue } catch { }
}
