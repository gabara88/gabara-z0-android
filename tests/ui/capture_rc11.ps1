param(
  [string]$OutDir = "screenshots\v2.2.0-rc11",
  [int]$Port = 9336,
  [string]$Base = "http://127.0.0.1:18120",
  [string]$Chrome = "C:\Program Files\Google\Chrome\Application\chrome.exe"
)
# rc11 screenshots + layout checks: Storage Saver five states, permanent ON/OFF switch, mobile
# Settings navigation list, first-install wizard, icon geometry preview. Runs against the fixture
# server (tests/ui/fixture_server.exe, fictitious demo data only) - nothing touches a real device.
$ErrorActionPreference = "Stop"
$root = (Get-Location).Path
$outPath = Join-Path $root $OutDir
New-Item -ItemType Directory -Force -Path $outPath | Out-Null
$iconPreview = ([Uri](Join-Path $root "tests\ui\icon_preview.html")).AbsoluteUri

$openDetails = "(function(){var d=document.querySelector('details.saver-details'); if(d){d.open=true;}})()"
$ovWait = "window.__z0 && __z0.S.status && __z0.S.status.storage_saver && document.getElementById('view') && document.getElementById('view').innerText.length > 300"
function StorageWait([string]$state) { return "window.__z0 && document.querySelector('#view [data-storage-saver]') && document.querySelector('#view [data-storage-saver]').getAttribute('data-saver-state') === '$state' && !!document.querySelector('#view [data-saver-switch]')" }
$pruneWait = "window.__z0 && document.querySelector('#view [data-storage-saver]') && !!document.querySelector('#view [data-saver-switch]')"
$setStorWait = "window.__z0 && document.querySelector('#view [data-saver-switch-card]') && document.querySelector('#view [data-saver-switch]') && /Storage Settings/.test(document.getElementById('view').innerText)"
$navWait = "window.__z0 && document.querySelector('#view .subtabs.settings-nav') && document.querySelectorAll('#view .subtabs.settings-nav .subtab').length >= 10"
$wizWait = "window.__z0 && document.querySelector('#overlay .wiz-modal') && !!document.getElementById('wizStartBtn')"
$wizStep2 = "document.querySelector('#overlay .wiz-modal') && /Step 2 of 5/i.test(document.querySelector('#overlay .wiz-modal').innerText)"
$wizClickNext = "(function(){var b=document.getElementById('wizStartBtn'); if(b){b.click();} return !!b;})()"

# name, state(set), sv(saver), tab, sub, theme, w, h, dpr, mode(full|viewport), wait, prep
$shots = @(
  @{ n = "01-overview-active-desktop-dark"; st = "full"; sv = "active"; tab = "overview"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = $ovWait },
  @{ n = "02-overview-active-desktop-light"; st = "full"; sv = "active"; tab = "overview"; sub = ""; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = $ovWait },
  @{ n = "03-overview-active-tablet-landscape-dark"; st = "full"; sv = "active"; tab = "overview"; sub = ""; th = "dark"; w = 1280; h = 800; dpr = 1; mode = "full"; wait = $ovWait },
  @{ n = "04-overview-active-phone-portrait-dark"; st = "full"; sv = "active"; tab = "overview"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $ovWait },
  @{ n = "05-storage-active-desktop-dark"; st = "full"; sv = "active"; tab = "node"; sub = "storage"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = (StorageWait "active") },
  @{ n = "06-storage-active-desktop-light"; st = "full"; sv = "active"; tab = "node"; sub = "storage"; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = (StorageWait "active") },
  @{ n = "07-storage-waiting-desktop-dark"; st = "full"; sv = "waiting"; tab = "node"; sub = "storage"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = (StorageWait "waiting") },
  @{ n = "08-storage-pending-desktop-dark"; st = "full"; sv = "pending"; tab = "node"; sub = "storage"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = (StorageWait "pending") },
  @{ n = "09-storage-error-desktop-dark"; st = "full"; sv = "error"; tab = "node"; sub = "storage"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = (StorageWait "error") },
  @{ n = "10-storage-disabled-user-desktop-dark"; st = "full"; sv = "disabled-user"; tab = "node"; sub = "storage"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = (StorageWait "disabled") },
  @{ n = "11-storage-off-existing-desktop-light"; st = "full"; sv = "base"; tab = "node"; sub = "storage"; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = (StorageWait "disabled") },
  @{ n = "12-storage-active-phone-portrait-dark"; st = "full"; sv = "active"; tab = "node"; sub = "storage"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "full"; wait = (StorageWait "active") },
  @{ n = "13-storage-waiting-phone-portrait-light"; st = "full"; sv = "waiting"; tab = "node"; sub = "storage"; th = "light"; w = 390; h = 844; dpr = 2; mode = "full"; wait = (StorageWait "waiting") },
  @{ n = "14-storage-active-tablet-portrait-dark"; st = "full"; sv = "active"; tab = "node"; sub = "storage"; th = "dark"; w = 800; h = 1280; dpr = 1; mode = "full"; wait = (StorageWait "active") },
  @{ n = "15-storage-waiting-tablet-portrait-light"; st = "full"; sv = "waiting"; tab = "node"; sub = "storage"; th = "light"; w = 800; h = 1280; dpr = 1; mode = "full"; wait = (StorageWait "waiting") },
  @{ n = "16-storage-switch-confirm-phone-dark"; st = "full"; sv = "disabled-user"; tab = "node"; sub = "storage"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = (StorageWait "disabled"); prep = "(function(){var b=document.getElementById('saverSwitch'); if(b){b.click();} return !!b;})()"; prepWait = "!!document.querySelector('#cfYes')" },
  @{ n = "17-pruning-active-desktop-dark"; st = "full"; sv = "active"; tab = "node"; sub = "pruning"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = $pruneWait; prep = $openDetails; prepWait = "document.querySelector('details.saver-details') && document.querySelector('details.saver-details').open" },
  @{ n = "18-pruning-active-phone-portrait-light"; st = "full"; sv = "active"; tab = "node"; sub = "pruning"; th = "light"; w = 390; h = 844; dpr = 2; mode = "full"; wait = $pruneWait; prep = $openDetails; prepWait = "document.querySelector('details.saver-details') && document.querySelector('details.saver-details').open" },
  @{ n = "19-settings-storage-desktop-dark"; st = "full"; sv = "active"; tab = "settings"; sub = "storage"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = $setStorWait },
  @{ n = "20-settings-storage-desktop-light"; st = "full"; sv = "active"; tab = "settings"; sub = "storage"; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = $setStorWait },
  @{ n = "21-settings-storage-tablet-portrait-dark"; st = "full"; sv = "active"; tab = "settings"; sub = "storage"; th = "dark"; w = 800; h = 1280; dpr = 1; mode = "full"; wait = $setStorWait },
  @{ n = "22-settings-storage-phone-portrait-dark"; st = "full"; sv = "active"; tab = "settings"; sub = "storage"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "full"; wait = $setStorWait },
  @{ n = "23-settings-nav-mobile-390-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "wallet"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "full"; wait = $navWait },
  @{ n = "24-settings-nav-mobile-390-light"; st = "full"; sv = "base"; tab = "settings"; sub = "wallet"; th = "light"; w = 390; h = 844; dpr = 2; mode = "full"; wait = $navWait },
  @{ n = "25-settings-nav-mobile-360-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "wallet"; th = "dark"; w = 360; h = 640; dpr = 2; mode = "full"; wait = $navWait },
  @{ n = "26-settings-nav-tablet-landscape-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "wallet"; th = "dark"; w = 1280; h = 800; dpr = 1; mode = "full"; wait = $navWait },
  @{ n = "27-settings-nav-desktop-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "wallet"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = $navWait },
  @{ n = "28-wizard-fresh-welcome-desktop-dark"; st = "fresh"; sv = "waiting"; tab = "overview"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $wizWait },
  @{ n = "29-wizard-fresh-welcome-phone-dark"; st = "fresh"; sv = "waiting"; tab = "overview"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $wizWait },
  @{ n = "30-wizard-fresh-welcome-phone-light"; st = "fresh"; sv = "waiting"; tab = "overview"; sub = ""; th = "light"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $wizWait },
  @{ n = "31-wizard-fresh-step2-phone-dark"; st = "fresh"; sv = "waiting"; tab = "overview"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $wizWait; prep = $wizClickNext; prepWait = $wizStep2 },
  @{ n = "32-wizard-fresh-step2-desktop-light"; st = "fresh"; sv = "waiting"; tab = "overview"; sub = ""; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = "window.__z0 && document.querySelector('#overlay .wiz-modal') && /Step [12] of 5/i.test(document.querySelector('#overlay .wiz-modal').innerText)"; prep = $wizClickNext; prepWait = $wizStep2 },
  @{ n = "33-overview-waiting-sync-phone-dark"; st = "full"; sv = "waiting"; tab = "overview"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $ovWait }
)

$prof = Join-Path $env:TEMP ("z0-cdp-rc11-" + [guid]::NewGuid().ToString("N"))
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
  function Set-State([string]$set, [string]$sv) {
    Invoke-RestMethod -Uri "$Base/__state?set=$set&saver=$sv&fresh=120" -TimeoutSec 5 | Out-Null
  }
  function Set-Viewport([int]$w, [int]$h, [int]$dpr) {
    Send-Cdp "Emulation.setDeviceMetricsOverride" @{ width = $w; height = $h; deviceScaleFactor = $dpr; mobile = ($w -lt 1024) } | Out-Null
  }
  function Go([string]$url, [string]$wait, [int]$secs) {
    Send-Cdp "Page.navigate" @{ url = $url } | Out-Null
    return (Wait-Expr $wait $secs)
  }
  Send-Cdp "Page.enable" $null | Out-Null
  Send-Cdp "Runtime.enable" $null | Out-Null

  # ============================ screenshots ============================
  $results = @()
  foreach ($s in $shots) {
    Set-State $s.st $s.sv
    Set-Viewport $s.w $s.h $s.dpr
    $url = "$Base/?shot=1&tab=$($s.tab)&sub=$($s.sub)&theme=$($s.th)&_t=$([DateTime]::Now.Ticks)"
    $ready = Go $url $s.wait 18
    Start-Sleep -Milliseconds 600
    if ($s.ContainsKey("prep")) {
      Eval $s.prep | Out-Null
      if ($s.ContainsKey("prepWait")) { Wait-Expr $s.prepWait 5 | Out-Null }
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

  # ============================ layout checks ============================
  $script:checks = @()
  $script:bad = 0
  function Add-Check([string]$text, [bool]$pass) {
    if (-not $pass) { $script:bad++ }
    $tag = if ($pass) { "ok  " } else { "FAIL" }
    $script:checks += ("{0}  {1}" -f $tag, $text)
  }

  # ---- A. Settings navigation list: phone (vertical, aligned, >=44 px rows, consistent icons) vs
  #         tablet/desktop (existing horizontal pill row preserved)
  $navJs = @'
JSON.stringify((function(){
  var nav=document.querySelector('#view .subtabs.settings-nav');
  if(!nav) return {ok:false};
  var tabs=[].slice.call(nav.querySelectorAll('.subtab'));
  var nr=nav.getBoundingClientRect();
  var rects=tabs.map(function(t){var r=t.getBoundingClientRect(); var ic=t.querySelector('.ic'); var ir=ic?ic.getBoundingClientRect():null; return {x:Math.round(r.x), y:Math.round(r.y), w:Math.round(r.width), h:Math.round(r.height), iw:ir?Math.round(ir.width):0, ih:ir?Math.round(ir.height):0, dx:ir?Math.round(ir.x-r.x):0, on:t.classList.contains('on')};});
  return {ok:true, w:window.innerWidth, sw:document.documentElement.scrollWidth, navX:Math.round(nr.x), navW:Math.round(nr.width), navR:Math.round(nr.right), n:tabs.length, active:!!document.querySelector('#view .subtabs.settings-nav .subtab.on'), rects:rects};
})())
'@
  $navSizes = @(
    @{ n = "phone-360x640"; w = 360; h = 640; dpr = 2 },
    @{ n = "phone-390x844"; w = 390; h = 844; dpr = 2 },
    @{ n = "phone-412x915"; w = 412; h = 915; dpr = 2 },
    @{ n = "phone-landscape-812x375"; w = 812; h = 375; dpr = 2 },
    @{ n = "tablet-portrait-800x1280"; w = 800; h = 1280; dpr = 1 },
    @{ n = "tablet-landscape-1280x800"; w = 1280; h = 800; dpr = 1 },
    @{ n = "desktop-1440x1000"; w = 1440; h = 1000; dpr = 1 }
  )
  foreach ($z in $navSizes) {
    foreach ($th in @("dark", "light")) {
      Set-State "full" "base"
      Set-Viewport $z.w $z.h $z.dpr
      $ready = Go "$Base/?shot=1&tab=settings&sub=wallet&theme=$th&_t=$([DateTime]::Now.Ticks)" $navWait 15
      Start-Sleep -Milliseconds 250
      $j = (Eval $navJs) | ConvertFrom-Json
      if (-not $j -or -not $j.ok) { Add-Check "settings-nav[$($z.n) $th]  nav missing ready=$ready" $false; continue }
      $ov = [int]$j.sw - [int]$j.w
      $tabs = @($j.rects)
      $mobile = $z.w -lt 1024
      $rs = @()
      $pass = $ready -and ($ov -le 1) -and ($j.n -ge 13) -and ($j.navR -le ($j.w + 1)) -and $j.active
      if ($mobile) {
        # vertical list: every row full width, equal left edge, >=44 px tall, one per line, icon 19 px
        $xs = @($tabs | ForEach-Object { $_.x }); $tws = @($tabs | ForEach-Object { $_.w }); $hs = @($tabs | ForEach-Object { $_.h })
        $ys = @($tabs | ForEach-Object { $_.y })
        $minW = ($tws | Measure-Object -Minimum).Minimum; $maxW = ($tws | Measure-Object -Maximum).Maximum
        $minH = ($hs | Measure-Object -Minimum).Minimum
        $minX = ($xs | Measure-Object -Minimum).Minimum; $maxX = ($xs | Measure-Object -Maximum).Maximum
        $rowOk = $true; for ($i = 1; $i -lt $ys.Count; $i++) { if ($ys[$i] -le $ys[$i - 1]) { $rowOk = $false } }
        $iconOk = $true; foreach ($t in $tabs) { if ($t.iw -ne 19 -or $t.ih -ne 19) { $iconOk = $false } }
        $fullW = ($minW -ge ($j.navW - 16)) -and ([Math]::Abs($maxW - $minW) -le 1)
        $pass = $pass -and $fullW -and ($minH -ge 44) -and ([Math]::Abs($maxX - $minX) -le 1) -and $rowOk -and $iconOk
        $rs += ("mode=list rows={0} rowW={1}..{2} minH={3} sameX={4} onePerRow={5} icon19={6}" -f $j.n, $minW, $maxW, $minH, ([Math]::Abs($maxX - $minX) -le 1), $rowOk, $iconOk)
      } else {
        # tablet landscape/desktop: existing horizontal pill flow (flex-wrap); every visual row has
        # strictly increasing x, the first row has several tabs and no tab is a full-width list row
        $sorted = @($tabs | Sort-Object @{Expression={$_.y}}, @{Expression={$_.x}})
        $rows = @(); $curRow = @(); $lastY = $null
        foreach ($tb in $sorted) {
          if ($null -eq $lastY) { $curRow = @($tb); $lastY = $tb.y }
          elseif ([Math]::Abs($tb.y - $lastY) -le 2) { $curRow += $tb }
          else { $rows += ,@($curRow); $curRow = @($tb); $lastY = $tb.y }
        }
        if ($curRow.Count -gt 0) { $rows += ,@($curRow) }
        $rowsOk = $true; foreach ($row in $rows) { for ($i = 1; $i -lt $row.Count; $i++) { if ($row[$i].x -le $row[$i - 1].x) { $rowsOk = $false } } }
        $firstRowN = if ($rows.Count -gt 0) { $rows[0].Count } else { 0 }
        $maxTabW = ($tabs | ForEach-Object { $_.w } | Measure-Object -Maximum).Maximum
        $pills = ($firstRowN -ge 2) -and $rowsOk -and ([double]$maxTabW -lt ([double]$j.navW * 0.9))
        $pass = $pass -and $pills
        $rs += ("mode=pill-wrap rows={0} firstRowTabs={1} rowXIncreasing={2} maxTabW={3}" -f $rows.Count, $firstRowN, $rowsOk, $maxTabW)
      }
      Add-Check ("settings-nav[{0} {1}]  ready={2}  overflowX={3}  navW={4}  {5}" -f $z.n, $th, $ready, $ov, $j.navW, ($rs -join " ")) $pass
      if ($mobile) {
        # the last row must be scrollable to sit clear of the fixed bottom navigation bar
        $rj = (Eval "JSON.stringify((function(){var ts=document.querySelectorAll('#view .subtabs.settings-nav .subtab'); var last=ts[ts.length-1]; var bn=document.getElementById('bottomNav'); var lr=last.getBoundingClientRect(); var br=bn.getBoundingClientRect(); var docBottom=lr.bottom+window.scrollY, maxScroll=document.documentElement.scrollHeight-window.innerHeight; var need=docBottom-br.top; window.scrollTo(0, Math.max(0, need)); var lr2=last.getBoundingClientRect(), br2=bn.getBoundingClientRect(); return {docBottom:Math.round(docBottom), maxScroll:Math.round(maxScroll), need:Math.round(need), sy:Math.round(window.scrollY), lastBottom:Math.round(lr2.bottom), lastTop:Math.round(lr2.top), navTop:Math.round(br2.top), visible: lr2.top>=0 && lr2.bottom<=br2.top+1 && lr2.bottom>0};})())") | ConvertFrom-Json
        $reach = $rj -and $rj.visible
        Add-Check ("settings-nav[{0} {1}]  last row scrolls clear of bottom nav: lastBottom={2} navTop={3} scrollY={4} maxScroll={5} need={6}" -f $z.n, $th, $(if ($rj) { $rj.lastBottom } else { "null" }), $(if ($rj) { $rj.navTop } else { "null" }), $(if ($rj) { $rj.sy } else { "null" }), $(if ($rj) { $rj.maxScroll } else { "null" }), $(if ($rj) { $rj.need } else { "null" })) $reach
      }
    }
  }

  # ---- B. Storage Saver card: states, dot colours, measured-vs-theoretical wording, switch touch target
  $saverJs = @'
JSON.stringify((function(){
  var c=document.querySelector('#view [data-storage-saver]');
  var sw=document.querySelector('#view [data-saver-switch]');
  if(!c) return {ok:false};
  var r=c.getBoundingClientRect();
  var q=function(sel){var e=c.querySelector(sel); return e?e.innerText.trim():'';};
  var chipEl=c.querySelector('[data-saver-status]');
  var dotEl=c.querySelector('[data-saver-dot]');
  var dot=dotEl?dotEl.textContent.trim():'';
  var cps=Array.from(dot).map(function(ch){return ch.codePointAt(0).toString(16).toUpperCase();}).join('+');
  var swr=sw?sw.getBoundingClientRect():null;
  var pb=sw?getComputedStyle(sw,'::before'):null;
  var it=0,ib=0,il=0,ir=0;
  if(pb && pb.content && pb.content!=='none'){ it=parseFloat(pb.top)||0; ib=parseFloat(pb.bottom)||0; il=parseFloat(pb.left)||0; ir=parseFloat(pb.right)||0; }
  var par=function(sel){var e=c.querySelector(sel); return e&&e.parentElement?e.parentElement.innerText.trim():'';};
  return {ok:true, w:window.innerWidth, sw:document.documentElement.scrollWidth, state:c.getAttribute('data-saver-state'), sub:c.getAttribute('data-saver-sub'),
    cardW:r.width, chip:chipEl?chipEl.innerText.trim():'', chipCp:cps, growth:q('[data-saver-growth]'), lifespan:q('[data-saver-lifespan]'),
    growthAll:par('[data-saver-growth]').replace(/\s+/g,' '), lifeAll:par('[data-saver-lifespan]').replace(/\s+/g,' '), optAll:par('[data-saver-opt]').replace(/\s+/g,' '),
    explain:q('[data-saver-explain]'), free:q('[data-saver-free]'), size:q('[data-saver-size]'), reclaimed:q('[data-saver-reclaimed]'),
    cache:q('[data-saver-cache]'), metric:q('[data-saver-status-metric]'), logged:q('[data-saver-logged]'), logical:q('[data-saver-logical]'), opt:q('[data-saver-opt]'),
    swAria:sw?sw.getAttribute('aria-checked'):null, swW:swr?swr.width:0, swH:swr?swr.height:0, hitW:swr?swr.width-il-ir:0, hitH:swr?swr.height-it-ib:0,
    swCount:document.querySelectorAll('#view [data-saver-switch]').length, labels:c.innerText, viewText:document.getElementById('view').innerText};
})())
'@
  $dotCode = @{ active = "1F7E2"; waiting = "1F535"; pending = "1F7E1"; error = "1F534"; disabled = "26AA" }
  $chipRe = @{ active = "Active"; waiting = "Waiting for initial sync"; pending = "Activation pending"; error = "Error"; disabled = "Disabled" }
  function Test-Saver([string]$tag, [int]$w, [int]$h, [int]$dpr, [string]$th, [string]$sv, [string]$expect, [string]$extra) {
    Set-State "full" $sv
    Set-Viewport $w $h $dpr
    $ready = Go "$Base/?shot=1&tab=node&sub=storage&theme=$th&_t=$([DateTime]::Now.Ticks)" (StorageWait $expect) 15
    Start-Sleep -Milliseconds 250
    $j = (Eval $saverJs) | ConvertFrom-Json
    if (-not $j -or -not $j.ok) { Add-Check "saver[$tag]  card missing ready=$ready" $false; return }
    $ov = [int]$j.sw - [int]$j.w
    $dotOk = ($j.chipCp -eq $dotCode[$expect])
    $chipOk = ($j.chip -match $chipRe[$expect])
    $touchOk = ([double]$j.hitH -ge 44) -and ([double]$j.hitW -ge 44)
    $pass = $ready -and ($ov -le 1) -and ($j.state -eq $expect) -and ([double]$j.cardW -le ([double]$j.w + 1)) -and ($j.swCount -eq 1) -and $dotOk -and $chipOk -and $touchOk
    if ($extra -eq "active") {
      $pass = $pass -and ($j.swAria -eq "true") -and ($j.growth -match "/day") -and ($j.growthAll -match "measured physical") -and ($j.growthAll -notmatch "Calculating") -and ($j.growthAll -notmatch "model") -and ($j.lifespan -match "[0-9]") -and ($j.lifespan -match "days|Not growing") -and ($j.lifeAll -match "measured physical") -and ($j.free.Length -gt 0) -and ($j.size.Length -gt 0) -and ($j.reclaimed.Length -gt 0) -and ($j.cache -match "256 MiB") -and ($j.logged.Length -gt 0) -and ($j.logical.Length -gt 0) -and ($j.optAll -match "Projection|model|Measured|estimate|not measured") -and ($j.labels -match "Available storage") -and ($j.labels -match "Physical blockchain size") -and ($j.labels -match "Actual space reclaimed") -and ($j.labels -match "Measured daily growth") -and ($j.labels -match "Estimated remaining lifespan") -and ($j.labels -match "Storage Saver status")
    } elseif ($extra -eq "waiting") {
      $pass = $pass -and ($j.swAria -eq "true") -and ($j.growth -match "Calculating after synchronisation") -and ($j.lifespan -match "Calculating after synchronisation") -and ($j.growth -notmatch "[0-9.]+ (GB|MB)/day") -and ($j.lifespan -notmatch "[0-9.]+ days") -and ($j.viewText -notmatch "6\.5 GB")
    } elseif ($extra -eq "pending") {
      $pass = $pass -and ($j.swAria -eq "true") -and ($j.growth -notmatch "Calculating") -and ($j.explain -match "graceful")
    } elseif ($extra -eq "error") {
      $pass = $pass -and ($j.explain -match "could not be applied") -and ($j.explain -match "z0d\.json")
    } elseif ($extra -eq "disabled-user") {
      $pass = $pass -and ($j.swAria -eq "false") -and ($j.explain -match "is disabled\.")
    } elseif ($extra -eq "disabled-base") {
      $pass = $pass -and ($j.swAria -eq "false")
    }
    Add-Check ("saver[{0}]  ready={1}  state={2}/{3}  chip='{4}'  dot={5}  overflowX={6}  cardW={7}  growth='{8}'  life='{9}'  switchOn={10} hit={11}x{12} (sw {13}x{14})" -f $tag, $ready, $j.state, $expect, $j.chip, $j.chipCp, $ov, [Math]::Round([double]$j.cardW), $j.growth.Replace("`n", " "), $j.lifespan.Replace("`n", " "), $j.swAria, [Math]::Round([double]$j.hitW), [Math]::Round([double]$j.hitH), [Math]::Round([double]$j.swW), [Math]::Round([double]$j.swH)) $pass
  }
  $saverSizes = @(
    @{ n = "phone-360x640"; w = 360; h = 640; dpr = 2 },
    @{ n = "phone-390x844"; w = 390; h = 844; dpr = 2 },
    @{ n = "phone-landscape-812x375"; w = 812; h = 375; dpr = 2 },
    @{ n = "tablet-portrait-800x1280"; w = 800; h = 1280; dpr = 1 },
    @{ n = "tablet-landscape-1280x800"; w = 1280; h = 800; dpr = 1 },
    @{ n = "desktop-1440x1000"; w = 1440; h = 1000; dpr = 1 }
  )
  foreach ($z in $saverSizes) {
    Test-Saver ("{0} dark active" -f $z.n) $z.w $z.h $z.dpr "dark" "active" "active" "active"
    Test-Saver ("{0} dark waiting" -f $z.n) $z.w $z.h $z.dpr "dark" "waiting" "waiting" "waiting"
  }
  Test-Saver "phone-390x844 light active" 390 844 2 "light" "active" "active" "active"
  Test-Saver "phone-390x844 light waiting" 390 844 2 "light" "waiting" "waiting" "waiting"
  Test-Saver "desktop light active" 1440 1000 1 "light" "active" "active" "active"
  Test-Saver "desktop dark pending" 1440 1000 1 "dark" "pending" "pending" "pending"
  Test-Saver "desktop dark error" 1440 1000 1 "dark" "error" "error" "error"
  Test-Saver "desktop dark disabled-user" 1440 1000 1 "dark" "disabled-user" "disabled" "disabled-user"
  Test-Saver "desktop dark disabled-base" 1440 1000 1 "dark" "base" "disabled" "disabled-base"
  Test-Saver "phone-390x844 dark pending" 390 844 2 "dark" "pending" "pending" "pending"
  Test-Saver "phone-390x844 dark error" 390 844 2 "dark" "error" "error" "error"
  Test-Saver "phone-390x844 dark disabled-user" 390 844 2 "dark" "disabled-user" "disabled" "disabled-user"

  # ---- C. First-install wizard: survives status polls without rebuilding its DOM node or losing
  #         the step; progress saved in the z0wiz cookie; no duplicate modals/overlays
  Set-State "fresh" "waiting"
  Set-Viewport 390 844 2
  Eval "document.cookie='z0wiz=; expires=Thu, 01 Jan 1970 00:00:00 GMT; path=/'; 1" | Out-Null
  $wReady = Go "$Base/?shot=1&tab=overview&theme=dark&_t=$([DateTime]::Now.Ticks)" $wizWait 18
  Eval "(function(){ window.__capWiz=document.querySelector('.wiz-modal'); window.__capOv=document.getElementById('overlay'); window.__capPolls=0; var of=window.fetch; window.fetch=function(){ window.__capPolls++; return of.apply(this, arguments); }; return 1; })()" | Out-Null
  Eval "(function(){var b=document.getElementById('wizStartBtn'); if(b){b.click();} return !!b;})()" | Out-Null
  $wStepOk = Wait-Expr $wizStep2 5
  Start-Sleep -Milliseconds 6500
  $wJs = @'
JSON.stringify((function(){
  var m=document.querySelector('.wiz-modal');
  var ck=(document.cookie.split('; ').filter(function(x){return x.indexOf('z0wiz=')===0;})[0]||'').slice(6);
  var wc=null; try{ wc=JSON.parse(decodeURIComponent(ck)); }catch(e){}
  return {step:__z0.S.wizard.step, n:document.querySelectorAll('.wiz-modal').length, ovs:document.querySelectorAll('.overlay').length,
    sameModal: !!m && m===window.__capWiz, sameOverlay: document.getElementById('overlay')===window.__capOv,
    stepText: m?m.innerText.substring(0,160):'', polls: window.__capPolls||0, cookie: wc, open: !!__z0.S.wizard.open};
})())
'@
  $wj = (Eval $wJs) | ConvertFrom-Json
  $wPass = $wReady -and $wStepOk -and ($wj.step -eq 1) -and ($wj.n -eq 1) -and ($wj.ovs -eq 1) -and $wj.sameModal -and $wj.sameOverlay -and ($wj.polls -ge 1) -and $wj.open -and ($wj.cookie -and ($wj.cookie.step -eq 1) -and ($wj.cookie.done -eq 0)) -and ($wj.stepText -match "Step 2 of 5")
  Add-Check ("wizard[phone dark fresh]  ready={0}  step1->{1}  modalCount={2}  overlayCount={3}  sameModalNode={4}  sameOverlayNode={5}  statusPollsSurvived={6}  cookieStep={7}  cookieDone={8}  stepText='{9}'" -f $wReady, $wj.step, $wj.n, $wj.ovs, $wj.sameModal, $wj.sameOverlay, $wj.polls, $(if ($wj.cookie) { $wj.cookie.step } else { "null" }), $(if ($wj.cookie) { $wj.cookie.done } else { "null" }), ($wj.stepText -replace "\s+", " ")) $wPass

  # ---- D. Storage Saver waiting state on a fresh install: the dashboard overview leads with the
  #         waiting status (not an error) while the initial sync runs
  Set-State "fresh" "waiting"
  Set-Viewport 390 844 2
  Eval "document.cookie='z0wiz=; expires=Thu, 01 Jan 1970 00:00:00 GMT; path=/'; 1" | Out-Null
  $ovReady = Go "$Base/?shot=1&tab=node&sub=storage&theme=dark&_t=$([DateTime]::Now.Ticks)" (StorageWait "waiting") 15
  Start-Sleep -Milliseconds 250
  $s2 = (Eval $saverJs) | ConvertFrom-Json
  $s2Pass = $ovReady -and $s2.ok -and ($s2.state -eq "waiting") -and ($s2.growth -match "Calculating after synchronisation") -and ($s2.swAria -eq "true") -and ($s2.explain -match "Waiting for initial sync")
  Add-Check ("fresh-install[phone dark]  ready={0}  state={1}  switchOn={2}  growth='{3}'" -f $ovReady, $(if ($s2) { $s2.state } else { "null" }), $(if ($s2) { $s2.swAria } else { "null" }), $(if ($s2 -and $s2.growth) { $s2.growth.Replace("`n", " ") } else { "" })) $s2Pass

  $script:checks += ("layout checks: {0} total, {1} failed" -f $script:checks.Count, $script:bad)
  $script:checks | Set-Content -Encoding UTF8 (Join-Path $outPath "layout-checks.txt")
  Write-Output $script:checks[-1]

  # ---- E. Launcher icon geometry preview (not a device screenshot; same vector paths as app/res)
  Set-Viewport 1240 430 1
  Send-Cdp "Page.navigate" @{ url = $iconPreview } | Out-Null
  Wait-Expr "document.readyState === 'complete' && document.querySelectorAll('.icon svg').length >= 7" 10 | Out-Null
  Start-Sleep -Milliseconds 300
  $ih = Eval "JSON.stringify({w: window.innerWidth, sw: document.documentElement.scrollWidth, sh: document.documentElement.scrollHeight})"
  $im = $ih | ConvertFrom-Json
  $ip = @{ format = "png"; clip = @{ x = 0; y = 0; width = [double]$im.w; height = [Math]::Min([double]$im.sh, 2000); scale = 1 }; captureBeyondViewport = $true }
  $ishot = Send-Cdp "Page.captureScreenshot" $ip
  $ifile = Join-Path $outPath "34-icon-adaptive-preview.png"
  [System.IO.File]::WriteAllBytes($ifile, [Convert]::FromBase64String($ishot.result.data))
  Write-Output ("34-icon-adaptive-preview  {0}x{1}  width={2}  file={3}KB" -f $im.w, $im.sh, $(if ($im.sw -gt ($im.w + 1)) { "OVERFLOW" } else { "ok" }), [Math]::Round((Get-Item $ifile).Length / 1024))
  if ($script:bad -gt 0) { exit 3 }
} finally {
  try { if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue } } catch { }
  try { Remove-Item -Recurse -Force $prof -ErrorAction SilentlyContinue } catch { }
}
