param(
  [string]$OutDir = "screenshots\v3.2.0",
  [int]$Port = 9344,
  [string]$Base = "http://127.0.0.1:18144",
  [string]$Chrome = "C:\Program Files\Google\Chrome\Application\chrome.exe",
  [string]$PublishDir = "",
  [string]$Only = "",
  [switch]$SkipBanner,
  [switch]$BannerOnly
)
# v3.2.0 screen capture driver (README / docs screenshots: five themes, guided recovery,
# truthful Storage Saver, Automatic Staking approval mode, live balances while locked, wallet
# alerts, plus the v3.1.0 screen set).
#
# Drives headless Chrome over the DevTools protocol against the UI fixture server
# (tests/ui/fixture_server.exe, fictitious synthetic demo data only - nothing touches a device
# or a real wallet). Captures go to the local, git-ignored screenshots\ folder.
#
# Port isolation: the v3.2.0 capture driver uses fixture port 18144 and DevTools port 9344
# (fixture_server.exe 18144; Chrome profile in %TEMP%\z0-cdp-v320-*).
#
#   tests\ui\fixture_server.exe 18144          # in one terminal (rebuilt: rustc --edition 2021 -O tests/ui/fixture_server.rs -o tests/ui/fixture_server.exe)
#   powershell -NoProfile -ExecutionPolicy Bypass -File tests\ui\capture_v320.ps1
#   powershell -NoProfile -ExecutionPolicy Bypass -File tests\ui\capture_v320.ps1 -PublishDir docs\images\gabara
#
# Before any capture the driver verifies the fixture server identity: the listening process on
# the fixture port must be fixture_server.exe, GET /api/status must report
# app_version "3.2.0 (36)", core_version "3.0.2 (g634501b)" and upstream_z0_version "v3.0.2",
# /__log must answer, the served page must be the final v3.2.0 UI (GabaraLooks theme module plus
# the additional-scope elements #asCard, #autoStakeCard, #liveBalancesCard, #setAlerts and
# #saverForecastV2, and the #asApprovalModal approval dialog), and the normal-mode synthetic
# routes for those cards (/api/autostake/status, /api/autostake/approve/prepare, /api/watch/status,
# /api/alerts/status, /api/storage/forecast and storage_saver.forecast.contract in /api/status)
# must answer for a probe state. If any check fails the run ABORTS - never capture from a
# foreign server or a pre-additional-scope fixture.
#
# Themes: every shot boots with ?theme=<dark|light|eclipse|nineveh|kyoto> (in-memory boot override,
# never saved to the preferences cookie), waits for data-theme/data-gabara and the painted
# theme canvases (hero scenery, Eclipse large eye, classic eye, Appearance previews) to settle
# (>= 500 ms) and verifies the applied theme before the image is accepted.
# Fixture variants: recovery shots use vj=wallet (&vjbackup=match) and a prep calling
# vjOpenReview('wallet'); Storage Saver shots use &phase=filling. v3.2.0 additional-scope shots
# use the normal-mode synthetic fixture states &auto=approval|prep_paid|unknown (Automatic
# Staking status + approval preview), &watch=live|locked (read-only live balance snapshot),
# &alerts=on|blocked (wallet notifications) and &contract=1 (storage_saver.forecast.contract,
# rendered as #saverForecastV2); the approval dialog shot opens openAutoStakeModal() and runs
# asPrepareRequest(false) so the fee/preparing breakdown and #asConfirmBondBtn render from the
# fixture's POST /api/autostake/approve/prepare response. -Only <regex> filters shot names.
#
# With -PublishDir the curated README set is written from the same captures: PNG screenshots are
# copied, WebP images (attestations.webp) are re-encoded in the page via a canvas
# toDataURL('image/webp'), and the README banner docs/images/gabara/banner-v3.2.0.png is composed
# locally from the captured synthetic theme hero/preview clips with an inline HTML/CSS page
# rendered by the same headless Chrome (system fonts only, data: URIs only, no external URLs or
# network requests, no file paths in the page). -SkipBanner skips the banner; -BannerOnly
# composes it from existing captures in -OutDir. The animated docs/images/gabara/wallet-eye.gif
# is produced separately by tests/ui/capture_eye_gif.ps1 (unchanged in v3.2.0).
$ErrorActionPreference = "Stop"
$root = if ($PSScriptRoot) { (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path } else { (Get-Location).Path }
$outPath = if ([System.IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $root $OutDir }
New-Item -ItemType Directory -Force -Path $outPath | Out-Null
$pubPath = $null
if ($PublishDir) {
  $pubPath = if ([System.IO.Path]::IsPathRooted($PublishDir)) { $PublishDir } else { Join-Path $root $PublishDir }
  New-Item -ItemType Directory -Force -Path $pubPath | Out-Null
}

# ---- expected fixture identity (the v3.2.0 fixture build only) ----
$ExpectApp = "3.2.0 (36)"
$ExpectCore = "3.0.2 (g634501b)"
$ExpectUpstream = "v3.0.2"
$ThemeBase = @{ dark = "dark"; light = "light"; eclipse = "dark"; nineveh = "dark"; kyoto = "light" }
$CustomThemes = @("eclipse", "nineveh", "kyoto")

function Get-StatusIdentity {
  $st = $null
  try { $st = Invoke-RestMethod -Uri "$Base/api/status" -TimeoutSec 5 } catch { throw "Fixture server did not answer $Base/api/status ($($_.Exception.Message)) - start tests/ui/fixture_server.exe on the configured port first" }
  if (-not $st -or $st.app_version -ne $ExpectApp -or $st.core_version -ne $ExpectCore -or $st.upstream_z0_version -ne $ExpectUpstream) {
    throw ("Fixture identity mismatch at {0}: app_version='{1}' core_version='{2}' upstream_z0_version='{3}' (expected '{4}', '{5}', '{6}') - ABORT (never capture from a foreign server)" -f $Base, $st.app_version, $st.core_version, $st.upstream_z0_version, $ExpectApp, $ExpectCore, $ExpectUpstream)
  }
  return $st
}
function Assert-FixtureIdentity {
  $u = [Uri]$Base
  $fp = $u.Port
  # 1. the listener on the fixture port must be fixture_server.exe (not a foreign server)
  if (Get-Command Get-NetTCPConnection -ErrorAction SilentlyContinue) {
    $conn = $null
    try { $conn = Get-NetTCPConnection -State Listen -LocalPort $fp -ErrorAction Stop | Select-Object -First 1 } catch { $conn = $null }
    if (-not $conn) { throw "Nothing is listening on fixture port $fp ($Base) - start tests/ui/fixture_server.exe $fp first" }
    $lp = $null
    try { $lp = Get-Process -Id $conn.OwningProcess -ErrorAction Stop } catch { }
    if (-not $lp -or $lp.ProcessName -ne "fixture_server") {
      throw ("Port {0} is held by '{1}' (pid {2}), not fixture_server.exe - ABORT (foreign server)" -f $fp, $(if ($lp) { $lp.ProcessName } else { "?" }), $conn.OwningProcess)
    }
  }
  # 2. /api/status identity: app 3.2.0 (36), core 3.0.2 (g634501b), upstream v3.0.2
  $st = Get-StatusIdentity
  # 3. fixture-only control endpoint
  $log = $null
  try { $log = Invoke-RestMethod -Uri "$Base/__log" -TimeoutSec 5 } catch { throw "Fixture control endpoint /__log missing at $Base - not the fixture server" }
  if ($null -eq $log.actions) { throw "Fixture control endpoint /__log has an unexpected shape - not the fixture server" }
  # 4. the served page is the final v3.2.0 UI (theme module + additional-scope cards/dialog)
  $page = $null
  try { $page = (Invoke-WebRequest -Uri "$Base/?shot=1" -UseBasicParsing -TimeoutSec 10).Content } catch { throw "Fixture page did not load at $Base ($($_.Exception.Message))" }
  if ($page -notmatch 'GabaraLooks' -or $page -notmatch 'data-gz-choice') { throw "The served page is not the v3.2.0 UI (no GabaraLooks theme picker) - ABORT" }
  # 4b. the final v3.2.0 additional-scope UI must be embedded in the served page: a pre-scope
  #     fixture (or an older ui.js) must never silently pass the identity gate again.
  $needIds = @('id="asCard"', 'id="autoStakeCard"', 'id="liveBalancesCard"', 'id="setAlerts"', 'id="saverForecastV2"', 'id="asApprovalModal"', 'id="asUnresolved"', 'id="alertsBlocked"', 'id="watchLiveData"')
  foreach ($nid in $needIds) {
    if ($page.IndexOf($nid) -lt 0) { throw ("The served page is not the final v3.2.0 additional-scope UI (missing DOM element {0}) - ABORT (pre-scope fixture?)" -f $nid) }
  }
  # 4c. the normal-mode synthetic fixture routes for the additional-scope cards must answer
  #     (pre-scope fixture builds 404 here). Probe one state, verify the fields ui.js consumes,
  #     then reset to the default state (every shot sets its own state anyway).
  try {
    Invoke-RestMethod -Uri "$Base/__state?set=full&saver=base&fresh=120&auto=approval&watch=live&alerts=on&contract=1&phase=filling" -TimeoutSec 5 | Out-Null
    $as = Invoke-RestMethod -Uri "$Base/api/autostake/status" -TimeoutSec 5
    if ($as.auto_state -ne "approval" -or $as.approval_required -ne $true -or -not $as.pending -or $as.pending.state -ne "proposed" -or $as.pending.plan.prep_required -ne $true) { throw "unexpected /api/autostake/status probe shape" }
    $prep = Invoke-RestMethod -Method Post -Uri "$Base/api/autostake/approve/prepare" -ContentType "application/json" -Body '{"allow_preparation":true}' -TimeoutSec 5
    if ($prep.ok -ne $true -or $prep.approval_required -ne $true -or $prep.owner_confirmed_fee_required -ne $true -or $prep.total_fee_atoms -ne 500000 -or -not $prep.plan -or $prep.plan.bond_atoms -ne 10000000000) { throw "unexpected /api/autostake/approve/prepare probe shape" }
    $wt = Invoke-RestMethod -Uri "$Base/api/watch/status" -TimeoutSec 5
    if ($wt.watch -ne $true -or $wt.balance_state -ne "live" -or $wt.indicator -ne "green" -or $wt.view_level -ne "full" -or $wt.bonds_known -ne $true -or $wt.total_atoms -ne 51543210000 -or -not $wt.fields -or -not $wt.transfers -or -not $wt.rewards) { throw "unexpected /api/watch/status probe shape" }
    $al = Invoke-RestMethod -Uri "$Base/api/alerts/status" -TimeoutSec 5
    if ($al.notifications -ne $true -or $al.permission -ne "granted" -or $al.system_blocked -ne $false -or -not $al.categories -or -not $al.history -or $al.history.Count -lt 1) { throw "unexpected /api/alerts/status probe shape" }
    $sf = Invoke-RestMethod -Uri "$Base/api/storage/forecast" -TimeoutSec 5
    if ($sf.phase -ne "filling" -or $sf.measured_gb_day -ne "6.63" -or $sf.eligibility -ne 73161 -or $sf.days_to_eligibility -ne "5.34") { throw "unexpected /api/storage/forecast probe shape" }
    $stc = Invoke-RestMethod -Uri "$Base/api/status" -TimeoutSec 5
    if (-not $stc.storage_saver.forecast -or -not $stc.storage_saver.forecast.contract -or $stc.storage_saver.forecast.contract.phase -ne "filling" -or $stc.storage_saver.forecast.contract.eligibility -ne 73161) { throw "unexpected storage_saver.forecast.contract probe shape" }
  } catch {
    throw ("The fixture server at {0} does not serve the v3.2.0 additional-scope synthetic routes (rebuild tests/ui/fixture_server.exe from tests/ui/fixture_server.rs) - ABORT ({1})" -f $Base, $_.Exception.Message)
  } finally {
    try { Invoke-RestMethod -Uri "$Base/__state?set=full&saver=base&fresh=120" -TimeoutSec 5 | Out-Null } catch { }
  }
  return $st
}

# ---- readiness expressions (one synchronisation vocabulary / v3.2.0 DOM) ----
$ovWait = "window.__z0 && __z0.S.bonds && __z0.S.history && __z0.S.history.points && document.getElementById('view').innerText.length > 300"
$walletWait = "window.__z0 && __z0.S.extra && __z0.S.extra.transfers && document.querySelectorAll('#view .tx-row').length >= 3"
$vjWalletWait = "window.__z0 && __z0.S.extra && __z0.S.extra.transfers && document.querySelectorAll('#view .tx-row').length >= 3 && !!document.querySelector('#vjBannerWallet')"
$vjReviewWait = "!!document.querySelector('#overlay .vj-modal') && !!document.querySelector('#vjConfirm') && !!document.querySelector('#vjPreflight') && document.querySelector('#vjPreflight').innerText.indexOf('Preflight passed') >= 0"
$vjDetailsWait = "!!document.querySelector('#overlay .vj-modal .vj-details') && document.querySelectorAll('#overlay .vj-detail-rows .krow').length >= 5"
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
$appWait = "window.__z0 && document.getElementById('view').innerText.indexOf('Appearance') >= 0 && document.getElementById('view').innerText.indexOf('Accessibility') >= 0 && document.querySelectorAll('#view .gz-options [data-gz-choice]').length === 5"
$updUnconfWait = "window.__z0 && document.getElementById('view').innerText.indexOf('Update source not configured.') >= 0"
$updPrep = "(async()=>{__z0.S.forms['upd.src']='https://github.com/gabara88/gabara-z0-android'; await saveUpdateSource(); await checkAppUpdate();})()"
$updWait = "window.__z0 && document.getElementById('view').innerText.indexOf('Release notes') >= 0"
$updUpToDateWait = "window.__z0 && document.getElementById('view').innerText.indexOf('3.0.3') >= 0 && document.getElementById('view').innerText.indexOf('Release notes') >= 0"
# ---- v3.2.0 additional-scope readiness expressions (watch live snapshot, automatic staking,
#      wallet notifications, Storage Saver forecast contract) ----
$watchLiveCore = "window.__z0 && __z0.S.watch && __z0.S.watch.watch === true && __z0.S.watch.balance_state === 'live' && document.querySelector('#view #ovSnapshot') && document.querySelector('#view #ovSnapshot #ovBalanceState') && document.querySelector('#view #ovSnapshot #ovBalanceState').innerText === 'Live' && document.querySelector('#view #ovSnapshot #ovIndicator') && document.querySelector('#view #ovSnapshot #ovIndicator').innerText.indexOf('Green') >= 0 && document.querySelector('#view #ovSnapshot #ovSpendableExact') && document.querySelector('#view #ovSnapshot #ovSpendableExact').innerText.indexOf('10 Z0') >= 0 && document.querySelector('#view #ovSnapshot #ovTotalExact') && document.querySelector('#view #ovSnapshot #ovTotalExact').innerText.indexOf('515.4321 Z0') >= 0 && document.querySelector('#view #ovSnapshot #ovWatchStatus') && document.querySelector('#view #ovSnapshot #ovWatchStatus').innerText.indexOf('Live \u2014 Green') >= 0"
$ovWatchWait = $ovWait + " && " + $watchLiveCore
$ovWatchLockedWait = "window.__z0 && __z0.S.status && __z0.S.watch && __z0.S.watch.watch === true && __z0.S.watch.balance_state === 'live' && __z0.S.watch.spending_locked === true && !!document.querySelector('#view .hero') && document.querySelector('#view #ovSnapshot') && document.querySelector('#view #ovSnapshot #ovBalanceState') && document.querySelector('#view #ovSnapshot #ovBalanceState').innerText === 'Live' && document.querySelector('#view #ovSnapshot #ovIndicator') && document.querySelector('#view #ovSnapshot #ovIndicator').innerText.indexOf('Green') >= 0 && document.querySelector('#view #ovSnapshot #spendLockState') && document.querySelector('#view #ovSnapshot #spendLockState').innerText === 'Spending: Locked' && document.querySelector('#view #ovSnapshot #ovTotalExact') && document.querySelector('#view #ovSnapshot #ovTotalExact').innerText.indexOf('515.4321 Z0') >= 0 && document.querySelector('#view #ovSnapshot #ovWatchStatus') && document.querySelector('#view #ovSnapshot #ovWatchStatus').innerText.indexOf('Live \u2014 Green') >= 0"
$walletWatchWait = $walletWait + " && window.__z0 && __z0.S.watch && __z0.S.watch.watch === true && __z0.S.watch.balance_state === 'live' && document.querySelector('#view #wSnapshot') && document.querySelector('#view #wSnapshot #wBalanceState') && document.querySelector('#view #wSnapshot #wBalanceState').innerText === 'Live' && document.querySelector('#view #wSnapshot #wIndicator') && document.querySelector('#view #wSnapshot #wIndicator').innerText.indexOf('Green') >= 0 && document.querySelector('#view #wSnapshot #wSpendableExact') && document.querySelector('#view #wSnapshot #wSpendableExact').innerText.indexOf('10 Z0') >= 0 && document.querySelector('#view #wSnapshot #wImmatureExact') && document.querySelector('#view #wSnapshot #wImmatureExact').innerText.indexOf('5.4321 Z0') >= 0 && document.querySelector('#view #wSnapshot #wBondedExact') && document.querySelector('#view #wSnapshot #wBondedExact').innerText.indexOf('500 Z0') >= 0 && document.querySelector('#view #wSnapshot #wTotalExact') && document.querySelector('#view #wSnapshot #wTotalExact').innerText.indexOf('515.4321 Z0') >= 0 && document.querySelector('#view #wSnapshot #wBondCount') && document.querySelector('#view #wSnapshot #wBondCount').innerText.indexOf('5 active bonds') >= 0 && document.querySelector('#view #wSnapshot #wScanHeight') && document.querySelector('#view #wSnapshot #wScanHeight').innerText.replace(/[^0-9]/g, '') === '47611' && document.querySelectorAll('#view #wSnapshot #wFieldSources li').length >= 9 && document.querySelector('#view #wSnapshot #wStatusText') && document.querySelector('#view #wSnapshot #wStatusText').innerText.indexOf('Live \u2014 Green') >= 0"
$rewardsWatchWait = $rewardsWait + " && window.__z0 && __z0.S.watch && __z0.S.watch.watch === true && __z0.S.watch.balance_state === 'live' && document.querySelector('#view #rwSnapshot') && document.querySelector('#view #rwSnapshot #rwBalanceState') && document.querySelector('#view #rwSnapshot #rwBalanceState').innerText === 'Live' && document.querySelector('#view #rwSnapshot #rwIndicator') && document.querySelector('#view #rwSnapshot #rwIndicator').innerText.indexOf('Green') >= 0 && document.querySelector('#view #rwSnapshot #rwTotalExact') && document.querySelector('#view #rwSnapshot #rwTotalExact').innerText.indexOf('515.4321 Z0') >= 0"
$contractWait = "!!document.querySelector('#view #saverForecastV2') && !!document.querySelector('#view #fcPhase') && !!document.querySelector('#view #fcMeasured') && !!document.querySelector('#view #fcEligible') && !!document.querySelector('#view #fcRemaining') && !!document.querySelector('#view #fcDays') && !!document.querySelector('#view #fcExtra') && !!document.querySelector('#view #fcFreeAfter') && !!document.querySelector('#view #fcLineMeasured') && !!document.querySelector('#view #fcLineProjection')"
$contractFillingWait = $contractWait + " && document.querySelector('#view #fcPhase').innerText.indexOf('filling') >= 0 && document.querySelector('#view #fcMeasured').innerText.indexOf('6.63 GB/day') >= 0 && document.querySelector('#view #fcEligible').innerText.replace(/[^0-9]/g, '') === '73161' && document.querySelector('#view #fcRemaining').innerText.replace(/[^0-9]/g, '') === '15368' && document.querySelector('#view #fcDays').innerText.indexOf('5.34 days') >= 0 && document.querySelector('#view #fcExtra').innerText.indexOf('35.38 GB') >= 0 && document.querySelector('#view #fcFreeAfter').innerText.indexOf('39.62 GB') >= 0"
$autoSettingsWait = "window.__z0 && __z0.S.auto && __z0.S.auto.auto === true && __z0.S.auto.auto_state === 'approval' && !!document.querySelector('#view #autoStakeCard') && !!document.querySelector('#view #autoStakeCard #asSettingsState') && document.querySelector('#view #autoStakeCard #asSettingsState').innerText === 'Approval required' && !!document.querySelector('#view #autoStakeCard #asApprovalNeeded') && !!document.querySelector('#view #autoStakeCard #asReviewBtnSettings') && !!document.querySelector('#view #autoStakeCard #setAutoStake') && document.querySelector('#view #autoStakeCard #setAutoStake').getAttribute('aria-checked') === 'true' && !!document.querySelector('#view #autoStakeCard #asFeeLimit') && document.querySelector('#view #autoStakeCard #asFeeLimit').value === '0.01' && !!document.querySelector('#view #autoStakeCard #asIdentity') && document.querySelector('#view #autoStakeCard #asIdentity').innerText === 'fixture-wallet-01' && !!document.querySelector('#view #autoStakeCard #asTerm') && document.querySelector('#view #autoStakeCard #asTerm').innerText.indexOf('Approved term: Open-ended (open)') >= 0 && !!document.querySelector('#view #autoStakeCard #asRevoke') && !document.querySelector('#view #autoStakeCard #asRevoke').disabled"
$asCardApprovalWait = "window.__z0 && __z0.S.node && __z0.S.node.stake && __z0.S.auto && __z0.S.auto.auto === true && __z0.S.auto.auto_state === 'approval' && !!document.querySelector('#view #asCard') && !!document.querySelector('#view #asCard #asState') && document.querySelector('#view #asCard #asState').innerText === 'Approval required' && !!document.querySelector('#view #asCard #asApprovalBanner') && !!document.querySelector('#view #asCard #asReviewBtn') && !!document.querySelector('#view #asCard #asPending') && !!document.querySelector('#view #asCard #asPendingBondFee') && !!document.querySelector('#view #asCard #asPendingPrepFee') && document.querySelector('#view #asCard #asPendingPrepFee').innerText.indexOf('0.005 Z0') >= 0 && !!document.querySelector('#view #asCard #asPendingPrepInputs') && document.querySelector('#view #asCard #asPendingPrepInputs').innerText.indexOf('2 input notes') >= 0 && document.querySelector('#view #asCard #asPendingPrepInputs').innerText.indexOf('110 Z0') >= 0 && !!document.querySelector('#view #asCard #asPendingPrepToSelf') && document.querySelector('#view #asCard #asPendingPrepToSelf').innerText.indexOf('100 Z0') >= 0 && !!document.querySelector('#view #asCard #asPendingPrepChange') && document.querySelector('#view #asCard #asPendingPrepChange').innerText.indexOf('9.995 Z0') >= 0 && !!document.querySelector('#view #asCard #asPendingTotalFee') && document.querySelector('#view #asCard #asPendingTotalFee').innerText.indexOf('0.005 Z0') >= 0 && !!document.querySelector('#view #asCard #asHistory') && document.querySelectorAll('#view #asCard #asHistory .as-hist-row').length >= 1 && !document.querySelector('#view #asCard #asUnresolved') && !document.querySelector('#view #asCard #asPendingFeeOver')"
$asCardUnresolvedWait = "window.__z0 && __z0.S.node && __z0.S.node.stake && __z0.S.auto && __z0.S.auto.auto === true && __z0.S.auto.auto_state === 'pending' && !!__z0.S.auto.pending && __z0.S.auto.pending.state === 'prep_paid' && !!document.querySelector('#view #asCard') && !!document.querySelector('#view #asCard #asState') && document.querySelector('#view #asCard #asState').innerText.indexOf('Pending \u2014 prep paid, bond missing') >= 0 && !document.querySelector('#view #asCard #asApprovalBanner') && !!document.querySelector('#view #asCard #asUnresolved') && document.querySelector('#view #asCard #asUnresolved').getAttribute('data-as-unresolved-state') === 'prep_paid' && !!document.querySelector('#view #asCard #asUnresolvedState') && document.querySelector('#view #asCard #asUnresolvedState').innerText.indexOf('Prep paid \u2014 bond missing') >= 0 && !!document.querySelector('#view #asCard #asUnresolvedIntent') && !!document.querySelector('#view #asCard #asUnresolvedPrepPayments') && !!document.querySelector('#view #asCard #asUnresolvedPrepFee') && !!document.querySelector('#view #asCard #asUnresolvedFeesPaid') && !!document.querySelector('#view #asCard #asUnresolvedPrepToSelf') && !!document.querySelector('#view #asCard #asUnresolvedResult') && !!document.querySelector('#view #asCard #asUnresolvedCache') && document.querySelector('#view #asCard #asUnresolvedCache').innerText.indexOf('baseline 100 Z0 bond indices') >= 0 && !!document.querySelector('#view #asCard #asReconcileBtn') && !document.querySelector('#view #asCard #asReconcileBtn').disabled && !!document.querySelector('#view #asCard #asDismissBtn') && !document.querySelector('#view #asCard #asDismissBtn').disabled && !document.querySelector('#view #asCard #asDismissReason')"
$asCardUnknownWait = "window.__z0 && __z0.S.node && __z0.S.node.stake && __z0.S.auto && __z0.S.auto.auto === true && __z0.S.auto.auto_state === 'pending' && !!__z0.S.auto.pending && __z0.S.auto.pending.state === 'unknown' && !!document.querySelector('#view #asCard') && !!document.querySelector('#view #asCard #asState') && document.querySelector('#view #asCard #asState').innerText.indexOf('Pending \u2014 outcome unknown') >= 0 && !!document.querySelector('#view #asCard #asUnresolved') && document.querySelector('#view #asCard #asUnresolved').getAttribute('data-as-unresolved-state') === 'unknown' && !!document.querySelector('#view #asCard #asUnresolvedState') && document.querySelector('#view #asCard #asUnresolvedState').innerText.indexOf('Outcome unknown \u2014 reconcile') >= 0 && !!document.querySelector('#view #asCard #asUnresolvedResult') && !!document.querySelector('#view #asCard #asUnresolvedResultError') && !!document.querySelector('#view #asCard #asReconcileBtn') && !document.querySelector('#view #asCard #asReconcileBtn').disabled && !!document.querySelector('#view #asCard #asDismissBtn') && document.querySelector('#view #asCard #asDismissBtn').disabled && !!document.querySelector('#view #asCard #asDismissReason') && document.querySelector('#view #asCard #asDismissReason').innerText.indexOf('Dismiss disabled') >= 0"
$asModalPrep = "(async()=>{ openAutoStakeModal(); await asPrepareRequest(false); })()"
$asModalWait = "!!document.querySelector('#overlay #asApprovalModal') && !!document.querySelector('#overlay #asConfirmBondBtn') && !document.querySelector('#overlay #asConfirmBondBtn').disabled && !!document.querySelector('#overlay #asPlanPrep') && !!document.querySelector('#overlay #asPlanPrepInputs') && document.querySelector('#overlay #asPlanPrepInputs').innerText.indexOf('60 Z0') >= 0 && document.querySelector('#overlay #asPlanPrepInputs').innerText.indexOf('50 Z0') >= 0 && !!document.querySelector('#overlay #asPlanPrepFee') && document.querySelector('#overlay #asPlanPrepFee').innerText.indexOf('0.005 Z0') >= 0 && !!document.querySelector('#overlay #asPlanTotalFee') && document.querySelector('#overlay #asPlanTotalFee').innerText.indexOf('0.005 Z0') >= 0 && !!document.querySelector('#overlay #asPlanPrepToSelf') && document.querySelector('#overlay #asPlanPrepToSelf').innerText.indexOf('100 Z0') >= 0 && !!document.querySelector('#overlay #asPlanPrepChange') && document.querySelector('#overlay #asPlanPrepChange').innerText.indexOf('9.995 Z0') >= 0 && !!document.querySelector('#overlay #asPlanPrepFloor') && !!document.querySelector('#overlay #asPlanDisclosure') && !!document.querySelector('#overlay #asPlanFeeLimit') && document.querySelector('#overlay #asPlanFeeLimit').innerText.indexOf('0.01 Z0') >= 0 && !!document.querySelector('#overlay #asPlanBond') && document.querySelector('#overlay #asPlanBond').innerText.indexOf('100 Z0') >= 0 && !document.querySelector('#overlay #asPlanReason') && !document.querySelector('#overlay #asModalErr') && !document.querySelector('#overlay #asPlanFeeExceeded') && !document.querySelector('#overlay #asPlanMergeFee')"
$liveBalancesWait = "window.__z0 && __z0.S.status && __z0.S.watch && __z0.S.watch.watch === true && __z0.S.watch.balance_state === 'live' && __z0.S.watch.spending_locked === true && !!document.querySelector('#view #liveBalancesCard') && !!document.querySelector('#view #liveBalancesCard #setWatch') && document.querySelector('#view #liveBalancesCard #setWatch').getAttribute('aria-checked') === 'true' && !!document.querySelector('#view #liveBalancesCard #watchStateChip') && document.querySelector('#view #liveBalancesCard #watchStateChip').innerText === 'Live' && !!document.querySelector('#view #liveBalancesCard #watchStateText') && document.querySelector('#view #liveBalancesCard #watchStateText').innerText.indexOf('Green \u2014 Live') >= 0 && document.querySelector('#view #liveBalancesCard #watchStateText').innerText.indexOf('synced node') >= 0 && !!document.querySelector('#view #liveBalancesCard #watchScannerState') && document.querySelector('#view #liveBalancesCard #watchScannerState').innerText.indexOf('Scanner ready \u2014 live full-view snapshot at height') >= 0 && !!document.querySelector('#view #watchLiveData') && !!document.querySelector('#view #watchBondedValue') && document.querySelector('#view #watchBondedValue').innerText.indexOf('500 Z0') >= 0 && document.querySelector('#view #watchBondCountValue').innerText === '5' && document.querySelector('#view #watchStakingValue').innerText.indexOf('4.26 Z0') >= 0 && document.querySelector('#view #watchBondSource').innerText.indexOf('Verified bond cache') >= 0 && document.querySelector('#view #watchBondSource').innerText.indexOf('cache height') >= 0 && document.querySelector('#view #watchRewardsText').innerText.indexOf('Claimable 1.2 Z0 of 4.26 Z0 unclaimed') >= 0 && document.querySelectorAll('#view #watchHistoryList tbody tr').length === 5 && !!document.querySelector('#view #liveBalancesCard #watchRevoke')"
$alertsWait = "window.__z0 && __z0.S.alerts && __z0.S.alerts.notifications === true && __z0.S.alerts.system_blocked === false && !!document.querySelector('#view #alertsCard') && !!document.querySelector('#view #alertsCard #setAlerts') && document.querySelector('#view #alertsCard #setAlerts').getAttribute('aria-checked') === 'true' && !!document.querySelector('#view #alertsCard #alertsStateChip') && document.querySelector('#view #alertsCard #alertsStateChip').innerText === 'On' && !document.querySelector('#view #alertsCard #alertsBlocked') && document.querySelectorAll('#view #alertsCard #alertsCategories [data-alert-cat]').length === 10 && document.querySelector('#view #alertCat_mining_reward') && document.querySelector('#view #alertCat_mining_reward').getAttribute('aria-checked') === 'true' && document.querySelector('#view #alertCat_mining_mature').getAttribute('aria-checked') === 'true' && document.querySelector('#view #alertCat_staking_reward').getAttribute('aria-checked') === 'true' && document.querySelector('#view #alertCat_staking_mature').getAttribute('aria-checked') === 'true' && document.querySelector('#view #alertCat_bond_failed').getAttribute('aria-checked') === 'false' && document.querySelectorAll('#view #alertsHistory .lrow').length >= 5 && document.querySelector('#view #alertsCard').innerText.toUpperCase().indexOf('8 OF 10 ON') >= 0"
$alertsBlockedWait = "window.__z0 && __z0.S.alerts && __z0.S.alerts.notifications === true && __z0.S.alerts.system_blocked === true && !!document.querySelector('#view #alertsCard') && !!document.querySelector('#view #alertsCard #alertsBlocked') && !!document.querySelector('#view #alertsCard #alertsAllowBtn') && !!document.querySelector('#view #alertsCard #alertsSettingsBtn') && !!document.querySelector('#view #alertsCard #setAlerts') && document.querySelector('#view #alertsCard #setAlerts').getAttribute('aria-checked') === 'true' && !document.querySelector('#view #alertsStateChip') && document.querySelectorAll('#view #alertsCard #alertsCategories [data-alert-cat]').length === 10 && document.querySelectorAll('#view #alertsHistory .lrow').length >= 3"
$asCardClip = "JSON.stringify((function(){var e=document.querySelector('#view #asCard'); if(!e) return null; var r=e.getBoundingClientRect(); return {x:Math.round(r.left+window.scrollX-8), y:Math.round(r.top+window.scrollY-8), w:Math.round(r.width+16), h:Math.round(r.height+16)};})())"
$saverForecastV2Clip = "JSON.stringify((function(){var e=document.querySelector('#view #saverForecastV2'); if(!e) return null; var r=e.getBoundingClientRect(); return {x:Math.round(r.left+window.scrollX-8), y:Math.round(r.top+window.scrollY-8), w:Math.round(r.width+16), h:Math.round(r.height+16)};})())"
function StorageWait([string]$state, [string]$phase = "") {
  $e = "window.__z0 && document.querySelector('#view [data-storage-saver]') && document.querySelector('#view [data-storage-saver]').getAttribute('data-saver-state') === '$state' && !!document.querySelector('#view [data-saver-switch]')"
  if ($phase) { $e = $e + " && document.querySelector('#view [data-storage-saver]').getAttribute('data-saver-phase') === '$phase' && !!document.querySelector('#view [data-saver-reserve]') && document.querySelector('#view [data-saver-reserve]').parentElement.innerText.indexOf('Time to the') >= 0 && !!document.querySelector('#view [data-saver-headline]') && document.querySelector('#view [data-saver-headline]').innerText.length > 0 && !!document.querySelector('#view [data-saver-summary]') && document.querySelector('#view [data-saver-summary]').innerText.length > 40" }
  return $e
}
# clip helpers (document coordinates, + padding)
$daemonClip = "JSON.stringify((function(){var cs=Array.prototype.slice.call(document.querySelectorAll('#view .card')); for(var i=0;i<cs.length;i++){var h=cs[i].querySelector('h2'); if(h && h.textContent.trim()==='Staking Daemon'){var r=cs[i].getBoundingClientRect(); return {x:Math.round(r.left+window.scrollX-8), y:Math.round(r.top+window.scrollY-8), w:Math.round(r.width+16), h:Math.round(r.height+16)};}} return null;})())"
$heroClip = "JSON.stringify((function(){var e=document.querySelector('#view .hero'); if(!e) return null; var r=e.getBoundingClientRect(); return {x:Math.round(r.left+window.scrollX-6), y:Math.round(r.top+window.scrollY-6), w:Math.round(r.width+12), h:Math.round(r.height+12)};})())"
$previewClipNineveh = "JSON.stringify((function(){var e=document.querySelector('#view .gz-choice[data-gz-choice=""nineveh""] .gz-thumb'); if(!e) return null; var r=e.getBoundingClientRect(); return {x:Math.round(r.left+window.scrollX-3), y:Math.round(r.top+window.scrollY-3), w:Math.round(r.width+6), h:Math.round(r.height+6)};})())"
$previewClipKyoto = "JSON.stringify((function(){var e=document.querySelector('#view .gz-choice[data-gz-choice=""kyoto""] .gz-thumb'); if(!e) return null; var r=e.getBoundingClientRect(); return {x:Math.round(r.left+window.scrollX-3), y:Math.round(r.top+window.scrollY-3), w:Math.round(r.width+6), h:Math.round(r.height+6)};})())"

# name, state(set), sv(saver), extra /__state query, tab, sub, theme, w, h, dpr, mode(full|viewport),
# maxh (full-page clip cap), wait, prep, prepWait, clip, pub (published file name under PublishDir)
$shots = @(
  # ---------------- Overview: five themes, desktop / phone / tablet landscape ----------------
  # v3.2.0 additional scope: every Overview shot runs with the synthetic live-balances watch
  # snapshot (&watch=live) so the Wallet Balance Snapshot card (#ovSnapshot) shows the Live/Green
  # read-only full-view state (spendable 10 Z0, immature 5.4321 Z0, bonded 500 Z0, total 515.4321 Z0).
  @{ n = "01-overview-desktop-dark"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $ovWatchWait; pub = "overview.png" },
  @{ n = "02-overview-desktop-light"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $ovWatchWait; pub = "theme-light-overview.png" },
  @{ n = "03-overview-desktop-eclipse"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "eclipse"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $ovWatchWait; pub = "theme-eclipse-overview.png" },
  @{ n = "04-overview-desktop-nineveh"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "nineveh"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $ovWatchWait; pub = "theme-nineveh-overview.png" },
  @{ n = "05-overview-desktop-kyoto"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "kyoto"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $ovWatchWait; pub = "theme-kyoto-overview.png" },
  @{ n = "06-overview-phone-dark"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $ovWatchWait },
  @{ n = "07-overview-phone-light"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "light"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $ovWatchWait },
  @{ n = "08-overview-phone-eclipse"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "eclipse"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $ovWatchWait; pub = "theme-eclipse-phone.png" },
  @{ n = "09-overview-phone-nineveh"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "nineveh"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $ovWatchWait },
  @{ n = "10-overview-phone-kyoto"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "kyoto"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $ovWatchWait; pub = "theme-kyoto-phone.png" },
  @{ n = "11-overview-tablet-landscape-dark"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "dark"; w = 1280; h = 800; dpr = 1; mode = "viewport"; wait = $ovWatchWait },
  @{ n = "12-overview-tablet-landscape-eclipse"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "eclipse"; w = 1280; h = 800; dpr = 1; mode = "viewport"; wait = $ovWatchWait },
  @{ n = "13-overview-tablet-landscape-nineveh"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "nineveh"; w = 1280; h = 800; dpr = 1; mode = "viewport"; wait = $ovWatchWait; pub = "theme-nineveh-tablet.png" },
  @{ n = "14-overview-tablet-landscape-kyoto"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "kyoto"; w = 1280; h = 800; dpr = 1; mode = "viewport"; wait = $ovWatchWait },
  # ---------------- Wallet: dark / light / custom themes (watch=live -> #wSnapshot 12 fields + per-field sources) ----------------
  @{ n = "15-wallet-desktop-dark"; st = "full"; sv = "base"; q = "watch=live"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $walletWatchWait; pub = "wallet.png" },
  @{ n = "16-wallet-desktop-light"; st = "full"; sv = "base"; q = "watch=live"; tab = "wallet"; sub = ""; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $walletWatchWait },
  @{ n = "17-wallet-desktop-eclipse"; st = "full"; sv = "base"; q = "watch=live"; tab = "wallet"; sub = ""; th = "eclipse"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $walletWatchWait; pub = "theme-eclipse-wallet.png" },
  @{ n = "18-wallet-desktop-nineveh"; st = "full"; sv = "base"; q = "watch=live"; tab = "wallet"; sub = ""; th = "nineveh"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $walletWatchWait },
  @{ n = "19-wallet-desktop-kyoto"; st = "full"; sv = "base"; q = "watch=live"; tab = "wallet"; sub = ""; th = "kyoto"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $walletWatchWait },
  @{ n = "20-wallet-phone-dark"; st = "full"; sv = "base"; q = "watch=live"; tab = "wallet"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $walletWatchWait },
  @{ n = "21-wallet-phone-eclipse"; st = "full"; sv = "base"; q = "watch=live"; tab = "wallet"; sub = ""; th = "eclipse"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $walletWatchWait },
  # ---------------- Guided recovery (v3.2.0): synthetic vote-journal host mismatch ----------------
  @{ n = "22-recovery-banner-desktop-dark"; st = "full"; sv = "base"; q = "vj=wallet"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $vjWalletWait; pub = "recovery-banner.png" },
  @{ n = "23-recovery-banner-desktop-eclipse"; st = "full"; sv = "base"; q = "vj=wallet"; tab = "wallet"; sub = ""; th = "eclipse"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $vjWalletWait },
  @{ n = "24-recovery-banner-phone-dark"; st = "full"; sv = "base"; q = "vj=wallet"; tab = "wallet"; sub = ""; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $vjWalletWait },
  @{ n = "25-recovery-banner-phone-eclipse"; st = "full"; sv = "base"; q = "vj=wallet"; tab = "wallet"; sub = ""; th = "eclipse"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $vjWalletWait },
  @{ n = "26-recovery-review-desktop-dark"; st = "full"; sv = "base"; q = "vj=wallet&vjbackup=match"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1700; dpr = 1; mode = "viewport"; wait = $vjWalletWait; prep = "vjOpenReview('wallet')"; prepWait = $vjReviewWait; pub = "recovery-review.png" },
  @{ n = "27-recovery-review-desktop-eclipse"; st = "full"; sv = "base"; q = "vj=wallet&vjbackup=match"; tab = "wallet"; sub = ""; th = "eclipse"; w = 1440; h = 1700; dpr = 1; mode = "viewport"; wait = $vjWalletWait; prep = "vjOpenReview('wallet')"; prepWait = $vjReviewWait },
  @{ n = "28-recovery-review-desktop-light"; st = "full"; sv = "base"; q = "vj=wallet&vjbackup=match"; tab = "wallet"; sub = ""; th = "light"; w = 1440; h = 1700; dpr = 1; mode = "viewport"; wait = $vjWalletWait; prep = "vjOpenReview('wallet')"; prepWait = $vjReviewWait },
  @{ n = "28b-recovery-review-desktop-dark-viewport"; st = "full"; sv = "base"; q = "vj=wallet&vjbackup=match"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $vjWalletWait; prep = "vjOpenReview('wallet')"; prepWait = $vjReviewWait },
  @{ n = "29-recovery-redacted-details-desktop-dark"; st = "full"; sv = "base"; q = "vj=wallet&vjleak=1"; tab = "wallet"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $vjWalletWait; prep = "vjOpenDetails('wallet')"; prepWait = $vjDetailsWait },
  # ---------------- Staking & Voting ----------------
  @{ n = "30-staking-overview-desktop-dark"; st = "full"; sv = "base"; tab = "staking"; sub = "overview"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2600; wait = $stakeOvWait },
  @{ n = "31-staking-bonds-desktop-dark"; st = "full"; sv = "base"; tab = "staking"; sub = "bonds"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $bondsWait },
  @{ n = "32-staking-voting-desktop-dark"; st = "full"; sv = "base"; tab = "staking"; sub = "voting"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $voteWait; pub = "staking-voting.png" },
  @{ n = "33-staking-voting-desktop-light"; st = "full"; sv = "base"; tab = "staking"; sub = "voting"; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $voteWait },
  @{ n = "34-staking-daemon-card"; st = "full"; sv = "base"; q = "daemon=0"; tab = "staking"; sub = "overview"; th = "dark"; w = 1440; h = 1000; dpr = 2; mode = "viewport"; wait = $stakeOvWait; clip = $daemonClip; pub = "attestations.webp" },
  # ---------------- Rewards ----------------
  @{ n = "35-rewards-desktop-dark"; st = "full"; sv = "base"; q = "watch=live"; tab = "rewards"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2600; wait = $rewardsWatchWait; pub = "rewards.png" },
  @{ n = "36-rewards-desktop-light"; st = "full"; sv = "base"; q = "watch=live"; tab = "rewards"; sub = ""; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $rewardsWatchWait },
  # ---------------- Mining ----------------
  @{ n = "37-mining-desktop-dark"; st = "mining"; sv = "base"; tab = "mining"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2600; wait = $miningWait; pub = "mining.png" },
  @{ n = "38-mining-desktop-light"; st = "mining"; sv = "base"; tab = "mining"; sub = ""; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $miningWait },
  # ---------------- Node & Storage ----------------
  @{ n = "39-node-storage-desktop-dark"; st = "full"; sv = "base"; tab = "node"; sub = "node"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2600; wait = $nodeWait; pub = "node-storage.png" },
  # v3.2.0 truthful Storage Saver: filling phase (synthetic owner-like fixture: tip 57,793, depth 20,160, first full proof 53,001)
  # v3.2.0 additional scope: &contract=1 adds storage_saver.forecast.contract (real
  # forecast::contract_eval over the same forecast inputs), rendered as #saverForecastV2.
  @{ n = "40-storage-saver-filling-desktop-dark"; st = "full"; sv = "base"; q = "phase=filling&contract=1"; tab = "node"; sub = "storage"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 4600; wait = ((StorageWait "active" "filling") + " && " + $contractFillingWait); pub = "storage-saver.png" },
  @{ n = "41-storage-saver-filling-desktop-light"; st = "full"; sv = "base"; q = "phase=filling&contract=1"; tab = "node"; sub = "storage"; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 4600; wait = ((StorageWait "active" "filling") + " && " + $contractFillingWait) },
  @{ n = "42-storage-saver-desktop-dark"; st = "full"; sv = "active"; q = "contract=1"; tab = "node"; sub = "storage"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 3600; wait = ((StorageWait "active") + " && " + $contractWait) },
  @{ n = "43-storage-saver-waiting-desktop-dark"; st = "full"; sv = "waiting"; q = "contract=1"; tab = "node"; sub = "storage"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 3800; wait = ((StorageWait "waiting") + " && " + $contractWait) },
  @{ n = "44-storage-saver-filling-phone-dark"; st = "full"; sv = "base"; q = "phase=filling&contract=1"; tab = "node"; sub = "storage"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = ((StorageWait "active" "filling") + " && " + $contractFillingWait); pub = "phone-storage.png" },
  # ---------------- System ----------------
  @{ n = "45-system-resources-desktop-dark"; st = "full"; sv = "base"; tab = "system"; sub = "resources"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $resWait; pub = "system-resources.png" },
  @{ n = "46-system-services-desktop-dark"; st = "full"; sv = "base"; tab = "system"; sub = "services"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $svcWait; pub = "system-services.png" },
  @{ n = "47-system-services-phone-dark"; st = "full"; sv = "base"; tab = "system"; sub = "services"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $svcWait },
  @{ n = "48-system-device-tablet-dark"; st = "full"; sv = "base"; tab = "system"; sub = "device"; th = "dark"; w = 800; h = 1280; dpr = 1; mode = "viewport"; wait = $devWait; pub = "tablet-device.png" },
  # ---------------- Settings ----------------
  @{ n = "49-settings-wallet-security-desktop-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "wallet"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $walSecWait },
  @{ n = "50-settings-access-security-desktop-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "access"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $accWait; pub = "security.png" },
  @{ n = "51-settings-access-security-phone-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "access"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $accWait },
  # Five-theme picker: previews + pressed state in every theme; 52 is the published README image (Original Dark selected)
  @{ n = "52-settings-appearance-desktop-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "appearance"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 1800; wait = $appWait; pub = "settings-appearance.png" },
  @{ n = "53-settings-appearance-desktop-light"; st = "full"; sv = "base"; tab = "settings"; sub = "appearance"; th = "light"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 1800; wait = $appWait },
  @{ n = "54-settings-appearance-desktop-eclipse"; st = "full"; sv = "base"; tab = "settings"; sub = "appearance"; th = "eclipse"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 1800; wait = $appWait },
  @{ n = "55-settings-appearance-desktop-nineveh"; st = "full"; sv = "base"; tab = "settings"; sub = "appearance"; th = "nineveh"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 1800; wait = $appWait },
  @{ n = "56-settings-appearance-desktop-kyoto"; st = "full"; sv = "base"; tab = "settings"; sub = "appearance"; th = "kyoto"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 1800; wait = $appWait },
  @{ n = "57-settings-updates-available-desktop-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "updates"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $updUnconfWait; prep = $updPrep; prepWait = $updWait },
  @{ n = "58-settings-updates-uptodate-desktop-dark"; st = "full"; sv = "base"; q = "update=uptodate"; tab = "settings"; sub = "updates"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $updUnconfWait; prep = $updPrep; prepWait = $updUpToDateWait; pub = "updates.png" },
  @{ n = "59-settings-updates-available-phone-dark"; st = "full"; sv = "base"; tab = "settings"; sub = "updates"; th = "dark"; w = 390; h = 844; dpr = 2; mode = "viewport"; wait = $updUnconfWait; prep = $updPrep; prepWait = $updWait },
  # ---------------- v3.2.0 additional scope: Automatic Staking approval mode, live balances, wallet alerts, forecast contract ----------------
  @{ n = "60-settings-staking-automation-desktop-dark"; st = "full"; sv = "base"; q = "auto=approval"; tab = "settings"; sub = "staking"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 3000; wait = $autoSettingsWait; pub = "settings-staking-automation.png" },
  @{ n = "61-settings-wallet-security-live-balances-desktop-dark"; st = "locked"; sv = "base"; q = "watch=locked"; tab = "settings"; sub = "wallet"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 3200; wait = $liveBalancesWait; pub = "settings-live-balances.png" },
  @{ n = "62-settings-alerts-enabled-desktop-dark"; st = "full"; sv = "base"; q = "alerts=on"; tab = "settings"; sub = "alerts"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 3600; wait = $alertsWait; pub = "settings-alerts.png" },
  @{ n = "63-settings-alerts-blocked-desktop-dark"; st = "full"; sv = "base"; q = "alerts=blocked"; tab = "settings"; sub = "alerts"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 3600; wait = $alertsBlockedWait; pub = "settings-alerts-blocked.png" },
  @{ n = "64-staking-overview-auto-approval-desktop-dark"; st = "full"; sv = "base"; q = "auto=approval"; tab = "staking"; sub = "overview"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 3600; wait = $asCardApprovalWait },
  @{ n = "65-staking-auto-card-approval-required"; st = "full"; sv = "base"; q = "auto=approval"; tab = "staking"; sub = "overview"; th = "dark"; w = 1440; h = 1000; dpr = 2; mode = "viewport"; wait = $asCardApprovalWait; clip = $asCardClip; pub = "automatic-staking.png" },
  @{ n = "66-staking-auto-approval-modal-desktop-dark"; st = "full"; sv = "base"; q = "auto=approval"; tab = "staking"; sub = "overview"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "viewport"; wait = $asCardApprovalWait; prep = $asModalPrep; prepWait = $asModalWait; pub = "automatic-staking-approval.png" },
  @{ n = "67-staking-auto-card-prep-paid-unresolved"; st = "full"; sv = "base"; q = "auto=prep_paid"; tab = "staking"; sub = "overview"; th = "dark"; w = 1440; h = 1000; dpr = 2; mode = "viewport"; wait = $asCardUnresolvedWait; clip = $asCardClip; pub = "automatic-staking-unresolved.png" },
  @{ n = "68-staking-overview-auto-prep-paid-desktop-dark"; st = "full"; sv = "base"; q = "auto=prep_paid"; tab = "staking"; sub = "overview"; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 4200; wait = $asCardUnresolvedWait },
  @{ n = "69-staking-auto-card-unknown-outcome"; st = "full"; sv = "base"; q = "auto=unknown"; tab = "staking"; sub = "overview"; th = "dark"; w = 1440; h = 1000; dpr = 2; mode = "viewport"; wait = $asCardUnknownWait; clip = $asCardClip },
  @{ n = "70-overview-locked-live-watch-desktop-dark"; st = "locked"; sv = "base"; q = "watch=locked"; tab = "overview"; sub = ""; th = "dark"; w = 1440; h = 1000; dpr = 1; mode = "full"; maxh = 2400; wait = $ovWatchLockedWait; pub = "live-balances-locked.png" },
  @{ n = "71-storage-forecast-v2-section"; st = "full"; sv = "base"; q = "phase=filling&contract=1"; tab = "node"; sub = "storage"; th = "dark"; w = 1440; h = 1000; dpr = 2; mode = "viewport"; wait = ((StorageWait "active" "filling") + " && " + $contractFillingWait); clip = $saverForecastV2Clip; pub = "storage-forecast.png" },
  # ---------------- local-only building blocks for the README banner (not published individually) ----------------
  @{ n = "90-hero-eclipse"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "eclipse"; w = 1440; h = 1000; dpr = 2; mode = "viewport"; wait = $ovWatchWait; clip = $heroClip },
  @{ n = "91-hero-nineveh"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "nineveh"; w = 1440; h = 1000; dpr = 2; mode = "viewport"; wait = $ovWatchWait; clip = $heroClip },
  @{ n = "92-hero-kyoto"; st = "full"; sv = "base"; q = "watch=live"; tab = "overview"; sub = ""; th = "kyoto"; w = 1440; h = 1000; dpr = 2; mode = "viewport"; wait = $ovWatchWait; clip = $heroClip },
  @{ n = "93-preview-nineveh"; st = "full"; sv = "base"; tab = "settings"; sub = "appearance"; th = "dark"; w = 1440; h = 1000; dpr = 2; mode = "viewport"; wait = $appWait; clip = $previewClipNineveh },
  @{ n = "94-preview-kyoto"; st = "full"; sv = "base"; tab = "settings"; sub = "appearance"; th = "dark"; w = 1440; h = 1000; dpr = 2; mode = "viewport"; wait = $appWait; clip = $previewClipKyoto }
)

# ---- banner composition (local HTML/CSS rendered by headless Chrome; data: URIs and system fonts only) ----
function New-Banner([string]$bannerOut) {
  $need = @("90-hero-eclipse.png", "91-hero-nineveh.png", "92-hero-kyoto.png")
  foreach ($f in $need) { if (-not (Test-Path (Join-Path $outPath $f))) { throw "Banner source capture missing: $f (run the capture first)" } }
  $hasPrevN = Test-Path (Join-Path $outPath "93-preview-nineveh.png")
  $hasPrevK = Test-Path (Join-Path $outPath "94-preview-kyoto.png")
  function ImgUri([string]$name) {
    $p = Join-Path $outPath $name
    if (-not (Test-Path $p)) { return "" }
    return "data:image/png;base64," + [Convert]::ToBase64String([System.IO.File]::ReadAllBytes($p))
  }
  $eclipse = ImgUri "90-hero-eclipse.png"
  $nineveh = ImgUri "91-hero-nineveh.png"
  $kyoto = ImgUri "92-hero-kyoto.png"
  $prevN = if ($hasPrevN) { ImgUri "93-preview-nineveh.png" } else { "" }
  $prevK = if ($hasPrevK) { ImgUri "94-preview-kyoto.png" } else { "" }
  $smallCards = if ($prevN -and $prevK) {
    @"
      <div class="mini"><div class="mini-img"><img src="$prevN" alt=""></div><div class="mini-lbl"><b>Nineveh</b><span>Lapis and gold</span></div></div>
      <div class="mini"><div class="mini-img"><img src="$prevK" alt=""></div><div class="mini-lbl"><b>Kyoto</b><span>Ink and blossom</span></div></div>
"@
  } else {
    @"
      <div class="mini"><div class="mini-img"><img src="$nineveh" alt=""></div><div class="mini-lbl"><b>Nineveh</b><span>Lapis and gold</span></div></div>
      <div class="mini"><div class="mini-img"><img src="$kyoto" alt=""></div><div class="mini-lbl"><b>Kyoto</b><span>Ink and blossom</span></div></div>
"@
  }
  $html = @"
<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Gabara Z0 Android v3.2.0</title>
<style>
  *{box-sizing:border-box;margin:0;padding:0}
  html,body{width:1600px;height:600px;overflow:hidden}
  body{font-family:"Segoe UI","Helvetica Neue",Arial,sans-serif;color:#eef3ff;background:#070b16;position:relative}
  .bg{position:absolute;inset:0;
    background:
      radial-gradient(760px 520px at 84% 38%, rgba(46,196,182,.24), transparent 63%),
      radial-gradient(700px 460px at 62% 112%, rgba(120,86,255,.22), transparent 62%),
      radial-gradient(520px 360px at 4% -4%, rgba(32,96,168,.34), transparent 70%),
      linear-gradient(132deg,#070b16 0%,#0b1224 46%,#171128 100%);}
  .stars{position:absolute;inset:0;opacity:.55;
    background-image:
      radial-gradient(1.4px 1.4px at 12% 22%, #cfe8ff 60%, transparent 61%),
      radial-gradient(1.2px 1.2px at 26% 68%, #9fb8e8 60%, transparent 61%),
      radial-gradient(1.6px 1.6px at 41% 14%, #e8f6ff 60%, transparent 61%),
      radial-gradient(1.2px 1.2px at 58% 82%, #b6c8ff 60%, transparent 61%),
      radial-gradient(1.5px 1.5px at 67% 26%, #d8fff8 60%, transparent 61%),
      radial-gradient(1.1px 1.1px at 74% 64%, #cfe8ff 60%, transparent 61%),
      radial-gradient(1.6px 1.6px at 88% 18%, #ffffff 60%, transparent 61%),
      radial-gradient(1.2px 1.2px at 94% 76%, #b9f3ea 60%, transparent 61%),
      radial-gradient(1.3px 1.3px at 6% 84%, #cfe8ff 60%, transparent 61%),
      radial-gradient(1.2px 1.2px at 33% 40%, #a9dcff 60%, transparent 61%);}
  .glowline{position:absolute;left:0;right:0;bottom:0;height:4px;background:linear-gradient(90deg,#2ec4b6 0%,#5b8def 38%,#b06cff 66%,#e2574c 100%);opacity:.9}
  .left{position:absolute;left:68px;top:70px;width:590px}
  .eyebrow{font-size:14px;letter-spacing:.34em;font-weight:700;color:#7fe3d8;text-transform:uppercase}
  h1{font-family:Georgia,"Times New Roman",serif;font-weight:700;font-size:82px;line-height:1.02;margin-top:20px;color:#f6f9ff;letter-spacing:-.5px}
  h1 .ver{display:block;font-size:40px;line-height:1.2;margin-top:8px;color:#8fe9dd;letter-spacing:.01em;font-family:"Segoe UI",Arial,sans-serif;font-weight:700}
  .rule{width:92px;height:4px;border-radius:2px;background:linear-gradient(90deg,#2ec4b6,#5b8def);margin-top:26px}
  .tag{margin-top:22px;font-size:21px;line-height:1.55;color:#c8d5ee;font-weight:500}
  .tag b{color:#ffffff;font-weight:600}
  .made{margin-top:36px;display:inline-flex;align-items:center;gap:11px;padding:10px 18px 10px 12px;border:1px solid rgba(140,220,215,.35);border-radius:999px;background:rgba(10,20,36,.55);font-size:16px;font-weight:600;color:#e9f6ff;letter-spacing:.02em}
  .made .dot{width:24px;height:24px;border-radius:50%;background:radial-gradient(circle at 42% 42%,#bff8ef 0 18%,#2ec4b6 22% 46%,#0b1224 50% 64%,#2ec4b6 68% 100%);box-shadow:0 0 14px rgba(46,196,182,.65)}
  .right{position:absolute;left:910px;top:64px;width:624px}
  .caprow{display:flex;align-items:center;gap:9px;font-size:13px;letter-spacing:.16em;text-transform:uppercase;font-weight:700;color:#9fe9e1;margin-bottom:9px}
  .caprow i{display:inline-block;width:9px;height:9px;border-radius:50%;background:#2ec4b6;box-shadow:0 0 10px rgba(46,196,182,.8)}
  .hero{position:relative;border-radius:16px;overflow:hidden;border:1px solid rgba(120,230,220,.45);box-shadow:0 24px 56px rgba(0,0,0,.55),0 0 0 1px rgba(0,0,0,.35)}
  .hero.main{width:624px}
  .hero img{display:block;width:100%}
  .minis{display:flex;gap:20px;margin-top:18px}
  .mini{flex:1 1 0;border-radius:14px;overflow:hidden;border:1px solid rgba(255,214,150,.4);box-shadow:0 16px 36px rgba(0,0,0,.5);background:#0c1322}
  .mini .mini-img img{display:block;width:100%;height:auto}
  .mini .mini-lbl{display:flex;align-items:baseline;justify-content:space-between;gap:8px;padding:9px 13px 10px;background:rgba(9,16,30,.92);border-top:1px solid rgba(255,255,255,.07)}
  .mini .mini-lbl b{font-size:14px;letter-spacing:.1em;text-transform:uppercase;color:#ffe3bd;font-weight:700}
  .mini .mini-lbl span{font-size:12px;color:#b9c6de}
  .mini:last-child{border-color:rgba(240,150,140,.42)}
  .mini:last-child .mini-lbl b{color:#ffd3cb}
</style></head>
<body>
  <div class="bg"></div><div class="stars"></div>
  <div class="left">
    <div class="eyebrow">Gabara Z0 Node &middot; Android</div>
    <h1>Gabara Z0<span class="ver">Android v3.2.0</span></h1>
    <div class="rule"></div>
    <div class="tag"><b>Automatic staking &mdash; approval mode</b> &middot; <b>Wallet alerts</b><br><b>Live balances while locked</b> &middot; <b>Guided recovery</b><br><b>Truthful Storage Saver</b> &middot; <b>Five themes</b> &middot; <b>Z0 v3.0.2</b></div>
    <div class="made"><span class="dot"></span>Made by Gabara</div>
  </div>
  <div class="right">
    <div class="caprow"><i></i>Eclipse &middot; large eye in the hero</div>
    <div class="hero main"><img id="im-eclipse" src="$eclipse" alt=""></div>
    <div class="minis">
$smallCards
    </div>
  </div>
  <div class="glowline"></div>
  <script>
    window.__bannerReady = false;
    (function(){
      var imgs = Array.prototype.slice.call(document.images);
      Promise.all(imgs.map(function(i){ try { return i.decode ? i.decode() : Promise.resolve(); } catch(e){ return Promise.resolve(); } }))
        .then(function(){ return new Promise(function(r){ setTimeout(r, 250); }); })
        .then(function(){ window.__bannerReady = true; })
        .catch(function(){ window.__bannerReady = true; });
    })();
  </script>
</body></html>
"@
  $tmpDir = Join-Path $env:TEMP ("z0-banner-v320-" + [guid]::NewGuid().ToString("N"))
  New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
  $htmlPath = Join-Path $tmpDir "banner.html"
  try {
    [System.IO.File]::WriteAllText($htmlPath, $html, (New-Object System.Text.UTF8Encoding($false)))
    $fileUrl = "file:///" + ($htmlPath -replace '\\', '/')
    Send-Cdp "Emulation.setDeviceMetricsOverride" @{ width = 1600; height = 600; deviceScaleFactor = 1; mobile = $false } | Out-Null
    Send-Cdp "Page.navigate" @{ url = $fileUrl } | Out-Null
    $ready = Wait-Expr "window.__bannerReady === true" 15
    Start-Sleep -Milliseconds 450
    $shot = Send-Cdp "Page.captureScreenshot" @{ format = "png"; captureBeyondViewport = $false }
    if (-not $shot.result -or -not $shot.result.data) { throw ("Banner capture failed: " + $(if ($shot.error) { $shot.error.message } else { "no image" })) }
    $bytes = [Convert]::FromBase64String($shot.result.data)
    [System.IO.File]::WriteAllBytes($bannerOut, $bytes)
    $dim = Get-PngSize $bytes
    return @([int]$dim[0], [int]$dim[1])
  } finally {
    try { Remove-Item -Recurse -Force $tmpDir -ErrorAction SilentlyContinue } catch { }
  }
}

# ---- fixture identity gate (before anything is captured) ----
$identity = $null
if (-not $BannerOnly) {
  $identity = Assert-FixtureIdentity
  Write-Output ("fixture identity OK: {0}  app_version='{1}'  core_version='{2}'  upstream_z0_version='{3}'" -f $Base, $identity.app_version, $identity.core_version, $identity.upstream_z0_version)
}

$prof = Join-Path $env:TEMP ("z0-cdp-v320-" + [guid]::NewGuid().ToString("N"))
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
  # theme settle: data-theme/data-gabara applied, hero scenery + eye mounted, Appearance previews painted
  function ThemeSettleExpr([string]$th) {
    $base = $ThemeBase[$th]
    $gab = if ($CustomThemes -contains $th) { $th } else { "" }
    return "(function(){var r=document.documentElement; if(r.getAttribute('data-theme')!=='$base') return false; if((r.getAttribute('data-gabara')||'')!=='$gab') return false; var hero=document.querySelector('#view .hero-left'); if('$gab' && hero && !hero.querySelector('canvas.gz-scenery')) return false; var ring=document.querySelector('#view .hero-ring'); if(ring){ if('$gab'==='eclipse'){ if(!ring.querySelector('canvas.gz-real-eye')) return false; } else { if(!ring.querySelector('canvas,svg')) return false; } } var app=document.querySelector('#view .gz-options'); if(app && app.querySelectorAll('.gz-thumb canvas').length<3) return false; return true;})()"
  }
  function ThemeInfoExpr {
    return "JSON.stringify((function(){var r=document.documentElement; var p=document.querySelector('#view [data-gz-choice][aria-pressed=""true""]'); var c=document.querySelector('#view .hero-ring canvas'); return {base:r.getAttribute('data-theme')||'', gab:r.getAttribute('data-gabara')||'', pressed:p?p.getAttribute('data-gz-choice'):'', eye:c?(c.className||'canvas'):'', scenery:!!document.querySelector('#view .gz-scenery'), skins:(document.querySelector('#view .gz-options')?document.querySelectorAll('#view .gz-options .gz-thumb canvas').length:0)};})())"
  }
  Send-Cdp "Page.enable" $null | Out-Null
  Send-Cdp "Runtime.enable" $null | Out-Null

  # ============================ screenshots ============================
  $results = @()
  if (-not $BannerOnly) {
    foreach ($s in $shots) {
      if ($Only -and ($s.n -notmatch $Only)) { continue }
      # re-check the fixture identity before every shot (never accept a result from a foreign server)
      Get-StatusIdentity | Out-Null
      $sv = if ($s.ContainsKey("sv") -and $s.sv) { $s.sv } else { "base" }
      $extra = if ($s.ContainsKey("q")) { $s.q } else { "" }
      $th = if ($s.ContainsKey("th") -and $s.th) { $s.th } else { "dark" }
      Set-State $s.st $sv $extra
      Set-Viewport $s.w $s.h $s.dpr
      $url = "$Base/?shot=1&tab=$($s.tab)&sub=$($s.sub)&theme=$th&_t=$([DateTime]::Now.Ticks)"
      $ready = Go $url $s.wait 20
      Start-Sleep -Milliseconds 550
      $themeOk = Wait-Expr (ThemeSettleExpr $th) 8
      Start-Sleep -Milliseconds 600
      if ($s.ContainsKey("prep")) {
        Eval $s.prep | Out-Null
        if ($s.ContainsKey("prepWait")) { Wait-Expr $s.prepWait 15 | Out-Null }
        Start-Sleep -Milliseconds 400
      }
      Start-Sleep -Milliseconds 550
      $ti = (Eval (ThemeInfoExpr)) | ConvertFrom-Json
      $expBase = $ThemeBase[$th]
      $expGab = if ($CustomThemes -contains $th) { $th } else { "" }
      $themeBad = ""
      if (-not $ti -or $ti.base -ne $expBase -or $ti.gab -ne $expGab) { $themeBad = "theme applied '$($ti.base)/$($ti.gab)' expected '$expBase/$expGab'" }
      elseif ($s.tab -eq "settings" -and $s.sub -eq "appearance" -and $ti.pressed -ne $th) { $themeBad = "appearance pressed '$($ti.pressed)' expected '$th'" }
      if ($themeBad) {
        Write-Output ("THEME MISMATCH: " + $s.n + "  " + $themeBad)
        $results += ("FAILED  " + $s.n + "  " + $themeBad)
        continue
      }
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
      $line = ("{0}  {1}x{2}@{3}  img={4}x{5}  kind={6}  ready={7}  theme={8}/{9}  settle={10}  text={11}  width={12}  file={13}KB" -f $s.n, $s.w, $s.h, $s.dpr, $dim[0], $dim[1], $kind, $ready, $(if ($ti.gab) { $ti.gab } else { $ti.base }), $(if ($ti.pressed) { "pressed:" + $ti.pressed } elseif ($ti.eye) { "eye:" + $ti.eye } else { "ok" }), $themeOk, $meta.textLen, $overflow, [Math]::Round($bytes.Length / 1024))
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
  }
  # ============================ README banner (composed locally from synthetic captures) ============================
  if ((-not $SkipBanner -and $pubPath) -or $BannerOnly) {
    try {
      $bannerFile = Join-Path $outPath "banner-v3.2.0.png"
      $bdim = New-Banner $bannerFile
      $pubNote = ""
      if ($pubPath) {
        $dest = Join-Path $pubPath "banner-v3.2.0.png"
        Copy-Item -Force $bannerFile $dest
        $pubNote = "  pub=banner-v3.2.0.png"
      }
      $bl = ("banner-v3.2.0.png  img={0}x{1}  file={2}KB  source=local HTML/CSS, data URIs, system fonts{3}" -f $bdim[0], $bdim[1], [Math]::Round((Get-Item $bannerFile).Length / 1024), $pubNote)
      $results += $bl
      Write-Output $bl
    } catch {
      Write-Output ("BANNER FAILED: " + $_.Exception.Message)
      $results += ("FAILED  banner-v3.2.0.png  " + $_.Exception.Message)
    }
  }
  $hdr = @("# capture_v320.ps1 summary", ("# fixture: {0} app_version={1} core_version={2} upstream_z0_version={3}" -f $Base, $(if ($identity) { $identity.app_version } else { "(banner only)" }), $(if ($identity) { $identity.core_version } else { "" }), $(if ($identity) { $identity.upstream_z0_version } else { "" })))
  $summaryFile = Join-Path $outPath $(if ($BannerOnly) { "banner-summary.txt" } else { "capture-summary.txt" })
  @($hdr + $results) | Set-Content -Encoding UTF8 $summaryFile
  Write-Output ("captured: {0}" -f @($results | Where-Object { $_ -cnotmatch '^FAILED|^MISSING|^THEME|^BANNER' }).Count)
  if (@($results | Where-Object { $_ -cmatch '^FAILED|^MISSING|^THEME|^BANNER' }).Count -gt 0) { exit 3 }
} finally {
  try { if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue } } catch { }
  try { Remove-Item -Recurse -Force $prof -ErrorAction SilentlyContinue } catch { }
}
