param(
  [string]$OutDir = "screenshots\v3.1.0",
  [int]$Port = 9340,
  [string]$Base = "http://127.0.0.1:18120",
  [string]$Chrome = "C:\Program Files\Google\Chrome\Application\chrome.exe",
  [string]$PublishDir = "",
  [string]$Only = ""
)
# v3.1.0 screen capture driver (README / docs screenshots + the owner's screen list).
# Drives headless Chrome over the DevTools protocol against the UI fixture server
# (tests/ui/fixture_server.exe, fictitious synthetic demo data only - nothing touches a device
# or a real wallet). Captures go to the local, git-ignored screenshots\ folder.
#
#   tests\ui\fixture_server.exe 18120          # in one terminal
#   powershell -NoProfile -ExecutionPolicy Bypass -File tests\ui\capture_v310.ps1
#   powershell -NoProfile -ExecutionPolicy Bypass -File tests\ui\capture_v310.ps1 -PublishDir docs\images\gabara
#
# With -PublishDir the curated README set is written from the same captures: PNG screenshots are
# copied, WebP images (attestations.webp) are re-encoded in the page via a canvas
# toDataURL('image/webp'). The supplied banner docs/images/gabara/gabara-android.png is not
# produced here; the animated docs/images/gabara/wallet-eye.gif (the Eclipse eye) is produced by
# tests/ui/capture_eye_gif.ps1 from the real dashboard eye component.
# -Only <regex> captures just the matching shot names (e.g. -Only 'overview|wallet').
$ErrorActionPreference = "Stop"
$root = (Get-Location).Path
$outPath = if ([System.IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $root $OutDir }
New-Item -ItemType Directory -Force -Path $outPath | Out-Null
$pubPath = $null
if ($PublishDir) {
  $pubPath = if ([System.IO.Path]::IsPathRooted($PublishDir)) { $PublishDir } else { Join-Path $root $PublishDir }
  New-Item -ItemType Directory -Force -Path $pubPath | Out-Null
}

# ---- readiness expressions (one synchronisation vocabulary / v3.1.0 DOM) ----
$ovWait = "window.__z0 && __z0.S.bonds && __z0.S.history && __z0.S.history.points && document.getElementById('view').innerText.length > 300"
$walletWait = "window.__z0 && __z0.S.extra && __z0.S.extra.transfers && document.querySelectorAll('#view .tx-row').length >= 3"
$stakeOvWait = "window.__z0 && __z0.S.bonds && __z0.S.node && __z0.S.node.stake && document.querySelector('#view .donut')"
$bondsWait = "window.__z0 && document.querySelectorAll('#view .bond').length >= 1"
$voteWait = "window.__z0 && __z0.S.node && __z0.S.node.finality && document.getElementById('view').innerText.indexOf('Key Registration Schedule') >= 0"
$rewardsWait = "window.__z0 && __z0.S.extra && __z0.S.extra.transfers && document.getElementById('view').innerText.indexOf('Lifetime Recorded Staking Rewards') >= 0"
$miningWait = "window.__z0 && __z0.S.status && __z0.S.status.miner && document.getElementById('view').innerText.indexOf('Miner Process') >= 0 && document.getElementById('view').innerText.indexOf('Thermal Protection') >= 0"
$nodeWait = "window.__z0 && __z0.S.node && document.getElementById('view').innerText.indexOf('Synchronization') >= 0"
$resWait = "window.__z0 && __z0.S.history && document.getElementById('view').innerText.indexOf('Reliability') >= 0 && document.querySelectorAll('#view canvas, #view svg').length >= 1"
$svcWait = "window.__z0 && document.getElementById('view').innerText.indexOf('Processes') >= 0"
$devWait = "window.__z0 && document.getElementById('view').innerText.indexOf('Feature Compatibility') >= 0"
$walSecWait = "window.__z0 && document.getElementById('view').innerText.indexOf('Fresh Authentication') >= 0"
$accWait = "window.__z0 && document.getElementById('view').innerText.indexOf('Dashboard Access Token') >= 0 && document.getElementById('view').innerText.indexOf('Device Lock Protection') >= 0"
$appWait = "window.__z0 && document.getElementById('view').innerText.indexOf('Appearance') >= 0 && document.getElementById('view').innerText.indexOf('Accessibility') >= 0"
$updUnconfWait = "window.__z0 && document.getElementById('view').innerText.indexOf('Update source not configured.') >= 0"
$updPrep = "(async()=>{__z0.S.forms['upd.src']='https://github.com/gabara88/gabara-z0-android'; await saveUpdateSource(); await checkAppUpdate();})()"
$updWait = "window.__z0 && document.getElementById('view').innerText.indexOf('Release notes') >= 0"
$updUpToDateWait = "window.__z0 && document.getElementById('view').innerText.indexOf('3.0.3') >= 0 && document.getElementById('view').innerText.indexOf('Release notes') >= 0"
function StorageWait([string]$state) { return "window.__z0 && document.querySelector('#view [data-storage-saver]') && document.querySelector('#view [data-storage-saver]').getAttribute('data-saver-state') === '$state' && !!document.querySelector('#view [data-saver-switch]')" }
# clip: the Staking Daemon card (+8 px padding) for attestations.webp, in document coordinates
$daemonClip = "JSON.stringify((function(){var cs=Array.prototype.slice.call(document.querySelectorAll('#view .card')); for(var i=0;i<cs.length;i++){var h=cs[i].querySelector('h2'); if(h && h.textContent.trim()==='Staking Daemon'){var r=cs[i].getBoundingClientRect(); return {x:Math.round(r.left+window.scrollX-8), y:Math.round(r.top+window.scrollY-8), w:Math.round(r.width+16), h:Math.round(r.height+16)};}} return null;})())"

# name, state(set), sv(saver), extra /__state query, tab, sub, theme, w, h, dpr, mode(full|viewport),
# maxh (full-page clip cap), wait, prep, prepWait, clip, pub (published file name under PublishDir)
$shots = @(
  # ---------------- Overview ----------------
  @{ n = "01-overview-desktop-dark"; st = "full"; sv = "base"; tab = "overview"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $ovWait; pub = "overview.png" },
  @{ n = "02-overview-desktop-light"; st = "full"; sv = "base"; tab = "overview"; sub = ""; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $ovWait },
  @{ n = "03-overview-phone-dark"; st = "full"; sv = "base"; tab = "overview"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $ovWait },
  @{ n = "04-overview-tablet-landscape-dark"; st = "full"; sv = "base"; tab = "overview"; sub = ""; th = "dark"; w = 1280; h = 800; dpr = 1; mode = "viewport"; wait = $ovWait },
  # ---------------- Wallet ----------------
  @{ n = "05-wallet-desktop-dark"; st = "full"; sv = "base"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $walletWait; pub = "wallet.png" },
  @{ n = "06-wallet-desktop-light"; st = "full"; sv = "base"; tab = "wallet"; sub = ""; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $walletWait },
  @{ n = "07-wallet-phone-dark"; st = "full"; sv = "base"; tab = "wallet"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $walletWait },
  # ---------------- Staking & Voting ----------------
  @{ n = "08-staking-overview-desktop-dark"; st = "full"; sv = "base"; tab = "staking"; sub = "overview"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2600; wait = $stakeOvWait },
  @{ n = "09-staking-bonds-desktop-dark"; st = "full"; sv = "base"; tab = "staking"; sub = "bonds"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $bondsWait },
  @{ n = "10-staking-voting-desktop-dark"; st = "full"; sv = "base"; tab = "staking"; sub = "voting"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $voteWait; pub = "staking-voting.png" },
  @{ n = "11-staking-voting-desktop-light"; st = "full"; sv = "base"; tab = "staking"; sub = "voting"; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $voteWait },
  # the staking daemon stopped while the wallet is still unlocked for spending (daemon=0 fixture flag)
  @{ n = "12-staking-daemon-card"; st = "full"; sv = "base"; q = "daemon=0"; tab = "staking"; sub = "overview"; th = "dark"; w = 1440; h = 1000; dpr = 2; mode = "viewport"; wait = $stakeOvWait; clip = $daemonClip; pub = "attestations.webp" },
  # ---------------- Rewards ----------------
  @{ n = "13-rewards-desktop-dark"; st = "full"; sv = "base"; tab = "rewards"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2600; wait = $rewardsWait; pub = "rewards.png" },
  @{ n = "14-rewards-desktop-light"; st = "full"; sv = "base"; tab = "rewards"; sub = ""; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $rewardsWait },
  # ---------------- Mining ----------------
  @{ n = "15-mining-desktop-dark"; st = "mining"; sv = "base"; tab = "mining"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2600; wait = $miningWait; pub = "mining.png" },
  @{ n = "16-mining-desktop-light"; st = "mining"; sv = "base"; tab = "mining"; sub = ""; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $miningWait },
  # ---------------- Node & Storage ----------------
  @{ n = "17-node-storage-desktop-dark"; st = "full"; sv = "base"; tab = "node"; sub = "node"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2600; wait = $nodeWait; pub = "node-storage.png" },
  @{ n = "18-storage-saver-desktop-dark"; st = "full"; sv = "active"; tab = "node"; sub = "storage"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2600; wait = (StorageWait "active"); pub = "storage-saver.png" },
  @{ n = "19-storage-saver-desktop-light"; st = "full"; sv = "active"; tab = "node"; sub = "storage"; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2600; wait = (StorageWait "active") },
  @{ n = "20-storage-saver-waiting-desktop-dark"; st = "full"; sv = "waiting"; tab = "node"; sub = "storage"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2600; wait = (StorageWait "waiting") },
  @{ n = "21-storage-saver-phone-dark"; st = "full"; sv = "active"; tab = "node"; sub = "storage"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = (StorageWait "active"); pub = "phone-storage.png" },
  # ---------------- System ----------------
  @{ n = "22-system-resources-desktop-dark"; st = "full"; sv = "base"; tab = "system"; sub = "resources"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $resWait; pub = "system-resources.png" },
  @{ n = "23-system-services-desktop-dark"; st = "full"; sv = "base"; tab = "system"; sub = "services"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $svcWait; pub = "system-services.png" },
  @{ n = "24-system-services-phone-dark"; st = "full"; sv = "base"; tab = "system"; sub = "services"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $svcWait },
  @{ n = "25-system-device-tablet-dark"; st = "full"; sv = "base"; tab = "system"; sub = "device"; th = "dark"; w = 800; h = 1280; dpr = 1; mode = "viewport"; wait = $devWait; pub = "tablet-device.png" },
  # ---------------- Settings ----------------
  @{ n = "26-settings-wallet-security-desktop-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "wallet"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $walSecWait },
  @{ n = "27-settings-access-security-desktop-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "access"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $accWait; pub = "security.png" },
  @{ n = "28-settings-access-security-phone-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "access"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $accWait },
  @{ n = "29-settings-appearance-desktop-light"; st = "full"; sv = "base"; tab = "settings"; sub = "appearance"; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 1800; wait = $appWait; pub = "settings-appearance.png" },
  @{ n = "30-settings-appearance-desktop-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "appearance"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $appWait },
  @{ n = "31-settings-updates-available-desktop-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "updates"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $updUnconfWait; prep = $updPrep; prepWait = $updWait; },
  @{ n = "32-settings-updates-uptodate-desktop-dark"; st = "full"; sv = "base"; q = "update=uptodate"; tab = "settings"; sub = "updates"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $updUnconfWait; prep = $updPrep; prepWait = $updUpToDateWait; pub = "updates.png" },
  @{ n = "33-settings-updates-available-phone-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "updates"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $updUnconfWait; prep = $updPrep; prepWait = $updWait }
)

$prof = Join-Path $env:TEMP ("z0-cdp-v310-" + [guid]::NewGuid().ToString("N"))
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
  function Set-State([string]$set, [string]$sv, [string]$extra) {
    $u = "$Base/__state?set=$set&saver=$sv&fresh=120"
    if ($extra) { $u = $u + "&" + $extra }
    Invoke-RestMethod -Uri $u -TimeoutSec 5 | Out-Null
  }
  function Set-Viewport([int]$w, [int]$h, [int]$dpr) {
    Send-Cdp "Emulation.setDeviceMetricsOverride" @{ width = $w; height = $h; deviceScaleFactor = $dpr; mobile = ($w -lt 1024) } | Out-Null
  }
  function Go([string]$url, [string]$wait, [int]$secs) {
    Send-Cdp "Page.navigate" @{ url = $url } | Out-Null
    return (Wait-Expr $wait $secs)
  }
  function Get-PngSize([byte[]]$bytes) {
    if ($bytes.Length -lt 24) { return @(0, 0) }
    $w = ([int]$bytes[16] -shl 24) -bor ([int]$bytes[17] -shl 16) -bor ([int]$bytes[18] -shl 8) -bor [int]$bytes[19]
    $h = ([int]$bytes[20] -shl 24) -bor ([int]$bytes[21] -shl 16) -bor ([int]$bytes[22] -shl 8) -bor [int]$bytes[23]
    return @($w, $h)
  }
  function Convert-PngToWebp([byte[]]$bytes, [double]$quality) {
    $b64 = [Convert]::ToBase64String($bytes)
    $q = $quality.ToString([System.Globalization.CultureInfo]::InvariantCulture)
    $js = "(async()=>{const img=new Image(); img.src='data:image/png;base64," + $b64 + "'; await img.decode(); const c=document.createElement('canvas'); c.width=img.naturalWidth; c.height=img.naturalHeight; const x=c.getContext('2d'); x.drawImage(img,0,0); return c.toDataURL('image/webp', " + $q + ");})()"
    $res = Eval $js
    if (-not $res -or ($res -notmatch '^data:image/webp;base64,')) { throw "canvas WebP conversion failed" }
    return [Convert]::FromBase64String($res.Substring("data:image/webp;base64,".Length))
  }
  Send-Cdp "Page.enable" $null | Out-Null
  Send-Cdp "Runtime.enable" $null | Out-Null

  # ============================ screenshots ============================
  $results = @()
  foreach ($s in $shots) {
    if ($Only -and ($s.n -notmatch $Only)) { continue }
    $sv = if ($s.ContainsKey("sv") -and $s.sv) { $s.sv } else { "base" }
    $extra = if ($s.ContainsKey("q")) { $s.q } else { "" }
    Set-State $s.st $sv $extra
    Set-Viewport $s.w $s.h $s.dpr
    $url = "$Base/?shot=1&tab=$($s.tab)&sub=$($s.sub)&theme=$($s.th)&_t=$([DateTime]::Now.Ticks)"
    $ready = Go $url $s.wait 20
    Start-Sleep -Milliseconds 550
    if ($s.ContainsKey("prep")) {
      Eval $s.prep | Out-Null
      if ($s.ContainsKey("prepWait")) { Wait-Expr $s.prepWait 10 | Out-Null }
      Start-Sleep -Milliseconds 400
    }
    Start-Sleep -Milliseconds 550
    $m = Eval "JSON.stringify({w: window.innerWidth, sw: document.documentElement.scrollWidth, sh: Math.max(document.documentElement.scrollHeight, document.body.scrollHeight), textLen: (document.getElementById('view')||{innerText:''}).innerText.length})"
    $meta = $m | ConvertFrom-Json
    $p = @{ format = "png" }
    $kind = "viewport"
    if ($s.ContainsKey("clip")) {
      $cj = Eval $s.clip
      if (-not $cj) { Write-Output ("MISSING CLIP ELEMENT: " + $s.n); $results += ("FAILED  " + $s.n + "  clip element not found"); continue }
      $cr = $cj | ConvertFrom-Json
      $p["clip"] = @{ x = [double]$cr.x; y = [double]$cr.y; width = [double]$cr.w; height = [double]$cr.h; scale = 1 }
      $p["captureBeyondViewport"] = $true
      $kind = "element"
    } elseif ($s.mode -eq "full") {
      $cap = if ($s.ContainsKey("maxh")) { [double]$s.maxh } else { 7000 }
      $ch = [Math]::Min([double]$meta.sh, $cap)
      $pw = [double]$meta.w
      $p["clip"] = @{ x = 0; y = 0; width = $pw; height = $ch; scale = 1 }
      $p["captureBeyondViewport"] = $true
      $kind = "full"
    }
    $shot = Send-Cdp "Page.captureScreenshot" $p
    if (-not $shot.result -or -not $shot.result.data) { Write-Output ("NO IMAGE: " + $s.n); $results += ("FAILED  " + $s.n + "  " + ($shot.error.message)); continue }
    $bytes = [Convert]::FromBase64String($shot.result.data)
    $file = Join-Path $outPath ($s.n + ".png")
    [System.IO.File]::WriteAllBytes($file, $bytes)
    $dim = Get-PngSize $bytes
    $overflow = if ($meta.sw -gt ($meta.w + 1)) { "OVERFLOW+" + ($meta.sw - $meta.w) } else { "ok" }
    $line = ("{0}  {1}x{2}@{3}  img={4}x{5}  kind={6}  ready={7}  text={8}  width={9}  file={10}KB" -f $s.n, $s.w, $s.h, $s.dpr, $dim[0], $dim[1], $kind, $ready, $meta.textLen, $overflow, [Math]::Round($bytes.Length / 1024))
    if ($s.ContainsKey("pub") -and $pubPath) {
      $dest = Join-Path $pubPath $s.pub
      if ($s.pub -match '\.webp$') {
        $wb = Convert-PngToWebp $bytes 0.92
        [System.IO.File]::WriteAllBytes($dest, $wb)
        $line += ("  pub={0} {1}KB(webp canvas)" -f $s.pub, [Math]::Round($wb.Length / 1024))
      } else {
        [System.IO.File]::WriteAllBytes($dest, $bytes)
        $line += ("  pub={0}" -f $s.pub)
      }
    }
    $results += $line
    Write-Output $line
  }
  $results | Set-Content -Encoding UTF8 (Join-Path $outPath "capture-summary.txt")
  Write-Output ("captured: {0}" -f @($results | Where-Object { $_ -notmatch '^FAILED|^MISSING' }).Count)
  if (@($results | Where-Object { $_ -match '^FAILED|^MISSING' }).Count -gt 0) { exit 3 }
} finally {
  try { if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue } } catch { }
  try { Remove-Item -Recurse -Force $prof -ErrorAction SilentlyContinue } catch { }
}
