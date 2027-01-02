param(
  [string]$Url = "http://127.0.0.1:18120/?selftest=1&shot=1",
  [int]$Port = 9333,
  [int]$TimeoutSec = 600,
  [string]$OutFile = "tests\ui\selftest-report.json",
  [string]$Chrome = "C:\Program Files\Google\Chrome\Application\chrome.exe"
)
$ErrorActionPreference = "Stop"
$prof = Join-Path $env:TEMP ("z0-cdp-" + [guid]::NewGuid().ToString("N"))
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
    $v = Eval "var e=document.getElementById('selftestReport'); e ? e.textContent : null"
    if ($v) { $report = $v; break }
    Start-Sleep -Milliseconds 350
  }
  $outPath = Join-Path (Get-Location) $OutFile
  if ($report) {
    [System.IO.File]::WriteAllText($outPath, $report, [Text.Encoding]::UTF8)
    $j = $report | ConvertFrom-Json
    Write-Output ("SELFTEST ok={0} total={1} passed={2} failed={3}" -f $j.ok, $j.total, $j.passed, $j.failed)
    if ($j.errors.Count -gt 0) {
      Write-Output "ERRORS:"
      $j.errors | Select-Object -First 40 | ForEach-Object { Write-Output ("  - " + $_) }
    }
    if ($j.failed -gt 0) {
      Write-Output "FAILED STEPS:"
      $j.steps | Where-Object { -not $_.ok } | Select-Object -First 40 | ForEach-Object { Write-Output ("  - " + $_.name + " :: " + $_.detail) }
    }
    if (-not $j.ok -or $j.failed -gt 0 -or $j.passed -ne $j.total -or ($j.passed + $j.failed) -ne $j.total) {
      Write-Output ("SELFTEST GATE FAILED: ok={0} total={1} passed={2} failed={3}" -f $j.ok, $j.total, $j.passed, $j.failed)
      exit 1
    }
    Write-Output ("SELFTEST GATE OK: ok={0} total={1} passed={2} failed={3}" -f $j.ok, $j.total, $j.passed, $j.failed)
  } else {
    $title = Eval "document.title"
    $viewLen = Eval "var v=document.getElementById('view'); v ? v.innerText.length : -1"
    $viewHead = Eval "var v=document.getElementById('view'); v ? v.innerText.slice(0,300) : ''"
    Write-Output "SELFTEST TIMEOUT after $TimeoutSec s: title=$title viewLen=$viewLen"
    Write-Output ("view: " + $viewHead)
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
