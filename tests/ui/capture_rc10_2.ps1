param(
  [string]$OutDir = "screenshots\v2.2.0-rc10.2",
  [int]$Port = 9335,
  [string]$Base = "http://127.0.0.1:18120",
  [string]$Chrome = "C:\Program Files\Google\Chrome\Application\chrome.exe"
)
$ErrorActionPreference = "Stop"
$root = (Get-Location).Path
$outPath = Join-Path $root $OutDir
New-Item -ItemType Directory -Force -Path $outPath | Out-Null
$framesDir = Join-Path $outPath "eye-frames"
New-Item -ItemType Directory -Force -Path $framesDir | Out-Null

$activePrep = @'
(function(){
  var S = window.__z0.S;
  __z0.stopPolling();
  Object.assign(S.status.storage, {
    archive:false, past_checkpoint:true, prune_depth:20160, prune_without_finality:true, prune_experimental:true, prune_enabled:true, prune_mode:"experimental",
    finalized_height:0, eligible_height:29800, tip_height:49960, max_digest_height:28698, min_whole_height:1,
    prune_running_known:true, prune_running_source:"z0d-startup-log", prune_running_archive:false, prune_running_depth:20160, prune_running_explicit:true, prune_running_without_finality:true, statements_cache_running_mb:256,
    prune_pending_restart:false, prune_configured_archive:false, prune_configured_depth:20160, prune_configured_explicit:true, prune_configured_without_finality:true, statements_cache_configured_mb:256,
    statements_cache_enabled:true, statements_cache_limit_mb:256, statements_cache_limit_bytes:268435456, statements_bytes:201378221,
    reclaimed_bytes:487628800, reclaimed_logged_bytes:600000000, last_prune_error:null,
    last_prune_event:"z0d: dropped the proofs of 9 stored blocks (25 MiB reclaimed)", prune_events_in_log:7,
    growth_measured_physical_state:"estimate", growth_measured_physical_mb_per_day:7680, growth_window_min:60,
    growth_optimised_mb_per_day:156.48, growth_optimised_source:"model_optimised", lifespan_days:258.4, lifespan_source:"model_optimised"
  });
  S.status.storage_saver = {state:"active", label:"Active", sub:"active", detail:"Full proofs are kept for the latest 20,160 blocks. Older proofs may be removed before network finality.", switch_on:true, auto:true, user:"auto", verified:true, attempts:0, error:null, caught_up:true, profile:{prune_depth:20160, prune_without_finality:true, statements_cache_mb:256}};
  __z0.renderView(true);
})()
'@
$openDetails = "(function(){var d=document.querySelector('details.saver-details'); if(d){d.open=true;}})()"

# name, state, tab, sub, theme, w, h, dpr, mode(full|viewport), wait, prep
$shots = @(
  @{ n = "01-eye-unlocked-tablet-landscape-dark"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 1280; h = 800; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.walletEyeDebug && __z0.walletEyeDebug().mounted && __z0.walletEyeDebug().shown === 'unlocked' && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "02-eye-locked-tablet-landscape-dark"; st = "locked"; tab = "overview"; sub = ""; th = "dark"; w = 1280; h = 800; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.walletEyeDebug && __z0.walletEyeDebug().mounted && __z0.walletEyeDebug().shown === 'locked' && document.getElementById('view').innerText.indexOf('Verified Holdings') >= 0" },
  @{ n = "03-eye-unlocked-tablet-landscape-light"; st = "full"; tab = "overview"; sub = ""; th = "light"; w = 1280; h = 800; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.walletEyeDebug && __z0.walletEyeDebug().shown === 'unlocked' && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "04-eye-locked-tablet-landscape-light"; st = "locked"; tab = "overview"; sub = ""; th = "light"; w = 1280; h = 800; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.walletEyeDebug && __z0.walletEyeDebug().shown === 'locked' && document.getElementById('view').innerText.indexOf('Verified Holdings') >= 0" },
  @{ n = "05-eye-unlocked-phone-portrait-dark"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.walletEyeDebug && __z0.walletEyeDebug().shown === 'unlocked' && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "06-eye-locked-phone-portrait-light"; st = "locked"; tab = "overview"; sub = ""; th = "light"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.walletEyeDebug && __z0.walletEyeDebug().shown === 'locked' && document.getElementById('view').innerText.indexOf('Verified Holdings') >= 0" },
  @{ n = "07-eye-unlocked-phone-landscape-dark"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 844; h = 390; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.walletEyeDebug && __z0.walletEyeDebug().shown === 'unlocked' && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "08-storage-saver-active-desktop-dark"; st = "full"; tab = "node"; sub = "storage"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.S.history && document.querySelector('[data-storage-saver]')"; prep = $activePrep; prepWait = "document.querySelector('[data-storage-saver]') && document.querySelector('[data-storage-saver]').getAttribute('data-saver-state') === 'active'" },
  @{ n = "09-storage-saver-active-desktop-light"; st = "full"; tab = "node"; sub = "storage"; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.S.history && document.querySelector('[data-storage-saver]')"; prep = $activePrep; prepWait = "document.querySelector('[data-storage-saver]') && document.querySelector('[data-storage-saver]').getAttribute('data-saver-state') === 'active'" },
  @{ n = "10-pruning-saver-active-desktop-dark"; st = "full"; tab = "node"; sub = "pruning"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.querySelector('[data-storage-saver]')"; prep = $activePrep + ";" + $openDetails; prepWait = "document.querySelector('[data-storage-saver]') && document.querySelector('[data-storage-saver]').getAttribute('data-saver-state') === 'active' && document.querySelector('details.saver-details') && document.querySelector('details.saver-details').open" },
  @{ n = "11-pruning-saver-active-phone-portrait-light"; st = "full"; tab = "node"; sub = "pruning"; th = "light"; w = 390; h = 844; dpr = 2; mode = "full"; wait = "window.__z0 && document.querySelector('[data-storage-saver]')"; prep = $activePrep + ";" + $openDetails; prepWait = "document.querySelector('[data-storage-saver]') && document.querySelector('[data-storage-saver]').getAttribute('data-saver-state') === 'active' && document.querySelector('details.saver-details') && document.querySelector('details.saver-details').open" },
  @{ n = "12-storage-saver-active-tablet-portrait-dark"; st = "full"; tab = "node"; sub = "storage"; th = "dark"; w = 800; h = 1280; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.S.history && document.querySelector('[data-storage-saver]')"; prep = $activePrep; prepWait = "document.querySelector('[data-storage-saver]') && document.querySelector('[data-storage-saver]').getAttribute('data-saver-state') === 'active'" }
)

$prof = Join-Path $env:TEMP ("z0-cdp-rc102-" + [guid]::NewGuid().ToString("N"))
$cargs = @(
  "--headless=new", "--disable-gpu", "--no-proxy-server", "--no-first-run", "--no-default-browser-check",
  "--disable-extensions", "--hide-scrollbars", "--window-size=1440,1000",
  "--remote-debugging-port=$Port", "--remote-allow-origins=*", "--user-data-dir=$prof", "about:blank"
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
    if ($r.result -and $r.result.exceptionDetails) { return $null }
    if ($r.result -and $r.result.result) { return $r.result.result.value }
    return $null
  }
  function Wait-Expr([string]$expr, [int]$secs) {
    $deadline = (Get-Date).AddSeconds($secs)
    while ((Get-Date) -lt $deadline) {
      $v = Eval ("try { !!(" + $expr + ") } catch(e) { false }")
      if ($v -eq $true) { return $true }
      Start-Sleep -Milliseconds 160
    }
    return $false
  }
  function Shot([string]$clipJson) {
    $p = @{ format = "png" }
    if ($clipJson) {
      $p["clip"] = ($clipJson | ConvertFrom-Json)
    }
    $r = Send-Cdp "Page.captureScreenshot" $p
    return $r.result.data
  }
  Send-Cdp "Page.enable" $null | Out-Null
  Send-Cdp "Runtime.enable" $null | Out-Null
  $results = @()
  foreach ($s in $shots) {
    Invoke-RestMethod -Uri "$Base/__state?set=$($s.st)&fresh=120" -TimeoutSec 5 | Out-Null
    Send-Cdp "Emulation.setDeviceMetricsOverride" @{ width = $s.w; height = $s.h; deviceScaleFactor = $s.dpr; mobile = ($s.w -lt 1024) } | Out-Null
    $url = "$Base/?shot=1&tab=$($s.tab)&sub=$($s.sub)&theme=$($s.th)&_t=$([DateTime]::Now.Ticks)"
    Send-Cdp "Page.navigate" @{ url = $url } | Out-Null
    $ready = Wait-Expr $s.wait 18
    Start-Sleep -Milliseconds 600
    if ($s.ContainsKey("prep")) {
      Eval $s.prep | Out-Null
      if ($s.ContainsKey("prepWait")) { Wait-Expr $s.prepWait 4 | Out-Null }
      Start-Sleep -Milliseconds 350
    }
    Start-Sleep -Milliseconds 550
    $m = Eval "JSON.stringify({w: window.innerWidth, sw: document.documentElement.scrollWidth, sh: Math.max(document.documentElement.scrollHeight, document.body.scrollHeight), textLen: (document.getElementById('view')||{innerText:''}).innerText.length})"
    $meta = $m | ConvertFrom-Json
    $p = @{ format = "png" }
    if ($s.mode -eq "full") {
      $ch = [Math]::Min([double]$meta.sh, 7000)
      $pw = [double]$meta.w
      $p["clip"] = @{ x = 0; y = 0; width = $pw; height = $ch; scale = 1 }
      $p["captureBeyondViewport"] = $true
    }
    $shot = Send-Cdp "Page.captureScreenshot" $p
    $file = Join-Path $outPath ($s.n + ".png")
    [System.IO.File]::WriteAllBytes($file, [Convert]::FromBase64String($shot.result.data))
    $overflow = if ($meta.sw -gt ($meta.w + 1)) { "OVERFLOW+" + ($meta.sw - $meta.w) } else { "ok" }
    $results += ("{0}  {1}x{2}  ready={3}  text={4}  width={5}  file={6}KB" -f $s.n, $s.w, $s.h, $ready, $meta.textLen, $overflow, [Math]::Round((Get-Item $file).Length / 1024))
    Write-Output $results[-1]
  }
  $results | Set-Content -Encoding UTF8 (Join-Path $outPath "capture-summary.txt")

  # ---- layout checks: phone/tablet portrait+landscape, dark+light, both eye states
  $checks = @()
  $bad = 0
  $sizes = @(
    @{ n = "phone-portrait-375x812"; w = 375; h = 812; dpr = 2 },
    @{ n = "phone-landscape-812x375"; w = 812; h = 375; dpr = 2 },
    @{ n = "tablet-portrait-800x1280"; w = 800; h = 1280; dpr = 1 },
    @{ n = "tablet-landscape-1280x800"; w = 1280; h = 800; dpr = 1 },
    @{ n = "desktop-1440x1000"; w = 1440; h = 1000; dpr = 1 }
  )
  foreach ($z in $sizes) {
    foreach ($th in @("dark", "light")) {
      foreach ($st in @("full", "locked")) {
        Invoke-RestMethod -Uri "$Base/__state?set=$st&fresh=120" -TimeoutSec 5 | Out-Null
        Send-Cdp "Emulation.setDeviceMetricsOverride" @{ width = $z.w; height = $z.h; deviceScaleFactor = $z.dpr; mobile = ($z.w -lt 1024) } | Out-Null
        Send-Cdp "Page.navigate" @{ url = "$Base/?shot=1&tab=overview&theme=$th&_t=$([DateTime]::Now.Ticks)" } | Out-Null
        $ready = Wait-Expr "window.__z0 && __z0.walletEyeDebug && __z0.walletEyeDebug().mounted && __z0.walletEyeDebug().shown !== 'unknown' && __z0.S.bonds && document.getElementById('view').innerText.length > 300" 15
        Start-Sleep -Milliseconds 450
        $js = @'
JSON.stringify((function(){
  var host=document.querySelector('#view [data-wallet-eye-host]');
  var ring=document.querySelector('#view .hero-ring');
  var svg=host?host.querySelector('svg'):null;
  var mark=svg?svg.querySelector('path[stroke="#ffffff"]'):null;
  var body=svg?svg.querySelector('g'):null;
  var hb=host?host.getBoundingClientRect():null, rb=ring?ring.getBoundingClientRect():null;
  return {
    w:window.innerWidth, sw:document.documentElement.scrollWidth,
    state:host?host.dataset.eyeState:null,
    hostW:hb?hb.width:0, hostH:hb?hb.height:0, ringW:rb?rb.width:0, ringH:rb?rb.height:0,
    hostBg:host?getComputedStyle(host).backgroundColor:null,
    ringBg:ring?getComputedStyle(ring).backgroundImage:null,
    svgDisplay:svg?getComputedStyle(svg).display:null,
    mark:mark?mark.getAttribute('opacity'):null, bodyVis:body?body.getAttribute('visibility'):null,
    label:(document.querySelector('#view [data-wallet-eye-label]')||{textContent:''}).textContent,
    ringText:ring?ring.innerText.trim():'',
    overflowX:document.documentElement.scrollWidth-window.innerWidth
  };
})())
'@
        $j = (Eval $js) | ConvertFrom-Json
        $wantUnlocked = ($st -eq "full")
        $eyeOk = if ($wantUnlocked) { ([double]$j.mark -lt 0.05) -and ($j.bodyVis -eq "visible") -and ($j.state -eq "unlocked") } else { ([double]$j.mark -gt 0.95) -and ($j.bodyVis -eq "hidden") -and ($j.state -eq "locked") }
        $pass = $ready -and ($j.overflowX -le 1) -and ($j.hostBg -eq "rgb(0, 0, 0)") -and ($j.ringBg -match "conic-gradient") -and ($j.svgDisplay -eq "block") -and ([Math]::Abs($j.hostW - $j.hostH) -lt 1) -and ([Math]::Abs($j.ringW - $j.ringH) -lt 1) -and ($j.hostW -le $j.ringW) -and ($j.hostW -ge ($j.ringW - 10)) -and ($j.ringText -eq "") -and ($j.label.Length -gt 5) -and $eyeOk
        if (-not $pass) { $bad++ }
        $checks += ("{0}  eye[{1} {2}]  {3}  ring={4}x{5} host={6}x{7} bg={8} mark={9} body={10} overflowX={11} label='{12}'" -f $(if($pass){"ok  "}else{"FAIL"}), $z.n, $th, $st, [Math]::Round($j.ringW), [Math]::Round($j.ringH), [Math]::Round($j.hostW), [Math]::Round($j.hostH), $j.hostBg, $j.mark, $j.bodyVis, $j.overflowX, $j.label)
      }
      # Storage Saver active layout in the same width/theme
      Invoke-RestMethod -Uri "$Base/__state?set=full&fresh=120" -TimeoutSec 5 | Out-Null
      Send-Cdp "Page.navigate" @{ url = "$Base/?shot=1&tab=node&sub=storage&theme=$th&_t=$([DateTime]::Now.Ticks)" } | Out-Null
      Wait-Expr "window.__z0 && __z0.S.history && document.querySelector('[data-storage-saver]')" 15 | Out-Null
      Eval $activePrep | Out-Null
      Start-Sleep -Milliseconds 350
      $js2 = @'
JSON.stringify((function(){
  var c=document.querySelector('[data-storage-saver]');
  var r=c?c.getBoundingClientRect():null;
  return {w:window.innerWidth, sw:document.documentElement.scrollWidth, state:c?c.getAttribute('data-saver-state'):null, cw:r?r.width:0, overflowX:document.documentElement.scrollWidth-window.innerWidth};
})())
'@
      $j2 = (Eval $js2) | ConvertFrom-Json
      $pass2 = ($j2.state -eq "active") -and ($j2.overflowX -le 1) -and ($j2.cw -le $j2.w)
      if (-not $pass2) { $bad++ }
      $checks += ("{0}  storage[{1} {2}]  state={3} cardW={4} overflowX={5}" -f $(if($pass2){"ok  "}else{"FAIL"}), $z.n, $th, $j2.state, [Math]::Round($j2.cw), $j2.overflowX)
    }
  }
  $checks += ("layout checks: {0} total, {1} failed" -f $checks.Count, $bad)
  $checks | Set-Content -Encoding UTF8 (Join-Path $outPath "layout-checks.txt")
  Write-Output $checks[-1]

  # ---- short local animation preview: capture frames of the real integrated ring transition
  Invoke-RestMethod -Uri "$Base/__state?set=locked&fresh=120" -TimeoutSec 5 | Out-Null
  Send-Cdp "Emulation.setDeviceMetricsOverride" @{ width = 1280; height = 800; deviceScaleFactor = 1; mobile = $false } | Out-Null
  Send-Cdp "Page.navigate" @{ url = "$Base/?shot=1&tab=overview&theme=dark&_t=$([DateTime]::Now.Ticks)" } | Out-Null
  Wait-Expr "window.__z0 && __z0.walletEyeDebug && __z0.walletEyeDebug().shown === 'locked' && document.querySelector('#view .hero-ring')" 15 | Out-Null
  Start-Sleep -Milliseconds 500
  $rect = (Eval "JSON.stringify(document.querySelector('#view .hero-ring').getBoundingClientRect())") | ConvertFrom-Json
  $clip = @{ x = [Math]::Max(0, [Math]::Round($rect.x) - 12); y = [Math]::Max(0, [Math]::Round($rect.y) - 12); width = [Math]::Round($rect.width) + 24; height = [Math]::Round($rect.height) + 24; scale = 2 }
  $clipJson = $clip | ConvertTo-Json -Compress
  $frameFiles = @()
  $idx = 0
  function Save-Frame([string]$tag) {
    $script:idx++
    $b64 = Shot $clipJson
    $fn = "frame_{0:d2}_{1}.png" -f $script:idx, $tag
    $fp = Join-Path $framesDir $fn
    [System.IO.File]::WriteAllBytes($fp, [Convert]::FromBase64String($b64))
    return $fn
  }
  $frameFiles += Save-Frame "closed"
  Start-Sleep -Milliseconds 120
  $frameFiles += Save-Frame "closed2"
  # Trigger a real unlock transition (locked -> full) without touching any wallet: fixture status only.
  Eval "(function(){ fetch('/__state?set=full&fresh=120').then(function(){ __z0.refreshStatus(true); }); return 1; })()" | Out-Null
  for ($k = 0; $k -lt 11; $k++) {
    Start-Sleep -Milliseconds 35
    $frameFiles += Save-Frame "opening"
  }
  Start-Sleep -Milliseconds 500
  $frameFiles += Save-Frame "open"
  Start-Sleep -Milliseconds 350
  $frameFiles += Save-Frame "open2"
  # Trigger a real lock transition
  Eval "(function(){ fetch('/__state?set=locked&fresh=120').then(function(){ __z0.refreshStatus(true); }); return 1; })()" | Out-Null
  for ($k = 0; $k -lt 8; $k++) {
    Start-Sleep -Milliseconds 35
    $frameFiles += Save-Frame "closing"
  }
  Start-Sleep -Milliseconds 400
  $frameFiles += Save-Frame "closed3"
  $uniq = ($frameFiles | ForEach-Object { (Get-FileHash -Algorithm SHA256 (Join-Path $framesDir $_)).Hash } | Select-Object -Unique).Count
  $preview = @"
<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Gabara wallet eye transition — local preview</title>
<style>body{margin:0;background:#070b14;color:#e9effc;font:14px system-ui,sans-serif;display:flex;flex-direction:column;align-items:center;gap:14px;padding:24px}img{width:232px;height:232px;image-rendering:auto;border-radius:12px;background:#000}small{color:#8a9bb8}</style></head>
<body><h1 style="font-size:16px;margin:0">Gabara wallet eye — transition preview</h1>
<img id="f" alt="Captured frames of the wallet eye opening and closing">
<div><button id="replay">Replay</button> <button id="pause">Pause</button></div>
<small>Local preview of captured frames from the fixture dashboard (no wallet data). Not shipped in the APK.</small>
<script>
var frames = $(($frameFiles | ConvertTo-Json -Compress));
var delays = frames.map(function(n){ return n.indexOf('opening')>=0 || n.indexOf('closing')>=0 ? 55 : 420; });
var i = 0, timer = null, paused = false;
function show(){ document.getElementById('f').src = 'eye-frames/' + frames[i]; }
function next(){ if(paused) return; i = (i + 1) % frames.length; show(); timer = setTimeout(next, delays[i]); }
function replay(){ clearTimeout(timer); i = 0; paused = false; show(); timer = setTimeout(next, delays[0]); }
document.getElementById('replay').onclick = replay;
document.getElementById('pause').onclick = function(){ paused = !paused; this.textContent = paused ? 'Resume' : 'Pause'; if(!paused) next(); };
replay();
</script></body></html>
"@
  [System.IO.File]::WriteAllText((Join-Path $outPath "eye-transition-preview.html"), $preview, [System.Text.Encoding]::UTF8)
  Write-Output ("animation preview frames: {0} ({1} distinct) -> eye-transition-preview.html" -f $frameFiles.Count, $uniq)
  if ($bad -gt 0) { exit 3 }
} finally {
  try { if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue } } catch { }
  try { Remove-Item -Recurse -Force $prof -ErrorAction SilentlyContinue } catch { }
}
