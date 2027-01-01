param(
  [string]$Url = "http://127.0.0.1:18146/?acceptance=1",
  [int]$Port = 9346,
  [int]$TimeoutSec = 900,
  [string]$OutFile = "tests\acceptance\out\report.json",
  [string]$Chrome = "C:\Program Files\Google\Chrome\Application\chrome.exe"
)
$ErrorActionPreference = "Stop"
$prof = Join-Path $env:TEMP ("z0-acc-cdp-" + [guid]::NewGuid().ToString("N"))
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
  $script:events = New-Object System.Collections.ArrayList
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
        $buf = New-Object byte[] 131072
        $r = $ws.ReceiveAsync((New-Object System.ArraySegment[byte] -ArgumentList @(, $buf)), $ct).Result
        $ms.Write($buf, 0, $r.Count)
      } while (-not $r.EndOfMessage)
      $txt = [Text.Encoding]::UTF8.GetString($ms.ToArray())
      $obj = $txt | ConvertFrom-Json
      if ($obj.id -eq $id) { return $obj }
      if ($obj.method) {
        if ($obj.method -eq "Runtime.exceptionThrown" -or $obj.method -eq "Runtime.consoleAPICalled" -or $obj.method -eq "Log.entryAdded") {
          [void]$script:events.Add($txt)
          if ($script:events.Count -gt 60) { $script:events.RemoveAt(0) }
        }
      }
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
  Send-Cdp "Log.enable" $null | Out-Null
  Send-Cdp "Page.navigate" @{ url = $Url } | Out-Null
  $deadline = (Get-Date).AddSeconds($TimeoutSec)
  $report = $null
  while ((Get-Date) -lt $deadline) {
    $v = Eval "var e=document.getElementById('acceptanceReport'); e ? e.textContent : null"
    if ($v) { $report = $v; break }
    Start-Sleep -Milliseconds 500
  }
  $outPath = if ([System.IO.Path]::IsPathRooted($OutFile)) { $OutFile } else { Join-Path (Get-Location) $OutFile }
  $outDir = Split-Path -Parent $outPath
  if ($outDir -and -not (Test-Path $outDir)) { New-Item -ItemType Directory -Force -Path $outDir | Out-Null }
  if ($report) {
    [System.IO.File]::WriteAllText($outPath, $report, [Text.Encoding]::UTF8)
    $j = $report | ConvertFrom-Json
    Write-Output ("ACCEPTANCE ok={0} total={1} passed={2} failed={3}" -f $j.ok, $j.total, $j.passed, $j.failed)
    if ($j.errors -and $j.errors.Count -gt 0) {
      Write-Output "ERRORS:"
      $j.errors | Select-Object -First 60 | ForEach-Object { Write-Output ("  - " + $_) }
    }
    if ($j.driven) {
      $bad = @($j.driven | Where-Object { -not $_.ok })
      if ($bad.Count -gt 0) {
        Write-Output "FAILED CASES:"
        $bad | Select-Object -First 60 | ForEach-Object { Write-Output ("  - " + $_.case + " :: " + $_.error) }
      }
    }
  } else {
    $title = Eval "document.title"
    $prog = Eval "window.__accProgress ? JSON.stringify(window.__accProgress) : ''"
    $viewLen = Eval "var v=document.getElementById('view'); v ? v.innerText.length : -1"
    $viewHead = Eval "var v=document.getElementById('view'); v ? v.innerText.slice(0,300) : ''"
    $overlay = Eval "var o=document.getElementById('overlay'); o ? (o.innerText || '').slice(0,300) : ''"
    Write-Output "ACCEPTANCE TIMEOUT after $TimeoutSec s: title=$title viewLen=$viewLen"
    Write-Output ("progress: " + $prog)
    Write-Output ("view: " + $viewHead)
    if ($overlay) { Write-Output ("overlay: " + $overlay) }
    if ($script:events.Count -gt 0) {
      Write-Output "EVENTS:"
      $script:events | Select-Object -Last 15 | ForEach-Object { Write-Output ("  " + $_.Substring(0, [Math]::Min(500, $_.Length))) }
    }
    exit 2
  }
} finally {
  try { if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue } } catch { }
  try { Remove-Item -Recurse -Force $prof -ErrorAction SilentlyContinue } catch { }
}
