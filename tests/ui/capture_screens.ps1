param(
  [string]$OutDir = "screenshots\v2.2.0-rc11",
  [int]$Port = 9334,
  [string]$Base = "http://127.0.0.1:18120",
  [string]$Chrome = "C:\Program Files\Google\Chrome\Application\chrome.exe",
  [string]$Only = ""
)
$ErrorActionPreference = "Stop"
$root = (Get-Location).Path
$outPath = Join-Path $root $OutDir
New-Item -ItemType Directory -Force -Path $outPath | Out-Null

# name, state, tab, sub, theme, width, height, dpr, mode(full|viewport), waitExpr, actionExpr
$shots = @(
  @{ n = "01-overview-desktop-dark"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.S.bonds && __z0.S.history && __z0.S.history.points && document.getElementById('view').innerText.length > 300" },
  @{ n = "02-overview-desktop-light"; st = "full"; tab = "overview"; sub = ""; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.S.bonds && __z0.S.history && document.getElementById('view').innerText.length > 300" },
  @{ n = "03-wallet-desktop"; st = "full"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.transfers && document.querySelectorAll('#view .tx-row').length >= 34" },
  @{ n = "04-wallet-restricted-staking-active"; st = "restricted"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && window.__z0.S.status.wallet.staking_locked && document.getElementById('view').innerText.indexOf('spending is locked') >= 0" },
  @{ n = "05-wallet-locked"; st = "locked"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.getElementById('wu.pass')" },
  @{ n = "06-send-modal"; st = "full"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.balance"; act = "window.__z0.openSend(); var e=document.getElementById('sd.amount'); if(e){e.value='1.5'; e.dispatchEvent(new Event('input',{bubbles:true}));}" },
  @{ n = "07-receive-qr-modal"; st = "full"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.addr"; act = "window.__z0.openReceive()"; actWait = "document.querySelector('#rcvQr svg')" },
  @{ n = "08-tx-detail-modal"; st = "full"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.transfers"; act = "window.__z0.openTxDetail(33)" },
  @{ n = "09-addressbook-modal"; st = "full"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.balance"; act = "window.__z0.openAddressBook()"; actWait = "document.querySelector('#overlay .modal') && document.querySelector('#overlay .modal').innerText.indexOf('Address Book') >= 0" },
  @{ n = "10-staking-overview-desktop"; st = "full"; tab = "staking"; sub = "overview"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.S.bonds && __z0.S.node.stake && document.querySelector('#view .donut')" },
  @{ n = "11-staking-my-bonds-desktop"; st = "full"; tab = "staking"; sub = "bonds"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.querySelectorAll('#view .bond').length === 5" },
  @{ n = "12-staking-voting-desktop"; st = "full"; tab = "staking"; sub = "voting"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.S.node.finality && document.querySelector('#view').innerText.indexOf('Key Registration Schedule') >= 0" },
  @{ n = "13-staking-network-desktop"; st = "full"; tab = "staking"; sub = "network"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.S.node.stake && document.querySelector('#view .tbl tbody tr')" },
  @{ n = "14-rewards-desktop"; st = "full"; tab = "rewards"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.transfers && document.getElementById('view').innerText.indexOf('4.260000') >= 0" },
  @{ n = "15-mining-desktop"; st = "mining"; tab = "mining"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.S.history && document.getElementById('view').innerText.indexOf('0.42 MH/s') >= 0" },
  @{ n = "16-node-desktop"; st = "full"; tab = "node"; sub = "node"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.getElementById('view').innerText.indexOf('Synchronization') >= 0" },
  @{ n = "17-storage-desktop"; st = "full"; tab = "node"; sub = "storage"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.S.history && document.getElementById('view').innerText.indexOf('Storage Forecast') >= 0" },
  @{ n = "18-pruning-desktop"; st = "full"; tab = "node"; sub = "pruning"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.querySelector('#view [data-storage-saver]') && document.getElementById('view').innerText.indexOf('Gabara Storage Saver') >= 0" },
  @{ n = "19-system-resources-desktop"; st = "full"; tab = "system"; sub = "resources"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && __z0.S.history && document.getElementById('view').innerText.indexOf('Reliability') >= 0" },
  @{ n = "20-system-services-desktop"; st = "full"; tab = "system"; sub = "services"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.getElementById('view').innerText.indexOf('Processes') >= 0" },
  @{ n = "21-system-diagnostics-desktop"; st = "full"; tab = "system"; sub = "diagnostics"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.querySelectorAll('#logViewer .log-line').length > 5" },
  @{ n = "22-settings-wallet-desktop"; st = "full"; tab = "settings"; sub = "wallet"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.getElementById('view').innerText.indexOf('Fresh Authentication') >= 0" },
  @{ n = "23-settings-appearance-desktop"; st = "full"; tab = "settings"; sub = "appearance"; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.getElementById('view').innerText.indexOf('Appearance') >= 0" },
  @{ n = "24-wizard-first-run"; st = "wizard"; tab = "overview"; sub = ""; th = "dark"; w = 1280; h = 900; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.status"; act = "if(!__z0.S.wizard.open) __z0.startWizard(false)"; actWait = "document.querySelector('#overlay .modal') && document.querySelector('#overlay .modal').textContent.indexOf('Step 1 of 5') >= 0" },
  @{ n = "25-voting-only-overview"; st = "voting-only"; tab = "overview"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.getElementById('view').innerText.indexOf('Node verified height') >= 0" },
  @{ n = "26-tablet-landscape-overview"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 1280; h = 800; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "27-tablet-portrait-overview"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 800; h = 1280; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "28-tablet-portrait-wallet"; st = "full"; tab = "wallet"; sub = ""; th = "dark"; w = 800; h = 1280; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.transfers" },
  @{ n = "29-tablet-portrait-staking"; st = "full"; tab = "staking"; sub = "overview"; th = "dark"; w = 800; h = 1280; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.bonds && __z0.S.node.stake" },
  @{ n = "30-phone-overview"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "31-phone-wallet"; st = "full"; tab = "wallet"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.transfers" },
  @{ n = "32-phone-staking"; st = "full"; tab = "staking"; sub = "overview"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.S.bonds && __z0.S.node.stake && document.querySelector('#view .donut')" },
  @{ n = "33-phone-staking-bonds"; st = "full"; tab = "staking"; sub = "bonds"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && document.querySelectorAll('#view .bond').length === 5" },
  @{ n = "34-phone-rewards"; st = "full"; tab = "rewards"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.transfers && document.getElementById('view').innerText.indexOf('4.260000') >= 0" },
  @{ n = "35-phone-settings"; st = "full"; tab = "settings"; sub = "wallet"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && document.getElementById('view').innerText.indexOf('Fresh Authentication') >= 0" },
  @{ n = "36-phone-landscape-overview"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 844; h = 390; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "37-phone-light-wallet"; st = "full"; tab = "wallet"; sub = ""; th = "light"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.transfers" },
  @{ n = "38-phone-open-nav-overflow-check"; st = "full"; tab = "node"; sub = "storage"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.S.history && document.getElementById('view').innerText.indexOf('Storage Forecast') >= 0" }
  @{ n = "39-settings-about-desktop"; st = "full"; tab = "settings"; sub = "about"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.querySelector('#view img.about-logo') && document.querySelector('#view img.about-logo').complete && document.getElementById('view').innerText.indexOf('Support my work') >= 0" },
  @{ n = "40-settings-performance-desktop"; st = "full"; tab = "settings"; sub = "performance"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.getElementById('view').innerText.indexOf('Performance Profile') >= 0 && document.querySelectorAll('#view .opt').length === 6" },
  @{ n = "41-system-device-desktop"; st = "full"; tab = "system"; sub = "device"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.getElementById('view').innerText.indexOf('Feature Compatibility') >= 0" },
  @{ n = "42-settings-about-light"; st = "full"; tab = "settings"; sub = "about"; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.querySelector('#view img.about-logo') && document.querySelector('#view img.about-logo').complete && document.getElementById('view').innerText.indexOf('Support my work') >= 0" },
  @{ n = "43-about-donation-qr-modal"; st = "full"; tab = "settings"; sub = "about"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = "window.__z0 && document.getElementById('donQrBtn')"; act = "document.getElementById('donQrBtn').click()"; actWait = "document.querySelector('#donQr svg')" },
  @{ n = "44-phone-settings-about"; st = "full"; tab = "settings"; sub = "about"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && document.querySelector('#view img.about-logo') && document.querySelector('#view img.about-logo').complete && document.getElementById('view').innerText.indexOf('Support my work') >= 0" },
  @{ n = "45-tablet-portrait-device"; st = "full"; tab = "system"; sub = "device"; th = "dark"; w = 800; h = 1280; dpr = 1; mode = "viewport"; wait = "window.__z0 && document.getElementById('view').innerText.indexOf('Feature Compatibility') >= 0" },
  @{ n = "46-small-phone-360x640-overview"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 360; h = 640; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "47-large-phone-412x915-overview"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 412; h = 915; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "48-foldable-cover-717x512-overview"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 717; h = 512; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "49-foldable-unfolded-884x1104-overview"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 884; h = 1104; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "50-small-tablet-600x960-overview"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 600; h = 960; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "51-large-tablet-1024x1366-overview"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 1024; h = 1366; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "52-wide-1600x1000-overview"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 1600; h = 1000; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "53-split-screen-720x900-overview"; st = "full"; tab = "overview"; sub = ""; th = "dark"; w = 720; h = 900; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.bonds && document.getElementById('view').innerText.length > 300" },
  @{ n = "54-settings-access-security-desktop"; st = "full"; tab = "settings"; sub = "access"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.getElementById('view').innerText.indexOf('Dashboard Access Token') >= 0 && document.getElementById('view').innerText.indexOf('Device Lock Protection') >= 0" },
  @{ n = "55-settings-updates-unconfigured-desktop"; st = "full"; tab = "settings"; sub = "updates"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.getElementById('view').innerText.indexOf('Update source not configured.') >= 0" },
  @{ n = "56-settings-updates-available-desktop"; st = "full"; tab = "settings"; sub = "updates"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; wait = "window.__z0 && document.getElementById('view').innerText.indexOf('Update source not configured.') >= 0"; act = "(async()=>{__z0.S.forms['upd.src']='https://github.com/gabara88/gabara-z0-android'; await saveUpdateSource(); await checkAppUpdate();})()"; actWait = "document.getElementById('view').innerText.indexOf('2.2.0-rc12') >= 0 && document.getElementById('view').innerText.indexOf('Release notes') >= 0" },
  @{ n = "57-wizard-step2-permissions"; st = "fresh"; tab = "overview"; sub = ""; th = "dark"; w = 1280; h = 900; dpr = 1; mode = "viewport"; wait = "window.__z0 && document.querySelector('#overlay .modal') && document.querySelector('#overlay .modal').textContent.indexOf('Step 1 of 5') >= 0"; act = "(function(){var k=0;var iv=setInterval(function(){var b=document.querySelector('#overlay .modal .modal-foot .btn-primary'); if(b) b.click(); if(++k>=1) clearInterval(iv);},450);})()"; actWait = "document.querySelector('#overlay .modal').textContent.indexOf('Step 2 of 5') >= 0" },
  @{ n = "58-wizard-step3-wallet"; st = "fresh"; tab = "overview"; sub = ""; th = "dark"; w = 1280; h = 900; dpr = 1; mode = "viewport"; wait = "window.__z0 && document.querySelector('#overlay .modal') && document.querySelector('#overlay .modal').textContent.indexOf('Step 1 of 5') >= 0"; act = "(function(){var k=0;var iv=setInterval(function(){var b=document.querySelector('#overlay .modal .modal-foot .btn-primary'); if(b) b.click(); if(++k>=2) clearInterval(iv);},450);})()"; actWait = "document.querySelector('#overlay .modal').textContent.indexOf('Step 3 of 5') >= 0" },
  @{ n = "59-wizard-step4-security"; st = "fresh"; tab = "overview"; sub = ""; th = "dark"; w = 1280; h = 900; dpr = 1; mode = "viewport"; wait = "window.__z0 && document.querySelector('#overlay .modal') && document.querySelector('#overlay .modal').textContent.indexOf('Step 1 of 5') >= 0"; act = "(function(){var k=0;var iv=setInterval(function(){var b=document.querySelector('#overlay .modal .modal-foot .btn-primary'); if(b) b.click(); if(++k>=3) clearInterval(iv);},450);})()"; actWait = "document.querySelector('#overlay .modal').textContent.indexOf('Step 4 of 5') >= 0" },
  @{ n = "60-wizard-step5-services"; st = "fresh"; tab = "overview"; sub = ""; th = "dark"; w = 1280; h = 900; dpr = 1; mode = "viewport"; wait = "window.__z0 && document.querySelector('#overlay .modal') && document.querySelector('#overlay .modal').textContent.indexOf('Step 1 of 5') >= 0"; act = "(function(){var k=0;var iv=setInterval(function(){var b=document.querySelector('#overlay .modal .modal-foot .btn-primary'); if(b) b.click(); if(++k>=4) clearInterval(iv);},450);})()"; actWait = "document.querySelector('#overlay .modal').textContent.indexOf('Step 5 of 5') >= 0" },
  @{ n = "61-phone-settings-access"; st = "full"; tab = "settings"; sub = "access"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && document.getElementById('view').innerText.indexOf('Dashboard Access Token') >= 0" },
  @{ n = "62-phone-settings-updates"; st = "full"; tab = "settings"; sub = "updates"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && document.getElementById('view').innerText.indexOf('Update source not configured.') >= 0" },
  @{ n = "63-phone-mining-running"; st = "mining"; tab = "mining"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.S.history && document.getElementById('view').innerText.indexOf('0.42 MH/s') >= 0" },
  @{ n = "64-wallet-my-address-modal-desktop"; st = "full"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.addr"; act = "window.__z0.openAddressModal()"; actWait = "document.getElementById('addrFull') && document.getElementById('addrCopyShort')" },
  @{ n = "65-wallet-full-qr-code-view-desktop"; st = "full"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.addr"; act = "window.__z0.openAddressModal(); setTimeout(function(){var b=document.getElementById('addrShowQr'); if(b) b.click();}, 200);"; actWait = "document.querySelector('#addrQrBox svg') && document.getElementById('addrQrView').style.display !== 'none'" },
  @{ n = "66-phone-my-address-modal"; st = "full"; tab = "wallet"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.addr"; act = "window.__z0.openAddressModal()"; actWait = "document.getElementById('addrFull') && document.getElementById('addrCopyShort')" },
  @{ n = "67-wallet-stake-modal-desktop"; st = "full"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.balance"; act = "window.__z0.openStakeModal()"; actWait = "document.getElementById('stakeAvailVal') && document.getElementById('stakeAvailVal').textContent.indexOf('10.00000000 Z0') >= 0" },
  @{ n = "68-phone-send-modal"; st = "full"; tab = "wallet"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.balance"; act = "window.__z0.openSend()"; actWait = "document.getElementById('sendAvailVal') && document.getElementById('sendAvailVal').textContent.indexOf('10.00000000 Z0') >= 0" },
  @{ n = "69-phone-stake-modal"; st = "full"; tab = "wallet"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = "window.__z0 && __z0.S.extra && __z0.S.extra.balance"; act = "window.__z0.openStakeModal()"; actWait = "document.getElementById('stakeAvailVal') && document.getElementById('stakeAvailVal').textContent.indexOf('10.00000000 Z0') >= 0" }
)

$prof = Join-Path $env:TEMP ("z0-cdp-shots-" + [guid]::NewGuid().ToString("N"))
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
        $buf = New-Object byte[] 262144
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
  Send-Cdp "Page.enable" $null | Out-Null
  Send-Cdp "Runtime.enable" $null | Out-Null
  $results = @()
  foreach ($s in $shots) {
    if ($Only -and ($s.n -notmatch $Only)) { continue }
    Invoke-RestMethod -Uri "$Base/__state?set=$($s.st)&fresh=120" -TimeoutSec 5 | Out-Null
    if ($s.st -eq "fresh" -or $s.st -eq "wizard") { Send-Cdp "Network.clearBrowserCookies" $null | Out-Null }
    Send-Cdp "Emulation.setDeviceMetricsOverride" @{ width = $s.w; height = $s.h; deviceScaleFactor = $s.dpr; mobile = ($s.w -lt 1024) } | Out-Null
    $url = "$Base/?shot=1&tab=$($s.tab)&sub=$($s.sub)&theme=$($s.th)&_t=$([DateTime]::Now.Ticks)"
    Send-Cdp "Page.navigate" @{ url = $url } | Out-Null
    $deadline = (Get-Date).AddSeconds(18)
    $ready = $false
    while ((Get-Date) -lt $deadline) {
      $v = Eval ("try { !!(" + $s.wait + ") } catch(e) { false }")
      if ($v -eq $true) { $ready = $true; break }
      Start-Sleep -Milliseconds 180
    }
    Start-Sleep -Milliseconds 550
    if ($s.ContainsKey("act")) {
      Eval $s.act | Out-Null
      if ($s.ContainsKey("actWait")) {
        $dl2 = (Get-Date).AddSeconds(6)
        while ((Get-Date) -lt $dl2) {
          $v2 = Eval ("try { !!(" + $s.actWait + ") } catch(e) { false }")
          if ($v2 -eq $true) { break }
          Start-Sleep -Milliseconds 120
        }
      }
      Start-Sleep -Milliseconds 450
    }
    Start-Sleep -Milliseconds 350
    $m = Eval "JSON.stringify({w: window.innerWidth, sw: document.documentElement.scrollWidth, sh: Math.max(document.documentElement.scrollHeight, document.body.scrollHeight), title: document.title, textLen: (document.getElementById('view')||{innerText:''}).innerText.length})"
    $meta = $m | ConvertFrom-Json
    $p = @{ format = "png" }
    if ($s.mode -eq "full") {
      $ch = [Math]::Min([double]$meta.sh, 7000)
      $pw = [double]$meta.w
      $p["clip"] = @{ x = 0; y = 0; width = $pw; height = $ch; scale = 1 }
      $p["captureBeyondViewport"] = $true
    }
    $shot = Send-Cdp "Page.captureScreenshot" $p
    $b64 = $shot.result.data
    $file = Join-Path $outPath ($s.n + ".png")
    [System.IO.File]::WriteAllBytes($file, [Convert]::FromBase64String($b64))
    $overflow = if ($meta.sw -gt ($meta.w + 1)) { "OVERFLOW+" + ($meta.sw - $meta.w) } else { "ok" }
    $results += ("{0}  {1}x{2}  ready={3}  text={4}  width={5}  file={6}KB" -f $s.n, $s.w, $s.h, $ready, $meta.textLen, $overflow, [Math]::Round((Get-Item $file).Length / 1024))
    Write-Output $results[-1]
  }
  $results | Set-Content -Encoding UTF8 (Join-Path $outPath "capture-summary.txt")
} finally {
  try { if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue } } catch { }
  try { Remove-Item -Recurse -Force $prof -ErrorAction SilentlyContinue } catch { }
}
