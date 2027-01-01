/* acceptance.js - v3.2.0 release-checks in-page driver (TEST-ONLY).
 *
 * Injected by tests/ui/fixture_server.rs when the server runs with ACC_MODE=1 and the page is
 * opened with ?acceptance=1. It drives the REAL production dashboard (dashboard/src/ui.js: all
 * views and controls) in headless Chrome against the synthetic-chain adapter
 * (tests/acceptance/acc_adapter.rs).
 *
 * It never reads expected results. The only inputs are inputs-approval.json (/__acc/inputs) and
 * the harness meta (/__acc/meta). For every case it:
 *   1. seeds the synthetic world through POST /__acc/seed from the case INPUT only,
 *   2. performs the owner gestures through the rendered production UI controls,
 *   3. records real API JSON (/api/autostake/status, /api/watch/status, /api/alerts/status,
 *      /api/storage/forecast), values parsed ONLY from the visible rendered DOM, and the adapter
 *      runtime facts (GET /__acc/runtime),
 *   4. posts the raw artefacts to /__acc/evidence (<case>/{api.json,ui.txt,runtime.json}),
 *   5. finally posts observations.json and acceptance-report.json and exposes the report in
 *      <pre id="acceptanceReport"> for tests/acceptance/run_acceptance.ps1.
 *
 * Plain browser script: no modules, no web storage, no network beyond the local fixture server.
 */
(function () {
  "use strict";

  var META = null;
  var INPUTS = null;
  var OBS = { cases: {} };
  var ERRORS = [];
  var PROGRESS = { index: 0, total: 0, case: "boot", startedAt: Date.now(), done: false };

  // ------------------------------------------------------------------------------------------
  // Small utilities
  // ------------------------------------------------------------------------------------------
  function sleep(ms) {
    return new Promise(function (resolve) { setTimeout(resolve, ms); });
  }
  function q(sel) {
    try { return document.querySelector(sel); } catch (e) { return null; }
  }
  function qAll(sel) {
    try { return Array.prototype.slice.call(document.querySelectorAll(sel)); } catch (e) { return []; }
  }
  function normStr(s) {
    return String(s == null ? "" : s).replace(/\u00a0/g, " ").replace(/\s+/g, " ").trim();
  }
  function normText(el) {
    if (!el) return null;
    var s = (typeof el.innerText === "string" && el.innerText !== "") ? el.innerText : (el.textContent || "");
    return normStr(s);
  }
  function attr(el, name) {
    return el && el.getAttribute ? el.getAttribute(name) : null;
  }
  function isVisible(el) {
    if (!el) return false;
    try {
      if (el.hidden) return false;
      var cs = window.getComputedStyle(el);
      if (cs && (cs.display === "none" || cs.visibility === "hidden")) return false;
      var r = el.getBoundingClientRect();
      var hasBox = (r.width > 0 || r.height > 0 || el.getClientRects().length > 0);
      if (!hasBox) return false;
      return el.offsetParent !== null || cs.position === "fixed";
    } catch (e) {
      return false;
    }
  }
  function firstVisibleText(sel) {
    var els = qAll(sel);
    for (var i = 0; i < els.length; i++) {
      if (isVisible(els[i])) {
        var t = normText(els[i]);
        if (t) return t;
      }
    }
    for (var j = 0; j < els.length; j++) {
      var t2 = normText(els[j]);
      if (t2) return t2;
    }
    return null;
  }
  function firstVisible(sel) {
    var els = qAll(sel);
    for (var i = 0; i < els.length; i++) if (isVisible(els[i])) return els[i];
    return els.length ? els[0] : null;
  }

  async function waitFor(fn, timeoutMs, intervalMs) {
    var deadline = Date.now() + (timeoutMs || 5000);
    var step = intervalMs || 80;
    while (true) {
      var v = null;
      try { v = fn(); } catch (e) { v = null; }
      if (v) return v;
      if (Date.now() >= deadline) return null;
      await sleep(step);
    }
  }
  async function waitUntil(fn, timeoutMs, intervalMs) {
    var deadline = Date.now() + (timeoutMs || 5000);
    var step = intervalMs || 100;
    while (true) {
      var v = null;
      try { v = await fn(); } catch (e) { v = null; }
      if (v) return v;
      if (Date.now() >= deadline) return null;
      await sleep(step);
    }
  }

  function setNativeInputValue(el, value) {
    var proto = window.HTMLInputElement && window.HTMLInputElement.prototype;
    var desc = proto ? Object.getOwnPropertyDescriptor(proto, "value") : null;
    if (desc && typeof desc.set === "function") {
      desc.set.call(el, value);
    } else {
      el.value = value;
    }
    try { el.dispatchEvent(new Event("input", { bubbles: true })); } catch (e) {}
  }

  // ------------------------------------------------------------------------------------------
  // HTTP helpers (same-origin fixture server only)
  // ------------------------------------------------------------------------------------------
  async function postForm(path, params) {
    var body = new URLSearchParams();
    var keys = Object.keys(params || {});
    for (var i = 0; i < keys.length; i++) {
      var v = params[keys[i]];
      body.append(keys[i], v == null ? "" : String(v));
    }
    var r = await fetch(path, {
      method: "POST",
      headers: { "Content-Type": "application/x-www-form-urlencoded" },
      body: body.toString(),
      cache: "no-store"
    });
    var txt = await r.text();
    try {
      return JSON.parse(txt);
    } catch (e) {
      throw new Error("non-JSON response from " + path + " (HTTP " + r.status + "): " + txt.slice(0, 160));
    }
  }
  async function fetchText(path) {
    var r = await fetch(path, { method: "GET", cache: "no-store" });
    var txt = await r.text();
    return { status: r.status, ok: r.ok, text: txt };
  }
  async function getJsonSafe(path) {
    try {
      var r = await fetch(path, { method: "GET", cache: "no-store" });
      var txt = await r.text();
      var j = JSON.parse(txt);
      if (!j || typeof j !== "object") return null;
      return j;
    } catch (e) {
      return null;
    }
  }
  async function getJsonRequired(path) {
    var r = await fetchText(path);
    var j = null;
    try { j = JSON.parse(r.text); } catch (e) { throw new Error("non-JSON from " + path + ": " + r.text.slice(0, 120)); }
    if (!j || typeof j !== "object") throw new Error("bad JSON from " + path);
    if (j.error != null) throw new Error(path + " returned error: " + j.error);
    return j;
  }
  async function refreshStatusSafe() {
    try {
      var z = window.__z0;
      if (z && typeof z.refreshStatus === "function") {
        await z.refreshStatus(true);
        return true;
      }
      if (typeof window.refreshStatus === "function") {
        await window.refreshStatus(true);
        return true;
      }
    } catch (e) {}
    return false;
  }
  function openTab(tab, sub) {
    var z = window.__z0;
    if (!z || typeof z.openTab !== "function") throw new Error("production openTab is not available");
    if (sub == null) z.openTab(tab);
    else z.openTab(tab, sub);
  }
  function closeOverlaySafe() {
    try { if (typeof window.closeOverlay === "function") window.closeOverlay(true); } catch (e) {}
  }

  // ------------------------------------------------------------------------------------------
  // Input flattening (inputs-approval.json -> urlencoded seed form; values only, never contracts)
  // ------------------------------------------------------------------------------------------
  function flattenInput(input) {
    var out = {};
    var keys = Object.keys(input || {});
    for (var i = 0; i < keys.length; i++) {
      var k = keys[i];
      var v = input[k];
      if (v === null || v === undefined) out[k] = "";
      else if (Array.isArray(v)) {
        out[k] = v.map(function (x) { return (x === null || x === undefined) ? "" : String(x); }).join(",");
      } else if (typeof v === "boolean") out[k] = v ? "1" : "0";
      else out[k] = String(v);
    }
    return out;
  }

  function groupOf(id) {
    if (id === "combined-locked-maturity") return "combined";
    if (id.indexOf("storage-") === 0) return "storage";
    if (id.indexOf("view-") === 0) return "view";
    if (id.indexOf("settings-") === 0) return "settings";
    if (id.indexOf("alerts-") === 0) return "alerts";
    return "bond";
  }

  // ------------------------------------------------------------------------------------------
  // DOM parsing helpers (values come ONLY from the rendered text / aria-checked state)
  // ------------------------------------------------------------------------------------------
  function dashNull(s) {
    if (s == null) return null;
    var t = normStr(s);
    if (t === "" || t === "\u2014" || t === "\u2013" || t === "-") return null;
    return t;
  }
  function afterColon(text, label) {
    if (text == null) return null;
    var t = normStr(text);
    if (t.indexOf(label) === 0) return t.slice(label.length).trim();
    return null;
  }
  function z0TextToAtoms(txt) {
    if (txt == null) return null;
    var t = normStr(txt);
    if (t === "" || t === "\u2014" || t === "\u2013" || t === "-") return null;
    var m = /^([0-9][0-9,]*)(?:\.([0-9]+))?\s*Z0$/.exec(t);
    if (!m) return null;
    if (m[2] && m[2].length > 8) return null;
    var whole = m[1].replace(/,/g, "");
    var frac = ((m[2] || "") + "00000000").slice(0, 8);
    var n = Number(whole) * 1e8 + Number(frac);
    return Number.isSafeInteger(n) ? n : null;
  }
  function intOrNull(txt) {
    if (txt == null) return null;
    var t = normStr(txt).replace(/,/g, "");
    if (!/^-?\d+$/.test(t)) return null;
    var n = Number(t);
    return Number.isSafeInteger(n) ? n : null;
  }
  function leadingInt(txt) {
    if (txt == null) return null;
    var m = /^([0-9]+)/.exec(normStr(txt));
    if (!m) return null;
    var n = Number(m[1]);
    return Number.isSafeInteger(n) ? n : null;
  }
  function mapBalanceState(txt) {
    if (txt == null) return null;
    var t = normStr(txt).toLowerCase();
    if (t === "live") return "live";
    if (t === "stale") return "stale";
    if (t === "cached") return "cached";
    if (t === "unavailable") return "unavailable";
    if (t.indexOf("unavailable") === 0) return "unavailable";
    if (t.indexOf("cached") === 0) return "cached";
    if (t.indexOf("stale") === 0) return "stale";
    if (t.indexOf("live") === 0) return "live";
    return null;
  }
  function mapIndicator(txt) {
    if (txt == null) return null;
    var t = normStr(txt).toLowerCase();
    if (t.indexOf("green") === 0) return "green";
    if (t.indexOf("yellow") === 0) return "yellow";
    if (t.indexOf("red") === 0) return "red";
    return null;
  }
  function mapEye(txt) {
    if (txt == null) return null;
    var t = normStr(txt).toLowerCase();
    if (t === "eye open" || t.indexOf("eye open") === 0) return true;
    return false;
  }
  function mapSpendLock(txt) {
    if (txt == null) return null;
    var t = normStr(txt).toLowerCase();
    if (/unlocked/.test(t)) return false;
    if (/locked/.test(t)) return true;
    return null;
  }
  function mapAutoState(txt) {
    if (txt == null) return null;
    var t = normStr(txt).toLowerCase();
    if (t === "off") return "off";
    if (t === "waiting") return "waiting";
    if (t === "paused") return "paused";
    if (t === "approval required" || t === "approval") return "approval";
    if (t === "pending") return "pending";
    if (t === "confirmed") return "confirmed";
    if (t === "failed") return "failed";
    if (t.indexOf("approval") === 0) return "approval";
    if (t.indexOf("waiting") === 0) return "waiting";
    if (t.indexOf("paused") === 0) return "paused";
    if (t.indexOf("pending") === 0) return "pending";
    if (t.indexOf("confirmed") === 0) return "confirmed";
    if (t.indexOf("failed") === 0) return "failed";
    return null;
  }
  function parseConfirmedCount(txt) {
    if (txt == null) return null;
    var m = /Confirmed new bonds:\s*([0-9]+)/i.exec(normStr(txt));
    if (!m) return null;
    var n = Number(m[1]);
    return Number.isSafeInteger(n) ? n : null;
  }

  // ---- group readers ------------------------------------------------------------------------
  function readBondUi() {
    var lines = [];
    function t(sel) {
      var el = q(sel);
      var s = el ? normText(el) : null;
      lines.push(sel + ": " + (s == null ? "(absent)" : s));
      return s;
    }
    var stateTxt = t("#asState");
    var autoEl = q("#asAutoSwitch");
    var autoAttr = attr(autoEl, "aria-checked");
    lines.push("#asAutoSwitch aria-checked: " + (autoAttr == null ? "(absent)" : autoAttr));
    var countTxt = t("#asConfirmedCount");
    t("#asReason");
    t("#asNext");
    t("#asFeeInfo");
    var lockTxt = firstVisibleText("#spendLockState");
    lines.push("#spendLockState (visible): " + (lockTxt == null ? "(absent)" : lockTxt));
    var eyeTxt = firstVisibleText("#eyeStateText");
    lines.push("#eyeStateText (visible): " + (eyeTxt == null ? "(absent)" : eyeTxt));
    var histEl = q("#asHistory");
    if (histEl) lines.push("#asHistory: " + normStr(normText(histEl)).slice(0, 600));
    var ui = {};
    ui.auto = autoAttr === "true";
    ui.auto_state = mapAutoState(stateTxt);
    ui.confirmed_new_bonds = parseConfirmedCount(countTxt);
    ui.spending_locked = mapSpendLock(lockTxt);
    ui.eye_open = mapEye(eyeTxt);
    return { ui: ui, lines: lines };
  }

  function readWalletUi() {
    var lines = [];
    function t(sel) {
      var el = q(sel);
      var s = el ? normText(el) : null;
      lines.push(sel + ": " + (s == null ? "(absent)" : s));
      return s;
    }
    var stateTxt = t("#wBalanceState");
    var indTxt = t("#wIndicator");
    var eyeTxt = firstVisibleText("#eyeStateText");
    lines.push("#eyeStateText (visible): " + (eyeTxt == null ? "(absent)" : eyeTxt));
    var lockTxt = firstVisibleText("#spendLockState");
    lines.push("#spendLockState (visible): " + (lockTxt == null ? "(absent)" : lockTxt));
    var spendTxt = t("#wSpendableExact");
    var immTxt = t("#wImmatureExact");
    var bondTxt = t("#wBondedExact");
    var totTxt = t("#wTotalExact");
    var pcTxt = t("#wPendingChangeExact");
    var poTxt = t("#wPendingOutExact");
    var bcTxt = t("#wBondCount");
    t("#wDeposits");
    t("#wMiningRewards");
    t("#wStakingRewards");
    var shTxt = t("#wScanHeight");
    var nhTxt = t("#wNodeHeight");
    t("#wStatusText");
    var ui = {};
    ui.balance_state = mapBalanceState(stateTxt);
    ui.indicator = mapIndicator(indTxt);
    ui.eye_open = mapEye(eyeTxt);
    ui.spending_locked = mapSpendLock(lockTxt);
    ui.spendable_atoms = z0TextToAtoms(spendTxt);
    ui.immature_atoms = z0TextToAtoms(immTxt);
    ui.bonded_atoms = z0TextToAtoms(bondTxt);
    ui.total_atoms = z0TextToAtoms(totTxt);
    ui.pending_change_atoms = z0TextToAtoms(pcTxt);
    ui.pending_out_atoms = z0TextToAtoms(poTxt);
    ui.bond_count = leadingInt(bcTxt);
    ui.scan_height = intOrNull(shTxt);
    ui.node_height = intOrNull(nhTxt);
    return { ui: ui, lines: lines };
  }

  function readStakingSettingsUi() {
    var lines = [];
    var autoEl = q("#setAutoStake");
    var autoChecked = attr(autoEl, "aria-checked");
    lines.push("#autoStakeCard present: " + (q("#autoStakeCard") ? "yes" : "no"));
    lines.push("#setAutoStake aria-checked: " + (autoChecked == null ? "(absent)" : autoChecked));
    var stateTxt = q("#asSettingsState") ? normText(q("#asSettingsState")) : null;
    lines.push("#asSettingsState: " + (stateTxt == null ? "(absent)" : stateTxt));
    var termTxt = q("#asTerm") ? normText(q("#asTerm")) : null;
    lines.push("#asTerm: " + (termTxt == null ? "(absent)" : termTxt));
    var feeTxt = q("#asFeeLimit") ? String(q("#asFeeLimit").value) : null;
    lines.push("#asFeeLimit value: " + (feeTxt == null ? "(absent)" : feeTxt));
    var bgTxt = q("#asBgPerm") ? normText(q("#asBgPerm")) : null;
    lines.push("#asBgPerm: " + (bgTxt == null ? "(absent)" : bgTxt));
    var idTxt = q("#asIdentity") ? normText(q("#asIdentity")) : null;
    lines.push("#asIdentity: " + (idTxt == null ? "(absent)" : idTxt));
    var rev = q("#asRevoke");
    lines.push("#asRevoke disabled: " + (rev ? String(!!rev.disabled) : "(absent)"));
    return {
      ui: { auto: autoChecked === "true" },
      stateLabel: stateTxt,
      feeLimit: feeTxt,
      term: termTxt,
      bgPerm: bgTxt,
      identity: idTxt,
      lines: lines
    };
  }

  function readWalletSettingsUi() {
    var lines = [];
    var watchEl = q("#setWatch");
    var watchChecked = attr(watchEl, "aria-checked");
    lines.push("#liveBalancesCard present: " + (q("#liveBalancesCard") ? "yes" : "no"));
    lines.push("#setWatch aria-checked: " + (watchChecked == null ? "(absent)" : watchChecked));
    var fbEl = q("#setWatchFallback");
    var fbVal = fbEl ? String(fbEl.value) : null;
    lines.push("#setWatchFallback value: " + (fbVal == null ? "(absent)" : fbVal));
    var chipTxt = q("#watchStateChip") ? normText(q("#watchStateChip")) : null;
    lines.push("#watchStateChip: " + (chipTxt == null ? "(absent)" : chipTxt));
    var stateTxt = q("#watchStateText") ? normText(q("#watchStateText")) : null;
    lines.push("#watchStateText: " + (stateTxt == null ? "(absent)" : stateTxt));
    return {
      ui: { watch: watchChecked === "true", fallback_seconds: intOrNull(fbVal) },
      stateChip: chipTxt,
      stateText: stateTxt,
      lines: lines
    };
  }

  function readAlertsUi() {
    var lines = [];
    var el = q("#setAlerts");
    var checked = attr(el, "aria-checked");
    lines.push("#alertsCard present: " + (q("#alertsCard") ? "yes" : "no"));
    lines.push("#setAlerts aria-checked: " + (checked == null ? "(absent)" : checked));
    var chip = q("#alertsStateChip") ? normText(q("#alertsStateChip")) : null;
    lines.push("#alertsStateChip: " + (chip == null ? "(absent)" : chip));
    var blockedEl = q("#alertsBlocked");
    var blockedVisible = !!(blockedEl && isVisible(blockedEl));
    var blockedTxt = blockedEl ? normText(blockedEl) : null;
    lines.push("#alertsBlocked present: " + (blockedEl ? "yes" : "no") + " visible: " + blockedVisible + " text: " + (blockedTxt == null ? "(absent)" : blockedTxt));
    var histEl = q("#alertsHistory");
    var histTxt = histEl ? normText(histEl) : null;
    lines.push("#alertsHistory present: " + (histEl ? "yes" : "no"));
    if (histTxt != null) lines.push("#alertsHistory text: " + histTxt.slice(0, 1500));
    var ui = {};
    ui.notifications = checked === "true";
    ui.system_notifications_blocked = blockedVisible;
    return { ui: ui, lines: lines, historyText: histTxt };
  }

  function parseRateWithUnit(txt, label, unit) {
    var v = dashNull(afterColon(txt, label));
    if (v == null) return null;
    var m = new RegExp("^(-?[0-9]+(?:\\.[0-9]+)?)\\s+" + unit + "$").exec(v);
    return m ? m[1] : null;
  }
  function parseLabelText(txt, label) {
    var v = dashNull(afterColon(txt, label));
    return v == null ? null : v;
  }
  function parseLabelInt(txt, label, stripCommas) {
    var v = dashNull(afterColon(txt, label));
    if (v == null) return null;
    if (stripCommas) v = v.replace(/,/g, "");
    if (!/^-?\d+$/.test(v)) return null;
    var n = Number(v);
    return Number.isSafeInteger(n) ? n : null;
  }

  function readStorageUi() {
    var lines = [];
    function t(sel) {
      var el = q(sel);
      var s = el ? normText(el) : null;
      lines.push(sel + ": " + (s == null ? "(absent)" : s));
      return s;
    }
    var phaseT = t("#fcPhase");
    var measuredT = t("#fcMeasured");
    var eligT = t("#fcEligible");
    var remT = t("#fcRemaining");
    var daysT = t("#fcDays");
    var extraT = t("#fcExtra");
    var freeT = t("#fcFreeAfter");
    var modelT = t("#fcModel");
    var projMbT = t("#fcProjMb");
    var proj30T = t("#fcProj30");
    var rwEl = q("#fcReserveWarn");
    var cwEl = q("#fcReclaimWarn");
    var rwVisible = !!(rwEl && isVisible(rwEl));
    var cwVisible = !!(cwEl && isVisible(cwEl));
    lines.push("#fcReserveWarn present: " + (rwEl ? "yes" : "no") + " visible: " + rwVisible + (rwEl ? " text: " + normText(rwEl).slice(0, 200) : ""));
    lines.push("#fcReclaimWarn present: " + (cwEl ? "yes" : "no") + " visible: " + cwVisible + (cwEl ? " text: " + normText(cwEl).slice(0, 200) : ""));
    var ui = {};
    ui.phase = parseLabelText(phaseT, "Phase:");
    ui.measured_gb_day = parseRateWithUnit(measuredT, "Measured physical growth:", "GB\\/day");
    ui.eligibility = parseLabelInt(eligT, "First eligible block:", true);
    ui.remaining_blocks = parseLabelInt(remT, "Blocks to eligibility:", false);
    ui.days_to_eligibility = parseRateWithUnit(daysT, "Time to eligibility:", "days");
    ui.extra_gb = parseRateWithUnit(extraT, "Additional growth before eligibility:", "GB");
    ui.free_after_gb = parseRateWithUnit(freeT, "Free space after growth:", "GB");
    ui.model_label = parseLabelText(modelT, "Model:");
    ui.projected_mb_day = (projMbT == null) ? null : parseRateWithUnit(projMbT, "Projected rate:", "MB\\/day");
    ui.projected_30d_gb = parseRateWithUnit(proj30T, "30-day projection:", "GB");
    ui.reserve_warning = rwVisible;
    ui.reclaim_warning = cwVisible;
    return { ui: ui, lines: lines };
  }

  // ------------------------------------------------------------------------------------------
  // UI driving helpers
  // ------------------------------------------------------------------------------------------
  async function gotoSettingSub(sub) {
    await refreshStatusSafe();
    openTab("settings", sub);
    if (sub === "staking") {
      var a = await waitFor(function () { return q("#autoStakeCard") && q("#setAutoStake") ? true : null; }, 5000, 60);
      if (!a) throw new Error("Settings -> Staking automation card did not render");
    } else if (sub === "wallet") {
      var w = await waitFor(function () { return q("#liveBalancesCard") && q("#setWatch") && q("#setWatchFallback") ? true : null; }, 5000, 60);
      if (!w) throw new Error("Settings -> Wallet live-balances card did not render");
    } else if (sub === "alerts") {
      var al = await waitFor(function () { return q("#alertsCard") && q("#setAlerts") ? true : null; }, 5000, 60);
      if (!al) throw new Error("Settings -> Alerts wallet-notifications card did not render");
    }
    await sleep(90);
  }

  async function modalDiag() {
    try {
      var parts = [];
      var err = q("#asModalErr");
      if (err && normText(err)) parts.push("modal error: " + normText(err));
      var reason = q("#asPlanReason");
      if (reason && normText(reason)) parts.push("plan reason: " + normText(reason));
      var rerr = q("#reauthErr");
      if (rerr && normText(rerr)) parts.push("reauth error: " + normText(rerr));
      var ov = q("#overlay");
      if (ov && normText(ov)) parts.push("overlay: " + normText(ov).slice(0, 260));
      var s = await getJsonSafe("/api/autostake/status");
      if (s) parts.push("status: auto_state=" + s.auto_state + " reason=" + s.reason + " approval_required=" + s.approval_required + (s.error ? " error=" + s.error : ""));
      return parts.length ? " [" + parts.join("; ") + "]" : "";
    } catch (e) {
      return "";
    }
  }

  async function clickWhenReady(sel, timeoutMs) {
    var el = await waitFor(function () {
      var e = q(sel);
      return e && isVisible(e) && !e.disabled ? e : null;
    }, timeoutMs || 5000, 50);
    if (!el) throw new Error("control not found, hidden or disabled: " + sel + await modalDiag());
    el.click();
    return el;
  }

  // Click a control that must open the production fresh-auth modal (#reauthPass).
  async function clickAndWaitReauth(sel) {
    var lastErr = null;
    for (var attempt = 0; attempt < 2; attempt++) {
      try {
        await clickWhenReady(sel, 5000);
      } catch (e) {
        lastErr = e;
        await sleep(150);
        continue;
      }
      var pass = await waitFor(function () {
        var e = q("#reauthPass");
        return e && isVisible(e) ? e : null;
      }, 4000, 50);
      if (pass) return;
      lastErr = new Error("fresh-auth prompt did not open after clicking " + sel);
      await sleep(200);
    }
    throw lastErr || new Error("fresh-auth prompt did not open after clicking " + sel);
  }

  // Complete the open fresh-auth modal with the synthetic passphrase from /__acc/meta.
  async function passReauth() {
    var passEl = await waitFor(function () {
      var e = q("#reauthPass");
      return e && isVisible(e) ? e : null;
    }, 5000, 50);
    if (!passEl) throw new Error("fresh-auth prompt (#reauthPass) did not appear" + await modalDiag());
    setNativeInputValue(passEl, String(META.synth_passphrase || ""));
    var go = await waitFor(function () {
      var e = q("#reauthGo");
      return e && isVisible(e) && !e.disabled ? e : null;
    }, 3000, 50);
    if (!go) throw new Error("fresh-auth Confirm button (#reauthGo) not found");
    go.click();
    var res = await waitFor(function () {
      var rerr = q("#reauthErr");
      if (rerr && normText(rerr)) return { kind: "error", text: normText(rerr) };
      if (!q("#reauthPass")) return { kind: "closed" };
      return null;
    }, 8000, 50);
    if (!res) throw new Error("fresh authentication did not complete: #reauthErr=" + (q("#reauthErr") ? normText(q("#reauthErr")) : "(absent)"));
    if (res.kind === "error") throw new Error("fresh authentication failed: " + res.text);
  }

  async function cancelReauth() {
    var btn = await waitFor(function () {
      var ov = q("#overlay");
      if (!ov) return null;
      var btns = ov.querySelectorAll("button");
      for (var i = 0; i < btns.length; i++) {
        var b = btns[i];
        var oc = attr(b, "onclick") || "";
        if (oc.indexOf("__reauthDone(false)") >= 0 && isVisible(b) && !b.disabled) return b;
      }
      return null;
    }, 3000, 50);
    if (!btn) throw new Error("fresh-auth Cancel button was not found");
    btn.click();
    var closed = await waitFor(function () { return !q("#reauthPass") ? true : null; }, 4000, 50);
    if (!closed) throw new Error("fresh-auth prompt did not close after Cancel");
    await sleep(120);
  }

  // ------------------------------------------------------------------------------------------
  // Owner approval gesture (bond proposal -> fresh auth -> preview -> confirm -> commit)
  // ------------------------------------------------------------------------------------------
  async function driveApproval(caseId, label, ctx) {
    var stBefore = await getJsonRequired("/api/autostake/status");
    if (stBefore.approval_required !== true || stBefore.auto_state !== "approval") {
      throw new Error(label + ": backend has no queued proposal before approval (auto_state=" + stBefore.auto_state + ", approval_required=" + stBefore.approval_required + ")");
    }
    var beforeCount = Number(stBefore.confirmed_new_bonds || 0);
    ctx.log.push(label + ": before approval auto_state=" + stBefore.auto_state + " confirmed_new_bonds=" + beforeCount + " pending=" + (stBefore.pending && stBefore.pending.state ? stBefore.pending.state : "none"));

    // 1. Staking view -> "Review bond proposal" (#asReviewBtn)
    await refreshStatusSafe();
    openTab("staking");
    var review = await waitFor(function () {
      var card = q("#asCard");
      var btn = q("#asReviewBtn");
      return card && btn && isVisible(btn) && !btn.disabled ? btn : null;
    }, 6000, 80);
    if (review) {
      review.click();
    } else {
      // Fallback: Settings -> Staking automation (#asReviewBtnSettings)
      await refreshStatusSafe();
      openTab("settings", "staking");
      var btn2 = await waitFor(function () {
        var b = q("#asReviewBtnSettings");
        return b && isVisible(b) && !b.disabled ? b : null;
      }, 5000, 80);
      if (btn2) {
        btn2.click();
        ctx.log.push(label + ": used Settings -> Staking review button");
      } else {
        await sleep(400);
        await refreshStatusSafe();
        openTab("staking");
        var retry = await waitFor(function () {
          var card = q("#asCard");
          var b = q("#asReviewBtn");
          return card && b && isVisible(b) && !b.disabled ? b : null;
        }, 4000, 80);
        if (!retry) throw new Error(label + ": Review bond proposal button did not appear" + await modalDiag());
        retry.click();
      }
    }
    var modal = await waitFor(function () {
      var m = q("#asApprovalModal");
      return m && isVisible(m) ? m : null;
    }, 5000, 50);
    if (!modal) throw new Error(label + ": approval modal (#asApprovalModal) did not open" + await modalDiag());

    // 2. "Approve with fresh authentication" -> owner passphrase -> preview refreshed
    await clickWhenReady("#asApproveBtn", 5000);
    await passReauth();
    var outcome = await waitFor(function () {
      var btn = q("#asConfirmBondBtn");
      if (btn && isVisible(btn) && !btn.disabled) return { kind: "confirm", el: btn };
      var err = q("#asModalErr");
      if (err && isVisible(err) && normText(err)) return { kind: "error", text: normText(err) };
      var reason = q("#asPlanReason");
      if (reason && isVisible(reason) && normText(reason)) return { kind: "reason", text: normText(reason) };
      return null;
    }, 12000, 80);
    if (!outcome) throw new Error(label + ": refreshed bond preview did not become confirmable" + await modalDiag());
    if (outcome.kind !== "confirm") throw new Error(label + ": preview refused (" + outcome.kind + "): " + outcome.text);

    var discl = firstVisibleText("#asPlanDisclosure");
    if (discl) ctx.log.push(label + ": fee disclosure shown: " + discl.slice(0, 200));
    var planBond = q("#asPlanBond") ? normText(q("#asPlanBond")) : null;
    var planFee = q("#asPlanFee") ? normText(q("#asPlanFee")) : null;
    var planRem = q("#asPlanRemaining") ? normText(q("#asPlanRemaining")) : null;
    ctx.log.push(label + ": preview shown bond=" + planBond + " fee=" + planFee + " remaining=" + planRem + (q("#asPlanPrep") ? " prep=same-wallet" : ""));

    // 3. "Confirm & create bond" -> confirmation dialog (#cfYes) -> commit
    outcome.el.click();
    var yes = await waitFor(function () {
      var b = q("#cfYes");
      return b && isVisible(b) && !b.disabled ? b : null;
    }, 5000, 50);
    if (!yes) throw new Error(label + ": confirmation dialog (#cfYes) did not open" + await modalDiag());
    yes.click();

    // 4. Wait for the real backend state: confirmed_new_bonds must increase by exactly one.
    var done = await waitUntil(async function () {
      var s = await getJsonSafe("/api/autostake/status");
      return (s && Number(s.confirmed_new_bonds || 0) === beforeCount + 1) ? s : null;
    }, 15000, 150);
    if (!done) throw new Error(label + ": commit did not confirm a new bond within 15 s" + await modalDiag());

    // 5. Overlay closes after the commit response; refresh the production state.
    await waitFor(function () {
      var ov = q("#overlay");
      return ov && ov.children.length === 0 ? true : null;
    }, 6000, 60);
    await sleep(320);
    await refreshStatusSafe();
    var stAfter = await getJsonSafe("/api/autostake/status");
    ctx.log.push(label + ": approved; confirmed_new_bonds " + beforeCount + " -> " + (stAfter ? stAfter.confirmed_new_bonds : "?") + " (auto_state " + (stAfter ? stAfter.auto_state : "?") + ")");
    return stAfter;
  }

  async function finishOnStaking(ctx) {
    await refreshStatusSafe();
    openTab("staking");
    var ok = await waitFor(function () { return q("#asCard") && q("#asState") ? true : null; }, 6000, 80);
    if (!ok) throw new Error("Staking auto-staking card (#asCard) did not render");
    await sleep(180);
    await refreshStatusSafe();
    await waitFor(function () { return q("#asCard") && q("#asState") ? true : null; }, 4000, 50);
  }

  async function finishOnWallet(ctx) {
    await refreshStatusSafe();
    openTab("wallet");
    var ok = await waitFor(function () { return q("#wBalanceState") && q("#wSnapshot") ? true : null; }, 6000, 80);
    if (!ok) throw new Error("Wallet balance snapshot (#wSnapshot) did not render");
    await sleep(200);
    await refreshStatusSafe();
    await waitFor(function () { return q("#wBalanceState") ? true : null; }, 4000, 50);
  }

  // ---- settings -----------------------------------------------------------------------------
  async function readSettingsPages(ctx) {
    await gotoSettingSub("staking");
    await sleep(60);
    var st = readStakingSettingsUi();
    await gotoSettingSub("wallet");
    await sleep(60);
    var wa = readWalletSettingsUi();
    ctx.lines = ctx.lines.concat(["== Settings -> Staking automation =="], st.lines, ["", "== Settings -> Wallet live balances =="], wa.lines);
    ctx.ui = { auto: st.ui.auto, watch: wa.ui.watch, fallback_seconds: wa.ui.fallback_seconds };
    ctx.settingsDetail = {
      staking_state_label: st.stateLabel,
      staking_fee_limit: st.feeLimit,
      staking_term: st.term,
      staking_bg_permission: st.bgPerm,
      staking_identity: st.identity,
      wallet_state_chip: wa.stateChip,
      wallet_state_text: wa.stateText
    };
  }

  async function runSettingsCase(id, input, ctx) {
    await refreshStatusSafe();
    if (id === "settings-defaults") {
      await readSettingsPages(ctx);
      return;
    }
    if (id === "settings-refused") {
      // Owner authentication cancelled for both opt-ins: nothing may be enabled or persisted.
      await gotoSettingSub("staking");
      await clickAndWaitReauth("#setAutoStake");
      await cancelReauth();
      await refreshStatusSafe();
      await waitFor(function () { var e = q("#setAutoStake"); return e && attr(e, "aria-checked") === "false" ? true : null; }, 4000, 60);
      ctx.log.push("clicked #setAutoStake -> fresh-auth prompt -> Cancel; automatic staking stays off");
      await gotoSettingSub("wallet");
      await clickAndWaitReauth("#setWatch");
      await cancelReauth();
      await refreshStatusSafe();
      await waitFor(function () { var e = q("#setWatch"); return e && attr(e, "aria-checked") === "false" ? true : null; }, 4000, 60);
      ctx.log.push("clicked #setWatch -> fresh-auth prompt -> Cancel; live balances stay off");
      await readSettingsPages(ctx);
      return;
    }
    if (id === "settings-restart") {
      var fb = input.fallback_seconds != null ? String(input.fallback_seconds) : "60";
      if (input.enable_both !== false) {
        await gotoSettingSub("staking");
        await clickAndWaitReauth("#setAutoStake");
        await passReauth();
        var autoOn = await waitUntil(async function () {
          var s = await getJsonSafe("/api/autostake/status");
          return s && s.auto === true;
        }, 9000, 120);
        if (!autoOn) throw new Error("automatic staking did not become enabled after fresh authentication");
        await refreshStatusSafe();
        await waitFor(function () { var e = q("#setAutoStake"); return e && attr(e, "aria-checked") === "true" ? true : null; }, 5000, 60);
        ctx.log.push("enabled automatic staking through Settings -> Staking (fresh auth ok)");
        await gotoSettingSub("wallet");
        await waitFor(function () { return q("#setWatchFallback") && q("#setWatch") ? true : null; }, 4000, 60);
        setNativeInputValue(q("#setWatchFallback"), fb);
        await sleep(60);
        await clickAndWaitReauth("#setWatch");
        await passReauth();
        var watchOn = await waitUntil(async function () {
          var s = await getJsonSafe("/api/watch/status");
          return s && s.watch === true && Number(s.fallback_seconds) === Number(fb);
        }, 9000, 120);
        if (!watchOn) throw new Error("live balances did not become enabled with fallback " + fb + " after fresh authentication");
        await refreshStatusSafe();
        await waitFor(function () { var e = q("#setWatch"); return e && attr(e, "aria-checked") === "true" ? true : null; }, 5000, 60);
        ctx.log.push("enabled live balances with fallback " + fb + " through Settings -> Wallet (fresh auth ok)");
      }
      var rr = await postForm("/__acc/restart", { mode: "settings" });
      if (!rr || rr.ok !== true) throw new Error("restart (settings) failed: " + JSON.stringify(rr));
      ctx.log.push("restart: " + JSON.stringify(rr));
      await refreshStatusSafe();
      await sleep(120);
      await readSettingsPages(ctx);
      return;
    }
    if (id === "settings-revoke") {
      // Seeded pre-enrolled: turn both switches off through the real controls, then restart.
      await gotoSettingSub("staking");
      await refreshStatusSafe();
      var autoEl = await waitFor(function () {
        var e = q("#setAutoStake");
        return e && attr(e, "aria-checked") === "true" ? e : null;
      }, 5000, 60);
      if (!autoEl) throw new Error("automatic staking switch (#setAutoStake) is not on before revoke (seeded enrolment)");
      await clickWhenReady("#setAutoStake", 4000);
      var offAuto = await waitUntil(async function () {
        var s = await getJsonSafe("/api/autostake/status");
        return s && s.auto === false;
      }, 9000, 120);
      if (!offAuto) throw new Error("automatic staking did not turn off after clicking #setAutoStake");
      await refreshStatusSafe();
      await waitFor(function () { var e = q("#setAutoStake"); return e && attr(e, "aria-checked") === "false" ? true : null; }, 5000, 60);
      ctx.log.push("disabled automatic staking through Settings -> Staking");
      await gotoSettingSub("wallet");
      await refreshStatusSafe();
      var watchEl = await waitFor(function () {
        var e = q("#setWatch");
        return e && attr(e, "aria-checked") === "true" ? e : null;
      }, 5000, 60);
      if (!watchEl) throw new Error("live balances switch (#setWatch) is not on before revoke (seeded enrolment)");
      await clickWhenReady("#setWatch", 4000);
      var offWatch = await waitUntil(async function () {
        var s = await getJsonSafe("/api/watch/status");
        return s && s.watch === false;
      }, 9000, 120);
      if (!offWatch) throw new Error("live balances did not turn off after clicking #setWatch");
      await refreshStatusSafe();
      await waitFor(function () { var e = q("#setWatch"); return e && attr(e, "aria-checked") === "false" ? true : null; }, 5000, 60);
      ctx.log.push("disabled live balances through Settings -> Wallet");
      var rr = await postForm("/__acc/restart", { mode: "settings" });
      if (!rr || rr.ok !== true) throw new Error("restart (settings) failed: " + JSON.stringify(rr));
      ctx.log.push("restart: " + JSON.stringify(rr));
      await refreshStatusSafe();
      await sleep(120);
      await readSettingsPages(ctx);
      return;
    }
    throw new Error("unknown settings case " + id);
  }

  // ---- alerts -------------------------------------------------------------------------------
  async function runAlertsCase(id, input, ctx) {
    await refreshStatusSafe();
    await gotoSettingSub("alerts");
    await refreshStatusSafe();
    await waitFor(function () { return q("#alertsCard") && q("#setAlerts") ? true : null; }, 4000, 60);
    var on = attr(q("#setAlerts"), "aria-checked") === "true";
    if (!on && input.notifications === true) {
      await clickAndWaitReauth("#setAlerts");
      await passReauth();
      var enabled = await waitUntil(async function () {
        var s = await getJsonSafe("/api/alerts/status");
        return s && s.notifications === true;
      }, 9000, 120);
      if (!enabled) throw new Error("wallet notifications did not become enabled after fresh authentication");
      await refreshStatusSafe();
      await sleep(150);
      await gotoSettingSub("alerts");
    }
    await sleep(100);
    var al = readAlertsUi();
    ctx.lines = al.lines;
    ctx.ui = al.ui;
  }

  // ---- storage ------------------------------------------------------------------------------
  async function runStorageCase(id, input, ctx) {
    await refreshStatusSafe();
    openTab("node", "storage");
    var ok = await waitFor(function () {
      return q("#saverForecastV2") && q("#fcPhase") ? true : null;
    }, 7000, 80);
    if (!ok) throw new Error("storage forecast section (#saverForecastV2) did not render");
    await sleep(180);
    await refreshStatusSafe();
    await waitFor(function () { return q("#saverForecastV2") && q("#fcPhase") ? true : null; }, 4000, 50);
    var sUi = readStorageUi();
    ctx.lines = sUi.lines;
    ctx.ui = sUi.ui;
  }

  // ---- view / combined ----------------------------------------------------------------------
  async function runViewCase(id, input, ctx) {
    var events = Array.isArray(input.events) ? input.events : [];
    for (var i = 0; i < events.length; i++) {
      var ev = String(events[i]);
      var r = await postForm("/__acc/event", { event: ev });
      if (!r || r.ok !== true) throw new Error("event '" + ev + "' failed: " + JSON.stringify(r));
      await refreshStatusSafe();
      var ws = await getJsonSafe("/api/watch/status");
      ctx.log.push("event " + ev + ": ok" + (ws ? " -> balance_state=" + ws.balance_state + " indicator=" + ws.indicator + " spendable_atoms=" + ws.spendable_atoms + " immature_atoms=" + ws.immature_atoms + " bonded_atoms=" + ws.bonded_atoms + " total_atoms=" + ws.total_atoms + " bond_count=" + ws.bond_count + " scan_height=" + ws.scan_height : ""));
    }
    await finishOnWallet(ctx);
    var wUi = readWalletUi();
    ctx.lines = wUi.lines;
    ctx.ui = wUi.ui;
  }

  async function runCombinedCase(id, input, ctx) {
    var events = Array.isArray(input.events) ? input.events : [];
    var approvalsTotal = Math.max(0, Number(input.owner_approvals) || 0);
    var approvalsDone = 0;
    for (var i = 0; i < events.length; i++) {
      var ev = String(events[i]);
      if (ev === "confirm_bond") {
        if (approvalsDone >= approvalsTotal) throw new Error("confirm_bond marker without a remaining owner_approvals entry");
        await driveApproval(id, "confirm_bond", ctx);
        approvalsDone++;
        ctx.log.push("event confirm_bond: owner approval performed through the real UI");
      } else {
        var r = await postForm("/__acc/event", { event: ev });
        if (!r || r.ok !== true) throw new Error("event '" + ev + "' failed: " + JSON.stringify(r));
        await refreshStatusSafe();
        var st = await getJsonSafe("/api/autostake/status");
        var ws = await getJsonSafe("/api/watch/status");
        ctx.log.push("event " + ev + ": ok" + (st && ws ? " -> auto_state=" + st.auto_state + " confirmed_new_bonds=" + st.confirmed_new_bonds + " pending=" + (st.pending && st.pending.state ? st.pending.state : "none") + " balance_state=" + ws.balance_state + " indicator=" + ws.indicator + " spendable_atoms=" + ws.spendable_atoms + " immature_atoms=" + ws.immature_atoms + " bonded_atoms=" + ws.bonded_atoms + " total_atoms=" + ws.total_atoms + " bond_count=" + ws.bond_count : ""));
      }
    }
    if (approvalsDone < approvalsTotal) throw new Error("only " + approvalsDone + "/" + approvalsTotal + " owner approvals were performed");
    // Automatic-staking card after all events (extra evidence; the required keys are the Wallet snapshot).
    await finishOnStaking(ctx);
    var bUi = readBondUi();
    ctx.lines = ctx.lines.concat(["== Staking view after all events =="], bUi.lines, [""]);
    // Final consistent snapshot on the Wallet view.
    await finishOnWallet(ctx);
    var wUi = readWalletUi();
    ctx.lines = ctx.lines.concat(["== Wallet view (final snapshot) =="], wUi.lines);
    ctx.ui = wUi.ui;
    ctx.stakingUi = bUi.ui;
  }

  // ------------------------------------------------------------------------------------------
  // Evidence capture
  // ------------------------------------------------------------------------------------------
  function pick(obj, keys) {
    var out = {};
    if (!obj || typeof obj !== "object") return out;
    for (var i = 0; i < keys.length; i++) {
      var k = keys[i];
      if (Object.prototype.hasOwnProperty.call(obj, k)) out[k] = obj[k];
    }
    return out;
  }
  function mergeInto(dst, src) {
    var ks = Object.keys(src);
    for (var i = 0; i < ks.length; i++) dst[ks[i]] = src[ks[i]];
  }

  function buildApi(group, raw) {
    var auto = raw.autostake || {};
    var watch = raw.watch || {};
    var alerts = raw.alerts || {};
    var storage = raw.storage || {};
    var out = {};
    if (group === "bond") {
      mergeInto(out, pick(auto, ["auto", "auto_state", "confirmed_new_bonds", "spending_locked"]));
      mergeInto(out, pick(watch, ["balance_state", "indicator", "eye_open"]));
    } else if (group === "combined") {
      mergeInto(out, pick(watch, ["balance_state", "indicator", "eye_open", "spending_locked", "spendable_atoms", "immature_atoms", "bonded_atoms", "total_atoms", "bond_count"]));
      mergeInto(out, pick(auto, ["auto", "auto_state", "confirmed_new_bonds"]));
    } else if (group === "view") {
      mergeInto(out, pick(watch, ["balance_state", "indicator", "eye_open", "spending_locked", "spendable_atoms", "immature_atoms", "bonded_atoms", "total_atoms", "bond_count", "scan_height", "node_height"]));
    } else if (group === "settings") {
      mergeInto(out, pick(auto, ["auto"]));
      mergeInto(out, pick(watch, ["watch", "fallback_seconds"]));
    } else if (group === "alerts") {
      mergeInto(out, pick(alerts, ["notifications", "system_notifications_blocked"]));
    } else if (group === "storage") {
      mergeInto(out, pick(storage, ["phase", "measured_gb_day", "eligibility", "remaining_blocks", "days_to_eligibility", "extra_gb", "free_after_gb", "model_label", "projected_mb_day", "projected_30d_gb", "reserve_warning", "reclaim_warning"]));
    }
    return out;
  }

  function buildUiEvidenceText(id, group, ctx) {
    var lines = [];
    lines.push("case: " + id);
    lines.push("group: " + group);
    if (ctx.log && ctx.log.length) {
      lines.push("drive log:");
      for (var i = 0; i < ctx.log.length; i++) lines.push("  - " + ctx.log[i]);
    }
    lines.push("");
    lines.push("== visible labelled elements (parsed DOM) ==");
    var ul = ctx.lines || [];
    for (var j = 0; j < ul.length; j++) lines.push(String(ul[j]));
    lines.push("");
    lines.push("== parsed ui object ==");
    lines.push(JSON.stringify(ctx.ui || {}, null, 1));
    var ovTxt = "";
    try { var ov = q("#overlay"); ovTxt = ov ? normStr(ov.innerText || "") : ""; } catch (e) {}
    if (ovTxt) {
      lines.push("");
      lines.push("== overlay text ==");
      lines.push(ovTxt.slice(0, 2000));
    }
    lines.push("");
    lines.push("== #view innerText (first 20000 chars) ==");
    var viewText = "";
    try { var v = q("#view"); viewText = v ? String(v.innerText || "") : ""; } catch (e2) {}
    lines.push(viewText.slice(0, 20000));
    return lines.join("\n");
  }

  async function postEvidence(caseId, kind, name, content) {
    var r = await postForm("/__acc/evidence", { case: caseId, kind: kind, name: name, content: content });
    if (!r || r.ok !== true || !r.path) throw new Error("evidence write failed for " + caseId + "/" + name + ": " + JSON.stringify(r));
    return r.path;
  }

  async function captureCase(id, group, input, ctx) {
    // Raw responses from the real endpoints (the same four the production dashboard polls).
    var rawResp = {};
    var parsed = {};
    var names = ["autostake", "watch", "alerts", "storage"];
    var paths = ["/api/autostake/status", "/api/watch/status", "/api/alerts/status", "/api/storage/forecast"];
    for (var i = 0; i < names.length; i++) {
      var fr = await fetchText(paths[i]);
      rawResp[names[i]] = { status: fr.status, body: fr.text };
      try { parsed[names[i]] = JSON.parse(fr.text); } catch (e) { parsed[names[i]] = { error: "unparseable response", raw: fr.text.slice(0, 200) }; }
    }
    var rtRawResp = await fetchText("/__acc/runtime");
    var runtimeText = rtRawResp.text || "";
    var runtime = null;
    try { runtime = JSON.parse(runtimeText); } catch (e2) { runtime = { error: "unparseable runtime JSON", raw: runtimeText.slice(0, 200) }; }

    var api = buildApi(group, parsed);
    var ui = ctx.ui || {};
    var apiText = JSON.stringify({ case: id, at: new Date().toISOString(), endpoints: rawResp }, null, 1);
    var uiText = buildUiEvidenceText(id, group, ctx);
    var runtimeEvText = runtimeText && runtimeText.trim() ? runtimeText : JSON.stringify(runtime);

    var pApi = await postEvidence(id, "api", "api.json", apiText);
    var pUi = await postEvidence(id, "ui", "ui.txt", uiText);
    var pRt = await postEvidence(id, "runtime", "runtime.json", runtimeEvText);

    OBS.cases[id] = {
      api: api,
      ui: ui,
      runtime: runtime,
      api_evidence: pApi,
      ui_evidence: pUi,
      runtime_evidence: pRt
    };
  }

  // Best-effort capture after a driver error, so observations still list the case and the
  // failure is visible to check.py instead of silently missing.
  async function captureAfterError(id, group, input, err) {
    var ctx = {
      log: ["DRIVER ERROR: " + String((err && err.message) || err) + (err && err.stack ? "\n" + String(err.stack).slice(0, 800) : "")],
      lines: ["(captured after driver error)"],
      ui: {}
    };
    try {
      var cur = null;
      var ds = [
        ["#asState", "asState"], ["#asConfirmedCount", "asConfirmedCount"], ["#asAutoSwitch", "asAutoSwitch"],
        ["#wBalanceState", "wBalanceState"], ["#wIndicator", "wIndicator"], ["#setAutoStake", "setAutoStake"],
        ["#setWatch", "setWatch"], ["#setWatchFallback", "setWatchFallback"], ["#setAlerts", "setAlerts"],
        ["#alertsBlocked", "alertsBlocked"], ["#fcPhase", "fcPhase"], ["#fcMeasured", "fcMeasured"]
      ];
      for (var i = 0; i < ds.length; i++) {
        var el = q(ds[i][0]);
        if (el) {
          cur = normText(el);
          ctx.lines.push(ds[i][0] + ": " + (cur == null ? "" : cur) + (ds[i][0] === "#setAutoStake" || ds[i][0] === "#setWatch" || ds[i][0] === "#setAlerts" || ds[i][0] === "#asAutoSwitch" ? " [aria-checked=" + attr(el, "aria-checked") + "]" : ""));
        }
      }
      var w = readWalletUi();
      var b = readBondUi();
      ctx.lines = ctx.lines.concat(["", "== bond card =="], b.lines, ["", "== wallet snapshot =="], w.lines);
      ctx.ui = {};
    } catch (e) {}
    await captureCase(id, group, input, ctx);
  }

  // ------------------------------------------------------------------------------------------
  // One case
  // ------------------------------------------------------------------------------------------
  async function runCase(id, input) {
    var group = groupOf(id);
    var ctx = { log: [], lines: [], ui: null };
    var seedParams = flattenInput(input || {});
    seedParams.case = id;
    var seed = await postForm("/__acc/seed", seedParams);
    if (!seed || seed.ok !== true) throw new Error("seed failed: " + JSON.stringify(seed));
    ctx.log.push("seed ok: kind=" + seed.kind + " auto_state=" + seed.auto_state + " pending=" + (seed.pending_state == null ? "none" : seed.pending_state) + " balance_state=" + seed.balance_state + " fault=" + (seed.fault || ""));
    await sleep(50);
    await refreshStatusSafe();

    if (group === "bond") {
      var n = Math.max(0, Number(input.owner_approvals) || 0);
      for (var i = 0; i < n; i++) {
        await driveApproval(id, "approval " + (i + 1) + "/" + n, ctx);
      }
      await finishOnStaking(ctx);
      var bUi = readBondUi();
      ctx.lines = bUi.lines;
      ctx.ui = bUi.ui;
    } else if (group === "combined") {
      await runCombinedCase(id, input, ctx);
    } else if (group === "view") {
      await runViewCase(id, input, ctx);
    } else if (group === "settings") {
      await runSettingsCase(id, input, ctx);
    } else if (group === "alerts") {
      await runAlertsCase(id, input, ctx);
    } else if (group === "storage") {
      await runStorageCase(id, input, ctx);
    } else {
      throw new Error("unknown case group for " + id);
    }
    await captureCase(id, group, input, ctx);
  }

  // ------------------------------------------------------------------------------------------
  // Boot + main loop
  // ------------------------------------------------------------------------------------------
  function setProgress(i, total, id) {
    PROGRESS.index = i;
    PROGRESS.total = total;
    PROGRESS.case = id;
    PROGRESS.at = Date.now();
    window.__accProgress = PROGRESS;
    try { document.title = "acceptance " + i + "/" + total + " " + id; } catch (e) {}
  }

  async function waitBoot() {
    var t0 = Date.now();
    while (Date.now() - t0 < 30000) {
      try {
        var z = window.__z0;
        if (typeof window.refreshStatus === "function" && z && z.S && z.S.status && document.getElementById("view")) {
          // Wait for the first status refresh to finish (statusAt is set by refreshStatus).
          if (z.S.statusAt) return true;
        }
      } catch (e) {}
      await sleep(100);
    }
    throw new Error("production dashboard UI did not boot within 30 s");
  }

  function publishReport(report) {
    window.__acceptanceReport = report;
    try {
      var old = document.getElementById("acceptanceReport");
      if (old && old.parentNode) old.parentNode.removeChild(old);
    } catch (e) {}
    var pre = document.createElement("pre");
    pre.id = "acceptanceReport";
    pre.style.display = "none";
    pre.textContent = JSON.stringify(report);
    document.body.appendChild(pre);
  }

  async function runAll() {
    setProgress(0, 0, "boot");
    await waitBoot();
    try { if (window.__z0 && typeof window.__z0.stopPolling === "function") window.__z0.stopPolling(); } catch (e) {}
    META = await getJsonRequired("/__acc/meta");
    var inRaw = await fetchText("/__acc/inputs");
    if (!inRaw.ok) throw new Error("could not read /__acc/inputs (HTTP " + inRaw.status + "): " + inRaw.text.slice(0, 120));
    INPUTS = JSON.parse(inRaw.text);
    var cases = Object.keys(INPUTS);
    PROGRESS.total = cases.length;
    var driven = [];
    for (var i = 0; i < cases.length; i++) {
      var id = cases[i];
      setProgress(i + 1, cases.length, id);
      try {
        await runCase(id, INPUTS[id] || {});
        driven.push({ case: id, ok: true });
      } catch (err) {
        var msg = String((err && err.message) || err);
        ERRORS.push(id + ": " + msg + (err && err.stack ? " | " + String(err.stack).split("\n").slice(0, 3).join(" ") : ""));
        driven.push({ case: id, ok: false, error: msg });
        try {
          await captureAfterError(id, groupOf(id), INPUTS[id] || {}, err);
        } catch (err2) {
          ERRORS.push(id + ": capture after error failed: " + String((err2 && err2.message) || err2));
          OBS.cases[id] = { api: {}, ui: {}, runtime: {}, api_evidence: "", ui_evidence: "", runtime_evidence: "" };
        }
        closeOverlaySafe();
        try { await refreshStatusSafe(); } catch (e3) {}
        await sleep(200);
      }
    }
    var obs = {
      package: "com.gabara.z0node",
      version: "3.2.0",
      versionCode: 36,
      apk_sha256: String((META && META.apk_sha256) || "").toLowerCase(),
      commit: String((META && META.commit) || "").toLowerCase(),
      isolated: true,
      synthetic: true,
      mode: "approval",
      cases: OBS.cases
    };
    var obsPost = await postForm("/__acc/observations", { content: JSON.stringify(obs, null, 1) });
    var passed = 0;
    for (var d = 0; d < driven.length; d++) if (driven[d].ok) passed++;
    var failed = driven.length - passed;
    var report = {
      ok: failed === 0 && ERRORS.length === 0 && driven.length === cases.length && !!obsPost && obsPost.ok === true,
      total: cases.length,
      passed: passed,
      failed: failed,
      errors: ERRORS.slice(),
      driven: driven
    };
    try { await postForm("/__acc/report", { content: JSON.stringify(report, null, 1) }); } catch (e4) {}
    PROGRESS.done = true;
    try { document.title = "acceptance done " + passed + "/" + cases.length; } catch (e5) {}
    publishReport(report);
    return report;
  }

  async function main() {
    try {
      await runAll();
    } catch (fatal) {
      var msg = String((fatal && fatal.message) || fatal);
      ERRORS.push("fatal: " + msg + (fatal && fatal.stack ? " | " + String(fatal.stack).split("\n").slice(0, 4).join(" ") : ""));
      var report = { ok: false, total: PROGRESS.total || 0, passed: 0, failed: PROGRESS.total || 0, errors: ERRORS.slice(), driven: [] };
      try { await postForm("/__acc/report", { content: JSON.stringify(report, null, 1) }); } catch (e) {}
      PROGRESS.done = true;
      publishReport(report);
    }
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", function () { main(); });
  } else {
    main();
  }
})();
