/* Phase 18 UI self-test: injected by tests/ui/fixture_server.rs when the page is opened with
   ?selftest=1. It drives the real dashboard page against the fixture backend and writes a JSON
   report into <pre id="selftestReport"> (extracted from Chrome's --dump-dom). */
(async function () {
  "use strict";
  const R = { ok: false, total: 0, passed: 0, failed: 0, errors: [], steps: [] };
  const step = (name, ok, detail) => {
    R.steps.push({ name, ok: !!ok, detail: detail == null ? "" : String(detail).slice(0, 700) });
    if (!ok) R.errors.push(name + (detail ? ": " + String(detail).slice(0, 700) : ""));
  };
  window.addEventListener("error", (e) => R.errors.push("js-error: " + e.message + " @" + (e.filename || "") + ":" + (e.lineno || "")));
  window.addEventListener("unhandledrejection", (e) => R.errors.push("js-rejection: " + ((e.reason && e.reason.stack) ? String(e.reason.stack).split("\n").slice(0, 4).join(" | ") : (e.reason && e.reason.message) || e.reason)));
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const until = async (fn, ms) => {
    const t0 = Date.now();
    const lim = ms || 6000;
    for (;;) {
      let v = false;
      try {
        v = fn();
      } catch (e) {}
      if (v) return true;
      if (Date.now() - t0 > lim) return false;
      await sleep(45);
    }
  };
  const q = (s) => {
    if (typeof s !== "string") return s;
    if (s[0] === "#" && s.indexOf(" ") < 0 && s.indexOf(".") > 0 && s.indexOf("[") < 0) return document.getElementById(s.slice(1));
    return document.querySelector(s);
  };
  const visible = (el) => {
    try {
      const r = el.getClientRects();
      return r.length > 0 && r[0].width + r[0].height > 0;
    } catch (e) {
      return false;
    }
  };
  const qa = (s) => Array.from(document.querySelectorAll(s));
  const txt = (s) => {
    const e = typeof s === "string" ? q(s) : s;
    return e ? e.textContent.replace(/\s+/g, " ").trim() : "";
  };
  // WP2 C3 review: scope assertions to one card / one key-value row so a matching line in another
  // card (e.g. the Storage Saver details row) can never satisfy a Database & Filesystem check.
  const cardEl = (title) => qa("#view .card").find((c) => { const h = c.querySelector("h2"); return h && txt(h).indexOf(title) >= 0; }) || null;
  const cardText = (title) => txt(cardEl(title));
  const rowIn = (scope, key) => {
    const root = typeof scope === "string" ? q(scope) : scope && (scope.querySelectorAll ? scope : cardEl(String(scope)));
    if (!root) return "";
    const row = Array.from(root.querySelectorAll(".krow")).find((r) => { const kk = r.querySelector(".kk"); return kk && txt(kk).indexOf(key) === 0; });
    const kv = row && row.querySelector(".kv");
    return kv ? txt(kv) : "";
  };
  const cardRow = (title, key) => rowIn(cardEl(title), key);
  const modal = () => q("#overlay .modal");
  const mtext = () => txt(modal());
  const click = (el) => {
    if (!el) return false;
    try {
      el.click();
      return true;
    } catch (e) {
      return false;
    }
  };
  const btn = (scope, text, exact) => {
    const list = Array.from((scope || document).querySelectorAll("button"));
    return list.find((b) => {
      const t = b.textContent.replace(/\s+/g, " ").trim();
      if (b.disabled || !visible(b)) return false;
      return exact ? t === text : t.includes(text);
    });
  };
  const anyBtn = (scope, text, exact) => Array.from((scope || document).querySelectorAll("button")).find((b) => visible(b) && (exact ? b.textContent.trim() === text : b.textContent.includes(text)));
  const nav = (label) => qa("#sideNav .side-link").find((b) => b.textContent.includes(label));
  const sub = (label) => {
    const b = qa("#view .subtab").find((x) => x.textContent.replace(/\s+/g, " ").includes(label));
    if (b) b.click();
    return !!b;
  };
  const setVal = (id, v) => {
    const e = document.getElementById(id);
    if (!e) return false;
    e.value = v;
    e.dispatchEvent(new Event("input", { bubbles: true }));
    return true;
  };
  const api = async (p) => (await fetch(p)).json();
  const reset = () => fetch("/__reset", { method: "POST" });
  const setState = async (name, extra) => {
    await fetch("/__state?set=" + name + (extra || ""));
    if (window.__z0) await window.__z0.refreshStatus(true);
    await sleep(260);
  };
  const actions = async () => (await api("/__log")).actions || [];
  const hasAction = async (a) => (await actions()).some((x) => x === a || x.startsWith(a));
  const confirmYes = async () => {
    const ok = await until(() => q("#cfYes"), 2500);
    if (!ok) return false;
    q("#cfYes").click();
    await sleep(180);
    return true;
  };
  const closeTop = async () => {
    const m = modal();
    if (!m) return;
    const b = q("#overlay .modal-h .icon-btn") || btn(m, "Close") || btn(m, "Cancel");
    if (b) b.click();
    await sleep(140);
  };
  const waitJobDone = async (ms) => {
    const ok = await until(() => {
      const m = modal();
      const jb = q("#jobBody");
      if (jb) {
        const st = jb.getAttribute("data-job-state");
        return st === "complete" || st === "failed";
      }
      return m && /complete|failed/.test(mtext()) && !/Running the official/.test(mtext());
    }, ms || 6000);
    return ok;
  };
  const canvasDrawn = (sel) => {
    const c = q(sel);
    if (!c) return false;
    try {
      const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let i = 3; i < d.length; i += 4) if (d[i] > 0) n++;
      return n > 150;
    } catch (e) {
      return false;
    }
  };
  const Z = () => window.__z0;
  const clearToasts = () => {
    const el = q("#toasts");
    if (el) el.innerHTML = "";
  };

  async function run() {
    // ---------------------------------------------------------------- boot & overview
    await until(() => window.__z0 && window.__z0.S && window.__z0.S.status, 12000);
    const z = window.__z0;
    const S = z.S;
    await reset();
    await sleep(800);
    step("boot: status loaded", !!S.status && S.status.wallet && S.status.wallet.mode === "full");
    step("boot: no wizard on completed install", !S.wizard.open);
    step("shell: header brand is 'Gabara z0 Node'", txt(q(".brand-text b")).trim() === "Gabara z0 Node" && document.title === "Gabara z0 Node", txt(q(".brand-text b")) + " / " + document.title);
    step("shell: 8 primary sections in sidebar", qa("#sideNav .side-link").length === 8, qa("#sideNav .side-link").length);
    step("shell: 8 bottom navigation items", qa("#bottomNav .bn-item").length === 8, qa("#bottomNav .bn-item").length);
    step("shell: topbar shows node online + wallet chip", /Node online/.test(txt("#topbar")) && /Wallet unlocked/.test(txt("#topbar")), txt("#topbar"));
    step("shell: sidebar footer shows height and version", /Height\s*47,611/.test(txt("#sideFoot")) && /3\.2\.0 \(36\)/.test(txt("#sideFoot")) && /core 3\.0\.2 \(g634501b\)/.test(txt("#sideFoot")), txt("#sideFoot"));
    await until(() => S.bonds && S.bonds.count === 5, 7000);
    await until(() => S.history && S.history.points && S.history.points.length > 50, 6000);
    step("bonds: parsed 5 fixture bonds (500 total, 300 active, 200 pending)", S.bonds && S.bonds.count === 5 && S.bonds.total === 500e8 && S.bonds.active === 300e8 && S.bonds.pending === 200e8, S.bonds ? JSON.stringify({ c: S.bonds.count, t: S.bonds.total, a: S.bonds.active, p: S.bonds.pending }) : "no bonds");
    step("history: real samples loaded", S.history && S.history.points && S.history.points.length >= 100, S.history ? S.history.points.length : 0);
    await until(() => /513\.4600/.test(txt("#view")), 4000);
    const ov = txt("#view");
    step("overview: total verified holdings 513.4600 (wallet 13.46 + bonded 500)", /Verified Holdings/.test(ov) && /513\.4600 Z0/.test(ov), ov.slice(0, 160));
    step("overview: accounting breakdown present", /Available Balance/.test(ov) && /Bonded Balance/.test(ov) && /Immature Balance/.test(ov) && /Active Stake/.test(ov) && /Pending Stake/.test(ov) && /Recorded Rewards/.test(ov));
    step("overview: recorded rewards 4.260000 not double counted", /4\.260000 Z0/.test(ov));
    step("overview: quick actions Send/Receive/Stake/Manage Voting", ["Receive Z0", "Send Z0", "Stake Z0", "Manage Voting"].every((t) => !!anyBtn(q("#view .qa-grid"), t)));
    const ovStats = qa("#view .stats .stat");
    step("overview: status cards node/daemon/voting/storage", ovStats.length === 4 && /Synchronized/.test(txt(ovStats[0])) && /Running/.test(txt(ovStats[1])) && /Ready/.test(txt(ovStats[2])) && /Healthy/.test(txt(ovStats[3])), ovStats.map((x) => txt(x)).join(" | ").slice(0, 200));
    step("overview: Storage card carries the Gabara Storage Saver state", /Storage Saver off/.test(txt(ovStats[3])), txt(ovStats[3]).slice(0, 160));
    await until(() => canvasDrawn("canvas[data-chart='ovRewards']"), 5000);
    step("overview: staking rewards chart drawn (real data)", canvasDrawn("canvas[data-chart='ovRewards']"));
    await until(() => canvasDrawn("canvas[data-chart='ovStorage']"), 5000);
    step("overview: storage growth chart drawn (real history)", canvasDrawn("canvas[data-chart='ovStorage']"));
    await until(() => canvasDrawn("canvas[data-chart='ovHealth']"), 5000);
    step("overview: system health chart drawn", canvasDrawn("canvas[data-chart='ovHealth']"));
    step("overview: recent activity rows & network card", qa("#view .split .lrow").length >= 3 && /Network & Epoch/.test(ov) && /Current epoch/.test(ov));

    // ---------------------------------------------------------------- wallet
    click(nav("Wallet"));
    await until(() => S.extra.transfers && S.extra.balance && S.extra.addr, 9000);
    await sleep(400);
    let wv = txt("#view");
    step("wallet: hero total holdings 513.4600 verified on chain", /Total Holdings/.test(wv) && /513\.4600 Z0/.test(wv) && /Verified on chain \(height 47,611\)/.test(wv), txt("#view .hero").slice(0, 220));
    const addrBtn = q("#view .addr-chip .icon-mini");
    step("wallet: address shortened by default with full address copy control", /…/.test(txt("#view .addr-chip .a")) && addrBtn && addrBtn.dataset.v && addrBtn.dataset.v.length === 2873, addrBtn ? addrBtn.dataset.v.length : "no button");
    step("wallet: security & backup card", /Encrypted \(AES-256-GCM\)/.test(wv) && /Last backup on this device/.test(wv));
    await until(() => qa("#view .tx-row").length >= 34, 5000);
    step("wallet: transaction history lists all 34 fixture transfers (synthetic)", qa("#view .tx-row").length === 34, qa("#view .tx-row").length);
    const chipClick = (l) => {
      const c = qa("#view .chip-btn").find((x) => x.textContent.trim() === l);
      if (c) c.click();
      return !!c;
    };
    chipClick("Rewards");
    await sleep(120);
    step("wallet: filter Rewards -> 14 reward notes (3 staking + 11 mining)", qa("#view .tx-row").length === 14, qa("#view .tx-row").length);
    chipClick("Staking");
    await sleep(120);
    step("wallet: filter Staking -> 11 rows (3 rewards + 8 stake bonds)", qa("#view .tx-row").length === 11, qa("#view .tx-row").length);
    chipClick("Sent");
    await sleep(120);
    step("wallet: filter Sent -> 9 rows", qa("#view .tx-row").length === 9, qa("#view .tx-row").length);
    chipClick("Received");
    await sleep(120);
    step("wallet: filter Received -> 25 rows", qa("#view .tx-row").length === 25, qa("#view .tx-row").length);
    chipClick("All");
    await sleep(120);
    // search
    const srch = q("#view input[aria-label='Search transactions']");
    if (srch) {
      srch.value = "stake preparation";
      srch.dispatchEvent(new Event("input", { bubbles: true }));
    }
    await sleep(140);
    step("wallet: transaction search narrows to 8 stake preparations", qa("#view .tx-row").length === 8, qa("#view .tx-row").length);
    if (srch) {
      const s2 = q("#view input[aria-label='Search transactions']");
      if (s2) {
        s2.value = "";
        s2.dispatchEvent(new Event("input", { bubbles: true }));
      }
    }
    await sleep(140);
    step("wallet: search cleared -> 34 rows", qa("#view .tx-row").length === 34, qa("#view .tx-row").length);
    // tx detail
    click(q("#view .tx-row"));
    await until(() => modal() && /Transaction details/.test(mtext()), 2500);
    step("wallet: tx detail modal shows fields", /Direction/.test(mtext()) && /Block height/.test(mtext()) && /Confirmations/.test(mtext()) && /Note commitment/.test(mtext()));
    await closeTop();
    // receive modal + QR
    click(anyBtn(q("#view .qa-grid"), "Receive Z0"));
    await until(() => q("#rcvQr svg"), 3500);
    step("wallet: receive modal shows QR code (address mode)", !!q("#rcvQr svg") && /Receive Z0/.test(mtext()));
    setVal("rq.amt", "abc");
    click(btn(modal(), "QR with amount / label"));
    await sleep(150);
    step("wallet: invalid request amount is refused with a message", /positive Z0/.test(txt("#toasts")) || /positive Z0/.test(mtext()), txt("#toasts").slice(0, 120));
    setVal("rq.amt", "1.5");
    setVal("rq.label", "Coffee");
    click(btn(modal(), "QR with amount / label"));
    await sleep(350);
    step("wallet: payment request QR with amount/label rendered", !!q("#rcvQr svg"));
    await closeTop();
    // address modal
    click(anyBtn(q("#view .qa-grid"), "My Address"));
    await until(() => q("#addrFull"), 2500);
    step("wallet: address modal expands the full 2873-char address", q("#addrFull") && q("#addrFull").textContent.length === 2873, q("#addrFull") ? q("#addrFull").textContent.length : "none");
    const fullAddr = (S.extra.addr && (S.extra.addr.long_address || S.extra.addr.address)) || "";
    const shortAddrVal = (S.extra.addr && S.extra.addr.short_address) || "";
    step("wallet: address modal has 'Copy full address' and 'Show full QR code' buttons", !!q("#addrCopyFull") && /Copy full address/.test(txt(q("#addrCopyFull"))) && !!q("#addrShowQr") && /Show full QR code/.test(txt(q("#addrShowQr"))));
    try { Object.defineProperty(navigator, "clipboard", { value: { writeText: (t) => { window.__copied = t; return Promise.resolve(); } }, configurable: true }); } catch (e) {}
    window.__copied = null;
    click(q("#addrCopyFull"));
    await sleep(250);
    step("wallet: Copy full address copies the complete 2873-char primary address", window.__copied === fullAddr && window.__copied.length === 2873 && /Full address copied/.test(txt("#toasts")), String((window.__copied || "").length));
    step("wallet: short address row has its own 'Copy short address' button", !!q("#addrShort") && q("#addrShort").textContent.trim() === shortAddrVal && shortAddrVal.length === 62 && !!q("#addrCopyShort") && /Copy short address/.test(txt(q("#addrCopyShort"))));
    window.__copied = null;
    click(q("#addrCopyShort"));
    await sleep(250);
    step("wallet: Copy short address copies the complete short address", window.__copied === shortAddrVal && /Short address copied/.test(txt("#toasts")) && window.__copied.length === 62, String((window.__copied || "").length));
    click(q("#addrShowQr"));
    await until(() => q("#addrQrBox svg"), 3000);
    step("wallet: Show full QR code opens a 'Full QR code' view with the QR and hides the My address view", /Full QR code/.test(txt(q("#overlay .modal-h h2"))) && /Full QR code/.test(mtext()) && !!q("#addrQrBox svg") && q("#addrView").style.display === "none" && q("#addrQrView").style.display !== "none" && !!q("#addrHideQr"));
    click(q("#addrHideQr"));
    await sleep(200);
    step("wallet: Hide QR closes the QR code and returns to My address", txt(q("#overlay .modal-h h2")) === "My address" && q("#addrView").style.display !== "none" && q("#addrQrView").style.display === "none" && !q("#addrQrBox svg"));
    click(q("#addrShowQr"));
    await until(() => q("#addrQrBox svg"), 3000);
    click(q("#addrQrBox"));
    await sleep(200);
    step("wallet: clicking the QR code itself closes it and goes back to My address", txt(q("#overlay .modal-h h2")) === "My address" && q("#addrView").style.display !== "none" && q("#addrQrView").style.display === "none" && !q("#addrQrBox svg"));
    await closeTop();
    // rc10: prover readiness card on the wallet page
    step("wallet: prover readiness card shows payment and staking provers ready with node suites", !!q("#proverReadiness") && /Payment prover \(send\)/.test(txt("#proverReadiness")) && /Staking prover \(stake\)/.test(txt("#proverReadiness")) && /Ready/.test(txt("#proverReadiness")) && /pa2-main-d2g8/.test(txt("#proverReadiness")) && /sa2-main/.test(txt("#proverReadiness")) && /suite 4 pa2-d2g-pqzk/.test(txt("#proverReadiness")) && /suite 2 sa2-pqzk/.test(txt("#proverReadiness")), txt("#proverReadiness").slice(0, 200));
    // send flow (dry run + confirm)
    click(anyBtn(q("#view .qa-grid"), "Send Z0"));
    await until(() => modal() && /Send Z0/.test(mtext()), 2500);
    step("wallet: send modal has scan/book/amount/fee/preview controls", !!(q("#sd.to") && q("#sd.amount") && q("#sd.fee") && btn(modal(), "Preview")), JSON.stringify({ m: !!modal(), mt: mtext().slice(0, 60), to: !!q("#sd.to"), amt: !!q("#sd.amount"), fee: !!q("#sd.fee"), prev: !!btn(modal(), "Preview") }));
    step("wallet: send confirm is disabled before preview and explains why", !!q("#sendGoBtn") && q("#sendGoBtn").disabled && /Run Preview \(dry run\) first/.test(txt("#sendConfirmNote")), txt("#sendConfirmNote"));
    step("wallet: send modal shows the available balance (spendable, not total)", !!q("#sendAvail") && /Available balance/.test(txt("#sendAvail")) && txt(q("#sendAvailVal")) === "10.00000000 Z0" && !/13\.46000000/.test(txt("#sendAvail")), txt(q("#sendAvail")));
    // an unknown balance must read "—", never a guessed 0
    const _balSv = S.extra.balance, _wlBalSv = S.status.wallet.balance;
    S.extra.balance = null;
    S.status.wallet.balance = null;
    window.__z0.openSend();
    await until(() => q("#sendAvailVal"), 1500);
    step("wallet: send modal shows '—' when the available balance is unknown", txt(q("#sendAvailVal")) === "—", txt(q("#sendAvail")));
    S.extra.balance = _balSv;
    S.status.wallet.balance = _wlBalSv;
    window.__z0.openSend();
    await until(() => q("#sendAvailVal") && /12\.96787040 Z0/.test(txt(q("#sendAvailVal"))), 1500);
    // address book select
    const selBook = q("#sd.book");
    if (selBook) {
      selBook.value = selBook.options[1].value;
      selBook.dispatchEvent(new Event("change", { bubbles: true }));
      await sleep(180);
    }
    setVal("sd.amount", "1");
    await sleep(120);
    // RC10.1: a busy flag captured while the preview job ran must not leave Confirm disabled.
    S.status.wallet.busy_job = 4242;
    S.status.wallet.busy_name = "send";
    click(btn(modal(), "Preview"));
    await until(() => /Preview ready|Preview failed/.test(mtext()), 5000);
    await until(() => q("#sendGoBtn") && !q("#sendGoBtn").disabled, 3000);
    step("wallet: preview clears a stale busy flag and enables Confirm without reopening", S.status.wallet.busy_job == null && !q("#sendGoBtn").disabled && /Preview ready/.test(mtext()), JSON.stringify({ busy: S.status.wallet.busy_job, dis: q("#sendGoBtn") && q("#sendGoBtn").disabled }));
    step("wallet: send dry-run preview shown, nothing broadcast", /Preview ready/.test(mtext()) && /nothing was proven or broadcast/i.test(mtext()));
    step("wallet: confirm disabled until preview ok / enabled after", !!q("#sendGoBtn") && !q("#sendGoBtn").disabled);
    // changing an input after the preview must disable confirmation and explain why
    setVal("sd.amount", "1.5");
    await sleep(150);
    step("wallet: changing inputs disables confirm and explains why", !!q("#sendGoBtn") && q("#sendGoBtn").disabled && /changed since the preview/.test(txt("#sendConfirmNote")) && /Inputs changed/.test(txt("#sendPreviewBox")), txt("#sendConfirmNote"));
    setVal("sd.amount", "1");
    await sleep(100);
    click(btn(modal(), "Preview"));
    await until(() => /Preview ready|Preview failed/.test(mtext()), 5000);
    step("wallet: previewing again after an input change re-enables confirm", !!q("#sendGoBtn") && !q("#sendGoBtn").disabled && /Preview ready/.test(mtext()));
    click(q("#sendGoBtn"));
    await until(() => q("#cfYes"), 2500);
    step("wallet: send confirmation dialog names amount and recipient", /Confirm payment/.test(mtext()) && /1\.000000 Z0/.test(mtext()));
    click(q("#cfYes"));
    await waitJobDone(6000);
    step("wallet: send job completes (fixture) with output", /Send payment.*complete/.test(mtext()), mtext().slice(0, 120));
    await closeTop();
    step("wallet: backend received send:dry and send", (await hasAction("cmd:send:dry")) && (await hasAction("cmd:send")));
    // rc10: invalid input shows an inline preview error instead of failing silently
    click(anyBtn(q("#view .qa-grid"), "Send Z0"));
    await until(() => modal() && /Send Z0/.test(mtext()), 2500);
    setVal("sd.to", "self");
    setVal("sd.amount", "abc");
    await sleep(100);
    click(btn(modal(), "Preview"));
    await sleep(250);
    step("wallet: invalid amount shows an inline preview error and keeps confirm disabled", !!q("#sendPreviewBox .banner.bad") && /Preview failed/.test(txt("#sendPreviewBox")) && q("#sendGoBtn").disabled && /Preview failed/.test(txt("#sendConfirmNote")), txt("#sendPreviewBox"));
    S.forms["sd.amount"] = "";
    S.sendPreview = null;
    await closeTop();
    // RC10.1: one informative progress card from the status busy state (no duplicate red warning);
    // a staking daemon paused for the operation is labelled Paused, not Stopped.
    await fetch("/__state?busy=9&busyname=stake&busystage=proving&paused=1");
    S.op = null;
    S.walletErr = "a wallet operation is running; try again shortly";
    await z.refreshStatus(true);
    await sleep(200);
    await z.ensureWallet(true);
    step("wallet: busy state shows one informative progress card (no duplicate red wallet-busy error)", !!q("#opDock .op-card") && /Stake/.test(txt("#opDock")) && /Generating proof/.test(txt("#opDock")) && /bond 1 of 4/.test(txt("#opDock")) && !/banner bad/.test(txt("#opDock")) && S.walletErr == null, txt("#opDock").slice(0, 220));
    z.openTab("overview");
    await sleep(200);
    step("daemon: temporarily paused daemon shows 'Paused — wallet operation in progress' instead of Stopped", /Paused — wallet operation in progress/.test(txt("#view")) && !/Staking Daemon[\s\S]{0,80}Stopped/.test(txt("#view")), (txt("#view").match(/Staking Daemon[\s\S]{0,120}/) || [""])[0]);
    await fetch("/__state?busy=0&paused=0");
    await z.refreshStatus(true);
    await sleep(150);
    step("wallet: busy progress card clears when the operation is no longer reported", !q("#opDock .op-card"), txt("#opDock").slice(0, 80));
    z.openTab("wallet");
    await sleep(200);
    // re-auth flow: force the backend to require a fresh passphrase confirmation
    await reset();
    await fetch("/__state?fresh=0");
    await z.refreshStatus(true);
    await sleep(200);
    click(anyBtn(q("#view .qa-grid"), "Send Z0"));
    await until(() => modal() && /Send Z0/.test(mtext()), 2500);
    setVal("sd.to", "z01alicefixtureaddress000000000000000000000000000000000000000000000");
    setVal("sd.amount", "0.5");
    await sleep(100);
    click(btn(modal(), "Preview"));
    await until(() => /Preview ready|Preview failed/.test(mtext()), 5000);
    step("wallet: dry-run preview needs no fresh confirmation", /Preview ready/.test(mtext()));
    // F038 (WP1): a non-sensitive dialog (send confirm, reauth prompt) never requests screen
    // protection (Z0Native.setSensitiveScreen).
    const prevNativeNs = window.Z0Native;
    window.__sec = [];
    try {
      window.Z0Native = Object.assign({}, prevNativeNs || {}, { setSensitiveScreen: function (on) { window.__sec.push(!!on); } });
    } catch (e) {}
    click(q("#sendGoBtn"));
    await until(() => q("#cfYes"), 2500);
    click(q("#cfYes"));
    await until(() => /Confirm it's you/.test(mtext()) || /reauth/i.test(mtext()), 4000);
    step("reauth: sensitive action asks to confirm the passphrase again", /Confirm it's you/.test(mtext()));
    step("screen (wp1): non-sensitive dialogs (send confirm, reauth prompt) never request FLAG_SECURE", window.__sec.length > 0 && window.__sec.indexOf(true) < 0, JSON.stringify(window.__sec));
    window.Z0Native = prevNativeNs;
    const rp = q("#reauthPass");
    if (rp) {
      rp.value = "wrongpass";
      click(q("#reauthGo"));
      await sleep(400);
    }
    step("reauth: wrong passphrase refused without leaking", /passphrase is incorrect/.test(mtext()) || /incorrect/.test(txt("#reauthErr")));
    const rp2 = q("#reauthPass");
    if (rp2) {
      rp2.value = "password123";
      rp2.dispatchEvent(new Event("input", { bubbles: true }));
      click(q("#reauthGo"));
    }
    await waitJobDone(7000);
    step("reauth: correct passphrase opens the 2-minute window and the job completes", (await hasAction("auth:fresh")) && /complete/.test(mtext()), mtext().slice(0, 120));
    await closeTop();
    await reset();
    // address book
    await z.openAddressBook();
    await until(() => /Address Book/.test(mtext()), 2500);
    const before = qa("#overlay .modal .lrow").length;
    step("wallet: address book shows saved contacts", before === 2, before);
    setVal("ab.label", "Bob");
    setVal("ab.addr", "z01bobfixtureaddress00000000000000000000000000000000000000000000000");
    click(btn(modal(), "Add contact"));
    await until(() => qa("#overlay .modal .lrow").length === before + 1, 2500);
    step("wallet: add contact persists (server round trip)", qa("#overlay .modal .lrow").length === before + 1 && /Bob/.test(mtext() && txt("#overlay .modal")));
    click(q("#overlay .modal .lrow .icon-mini[title='Delete contact']"));
    await until(() => q("#cfYes"), 2500);
    click(q("#cfYes"));
    await until(() => qa("#overlay .modal .lrow").length === before, 2500);
    step("wallet: delete contact asks confirmation and removes it", qa("#overlay .modal .lrow").length === before, qa("#overlay .modal .lrow").length);
    await closeTop();
    // backup (sensitive job): no generic Copy/Download; the secure clipboard bridge only (TEST 20)
    // F038 (WP1): the sensitive result overlay requests native screen protection and releases
    // it when closed (Z0Native.setSensitiveScreen).
    const prevNativeBk = window.Z0Native;
    window.__sens = null;
    window.__sec = [];
    try {
      window.Z0Native = Object.assign({}, prevNativeBk || {}, { copySensitive: function (t, l) { window.__sens = { t: String(t), l: String(l) }; }, setSensitiveScreen: function (on) { window.__sec.push(!!on); } });
    } catch (e) {}
    click(anyBtn(q("#view"), "Backup", true));
    await until(() => q("#cfYes"), 2500);
    step("wallet: backup confirm dialog warns output is shown once", /shown once/i.test(mtext()) || /shown once/.test(mtext()));
    click(q("#cfYes"));
    await waitJobDone(6000);
    const bkSecOn = window.__sec.indexOf(true) >= 0 && window.__sec[window.__sec.length - 1] === true;
    const bkBtns = Array.from(document.querySelectorAll("#overlay .modal-foot button"));
    const bkCopySec = bkBtns.find((b) => /Copy securely/.test(b.textContent));
    step("wallet: backup job shows sensitive-output warning + secure copy (no generic Copy/Download)", /Export backup.*complete/.test(mtext()) && /sensitive output is shown once/i.test(mtext()) && !!bkCopySec && !bkBtns.some((b) => /Download/.test(b.textContent)) && !bkBtns.some((b) => /\bCopy\b/.test(b.textContent) && !/Copy securely/.test(b.textContent)), bkBtns.map((b) => b.textContent.trim()).join(" | "));
    const bkOut = ((q("#jobOut") || {}).textContent) || "";
    window.__copied = null;
    if (bkCopySec) bkCopySec.click();
    await sleep(180);
    step("wallet: 'Copy securely' calls Z0Native.copySensitive with the output text and job label (no generic clipboard)", !!window.__sens && window.__sens.t === bkOut && bkOut.length > 0 && /Export backup/.test(window.__sens.l) && window.__copied == null, JSON.stringify(window.__sens || {}).slice(0, 160));
    step("wallet: sensitive job dialog has no button calling copyText or download", !bkBtns.some((b) => /copyText\(|download\(/.test(b.getAttribute("onclick") || "")), bkBtns.map((b) => b.getAttribute("onclick") || "").join(" | ").slice(0, 200));
    await closeTop();
    const bkSecOff = window.__sec.lastIndexOf(false) > window.__sec.lastIndexOf(true) && window.__sec.indexOf(true) >= 0;
    step("wallet (wp1): sensitive backup result requests screen protection and releases it on close", bkSecOn && bkSecOff, JSON.stringify(window.__sec));
    window.Z0Native = prevNativeBk;
    step("wallet: backend received backup command", await hasAction("cmd:backup"));
    // lock spending, then unlock from the wallet panel
    click(q("#view .status-chip") || q("#topbar .status-chip"));
    await sleep(150);
    const lockItem = btn(q("#walMenu") || document, "Lock spending");
    step("wallet: status chip menu offers lock spending", !!lockItem);
    click(lockItem);
    await until(() => q("#cfYes"), 2500);
    click(q("#cfYes"));
    await until(() => S.status.wallet && S.status.wallet.unlocked === false, 4000);
    await sleep(400);
    step("wallet: lock stops the spending session and shows the unlock panel", S.status.wallet.unlocked === false && !!q("#wu.pass"));
    setVal("wu.pass", "wrongpass");
    click(btn(q("#view"), "Unlock wallet"));
    await until(() => /passphrase is incorrect/.test(txt("#toasts")) || /incorrect/.test(txt("#view")), 3000);
    step("wallet: wrong passphrase shows an understandable error", /incorrect/i.test(txt("#toasts") + " " + txt("#view")));
    setVal("wu.pass", "password123");
    click(btn(q("#view"), "Unlock wallet"));
    await until(() => S.status.wallet && S.status.wallet.unlocked === true, 5000);
    await until(() => S.extra.balance && S.extra.transfers && q("#view .tx-row"), 8000);
    step("wallet: unlock restores the session and live data", S.status.wallet.unlocked === true && !!S.extra.balance && qa("#view .tx-row").length > 0);


    // ---------------------------------------------------------------- wallet eye (rc10.2)
    // Simulated wallet states via the fixture + direct component checks. The ornament is
    // decorative and only receives the confirmed spending state string.
    const eyeParts = () => {
      const host = q("#view [data-wallet-eye-host]");
      return {host, canvas: host && host.querySelector("canvas.gabara-iris"),
              label: q("#view [data-wallet-eye-label]")};
    };
    // Inspect real rendered pixels, independently of the wallet state string.
    // A blank canvas, a stuck iris or a hidden ornament must fail these tests.
    const renderedEye = canvas => {
      if (!canvas || !canvas.width || !canvas.height || !canvas.getBoundingClientRect().width ||
          getComputedStyle(canvas).visibility !== "visible") return "missing";
      const ctx = canvas.getContext("2d");
      const sample = (x,y) => ctx.getImageData(Math.round(x*canvas.width/560),
                                                Math.round(y*canvas.height/320),1,1).data;
      const pupil = sample(280,158), white = sample(154,158);
      if (pupil[3] > 240 && pupil[1] < 35 && white[3] > 235 && white[1] > 110) return "open";
      if (pupil[3] > 130 && pupil[1] > 40 && white[3] < 215 && white[1] < 105) {
        for (let y=192; y<=205; y++) {
          const edge = sample(275,y);
          if (edge[3] > 210 && edge[1] > 135) return "closed";
        }
      }
      return "transition";
    };
    const eyeClosed = () => renderedEye(eyeParts().canvas) === "closed";
    const eyeOpen = () => renderedEye(eyeParts().canvas) === "open";
    const _origRaf = window.requestAnimationFrame;
    const _origCaf = window.cancelAnimationFrame;
    let _rafCalls = 0;
    const _rafPending = new Set();
    window.requestAnimationFrame = (cb) => {
      _rafCalls++;
      let id = 0;
      id = _origRaf.call(window, (t) => {
        _rafPending.delete(id);
        cb(t);
      });
      _rafPending.add(id);
      return id;
    };
    window.cancelAnimationFrame = (id) => {
      _rafPending.delete(id);
      return _origCaf.call(window, id);
    };
    await setState("full");
    click(nav("Overview"));
    await sleep(350);
    await until(() => eyeParts().host && eyeParts().canvas, 3000);
    await until(eyeOpen, 2500);
    await sleep(500);
    let ep = eyeParts();
    let ringEl = q("#view .hero-ring");
    step("eye: decorative Eclipse eye fits the existing badge slot without a disc", !!ep.host &&
      ep.host.closest(".hero-ring") === ringEl && ringEl.querySelector(".inner") === ep.host &&
      !/Z0/.test(txt(ringEl)) && !ep.host.querySelector("svg") && getComputedStyle(ringEl).backgroundImage === "none" &&
      getComputedStyle(ep.host).backgroundColor === "rgba(0, 0, 0, 0)" &&
      Math.round(ringEl.getBoundingClientRect().width) === 104 && Math.round(ep.host.getBoundingClientRect().height) === 104 &&
      Math.round(ep.host.getBoundingClientRect().width) === 104 && getComputedStyle(ep.canvas).display === "block" &&
      ep.canvas.getAttribute("aria-hidden") === "true" && getComputedStyle(ep.canvas).pointerEvents === "none" &&
      !ep.host.hasAttribute("onclick") && !ep.canvas.hasAttribute("onclick") && !!ep.label && !ep.host.contains(ep.label) &&
      ep.label.className === "sr-only" && ep.label.getAttribute("role") === "status");
    step("eye: unlocked wallet shows the iris with a separate accessible label", !!ep.host &&
      ep.host.dataset.eyeState === "unlocked" && eyeOpen() && /Wallet unlocked — spending session open, eye open/.test(txt(ep.label)));
    const host0 = ep.host;
    z.openTab("wallet");
    await sleep(400);
    step("eye: navigating between hero pages keeps the same mounted host and a single canvas", q("#view [data-wallet-eye-host]") === host0 && qa("#view [data-wallet-eye-host] canvas.gabara-iris").length === 1 && eyeOpen());
    z.openTab("overview");
    await sleep(300);
    // locked state (manual lock / auto-lock / locked start)
    await setState("locked");
    await sleep(700);
    await until(eyeClosed, 2000);
    ep = eyeParts();
    step("eye: locked wallet shows closed lids and the locked label", ep.host.dataset.eyeState === "locked" &&
      eyeClosed() && /Wallet locked — spending locked, eye closed/.test(txt(ep.label)) &&
      /Wallet locked/.test(txt(q("#view .hero-verified"))), JSON.stringify({state:ep.host.dataset.eyeState, drawn:renderedEye(ep.canvas)}));
    // failed unlock keeps the eye closed; successful unlock opens it
    z.openUnlockModal();
    await until(() => q("#umPass"), 2000);
    setVal("umPass", "wrongpass");
    click(btn(modal(), "Unlock"));
    await until(() => /incorrect/i.test(txt("#umErr")), 2500);
    step("eye: failed unlock leaves the eye closed and the error visible", eyeClosed() && eyeParts().host.dataset.eyeState === "locked" && /incorrect/i.test(txt("#umErr")));
    setVal("umPass", "password123");
    click(btn(modal(), "Unlock"));
    await until(() => !modal() && S.status.wallet && S.status.wallet.unlocked === true, 4000);
    await until(eyeOpen, 2500);
    step("eye: successful spending unlock opens the eye after the confirmed state arrives", eyeOpen() && eyeParts().host.dataset.eyeState === "unlocked" && /Wallet unlocked/.test(txt(q("#topbar"))));
    // staking-only / restricted signer: closed while automatic attestations keep running
    await setState("restricted");
    await sleep(700);
    await until(eyeClosed, 2000);
    ep = eyeParts();
    step("eye: staking-only (restricted signer) keeps the eye closed with attestation status text", ep.host.dataset.eyeState === "attest-only" && eyeClosed() && /Automatic attestations running — spending locked, eye closed/.test(txt(ep.label)) && /Automatic attestations running · spending locked/.test(txt(q("#view .hero-verified"))));
    await setState("full");
    await sleep(750);
    await until(eyeOpen, 2500);
    // job in progress + repeated polls: eye stays open and no animation is replayed
    await fetch("/__state?busy=9&busyname=stake&busystage=proving&paused=1");
    await z.refreshStatus(true);
    await sleep(650);
    const _callsBeforePolls = _rafCalls;
    await z.refreshStatus(true);
    await sleep(250);
    await z.refreshStatus(true);
    await sleep(250);
    await z.refreshStatus(true);
    await sleep(300);
    step("eye: job in progress keeps the eye open; repeated polls do not replay animation and leave no timer", eyeOpen() && eyeParts().host.dataset.eyeState === "unlocked" && _rafCalls === _callsBeforePolls && _rafPending.size === 0 && !!q("#opDock .op-card"), JSON.stringify({ raf: _rafCalls - _callsBeforePolls, pending: _rafPending.size }));
    await fetch("/__state?busy=0&paused=0");
    await z.refreshStatus(true);
    await sleep(200);
    await sleep(500);
    const _callsIdle = _rafCalls;
    await sleep(600);
    step("eye: no ongoing animation timer when idle (rAF stays silent after the transition finishes)", _rafCalls === _callsIdle && _rafPending.size === 0, "raf=" + (_rafCalls - _callsIdle) + " pending=" + _rafPending.size);
    // rapid state changes settle on the final authoritative state
    await fetch("/__state?set=locked");
    await z.refreshStatus(true);
    await fetch("/__state?set=full");
    await z.refreshStatus(true);
    await sleep(800);
    step("eye: rapid state changes settle on the final authoritative unlocked state with no pending frame", eyeParts().host.dataset.eyeState === "unlocked" && eyeOpen() && _rafPending.size === 0, JSON.stringify({ state: eyeParts().host.dataset.eyeState, pending: _rafPending.size }));
    // lost connection -> unknown, closed, accurate status text; reconnect refreshes and reopens
    const _realFetch = window.fetch;
    window.fetch = (u, o) => (String(u).indexOf("/api/status") === 0 ? Promise.reject(new Error("offline")) : _realFetch.call(window, u, o));
    await z.refreshStatus(true);
    await sleep(120);
    step("eye: lost connection closes the eye as unknown and shows accurate status text", !S.connected && eyeParts().host.dataset.eyeState === "unknown" && eyeClosed() && /Connection lost — wallet state unknown/.test(txt(q("#view .hero-verified"))) && /Wallet status unknown/.test(txt(q("#topbar"))) && /Wallet status unknown — eye closed/.test(txt(q("#view [data-wallet-eye-label]"))));
    window.fetch = _realFetch;
    await z.refreshStatus(true);
    await until(eyeOpen, 2500);
    step("eye: reconnect refreshes the authoritative state and reopens quickly", S.connected && eyeParts().host.dataset.eyeState === "unlocked" && eyeOpen() && /Wallet unlocked/.test(txt(q("#topbar"))));
    // background (visibility hidden) closes it; on return the authoritative state is refreshed
    // before reopening (a wallet locked while backgrounded must not briefly reopen from stale UI state)
    const _hiddenBox = { v: true };
    Object.defineProperty(document, "hidden", { configurable: true, get: () => _hiddenBox.v });
    const _bgHost = eyeParts().host;
    const _bgStates = [];
    const _mo = new MutationObserver(() => _bgStates.push(_bgHost.dataset.eyeState || ""));
    _mo.observe(_bgHost, { attributes: true, attributeFilter: ["data-eye-state"] });
    document.dispatchEvent(new Event("visibilitychange"));
    await sleep(120);
    const _closedHidden = eyeClosed() && _bgHost.dataset.eyeState === "unknown" && /Wallet status unknown — eye closed/.test(txt(eyeParts().label));
    await fetch("/__state?set=locked");
    _hiddenBox.v = false;
    document.dispatchEvent(new Event("visibilitychange"));
    await sleep(750);
    step("eye: background closes it; on return the refreshed locked state is applied without a stale reopen", _closedHidden && eyeClosed() && _bgHost.dataset.eyeState === "locked" && _bgStates.indexOf("unlocked") < 0 && /Wallet locked — spending locked, eye closed/.test(txt(eyeParts().label)), JSON.stringify(_bgStates));
    await fetch("/__state?set=full");
    await z.refreshStatus(true);
    await until(eyeOpen, 2500);
    await sleep(350);
    _hiddenBox.v = true;
    document.dispatchEvent(new Event("visibilitychange"));
    await sleep(120);
    const _closedHidden2 = eyeClosed() && _bgHost.dataset.eyeState === "unknown";
    const _callsBeforeReturn = _rafCalls;
    _hiddenBox.v = false;
    document.dispatchEvent(new Event("visibilitychange"));
    await sleep(750);
    delete document.hidden;
    step("eye: returning while still unlocked refreshes then reopens without animation", _closedHidden2 && eyeOpen() && _bgHost.dataset.eyeState === "unlocked" && _rafCalls === _callsBeforeReturn && /Wallet unlocked/.test(txt(q("#topbar"))), "raf=" + (_rafCalls - _callsBeforeReturn));
    // teardown when a view without a hero replaces the page, then a fresh mount snaps without animation
    z.openTab("staking");
    await sleep(350);
    step("eye: leaving hero pages destroys the ornament (no orphan mounted instance)", !q("#view [data-wallet-eye-host]") && z.walletEyeDebug().mounted === false);
    await sleep(500);
    _rafCalls = 0;
    z.openTab("overview");
    await sleep(200);
    step("eye: fresh mount uses the confirmed unlocked state immediately without animation", eyeOpen() && q("#view [data-wallet-eye-host]").dataset.eyeState === "unlocked" && qa("#view [data-wallet-eye-host] canvas.gabara-iris").length === 1 && _rafCalls === 0, "raf=" + _rafCalls);
    // performance profile with animations disabled: transitions snap, no rAF
    const _realFetchStatus0 = window.fetch;
    window.fetch = async (u, o) => {
      const r = await _realFetchStatus0.call(window, u, o);
      if (String(u).indexOf("/api/status") === 0) {
        const j = JSON.parse(await r.clone().text());
        j.perf = { profile: "low", poll_secs: null, reduce_anim: false, miner_max_workers: null };
        return new Response(JSON.stringify(j), { status: r.status, headers: { "Content-Type": "application/json" } });
      }
      return r;
    };
    const _rafLow0 = _rafCalls;
    await fetch("/__state?set=locked");
    await z.refreshStatus(true);
    step("eye: app animations disabled (low profile) closes instantly without rAF", eyeClosed() && _rafCalls === _rafLow0 && S.perf && S.perf.profile === "low");
    await fetch("/__state?set=full");
    await z.refreshStatus(true);
    step("eye: app animations disabled (low profile) opens instantly without rAF", eyeOpen() && _rafCalls === _rafLow0 && S.perf && S.perf.profile === "low");
    window.fetch = _realFetchStatus0;
    await z.refreshStatus(true);
    await sleep(100);
    // OS reduced-motion + component teardown on a direct throw-away host
    const _tmpHost = document.createElement("div");
    _tmpHost.style.width = "96px";
    _tmpHost.style.height = "96px";
    document.body.appendChild(_tmpHost);
    const _origMM = window.matchMedia;
    window.matchMedia = (q) => ({ matches: /prefers-reduced-motion/.test(String(q)), media: String(q), addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {} });
    const _cRaf = _rafCalls;
    const _testEye = window.GabaraWalletEye.mount(_tmpHost);
    _testEye.setState("unlocked", true);
    const _snapped = renderedEye(_tmpHost.querySelector("canvas.gabara-iris")) === "open";
    const _noRaf = _rafCalls === _cRaf;
    _testEye.destroy();
    const _destroyed = !_tmpHost.querySelector("canvas,svg");
    window.matchMedia = _origMM;
    _tmpHost.remove();
    step("eye: prefers-reduced-motion snaps open without rAF and destroy() removes the canvas", _snapped && _noRaf && _destroyed);
    const _pure = z.walletEyeStateFor(false, { wallet: { mode: "full", wallet_exists: true, unlocked: true } }) === "unknown" && z.walletEyeStateFor(true, null) === "unknown" && z.walletEyeStateFor(true, { wallet: { mode: "voting-only" } }) === "locked" && z.walletEyeStateFor(true, { wallet: { mode: "full", wallet_exists: true, unlocked: false, staking_locked: true } }) === "attest-only" && z.walletEyeStateFor(true, { wallet: { mode: "full", wallet_exists: true, unlocked: false } }) === "locked" && z.walletEyeStateFor(true, { wallet: { mode: "full", wallet_exists: true, unlocked: true } }) === "unlocked";
    step("eye: state mapping keeps unknown/disconnected/expired/locked/attest-only closed and only full unlocked open", _pure);
    window.requestAnimationFrame = _origRaf;
    window.cancelAnimationFrame = _origCaf;
    await setState("full");
    await sleep(300);

    // ---------------------------------------------------------------- staking & voting
    click(nav("Staking & Voting"));
    await until(() => S.node.stake && S.node.finality, 7000);
    await sleep(400);
    let sv = txt("#view");
    step("staking: secondary tabs (Overview/My Bonds/Voting/Network/Advanced)", qa("#view .subtab").length === 5);
    step("staking: four stake stat cards", qa("#view .stats .stat").length === 4 && /Active Stake/.test(sv) && /Pending Activation/.test(sv) && /Unbonding/.test(sv) && /Recorded Rewards/.test(sv));
    step("staking: epoch, attestation window, next activation, registration shown", /Epoch & Attestation Window/.test(sv) && /Attestation window 46,140 – 48,959/.test(sv) && /Next activation/.test(sv) && /Key registration/.test(sv));
    step("staking: eligibility and finality explained in plain language", /Eligible/.test(sv) && /finality is not active|finality is inactive|stake floor/i.test(sv));
    step("staking: voting readiness checklist", /Voting Readiness/.test(sv) && qa("#view .check-item").length >= 8);
    step("staking: daemon status chip running", /Running/.test(txt("#view .card .chip.ok")));
    step("staking: composition donut (active/pending/unbonding)", !!q("#view .donut"));
    step("staking: bonds preview list with per-bond rows", qa("#view .split .card .lrow").length >= 4);
    {
      const advD = [...q("#view").querySelectorAll("details")].find((d) => /Advanced Details/.test((d.querySelector("summary") || {}).textContent || ""));
      if (advD) advD.open = true;
      await sleep(150);
      renderView(true);
      await sleep(300);
      const advD2 = [...q("#view").querySelectorAll("details")].find((d) => /Advanced Details/.test((d.querySelector("summary") || {}).textContent || ""));
      step("staking: Advanced Details accordion stays open across a re-render", !!advD2 && advD2.open === true);
      if (advD2) advD2.open = false;
      await sleep(120);
    }

    sub("My Bonds");
    await sleep(500);
    let bv = txt("#view");
    step("bonds: 5 fixture bond cards with amount/activation/status/rewards/missed/estimate", qa("#view .bond").length === 5, qa("#view .bond").length);
    const b0 = qa("#view .bond")[0] ? txt(qa("#view .bond")[0]) : "";
    const b0checks = { id: /Bond #0/.test(b0), act: /Activation epoch/.test(b0), rew: /Rewards earned/.test(b0), miss: /Missed epochs/.test(b0), est: /Estimated reward/.test(b0), amt: /100\.00 Z0/.test(b0) };
    step("bonds: card fields", Object.values(b0checks).every(Boolean), JSON.stringify(b0checks) + " " + b0.slice(0, 120));
    step("bonds: unbond actions shown per bond", qa("#view .bond").filter((b) => /Unbond/.test(txt(b))).length === 5);
    step("bonds: rules/banner present", /minimum 100 Z0/.test(bv));
    // unbond
    await reset();
    click(btn(q("#view .bond"), "Unbond"));
    await until(() => q("#cfYes"), 2500);
    step("bonds: unbond confirmation warns it cannot be cancelled", /cannot be cancelled/.test(mtext()));
    click(q("#cfYes"));
    await waitJobDone(6000);
    step("bonds: unbond job completes (send via official CLI bridge)", /Unbond bond #0.*complete/.test(mtext()), mtext().slice(0, 120));
    await closeTop();
    step("bonds: backend received unstake", await hasAction("cmd:unstake"));
    // stake modal
    click(btn(q("#view"), "Stake Z0"));
    await until(() => modal() && /Stake Z0/.test(mtext()), 2500);
    step("stake: stake modal shows the available balance (spendable, not total)", !!q("#stakeAvail") && /Available balance/.test(txt("#stakeAvail")) && txt(q("#stakeAvailVal")) === "10.00000000 Z0" && !/13\.46000000/.test(txt("#stakeAvail")), txt(q("#stakeAvail")));
    setVal("st.amount", "100");
    setVal("st.maxb", "16");
    click(btn(modal(), "Preview"));
    await until(() => /Preview ready|Preview failed/.test(mtext()), 5000);
    step("stake: dry-run preview shown", /Preview ready/.test(mtext()));
    click(q("#stakeGoBtn"));
    await until(() => q("#cfYes"), 2500);
    step("stake: confirm dialog warns funds are locked", /Funds leave your available balance/.test(mtext()));
    click(q("#cfYes"));
    await waitJobDone(6000);
    step("stake: stake job completes", /Stake.*complete/.test(mtext()), mtext().slice(0, 120));
    await closeTop();
    step("stake: backend received stake:dry and stake", (await hasAction("cmd:stake:dry")) && (await hasAction("cmd:stake")));
    // rc10: confirm disabled before preview with a reason; single-denomination preview is a safe dry run
    click(btn(q("#view"), "Stake Z0"));
    await until(() => modal() && /Stake Z0/.test(mtext()), 2500);
    step("stake: confirm is disabled before preview and explains why", !!q("#stakeGoBtn") && q("#stakeGoBtn").disabled && /Run Preview \(dry run\) first/.test(txt("#stakeConfirmNote")), txt("#stakeConfirmNote"));
    click(btn(modal(), "Single denomination"));
    await until(() => q("#st.denom"), 2500);
    click(btn(modal(), "Preview"));
    await until(() => /Preview ready|Preview failed/.test(mtext()), 5000);
    step("stake: single-denomination preview warns nothing is created and explains the exact-note rule", /Preview ready/.test(mtext()) && /Single-denomination dry runs only validate the existing exact note; they never create a bond/.test(mtext()) && !!q("#stakeGoBtn") && !q("#stakeGoBtn").disabled && /single denomination: one existing note of exactly/.test(txt("#stakeConfirmNote")), mtext().slice(0, 240));
    click(btn(modal(), "Cancel"));
    await sleep(200);
    // RC10.1: multi-bond stake progress with the fixture slow job, persistence across close /
    // navigation / refresh, genuine progress/ETA, auto-refresh and duplicate-submission guard.
    const beforeStake = (await actions()).filter((x) => x === "cmd:stake").length;
    S.forms["st.mode"] = "amount"; // the previous step left the modal on Single denomination
    click(btn(q("#view"), "Stake Z0"));
    await until(() => modal() && /Stake Z0/.test(mtext()), 2500);
    setVal("st.amount", "400");
    setVal("st.maxb", "16");
    S.status.wallet.busy_job = 777;
    S.status.wallet.busy_name = "stake";
    click(btn(modal(), "Preview"));
    await until(() => /Preview ready|Preview failed/.test(mtext()), 5000);
    await until(() => q("#stakeGoBtn") && !q("#stakeGoBtn").disabled, 3000);
    step("stake: successful preview clears stale busy and enables Confirm without reopening", S.status.wallet.busy_job == null && !q("#stakeGoBtn").disabled && /4 bond\(s\)/.test(mtext()), JSON.stringify({ busy: S.status.wallet.busy_job, dis: q("#stakeGoBtn") && q("#stakeGoBtn").disabled }));
    await fetch("/__state?slow=1");
    click(q("#stakeGoBtn"));
    await until(() => q("#cfYes"), 2500);
    click(q("#cfYes"));
    await until(() => S.op && S.op.running && q("#jobBody"), 4000);
    await sleep(300);
    step("progress: live stage, genuine 0/4 bond progress and all multi-bond counters while running", /Waiting for confirmations|Generating proof/.test(txt("#jobBody")) && !!q("#jobBody [data-op-progress-bar]") && /0 of 4 bonds submitted/.test(txt("#jobBody")) && /Total requested bonds/.test(txt("#jobBody")) && /4/.test(txt("#jobBody [data-op=total]")) && /Current bond being processed/.test(txt("#jobBody")) && /Successfully submitted bonds/.test(txt("#jobBody")) && /Confirmed bonds/.test(txt("#jobBody")) && /Remaining queued bonds/.test(txt("#jobBody")) && /Total amount successfully staked/.test(txt("#jobBody")) && !/banner bad/.test(txt("#jobBody")), txt("#jobBody").slice(0, 380));
    step("progress: ETA uses device-measured history and no percentage is guessed", /Estimated remaining|Taking longer than/.test(txt("#jobBody")) && /completed stake operation/.test(txt("#jobBody")) && (!!q("#jobBody [data-op-eta]")), (txt("#jobBody [data-op-eta]") || "").slice(0, 180));
    const el1 = txt("#jobBody [data-op-elapsed]");
    await until(() => txt("#jobBody [data-op-elapsed]") !== el1, 2300);
    const el2 = txt("#jobBody [data-op-elapsed]");
    step("progress: elapsed timer updates every second", el1 !== el2 && /^\d+[smh]/.test(el2), el1 + " → " + el2);
    click(btn(modal(), "Hide"));
    await sleep(150);
    step("progress: closing the staking window keeps the operation card visible", !!q("#opDock .op-card") && /Stake/.test(txt("#opDock")) && /bonds submitted/.test(txt("#opDock")) && !modal(), txt("#opDock").slice(0, 180));
    z.openTab("wallet");
    await sleep(120);
    z.openTab("staking", "overview");
    await sleep(150);
    step("progress: progress card survives navigation between dashboard pages", !!q("#opDock .op-card") && /Stake/.test(txt("#opDock")) && S.op && S.op.running, txt("#opDock").slice(0, 120));
    const savedOpId = S.op.id;
    S.op = null;
    S.jobOverlay = null;
    z.opRenderDock();
    await z.restoreActiveOp();
    await until(() => S.op && S.op.running && q("#jobBody"), 4000);
    step("progress: browser refresh restores the running operation from the server job table", S.op && S.op.id === savedOpId && S.op.running && /Stake/.test(txt("#jobBody")) && /4/.test(txt("#jobBody [data-op=total]")), (txt("#jobBody") || "").slice(0, 180));
    const actBeforeDone = await actions();
    await fetch("/__state?slow=0");
    await z.opTick();
    await waitJobDone(9000);
    const dbgActs = (await actions()).slice(-8);
    step("stake: operation completes with a clean result (no red warning, log folded into details)", /Stake completed/.test(mtext()) && !/banner bad/.test(mtext()) && /Operation log \(stderr\)/.test(mtext()) && !!q("#jobBody [data-op-bonds]"), JSON.stringify({ op: S.op && { id: S.op.id, running: S.op.running, exit: S.op.exit, stage: S.op.stage }, jobState: q("#jobBody") ? q("#jobBody").getAttribute("data-job-state") : null, acts: dbgActs, m: mtext().slice(0, 80) }));
    step("stake: four bonds reported successfully submitted and total amount staked 400 Z0", /4 of 4 bonds submitted/.test(mtext()) && /400\.000000 Z0/.test(txt("#jobBody")), txt("#jobBody").slice(0, 320));
    await closeTop();
    await sleep(250);
    const actsAfter = await actions();
    const newStakeActs = actsAfter.slice(actBeforeDone.length);
    const stakeSubmits = actsAfter.filter((x) => x === "cmd:stake").length - beforeStake;
    step("stake: no duplicate submission (exactly one real stake command)", stakeSubmits === 1, "count=" + stakeSubmits);
    step("stake: balances, transactions and bonds refreshed automatically after completion", newStakeActs.includes("rpc:get_balance") && newStakeActs.includes("rpc:get_transfers") && newStakeActs.some((x) => x === "cmd:bonds"), newStakeActs.join(","));
    step("daemon: paused flag clears after completion (no auto-start when it was stopped before)", S.status && S.status.wallet && S.status.wallet.daemon_paused !== true);
    // WP1: unfinished stake queue — banner in My Bonds, refusal of a new amount, explicit resume
    // dry-run preview and confirmed resume (fixture records cmd:stake:resume:dry / cmd:stake:resume).
    z.openTab("staking", "bonds");
    await fetch("/__state?stakequeue=1");
    await until(() => !S.bondsLoading, 3000);
    await z.ensureBonds(true);
    await sleep(250);
    const actBeforeQueue = (await actions()).length;
    step("bonds: unfinished stake banner shows the pending queue", /Unfinished stake/.test(txt("#view")) && /pending stake queue: 1 bond\(s\) not created yet: 1 x 100\.00000000 Z0/.test(txt("#view")) && qa("#view .bond").length === 5, JSON.stringify({ q: S.bonds && S.bonds.queueCount, ql: S.bonds && S.bonds.queueLine, n: qa("#view .bond").length, b: /Unfinished stake/.test(txt("#view")), p: /pending stake queue/.test(txt("#view")) }));
    click(btn(q("#view"), "Stake Z0"));
    await until(() => modal() && /Stake Z0/.test(mtext()), 2500);
    setVal("st.amount", "100");
    click(btn(modal(), "Preview"));
    await until(() => /Preview failed|Preview ready/.test(mtext()), 5000);
    await until(() => !!q("#stakeGoBtn") && q("#stakeGoBtn").disabled, 2000);
    step("stake: leftover queue refuses a new amount preview", /Preview failed/.test(mtext()) && /stake queue still holds 1 bond\(s\)/.test(mtext()), mtext().slice(0, 240));
    step("stake: refused preview keeps Confirm disabled and offers Resume pending stake", !!q("#stakeGoBtn") && q("#stakeGoBtn").disabled && !!q("#stakeResumeBtn") && /Resume pending stake/.test(txt(q("#stakeResumeBtn"))), txt("#stakePreviewBox").slice(0, 200));
    click(q("#stakeResumeBtn"));
    await until(() => /Preview ready/.test(mtext()), 5000);
    step("stake: resume preview lists the queued bond", /Preview ready \(resume the pending stake queue\)/.test(mtext()) && /resuming the stake queue: 1 bond\(s\) left/.test(mtext()) && /in 1 bond\(s\): 1 x 100\.00000000 Z0/.test(mtext()), mtext().slice(0, 260));
    await until(() => !!q("#stakeGoBtn") && !q("#stakeGoBtn").disabled, 3000);
    step("stake: resume preview enables confirm and drops the Resume button", !!q("#stakeGoBtn") && !q("#stakeGoBtn").disabled && !q("#stakeResumeBtn") && /resume the pending stake queue/.test(txt("#stakeConfirmNote")), txt("#stakeConfirmNote").slice(0, 160));
    click(q("#stakeGoBtn"));
    await until(() => q("#cfYes"), 2500);
    step("stake: resume confirm warns it creates the queued bond(s)", /queued bond/.test(mtext()) && /Resume the unfinished stake queue/.test(mtext()), mtext().slice(0, 200));
    click(q("#cfYes"));
    await waitJobDone(9000);
    await closeTop();
    await sleep(250);
    const actsQueue = (await actions()).slice(actBeforeQueue);
    step("stake: resume preview job recorded as a resume dry run", actsQueue.includes("cmd:stake:resume:dry"), actsQueue.slice(0, 8).join(","));
    step("stake: resume job recorded as resume (not a new amount stake)", actsQueue.includes("cmd:stake:resume") && !actsQueue.includes("cmd:stake") && !actsQueue.includes("cmd:stake:dry"), actsQueue.join(","));
    await sleep(300);
    await until(() => !S.bondsLoading, 4000);
    await z.ensureBonds(true);
    await sleep(300);
    step("bonds: unfinished stake banner clears after the resumed stake and bonds refresh", !/Unfinished stake/.test(txt("#view")) && !/pending stake queue:/.test(txt("#view")) && qa("#view .bond").length === 5 && S.bonds && S.bonds.queueCount === 0, txt("#view").slice(0, 160));
    // WP1 review fix: parseBonds flags a valid bond list (header / bond / pending-queue line /
    // "no bonds"), so a valid EMPTY list (0 bonds, 0 queued) replaces a queue-only S.bonds.
    {
      const hdr = "height 47546 epoch 16; window 46140..48959 (open); eligible weight 0.00000000 Z0";
      const empty = parseBonds(hdr + "\nno bonds\n");
      const qonly = parseBonds(hdr + "\npending stake queue: 1 bond(s) not created yet: 1 x 100.00000000 Z0\n");
      const junk = parseBonds("command failed: something else\n");
      step("bonds: a valid empty list (0 bonds, no queue) parses as valid so a queue-only banner can clear", !!empty && empty.valid === true && empty.count === 0 && empty.queueCount === 0 && !!qonly && qonly.valid === true && qonly.queueCount === 1 && !!junk && junk.valid === false, JSON.stringify({ e: empty && empty.valid, q: qonly && qonly.queueCount, j: junk && junk.valid }));
    }
    // WP1 review fix: legacy drifted queue — the wallet holds bond #0 of 100 Z0 and the queue
    // still lists 100 Z0 (stakeambig=1). A plain resume is refused as ambiguous and the dialog
    // offers two explicit resolutions (create the queued bond(s) anyway / drop the stale entry).
    await fetch("/__state?stakequeue=1&stakeambig=1");
    await sleep(120);
    await z.ensureBonds(true);
    await sleep(200);
    const actBeforeAmbig = (await actions()).length;
    click(btn(q("#view"), "Stake Z0"));
    await until(() => modal() && /Stake Z0/.test(mtext()), 2500);
    setVal("st.amount", "100");
    click(btn(modal(), "Preview"));
    await until(() => /Preview failed|Preview ready/.test(mtext()), 5000);
    await until(() => !!q("#stakeResumeBtn"), 2500);
    click(q("#stakeResumeBtn"));
    await until(() => /already holds bond/i.test(mtext()), 5000);
    await until(() => !!q("#stakeReconcileBtn") && !!q("#stakeExistingBtn"), 2500);
    step("stake: resume over a queued entry matching an existing bond is refused as ambiguous", /Preview failed/.test(mtext()) && /already holds bond/i.test(mtext()) && /--reconcile-existing/.test(mtext()) && /--resume-existing/.test(mtext()), mtext().slice(0, 340));
    step("stake: the ambiguous resume offers both resolutions and keeps Confirm disabled", !!q("#stakeReconcileBtn") && /Drop stale queued entries/.test(txt(q("#stakeReconcileBtn"))) && !!q("#stakeExistingBtn") && /Create the queued bond\(s\) anyway/.test(txt(q("#stakeExistingBtn"))) && !!q("#stakeGoBtn") && q("#stakeGoBtn").disabled, txt("#stakePreviewBox").slice(0, 260));
    click(q("#stakeExistingBtn"));
    await until(() => /Preview ready/.test(mtext()), 5000);
    await until(() => !!q("#stakeGoBtn") && !q("#stakeGoBtn").disabled, 3000);
    step("stake: 'create anyway' preview warns that a bond of that amount already exists", /creates another bond of the queued amount\(s\) even though a bond of that amount already exists/.test(mtext()) && /resuming the stake queue: 1 bond\(s\) left/.test(mtext()) && /another bond of the queued amount/.test(txt("#stakeConfirmNote")), mtext().slice(0, 320));
    click(q("#stakeGoBtn"));
    await until(() => q("#cfYes"), 2500);
    step("stake: 'create anyway' confirm warns another bond of the queued amount is created", /already exists/.test(mtext()) && /another bond of the queued amount/.test(mtext()) && /Resume and create/.test(txt(q("#cfYes"))), mtext().slice(0, 240));
    click(q("#cfYes"));
    await waitJobDone(9000);
    await closeTop();
    await sleep(250);
    const actsAmbig = (await actions()).slice(actBeforeAmbig);
    step("stake: 'create anyway' is recorded as resume_existing (dry preview and real job)", actsAmbig.includes("cmd:stake:resume:existing:dry") && actsAmbig.includes("cmd:stake:resume:existing") && !actsAmbig.includes("cmd:stake"), actsAmbig.join(","));
    await until(() => !S.bondsLoading, 4000);
    await z.ensureBonds(true);
    await sleep(250);
    step("stake: after the resolved resume the unfinished-stake banner is gone", !/Unfinished stake/.test(txt("#view")) && S.bonds && !S.bonds.queueCount, txt("#view").slice(0, 140));
    // Reconcile resolution: drop the stale queued entry — nothing left to create, no bond is made.
    await fetch("/__state?stakequeue=1&stakeambig=1");
    await sleep(150);
    await z.ensureBonds(true);
    await sleep(200);
    const actBeforeRecon = (await actions()).length;
    click(btn(q("#view"), "Stake Z0"));
    await until(() => modal() && /Stake Z0/.test(mtext()), 2500);
    setVal("st.amount", "100");
    click(btn(modal(), "Preview"));
    await until(() => !!q("#stakeResumeBtn"), 5000);
    click(q("#stakeResumeBtn"));
    await until(() => !!q("#stakeReconcileBtn"), 5000);
    click(q("#stakeReconcileBtn"));
    await until(() => /Preview ready/.test(mtext()), 5000);
    await until(() => !!q("#stakeGoBtn") && !q("#stakeGoBtn").disabled, 3000);
    step("stake: 'drop stale queued entries' preview reports nothing left to create", /drops the stale queued entries that match an existing bond; nothing left to create/.test(mtext()) && /dry run: would remove 1 queued stake item\(s\)/.test(mtext()) && /nothing left in the stake queue/.test(mtext()) && /no bond is created/.test(txt("#stakeConfirmNote")), mtext().slice(0, 320));
    click(q("#stakeGoBtn"));
    await until(() => q("#cfYes"), 2500);
    step("stake: reconcile confirm says no bond is created", /no bond is created/.test(mtext()) && /Remove stale queued entries/.test(txt(q("#cfYes"))), mtext().slice(0, 240));
    click(q("#cfYes"));
    await waitJobDone(9000);
    await closeTop();
    await sleep(250);
    const actsRecon = (await actions()).slice(actBeforeRecon);
    step("stake: reconcile is recorded as resume:reconcile (dry preview and real job)", actsRecon.includes("cmd:stake:resume:reconcile:dry") && actsRecon.includes("cmd:stake:resume:reconcile") && !actsRecon.includes("cmd:stake"), actsRecon.join(","));
    await until(() => !S.bondsLoading, 4000);
    await z.ensureBonds(true);
    await sleep(250);
    step("stake: after the reconcile the unfinished-stake banner is gone", !/Unfinished stake/.test(txt("#view")) && S.bonds && !S.bonds.queueCount, txt("#view").slice(0, 140));
    S.stakePreview = null;
    S.forms["st.mode"] = "amount";
    await setState("full");
    await sleep(260);
    // RC10.1: send progress with the genuine upstream prover percentage and device-measured ETA.
    z.openTab("wallet");
    await sleep(200);
    click(anyBtn(q("#view .qa-grid"), "Send Z0"));
    await until(() => modal() && /Send Z0/.test(mtext()), 2500);
    setVal("sd.to", "self");
    setVal("sd.amount", "0.5");
    await sleep(120);
    click(btn(modal(), "Preview"));
    await until(() => /Preview ready|Preview failed/.test(mtext()), 5000);
    await fetch("/__state?slow=1");
    const actBeforeSend = await actions();
    click(q("#sendGoBtn"));
    await until(() => q("#cfYes"), 2500);
    click(q("#cfYes"));
    await until(() => S.op && S.op.running && q("#jobBody"), 4000);
    await until(() => /~42%/.test(txt("#jobBody")) || /banner bad/.test(txt("#jobBody")), 5000);
    await sleep(200);
    const bar = q("#jobBody [data-op-progress-bar]");
    step("send: live proof percent comes from the upstream prover estimate and drives the progress bar", /~42%/.test(txt("#jobBody")) && /Generating proof/.test(txt("#jobBody")) && !!bar && /42%/.test(txt(bar)) && /width:\s*42%/.test(bar.innerHTML), txt("#jobBody").slice(0, 260));
    step("send: ETA is shown from measured send history on the device", /Estimated remaining|Taking longer than/.test(txt("#jobBody")) && /completed send operation/.test(txt("#jobBody")), (txt("#jobBody [data-op-eta]") || "").slice(0, 180));
    click(btn(modal(), "Hide"));
    await sleep(120);
    step("send: progress card persists while the operation runs after closing the window", !!q("#opDock .op-card") && /Send payment/.test(txt("#opDock")) && /Generating proof|Submitting|Preparing/.test(txt("#opDock")), txt("#opDock").slice(0, 160));
    await fetch("/__state?slow=0");
    await until(() => S.op && !S.op.running, 9000);
    await sleep(500);
    const newSendActs = (await actions()).slice(actBeforeSend.length);
    step("send: balances and transactions refreshed automatically after completion", newSendActs.includes("rpc:get_balance") && newSendActs.includes("rpc:get_transfers"), newSendActs.join(","));
    step("send: completion shown in the persistent card without a red warning", !!q("#opDock .op-card") && /Send payment completed/.test(txt("#opDock")) && !/banner bad/.test(txt("#opDock")), txt("#opDock").slice(0, 200));
    click(btn(q("#opDock"), "Dismiss"));
    await sleep(150);
    step("send: dismiss clears the completed operation card", !q("#opDock .op-card"));
    z.openTab("staking", "bonds");
    await sleep(200);
    // manage bonds (unstake preview, withdraw, recover)
    click(btn(q("#view"), "Unstake / withdraw / recover"));
    await until(() => modal() && /Manage bonds/.test(mtext()), 2500);
    step("manage bonds: unstake/withdraw/recover controls", !!(q("#un.bond") && btn(modal(), "Preview") && btn(modal(), "Unstake") && btn(modal(), "Withdraw") && btn(modal(), "Recover")));
    setVal("un.bond", "1");
    click(btn(modal(), "Preview"));
    await waitJobDone(5000);
    step("manage bonds: unstake dry-run preview completes", /Preview unstake.*complete/.test(mtext()));
    await closeTop();
    click(z.openManageBonds && q("#view") && anyBtn(q("#view"), "Unstake / withdraw / recover"));
    await until(() => modal() && /Manage bonds/.test(mtext()), 2500);
    click(btn(modal(), "Withdraw"));
    await until(() => q("#cfYes"), 2500);
    click(q("#cfYes"));
    await waitJobDone(5000);
    step("manage bonds: withdraw job completes", /Withdraw.*complete/.test(mtext()));
    await closeTop();

    // voting
    sub("Voting");
    await sleep(400);
    let vv = txt("#view");
    step("voting: voter process card (pid, key, journal, votes)", /Voter Process/.test(vv) && /Running · pid 18695/.test(vv) && /Voter identity/.test(vv) && /Vote journal/.test(vv), vv.slice(0, 200));
    step("voting: Start node & voter disabled while node running", (() => { const b = [...q("#view").querySelectorAll("button")].find((x) => /Start node & voter/.test(x.textContent)); return !!b && b.disabled === true; })());
    step("voting: finality card with mode/floor/keys/params", /Finality/.test(vv) && /Inactive \(none\)/.test(vv) && /Stake floor met/.test(vv) && /Period keys/.test(vv));
    step("voting: explanation why voting is not occurring yet", /Why voting may not be occurring yet/.test(vv) && /stake floor has not been met/.test(vv), vv.slice(0, 200));
    step("voting: key registration schedule tables (period + weekly)", /Period key registration/.test(vv) && /Weekly key registration/.test(vv));
    step("voting: pairing state shown as paired", /Wallet pairing/.test(vv) && /paired with a voter/.test(vv));
    // F038 (WP1): the pairing-code modal is a sensitive overlay — it requests native screen
    // protection while open and releases it on close. (window.Z0Native is undefined in the
    // browser-mode self-test, so this also proves openOverlay/closeOverlay work without it.)
    const prevNativePair = window.Z0Native;
    window.__sec = [];
    try {
      window.Z0Native = Object.assign({}, prevNativePair || {}, { setSensitiveScreen: function (on) { window.__sec.push(!!on); } });
    } catch (e) {}
    click(btn(q("#view"), "Show pairing code"));
    await until(() => /Voter pairing code/.test(mtext()), 2500);
    const pairCopy = btn(modal(), "Copy securely");
    step("voting: pairing code modal with secure copy button (sensitive clipboard helper)", /z0voter-fixture-pairing-code/.test(mtext()) && !!pairCopy && /copySensitiveText/.test(pairCopy.getAttribute("onclick") || "") && !btn(modal(), "Copy code"));
    step("voting (wp1): pairing code modal (sensitive) requests screen protection", window.__sec.indexOf(true) >= 0 && window.__sec[window.__sec.length - 1] === true, JSON.stringify(window.__sec));
    await closeTop();
    step("voting (wp1): closing the pairing code releases screen protection", window.__sec.lastIndexOf(false) > window.__sec.lastIndexOf(true) && window.__sec.indexOf(true) >= 0, JSON.stringify(window.__sec));
    window.Z0Native = prevNativePair;
    // F066 (WP1): the pairing code requires an unlocked, non-busy wallet and a fresh passphrase
    // confirmation. Locked: the button is disabled and nothing is sent.
    await setState("locked");
    sub("Voting");
    await sleep(350);
    const pairBtnLocked = anyBtn(q("#view"), "Show pairing code");
    const actsBeforeLocked = (await actions()).filter((x) => x === "cmd:voter-code").length;
    click(pairBtnLocked);
    await sleep(200);
    step(
      "voting (wp1): Show pairing code is disabled while the wallet is locked and sends nothing",
      !!pairBtnLocked && pairBtnLocked.disabled === true && (await actions()).filter((x) => x === "cmd:voter-code").length === actsBeforeLocked && !/Voter pairing code/.test(mtext()),
      JSON.stringify({ found: !!pairBtnLocked, disabled: pairBtnLocked ? pairBtnLocked.disabled : null })
    );
    await setState("full");
    sub("Voting");
    await sleep(250);
    await reset();
    await fetch("/__state?fresh=0");
    await z.refreshStatus(true);
    await sleep(200);
    click(anyBtn(q("#view"), "Show pairing code"));
    const reauthShown = await until(() => /Confirm it's you/.test(mtext()), 3500);
    step("voting (wp1): an expired fresh window opens 'Confirm it's you' for the pairing code", reauthShown && /show the voter pairing code/.test(mtext()), mtext().slice(0, 180));
    if (reauthShown) {
      setVal("reauthPass", "wrongpass");
      click(q("#reauthGo"));
      await until(() => /incorrect/i.test(txt("#reauthErr")), 2500);
      step("voting (wp1): a wrong passphrase is refused for the pairing code", /incorrect/i.test(txt("#reauthErr")) || /incorrect/i.test(mtext()), txt("#reauthErr"));
      setVal("reauthPass", "password123");
      click(q("#reauthGo"));
    }
    await until(() => /Voter pairing code/.test(mtext()), 3500);
    const pairActs = await actions();
    const iPairReauth = pairActs.indexOf("reauth_required:voter-code");
    const iPairCmd = pairActs.indexOf("cmd:voter-code");
    step(
      "voting (wp1): reauth opens the pairing code modal (reauth_required then cmd recorded)",
      /Voter pairing code/.test(mtext()) && /z0voter-fixture-pairing-code/.test(mtext()) && iPairReauth >= 0 && iPairCmd > iPairReauth,
      JSON.stringify({ modal: /Voter pairing code/.test(mtext()), iPairReauth, iPairCmd, acts: pairActs.slice(-6) })
    );
    await closeTop();
    await reset();
    await setState("full");

    // network
    sub("Network");
    await sleep(500);
    let nv = txt("#view");
    step("network: staking parameters from getstakinginfo", /Staking Parameters/.test(nv) && /Eligible weight/.test(nv) && /Reward maturity/.test(nv) && /Unlock lag/.test(nv));
    step("network: epoch tallies table", /Epoch Tallies/.test(nv) && qa("#view .tbl tbody tr").length >= 6);
    step("network: participation chart drawn", canvasDrawn("canvas[data-chart='netPart']") || !!q("#view .chart-empty"));
    step("network: open reward budgets & unbond totals", /Staking Reward Budgets/.test(nv) && /Network Unbond Totals/.test(nv));
    // advanced
    sub("Advanced");
    await sleep(400);
    step("advanced: raw JSON + logs confined to the advanced tab", /getstakinginfo \(raw JSON\)/.test(txt("#view")) && /getfinality \(raw JSON\)/.test(txt("#view")));
    {
      const rawD = [...q("#view").querySelectorAll("details")].find((d) => /Raw z0-wallet bonds output/.test((d.querySelector("summary") || {}).textContent || ""));
      if (rawD) rawD.open = true;
      await sleep(150);
      renderView(true);
      await sleep(200);
      const rawD2 = [...q("#view").querySelectorAll("details")].find((d) => /Raw z0-wallet bonds output/.test((d.querySelector("summary") || {}).textContent || ""));
      step("advanced: open raw-data details stay open across a re-render", !!rawD2 && rawD2.open === true);
      if (rawD2) rawD2.open = false;
      await sleep(120);
    }
    const reload = btn(q("#view"), "Reload");
    click(reload);
    await until(() => /bond #0 week 3|staking daemon|journal opened|restore barrier/.test(txt("#advDaemonLog")), 3500);
    step("advanced: daemon log loads on demand", /bond #0 week 3|staking daemon|journal opened|restore barrier/.test(txt("#advDaemonLog")), txt("#advDaemonLog").slice(0, 120));

    // daemon stop/start with restricted signing
    sub("Overview");
    await sleep(500);
    await reset();
    click(btn(q("#view"), "Stop daemon"));
    await until(() => q("#cfYes"), 2500);
    click(q("#cfYes"));
    await until(() => S.status.wallet && S.status.wallet.daemon_running === false, 4000);
    step("daemon: stop control works and is confirmed", (await hasAction("daemon:stop")) && S.status.wallet.daemon_running === false);
    await sleep(300);
    const sBtn = btn(q("#view"), "Start automatic attestations");
    const clickedStart = click(sBtn);
    await until(() => q("#daemonStartBtn"), 2500);
    step("daemon: explicit opt-in consent required before starting", !!q("#daemonStartBtn") && q("#daemonStartBtn").disabled === true && /explicit opt-in/i.test(mtext()), JSON.stringify({ found: !!sBtn, dis: sBtn ? sBtn.disabled : null, clicked: clickedStart, modal: mtext().slice(0, 70) }));
    const cbox = q("#daemonConsent");
    if (cbox) cbox.click();
    await sleep(100);
    step("daemon: start button enabled only after consent", q("#daemonStartBtn") && q("#daemonStartBtn").disabled === false);
    click(q("#daemonStartBtn"));
    await until(() => S.status.wallet && S.status.wallet.staking_locked === true, 5000);
    await sleep(400);
    step("daemon: start locks spending (restricted signing) and daemon runs", S.status.wallet.staking_locked === true && S.status.wallet.daemon_running === true && S.status.wallet.unlocked === false, JSON.stringify({ s: S.status.wallet.staking_locked, d: S.status.wallet.daemon_running, u: S.status.wallet.unlocked }));
    step("daemon: topbar shows staking active", /Staking active/.test(txt("#topbar")));
    click(nav("Wallet"));
    await sleep(500);
    step("restricted: wallet page shows spending-locked banner and Send Z0 explains the wallet is locked", /spending is locked/i.test(txt("#view")) && anyBtn(q("#view .qa-grid"), "Send Z0") && anyBtn(q("#view .qa-grid"), "Send Z0").disabled === false && /Unlock the wallet to send/.test(anyBtn(q("#view .qa-grid"), "Send Z0").title || ""), (anyBtn(q("#view .qa-grid"), "Send Z0") || {}).title);
    click(nav("Staking & Voting"));
    await sleep(500);
    step("restricted: staking overview still shows daemon running", /Running/.test(txt("#view .stats + div, #view")) && /Restricted signing/.test(txt("#view")));
    // unlock again (keeps daemon running)
    z.openUnlockModal();
    await until(() => q("#umPass"), 2500);
    const up = q("#umPass");
    up.value = "password123";
    up.dispatchEvent(new Event("input", { bubbles: true }));
    click(btn(modal(), "Unlock", true));
    await until(() => S.status.wallet && S.status.wallet.unlocked === true, 5000);
    await sleep(400);
    step("restricted: unlocking spending keeps the staking daemon running", S.status.wallet.unlocked === true && S.status.wallet.daemon_running === true);

    // ---------------------------------------------------------------- rewards
    click(nav("Rewards"));
    await until(() => S.extra.transfers && S.extra.reward, 8000);
    await sleep(500);
    let rv = txt("#view");
    step("rewards: lifetime recorded staking rewards 4.260000 Z0 (not a zero state)", /4\.260000 Z0/.test(rv) && /Lifetime Recorded Staking Rewards/.test(rv), rv.slice(0, 180));
    step("rewards: separate staking / mining / reward-account sections", /Reward History/.test(rv) && /Reward Account — Mining Credits/.test(rv) && /Mining Rewards/.test(rv) && /What pays what/.test(rv));
    step("rewards: explanation — finality votes pay no separate reward", /Finality voting/.test(rv) && /No separate reward/i.test(rv));
    const histRows = qa("#view .card .tbl tbody tr").filter((r) => /Epoch 16/.test(txt(r)));
    step("rewards: 3 staking reward notes with maturity progress", histRows.length === 3, histRows.length);
    step("rewards: rewards-by-epoch chart drawn", canvasDrawn("canvas[data-chart='rwEpoch']"));
    step("rewards: cumulative earnings chart drawn", canvasDrawn("canvas[data-chart='rwCum']"));
    step("rewards: claim button disabled when claimable is 0", anyBtn(q("#view"), "Claim") && anyBtn(q("#view"), "Claim").disabled === true);
    click(btn(q("#view"), "Run z0-wallet rewards"));
    await waitJobDone(5000);
    step("rewards: official rewards CLI output shown", /z0-wallet rewards.*complete/.test(mtext()) && /reward account/.test(mtext()));
    await closeTop();

    // ---------------------------------------------------------------- mining
    await setState("mining");
    await z.ensureHistory(true);
    click(nav("Mining"));
    await sleep(700);
    let mv = txt("#view");
    step("mining: hashrate, shares and thermal protection shown", /0\.42 MH\/s/.test(mv) && /124 accepted/.test(mv) && /Thermal Protection/.test(mv) && /Running/.test(txt(qa("#view .stats .stat")[0] || document.body)));
    await sleep(300);
    step("mining: hashrate history chart drawn from samples", canvasDrawn("canvas[data-chart='mineHash']"));
    await reset();
    setVal("mc.workers", "2");
    click(btn(q("#view"), "Save configuration"));
    await sleep(400);
    step("mining: configuration saves through the API", await hasAction("miner_config"));
    click(btn(q("#view"), "Stop miner"));
    await until(() => q("#cfYes"), 2500);
    click(q("#cfYes"));
    await until(() => hasAction("control:miner-stop"), 3000);
    step("mining: stop control sends the service action", await hasAction("control:miner-stop"));
    click(btn(q("#view"), "Restart"));
    await until(() => q("#cfYes"), 2500);
    click(q("#cfYes"));
    await until(() => hasAction("control:miner-restart"), 3000);
    step("mining: restart control sends the service action", await hasAction("control:miner-restart"));
    await setState("full");

    // ---------------------------------------------------------------- wallet synchronization status (rc10)
    click(nav("Overview"));
    await sleep(500);
    let syncOk = txt("#view");
    step("wallet sync: overview shows synced status and last successful sync", !!q("#walletSyncStatus[data-sync='ok']") && /Wallet synced/.test(syncOk) && /Last successful wallet scan/.test(syncOk) && !!q("#walletLastSync"), syncOk.slice(0, 220));
    await setState("syncerror");
    await sleep(500);
    let syncErr = txt("#view");
    step("wallet sync: overview shows sync_error, last successful sync and stale balance", !!q("#walletSyncBanner[data-sync='error']") && /Wallet synchronization error/.test(syncErr) && /d2 owner binding/.test(txt("#walletSyncError")) && /Last successful wallet scan/.test(syncErr) && !!q("#walletLastSync") && /Balance is stale/.test(syncErr) && !!q("#balanceStaleChip"), txt("#walletSyncBanner").slice(0, 240));
    click(nav("Wallet"));
    await sleep(700);
    let syncErrW = txt("#view");
    step("wallet sync: wallet page shows the error, stale balance chip and last successful sync", !!q("#walletSyncBanner[data-sync='error']") && !!q("#balanceStaleChip") && /stale/i.test(txt(q("#view .hero-label"))) && /Balance stale/.test(syncErrW) && /Last successful wallet scan/.test(syncErrW), syncErrW.slice(0, 240));
    await setState("locked");
    click(nav("Wallet"));
    await sleep(700);
    let syncLocked = txt("#view");
    step("wallet sync: locked wallet shows cached balance with last successful sync", !!q("#walletSyncStatus[data-sync='cached']") && /Cached balance/.test(syncLocked) && /Last successful wallet scan/.test(syncLocked) && /cached snapshot at height/.test(syncLocked), syncLocked.slice(0, 240));
    await setState("full");
    click(nav("Overview"));
    await sleep(500);

    // ---------------------------------------------------------------- WP1: sync freshness, cache clearing, refresh outcomes, starting guard, completion banner
    z.stopPolling(); // fixture mutations below must not be overwritten by a background poll
    // (1) first wallet scan pending: checking, not "Wallet synced" (F106)
    await setState("checking");
    click(nav("Overview"));
    await sleep(400);
    const wp1ChkTxt = txt("#walletSyncStatus");
    step("wallet sync (wp1): a session without a successful scan yet shows Checking sync… instead of Wallet synced", !!q("#walletSyncStatus[data-sync='checking']") && /Checking sync/.test(wp1ChkTxt) && /Waiting for the first successful wallet scan this session/.test(wp1ChkTxt) && !/Wallet synced/.test(txt("#view")), wp1ChkTxt.slice(0, 220));
    // (2) a sync error recorded while unlocked is history once the wallet is locked (F064/F109)
    await setState("syncerrorlocked");
    click(nav("Overview"));
    await sleep(400);
    const wp1HistTxt = txt("#walletSyncBanner");
    step("wallet sync (wp1): a sync error kept from an unlocked session reads as history while locked", !!q("#walletSyncBanner[data-sync='error-history']") && /Last wallet sync attempt failed .*ago/.test(wp1HistTxt) && /while the wallet was unlocked/.test(wp1HistTxt) && /Unlock to check again/.test(wp1HistTxt) && /d2 owner binding/.test(txt("#walletSyncError")) && !/Wallet synchronization error/.test(txt("#view")), wp1HistTxt.slice(0, 260));
    // (3) locking clears the live client cache; the hero is labelled as a cached snapshot (F063)
    await setState("full");
    await z.ensureWallet(true);
    const wp1HadBalance = !!(S.extra && S.extra.balance);
    await fetch("/__state?set=locked");
    await z.refreshStatus(true);
    await sleep(200);
    const wp1ExtraKeys = Object.keys(S.extra || {});
    const wp1OvLocked = txt("#view");
    click(nav("Wallet"));
    await sleep(500);
    const wp1WLockedTxt = txt("#view");
    step("wallet cache (wp1): a server-confirmed lock clears the live client cache", wp1HadBalance && wp1ExtraKeys.length === 0 && !("balance" in S.extra) && !("transfers" in S.extra) && !("addr" in S.extra), JSON.stringify(wp1ExtraKeys));
    step("wallet cache (wp1): the locked hero is a cached snapshot, not verified on chain", /Wallet locked · cached snapshot at height 47,611/.test(wp1OvLocked) && /cached/.test(txt(q("#view .hero-label"))) && /Cached snapshot at height 47,611 · unlock to refresh/.test(wp1WLockedTxt) && !/Verified on chain/.test(wp1WLockedTxt), txt(q("#view .hero")).slice(0, 260));
    // (4) refresh outcome: a failed RPC is reported and never toasted as success (F020/F106)
    await setState("full");
    click(nav("Overview"));
    await sleep(300);
    await z.ensureWallet(true);
    await fetch("/__state?wrpc=fail");
    clearToasts();
    const wp1WalletAtBefore = S.walletAt;
    await z.refreshWalletNow();
    const wp1FailToast = txt("#toasts");
    step("wallet refresh (wp1): a failed wallet RPC shows a bad toast, not Balances refreshed", /Balances could not be refreshed/.test(wp1FailToast) && !/Balances refreshed/.test(wp1FailToast) && !!q("#toasts .toast.bad") && S.walletAt === wp1WalletAtBefore && !!S.walletErr, wp1FailToast.slice(0, 200));
    await fetch("/__state?wrpc=ok");
    // (5) refresh outcome: locked and busy wallets are explained, never toasted as refreshed
    await setState("locked");
    clearToasts();
    await z.refreshWalletNow();
    const wp1LockedToast = txt("#toasts");
    step("wallet refresh (wp1): refreshing a locked wallet explains it is locked", /Wallet is locked — unlock it to refresh balances/.test(wp1LockedToast) && !/Balances refreshed/.test(wp1LockedToast), wp1LockedToast.slice(0, 200));
    await setState("full");
    await fetch("/__state?busy=77&busyname=bonds");
    await z.refreshStatus(true);
    await sleep(150);
    clearToasts();
    await z.refreshWalletNow();
    const wp1BusyToast = txt("#toasts");
    step("wallet refresh (wp1): refreshing during a wallet operation says it is running, not success", /A wallet operation is running — balances not refreshed/.test(wp1BusyToast) && !/Balances refreshed/.test(wp1BusyToast), wp1BusyToast.slice(0, 200));
    await fetch("/__state?busy=0");
    await z.refreshStatus(true);
    await sleep(150);
    // (6) normal refresh path: ok result, success toast and the balance is stored
    await setState("full");
    clearToasts();
    await z.refreshWalletNow();
    await sleep(80);
    const wp1OkToast = txt("#toasts");
    const wp1RBal = await z.ensureWallet(true);
    step("wallet refresh (wp1): a successful refresh toasts Balances refreshed and records the balance", /Balances refreshed/.test(wp1OkToast) && !/not refreshed/.test(wp1OkToast) && !!S.extra.balance && typeof S.extra.balance.balance === "number" && !!wp1RBal && wp1RBal.ok === true, wp1OkToast.slice(0, 200) + " " + JSON.stringify(wp1RBal));
    // (6b) the wallet auto-locks mid-poll: the RPC answers locked while the last status said unlocked
    await setState("full");
    await z.ensureWallet(true);
    const wp1HadBal2 = !!(S.extra && S.extra.balance);
    await fetch("/__state?wrpc=locked");
    S.walletErr = null;
    clearToasts();
    const wp1RLockedPoll = await z.ensureWallet(true);
    const wp1ExtraAfterLock = Object.keys(S.extra || {});
    const wp1LockedPollToast = txt("#toasts");
    step("wallet cache (wp1): a wallet that locks mid-poll drops the live cache quietly", wp1HadBal2 && !!wp1RLockedPoll && wp1RLockedPoll.ok === false && wp1RLockedPoll.skipped === "locked" && wp1ExtraAfterLock.length === 0 && S.walletAt === 0 && !S.walletErr && !/Balances could not be refreshed/.test(wp1LockedPollToast), JSON.stringify(wp1RLockedPoll) + " " + JSON.stringify(wp1ExtraAfterLock));
    await fetch("/__state?wrpc=ok");
    await setState("full");
    await z.refreshStatus(true);
    await sleep(150);
    // (7) daemon starting: ensureWallet skips without wallet RPC calls; the chip shows the start (F073/F128)
    await setState("full");
    await fetch("/__state?starting=1");
    await z.refreshStatus(true);
    await sleep(150);
    const wp1ActsBefore = (await actions()).length;
    const wp1RStarting = await z.ensureWallet(true);
    const wp1ActsAfter = (await actions()).slice(wp1ActsBefore);
    click(nav("Wallet"));
    await sleep(400);
    const wp1ChipStarting = txt("#view .page-head");
    step("wallet starting (wp1): ensureWallet skips while the staking daemon is starting (no wallet RPC)", !!wp1RStarting && wp1RStarting.ok === false && wp1RStarting.skipped === "starting" && !wp1ActsAfter.some((a) => /^rpc:/.test(a)), JSON.stringify(wp1RStarting) + " " + JSON.stringify(wp1ActsAfter));
    step("wallet starting (wp1): the wallet chip shows Starting automatic attestations… while the daemon starts", /Starting automatic attestations…/.test(wp1ChipStarting), wp1ChipStarting.slice(0, 160));
    clearToasts();
    await z.refreshWalletNow();
    await sleep(80);
    const wp1StartToastTxt = txt("#toasts");
    step("wallet starting (wp1): refreshing while the staking daemon starts explains it, never success", /The staking daemon is starting — balances not refreshed/.test(wp1StartToastTxt) && !/Balances refreshed/.test(wp1StartToastTxt), wp1StartToastTxt.slice(0, 200));
    clearToasts();
    const wp1GuardRes = z.requireUnlockedFor("send a payment");
    await sleep(60);
    const wp1GuardTxt = txt("#toasts");
    step("wallet starting (wp1): signing actions are guarded while the staking daemon starts", wp1GuardRes === false && /The staking daemon is starting — try again shortly/.test(wp1GuardTxt) && !q("#unlockModal"), wp1GuardTxt.slice(0, 200));
    await fetch("/__state?starting=0");
    click(nav("Overview"));
    await sleep(200);
    // (8) operation completion banner is honest about whether the automatic refresh ran (F106)
    await setState("locked");
    S.op = { id: 424242, name: "send", running: true, meta: {} };
    await z.opFinish({ id: 424242, name: "send", running: false, exit: 0, out: "submitted payment fixture", err: "" });
    await sleep(200);
    const wp1OpLockedTxt = txt("#opDock");
    step("op completion (wp1): a locked wallet's finished operation does not claim balances were refreshed", !!S.op && S.op.refreshed === false && /not refreshed/.test(wp1OpLockedTxt) && !/were refreshed automatically/.test(wp1OpLockedTxt) && /completed/.test(wp1OpLockedTxt), String(S.op && S.op.refreshed) + " | " + wp1OpLockedTxt.slice(0, 260));
    S.op = null;
    await setState("full");
    S.op = { id: 424243, name: "send", running: true, meta: {} };
    await z.opFinish({ id: 424243, name: "send", running: false, exit: 0, out: "submitted payment fixture", err: "" });
    await sleep(200);
    const wp1OpOpenTxt = txt("#opDock");
    step("op completion (wp1): an unlocked wallet's finished operation reports the automatic refresh", !!S.op && S.op.refreshed === true && /were refreshed automatically/.test(wp1OpOpenTxt) && !/not refreshed/.test(wp1OpOpenTxt), String(S.op && S.op.refreshed) + " | " + wp1OpOpenTxt.slice(0, 260));
    S.op = null;
    z.renderView(true);
    await setState("full");
    click(nav("Overview"));
    await sleep(400);
    z.startPolling();

    // ---------------------------------------------------------------- node & storage
    click(nav("Node & Storage"));
    await sleep(700);
    let nv2 = txt("#view");
    step("node: synchronization panel + network height + peers", /Synchronization/.test(nv2) && /Current height \(local tip\)/.test(nv2) && /Network height/.test(nv2) && /Connected peers/.test(nv2) && /Synchronized/.test(nv2) && /Freshest tip lane age/.test(nv2) && /Tip older than expected/.test(nv2) && /Height progress/.test(nv2) && !/Stalled: yes/.test(nv2));
    step("node: service controls", ["Start node", "Restart", "Stop node"].every((t) => !!anyBtn(q("#view .rowf"), t)));
    await reset();
    click(btn(q("#view"), "Restart", true));
    await until(() => q("#cfYes"), 2500);
    click(q("#cfYes"));
    await until(() => hasAction("control:restart"), 3000);
    step("node: restart control confirms and sends control action", await hasAction("control:restart"));
    await sleep(1100); // let the control handler's delayed status refresh land before mutating fixtures
    sub("Storage");
    await sleep(700);
    z.stopPolling(); // storage fixture mutations below must not be overwritten by a background poll
    let stv = txt("#view");
    step("storage: capacity bar + used/free/total in GB", !!q("#view .prog > i") && /GB/.test(stv) && /used/.test(stv) && /free of/.test(stv));
    step("storage: duplicate forecast cards and stat cards removed; one Storage Saver card carries the forecast", !/Storage Forecast & Safe-Stop/.test(stv) && qa("#view .stats").length === 0 && qa("#view [data-storage-saver]").length === 1 && !!q("#view [data-saver-summary]") && !!q("#view [data-saver-phase-chip]") && !/Estimated remaining storage lifespan|Estimated remaining lifespan/.test(txt(q("#view [data-storage-saver]"))));
    step("storage: measured allocated growth, chain file, reclaimed and cache appear once in the saver card; backup signals kept separate", /Measured allocated growth \(app-wide\)/.test(stv) && /Chain file \(blocks\.z0 only\)/.test(stv) && /Statements cache/.test(stv) && /Unbounded/.test(stv) && /Data dir allocated \/ logical/.test(stv) && /Logical growth \(blocks\.z0, chain-only\)/.test(stv) && !/6\.5 GB/.test(stv));
    await until(() => canvasDrawn("canvas[data-chart='nsGrowth']"), 4000);
    step("storage: data growth history chart drawn (physical + logical series)", canvasDrawn("canvas[data-chart='nsGrowth']"));
    step("storage: filesystem compatibility (f2fs + punch supported)", /f2fs · hole punch supported/.test(cardRow("Database & Filesystem", "Filesystem")) && /f2fs/.test(stv) && /hole punch supported/.test(stv));
    step("storage: external storage identified as not implemented", /External Storage/.test(stv) && /Not implemented in this build/.test(stv));
    step("storage: logical size, physical allocation, reclaimed/punched and prune journal kept separately", /Logical size/.test(stv) && /Physical allocated/.test(stv) && /Reclaimed \(punched\)/.test(stv) && /Prune journal/.test(stv) && /never added/.test(stv));

    // ---- v3.2.0 Storage Saver forecast: ONE summary + expandable details; base = stock legacy
    const _stOrig = JSON.parse(JSON.stringify(S.status.storage));
    const _estOrig = JSON.parse(JSON.stringify(S.status.system.storage_est || {}));
    let baseSaver = q("#view [data-storage-saver]");
    const baseSum = txt(q("#view [data-saver-summary]"));
    step("saver v3.2: stock legacy fixture shows ⚪ Disabled setup chip and the forecast phase chip (Eligible for pruning) separately", !!baseSaver && baseSaver.getAttribute("data-saver-state") === "disabled" && baseSaver.getAttribute("data-saver-sub") === "stock-legacy" && /⚪\s*Disabled/.test(txt(q("#view [data-saver-status]"))) && q("#view [data-saver-dot]").textContent === "⚪" && baseSaver.getAttribute("data-saver-phase") === "eligible" && /Eligible for pruning/.test(txt(q("#view [data-saver-phase-chip]"))) && /Network finality · Inactive/.test(txt(q("#view [data-saver-finality]"))) && !/Experimental pruning/i.test(stv) && !/Owner approval/.test(stv), baseSaver ? baseSaver.getAttribute("data-saver-phase") : "no card");
    step("saver v3.2: ONE readable summary (policy + phase + cutoff) appears exactly once; irreversible warning stays visible", /Gabara Storage Saver is off \(stock checkpoint-only retention\)/.test(baseSum) && /assume-valid checkpoint 56,400/.test(baseSum) && /oldest full-proof block stored is 1/.test(baseSum) && /prune cutoff is 7,291 \(prune depth\)/.test(baseSum) && /Pruning is eligible up to the cutoff/.test(baseSum) && /Older proofs may be permanently removed\. Disabling Storage Saver cannot restore proofs that were already removed/.test(txt(baseSaver)) && qa("#view [data-saver-summary]").length === 1 && (baseSum.match(/full proofs are kept below the assume-valid checkpoint/g) || []).length === 1 && !/Waiting for eligible blocks/.test(txt(baseSaver)), baseSum.slice(0, 220));
    step("saver v3.2: expandable details carry policy, flags, keys, eligibility basis, reorg, checkpoint, recovery and equivocation evidence", /Retention, pruning & forecast details/.test(txt(qa("#view details.saver-details")[0])) && /How pruning affects recovery/.test(txt(qa("#view details.saver-details")[1])) && /--prune-depth 40320 --prune-checkpoint-only/.test(txt(baseSaver)) && /prune_depth/.test(txt(baseSaver)) && /prune_without_finality/.test(txt(baseSaver)) && /statements_cache_mb/.test(txt(baseSaver)) && /Eligibility basis/.test(txt(baseSaver)) && /prune depth · depth 40,320 blocks · window full: yes/.test(txt(baseSaver)) && /Reorg horizon \/ base/.test(txt(baseSaver)) && /horizon 20,160 blocks/.test(txt(baseSaver)) && /Assume-valid checkpoint/.test(txt(baseSaver)) && /height 56,400 \(bundled core checkpoint/.test(txt(baseSaver)) && /Equivocation evidence:/.test(txt(baseSaver)) && /cannot be built from this node's store/.test(txt(baseSaver)) && /run an archive node or obtain the proofs from a peer/.test(txt(baseSaver)) && /Attesting, claiming, exiting and withdrawing are unaffected/.test(txt(baseSaver)) && /not an official Z0 feature/.test(txt(baseSaver)) && /ON\/OFF switch/.test(txt(baseSaver)));
    step("saver v3.2: base details show the eligible height from the forecast (≤ 7,291, tip 47,611); no linear lifespan headline", /≤ 7,291 \(tip 47,611\)/.test(txt(baseSaver)) && !/Estimated remaining lifespan/.test(txt(baseSaver)) && txt(q("#view [data-saver-headline]")) === "Not estimable yet" && /fill complete — post-fill growth not measured yet/.test(txt(q("#view [data-saver-reserve]").closest(".saver-metric"))) && !!q("#view [data-saver-scenario]") && /Constant-rate scenario: ~5\.64 days/.test(txt(q("#view [data-saver-scenario]"))) && !/Optimised growth/.test(txt(baseSaver)), txt(q("#view [data-saver-reserve]").closest(".saver-metric")));
    step("saver: Node & Storage → Storage shows the permanent ON/OFF switch, OFF for stock defaults", !!q("#view [data-saver-switch]") && q("#view [data-saver-switch]").getAttribute("aria-checked") === "false" && q("#view [data-saver-switch]").getAttribute("data-on") === "false" && !!q("#view [data-saver-switch-card]") && /Older proofs may be permanently removed/.test(txt(q("#view [data-saver-switch-card]"))));

    // ---- owner-device regression fixture (inputs only): filling, 0 B prune result, eligible at tip 73,161
    await setState("full", "&phase=filling");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    let cardF = q("#view [data-storage-saver]");
    const sumF = txt(q("#view [data-saver-summary]"));
    step("forecast filling: phase chip 'Filling retention window' and the 🟢 Active setup chip are separate; finality stays separate", !!cardF && cardF.getAttribute("data-saver-phase") === "filling" && /Filling retention window/.test(txt(q("#view [data-saver-phase-chip]"))) && cardF.getAttribute("data-saver-state") === "active" && /🟢\s*Active/.test(txt(q("#view [data-saver-status]"))) && /Network finality · Inactive/.test(txt(q("#view [data-saver-finality]"))), cardF ? cardF.getAttribute("data-saver-phase") : "no card");
    step("forecast filling: one summary states the fill plan (53,001 → tip 73,161, 15,368 blocks, ≈5.34 days), free 75.0 GB → ≈39.6 GB, reserve 5.37 GB and the unknown post-fill time", /keeps 20,160 blocks of full proofs \(seven days\)/.test(sumF) && /oldest full-proof block stored is 53,001/.test(sumF) && /eligible for pruning at chain height 73,161/.test(sumF) && /15,368 blocks \(≈5\.34 days\)/.test(sumF) && /75\.0 GB/.test(sumF) && /≈39\.6 GB/.test(sumF) && /5\.37 GB stop reserve/.test(sumF) && /Post-fill growth is not measured yet, so the time to the stop reserve after filling is not estimated\./.test(sumF) && /0 B prune result is normal while filling/.test(sumF) && qa("#view [data-saver-summary]").length === 1 && sumF.indexOf("20,160 blocks of full proofs") === sumF.lastIndexOf("20,160 blocks of full proofs"), sumF.slice(0, 240));
    const headF = txt(q("#view [data-saver-headline]"));
    const resTileF = txt(q("#view [data-saver-reserve]").closest(".saver-metric"));
    step("forecast filling: headline time to the 5.37 GB stop reserve is 'Not estimable yet' (post-fill rate unknown), never the linear 10.5 days", headF === "Not estimable yet" && /Time to the 5\.37 GB stop reserve/.test(resTileF) && /post-fill rate unknown/.test(resTileF) && /fills in ≈5\.34 days/.test(resTileF) && /≈39\.6 GB free when full/.test(resTileF) && /constant-rate scenario ~10\.5 days \(not a forecast\)/.test(resTileF), resTileF.slice(0, 220));
    step("forecast filling: eligibility tile shows tip 73,161, oldest full proof 53,001 + 20,160 blocks, ≈15,368 blocks, ≈5.34 days", /Eligible at tip 73,161/.test(txt(q("#view [data-saver-elig]"))) && /oldest full proof 53,001 \+ 20,160 blocks · ≈15,368 blocks · ≈5\.34 days/.test(txt(q("#view [data-saver-elig]").closest(".saver-metric"))), txt(q("#view [data-saver-elig]").closest(".saver-metric")));
    step("forecast filling: additional fill ≈35.4 GB from the measured allocated rate (355 min window)", /≈35\.4 GB/.test(txt(q("#view [data-saver-fill]"))) && /measured allocated rate · 355 min window/.test(txt(q("#view [data-saver-fill]").closest(".saver-metric"))), txt(q("#view [data-saver-fill]").closest(".saver-metric")));
    step("forecast filling: free space 75.0 GB → ≈39.6 GB, reserve 5.37 GB, above reserve by ≈34.3 GB", /75\.0 GB → ≈39\.6 GB/.test(txt(q("#view [data-saver-free]"))) && /stop reserve 5\.37 GB/.test(txt(q("#view [data-saver-free]").closest(".saver-metric"))) && /above reserve by 34\.3 GB/.test(txt(q("#view [data-saver-free]").closest(".saver-metric"))), txt(q("#view [data-saver-free]").closest(".saver-metric")));
    step("forecast filling: measured allocated growth 6.63 GB/day over 355 min, labelled app-wide and fill-phase (not post-fill)", /6\.63 GB\/day/.test(txt(q("#view [data-saver-growth]"))) && /measured allocated growth \(app-wide\)/.test(txt(q("#view [data-saver-growth]").closest(".saver-metric"))) && /355 min window/.test(txt(q("#view [data-saver-growth]").closest(".saver-metric"))) && /fill-phase rate \(not post-fill\)/.test(txt(q("#view [data-saver-growth]").closest(".saver-metric"))), txt(q("#view [data-saver-growth]").closest(".saver-metric")));
    step("forecast filling: post-fill growth is labelled as a model projection (digest records, statements capped), not measured", /≈114 MB\/day/.test(txt(q("#view [data-saver-postfill]"))) && /model projection \(digest records · statements capped: 0 extra growth\) — projection, not measured/.test(txt(q("#view [data-saver-postfill]").closest(".saver-metric"))), txt(q("#view [data-saver-postfill]").closest(".saver-metric")));
    step("forecast filling: chain file (blocks.z0 only) shown separately from the app-wide figure", /allocated/.test(txt(q("#view [data-saver-chain]"))) && /chain file only \(blocks\.z0\), separate from the app-wide figure/.test(txt(q("#view [data-saver-chain]").closest(".saver-metric"))), txt(q("#view [data-saver-chain]").closest(".saver-metric")));
    step("forecast filling: 0 B prune result is normal while filling, never an error, never added to punched bytes", /0 B \(normal while filling\)/.test(txt(q("#view [data-saver-logged]"))) && /0 B reported — normal while filling \(oldest full proof 53,001 becomes eligible at tip 73,161\)/.test(txt(q("#view [data-saver-logged]").closest(".saver-metric"))) && /never added to punched bytes/.test(txt(q("#view [data-saver-logged]").closest(".saver-metric"))) && !q("#view [data-saver-error]") && !q("#view [data-saver-warning='prune']"), txt(q("#view [data-saver-logged]").closest(".saver-metric")));
    const scenF = q("#view [data-saver-scenario]");
    step("forecast filling: the old ~10.5-day linear figure appears ONLY as the labelled constant-rate scenario (not a forecast or an expiry date)", !!scenF && /Constant-rate scenario: ~10\.5 days to the 5\.37 GB stop reserve/.test(txt(scenF)) && /assumes the current 6\.63 GB\/day fill rate continues unchanged/.test(txt(scenF)) && /It is not a forecast, a projection of post-fill growth, or an expiry date\./.test(txt(scenF)) && !/10\.5 days/.test(txt(q("#view [data-saver-headline]"))) && !/10\.5 days/.test(txt(q("#view [data-saver-reserve]").closest(".saver-metric")).replace(/constant-rate scenario ~10\.5 days \(not a forecast\)/, "")) && cardF.getAttribute("data-saver-phase") === "filling", scenF ? txt(scenF).slice(0, 200) : "no scenario");
    step("forecast filling: statements cache tile shows 224.8 / 256 MiB, 87.8 % of limit, oldest entries dropped first, startup compaction separate", /224\.8 \/ 256 MiB/.test(txt(q("#view [data-saver-cache]"))) && /87\.8% of limit/.test(txt(q("#view [data-saver-cache]").closest(".saver-metric"))) && /oldest entries dropped first/.test(txt(q("#view [data-saver-cache]").closest(".saver-metric"))) && /startup compaction is separate/.test(txt(q("#view [data-saver-cache]").closest(".saver-metric"))), txt(q("#view [data-saver-cache]").closest(".saver-metric")));

    // ---- steady growth measured: time to reserve from the measured post-fill rate, with quartile range
    await setState("full", "&phase=steady");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    const sumS = txt(q("#view [data-saver-summary]"));
    step("forecast steady: phase chip 'Steady growth measured'; measured post-fill rate 250 MB/day drives the stop-reserve time ≈218.5 days with a quartile range", q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "steady_growth" && /Steady growth measured/.test(txt(q("#view [data-saver-phase-chip]"))) && /Post-fill growth is measured at 250 MB\/day over 45 min \(5 stable samples\), rate range 200 MB–300 MB\/day/.test(sumS) && /≈218\.5 days \(range ≈182\.1–273\.2 days/.test(sumS) && txt(q("#view [data-saver-headline]")) === "~218.5 days" && /measured post-fill rate 250 MB\/day/.test(txt(q("#view [data-saver-reserve]").closest(".saver-metric"))) && /range ~182\.1 days–~273\.2 days/.test(txt(q("#view [data-saver-reserve]").closest(".saver-metric"))) && /measured, post-fill · 45 min window · 5 samples · range 200 MB\/day–300 MB\/day/.test(txt(q("#view [data-saver-postfill]").closest(".saver-metric"))) && !q("#view [data-saver-scenario]"), sumS.slice(0, 240));

    // ---- reclaiming: no countdown while prune passes settle
    await setState("full", "&phase=reclaiming");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast reclaiming: phase chip 'Reclaiming space', last pass 1 block / 2.10 MB reported, no countdown while passes settle", q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "reclaiming" && /Reclaiming space/.test(txt(q("#view [data-saver-phase-chip]"))) && /Reclamation is in progress: the last reported prune pass dropped 1 stored block\(s\) \(2\.10 MB reported reclaimed/.test(txt(q("#view [data-saver-summary]"))) && txt(q("#view [data-saver-headline]")) === "Not estimable yet" && /growth measurement paused while prune passes settle/.test(txt(q("#view [data-saver-reserve]").closest(".saver-metric"))) && !q("#view [data-saver-scenario]"), txt(q("#view [data-saver-summary]")).slice(0, 220));

    // ---- reserve-first warning (free 30 GB)
    await setState("full", "&phase=reservefirst");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    const rfw = q("#view [data-saver-warning='reserve']");
    step("forecast reserve-first: visible warning when free space reaches the stop reserve before the window fills; headline ~3.72 days; scenario hidden", !!rfw && /Stop reserve reached before the retention window fills\./.test(txt(rfw)) && /reached in ~3\.72 days/.test(txt(rfw)) && /the window itself needs ≈5\.34 days/.test(txt(rfw)) && txt(q("#view [data-saver-headline]")) === "~3.72 days" && /stop reserve reached before the retention window fills — at the current measured rate/.test(txt(q("#view [data-saver-reserve]").closest(".saver-metric"))) && !q("#view [data-saver-scenario]") && /exceeds the usable space above the 5\.37 GB stop reserve, so the reserve is reached before the retention window fills: at the measured fill rate the reserve is reached in ≈3\.72 days/.test(txt(q("#view [data-saver-summary]"))) && q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "filling", rfw ? txt(rfw).slice(0, 200) : "no warning");
    await setState("full", "&phase=reservefirstunknown");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast reserve-first without a measured rate: warning still shown with time unknown, fill via whole-record projection, no scenario", !!q("#view [data-saver-warning='reserve']") && /remaining time is unknown because no measured allocation rate is available/.test(txt(q("#view [data-saver-warning='reserve']"))) && txt(q("#view [data-saver-headline]")) === "Time unknown" && /projection: recent whole-record mean/.test(txt(q("#view [data-saver-fill]").closest(".saver-metric"))) && !q("#view [data-saver-scenario]"), txt(q("#view [data-saver-headline]")));
    // ---- no measured rate: fill via whole-record projection, no scenario, eligibility still shown
    await setState("full", "&phase=norate");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast norate: fill projected from the recent whole-record mean (not measured), scenario omitted, eligibility height/time still shown", /≈35\.4 GB/.test(txt(q("#view [data-saver-fill]"))) && /projection: recent whole-record mean \(2\.30 MB\/block\) — projection, not measured/.test(txt(q("#view [data-saver-fill]").closest(".saver-metric"))) && /Eligible at tip 73,161/.test(txt(q("#view [data-saver-elig]"))) && !q("#view [data-saver-scenario]") && /Collecting samples/.test(txt(q("#view [data-saver-growth]"))) && txt(q("#view [data-saver-headline]")) === "Not estimable yet", txt(q("#view [data-saver-fill]").closest(".saver-metric")));
    // ---- cache saturation: at limit — write amplification, not growth
    await setState("full", "&phase=cachesat");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast cache saturation: statements cache 238.4 / 256 MiB (93.1 %) warns 'at limit — write amplification, not growth'; projection adds no statements growth", /238\.4 \/ 256 MiB/.test(txt(q("#view [data-saver-cache]"))) && /93\.1% of limit/.test(txt(q("#view [data-saver-cache]").closest(".saver-metric"))) && /at limit — write amplification, not growth/.test(txt(q("#view [data-saver-cache]").closest(".saver-metric"))) && /statements capped: 0 extra growth/.test(txt(q("#view [data-saver-postfill]").closest(".saver-metric"))), txt(q("#view [data-saver-cache]").closest(".saver-metric")));
    // ---- digest projection with the statements cache capped (no double counting)
    await setState("full", "&phase=projection");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast projection: post-fill growth is a labelled digest-records model projection (~114 MB/day); a reduction is quoted only as a projection, never a measured 96–97 % claim", /≈114 MB\/day/.test(txt(q("#view [data-saver-postfill]"))) && /projection, not measured/.test(txt(q("#view [data-saver-postfill]").closest(".saver-metric"))) && /below the current fill rate \(projection, not measured\)/.test(txt(q("#view [data-saver-postfill]").closest(".saver-metric"))) && /statements capped: 0 extra growth/.test(txt(q("#view [data-saver-postfill]").closest(".saver-metric"))), txt(q("#view [data-saver-postfill]").closest(".saver-metric")));
    // ---- post-fill window still collecting after a reclaim pass
    await setState("full", "&phase=postfillcollect");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast post-fill collecting: window full and a pass observed, but no post-fill measurement yet -> eligible, no countdown, post-fill row is only the labelled model projection, scenario stays labelled", q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "eligible" && txt(q("#view [data-saver-headline]")) === "Not estimable yet" && /≈114 MB\/day/.test(txt(q("#view [data-saver-postfill]"))) && /projection, not measured/.test(txt(q("#view [data-saver-postfill]").closest(".saver-metric"))) && !!q("#view [data-saver-scenario]") && /not a forecast/.test(txt(q("#view [data-saver-scenario]"))) && /last prune pass reported nothing new/.test(txt(q("#view [data-saver-summary]"))), txt(q("#view [data-saver-postfill]").closest(".saver-metric")));

    // ---- paused / blocked / insufficient / warming / checkpoint-bound / archive phases
    await setState("full", "&phase=paused");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast paused: low-storage stop is 'Paused or blocked — low storage' with no forecast and no scenario", q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "paused_blocked" && /Paused or blocked — low storage/.test(txt(q("#view [data-saver-phase-chip]"))) && /Low-storage stop is active/.test(txt(q("#view [data-saver-summary]"))) && txt(q("#view [data-saver-headline]")) === "No forecast" && !q("#view [data-saver-scenario]") && !q("#view [data-saver-warning='reserve']"));
    await setState("full", "&phase=pruneerror");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast prune error: 'Paused or blocked — prune error', visible prune-error warning, 0 B is not treated as normal", q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "paused_blocked" && /Paused or blocked — prune error/.test(txt(q("#view [data-saver-phase-chip]"))) && /The last prune pass failed: z0d: proof pruning: disk error \(synthetic fixture\)/.test(txt(q("#view [data-saver-summary]"))) && !!q("#view [data-saver-warning='prune']") && !/normal while filling/.test(txt(q("#view [data-saver-logged]"))), txt(q("#view [data-saver-summary]")).slice(0, 200));
    await setState("full", "&phase=unsupported");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast unsupported filesystem: 'Paused or blocked — unsupported filesystem', hole punch unsupported, no forecast", q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "paused_blocked" && /Paused or blocked — unsupported filesystem/.test(txt(q("#view [data-saver-phase-chip]"))) && /does not support hole punching/.test(txt(q("#view [data-saver-summary]"))) && /hole punch unsupported/.test(txt(q("#view [data-storage-saver]"))));
    await setState("full", "&phase=pending");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast pending restart: 'Paused or blocked — restart pending' (no profile change, no forecast)", q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "paused_blocked" && /Paused or blocked — restart pending/.test(txt(q("#view [data-saver-phase-chip]"))) && /one graceful restart is required/.test(txt(q("#view [data-saver-summary]"))) && !q("#view [data-saver-scenario]"));
    await setState("full", "&phase=saver_enabled");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast saver_enabled: policy confirmed, first store measurement pending -> 'Storage Saver enabled — collecting measurements', eligibility Unknown (no invented numbers)", q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "saver_enabled" && /Storage Saver enabled — collecting measurements/.test(txt(q("#view [data-saver-phase-chip]"))) && /collecting its first store measurement/.test(txt(q("#view [data-saver-summary]"))) && txt(q("#view [data-saver-headline]")) === "No forecast" && txt(q("#view [data-saver-elig]")) === "Unknown" && !q("#view [data-saver-scenario]"));
    await setState("full", "&phase=insufficient");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast insufficient: fresh store with no full-proof record yet -> 'Insufficient data — no full-proof record stored yet', eligibility Unknown (no invented height)", q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "insufficient_data" && /Insufficient data — no full-proof record stored yet/.test(txt(q("#view [data-saver-phase-chip]"))) && /No full-proof record is stored yet/.test(txt(q("#view [data-saver-summary]"))) && txt(q("#view [data-saver-elig]")) === "Unknown" && !q("#view [data-saver-scenario]"));
    await setState("full", "&phase=truncated");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast truncated scan: 'Insufficient data — store scan incomplete (truncated)', eligibility Unknown (never max_digest_height as a substitute)", q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "insufficient_data" && /Insufficient data — store scan incomplete \(truncated\)/.test(txt(q("#view [data-saver-phase-chip]"))) && /did not complete \(truncated or unreadable\)/.test(txt(q("#view [data-saver-summary]"))) && txt(q("#view [data-saver-elig]")) === "Unknown" && /store scan truncated/.test(txt(q("#view [data-saver-elig]").closest(".saver-metric"))) && !q("#view [data-saver-scenario]"), txt(q("#view [data-saver-elig]").closest(".saver-metric")));
    await setState("full", "&phase=stale");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast stale telemetry: store scan older than 900 s -> 'Insufficient data — store scan out of date', no eligibility or fill number", q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "insufficient_data" && /Insufficient data — store scan out of date/.test(txt(q("#view [data-saver-phase-chip]"))) && /store measurement is out of date/.test(txt(q("#view [data-saver-summary]"))) && txt(q("#view [data-saver-elig]")) === "Unknown" && !q("#view [data-saver-scenario]"));
    await setState("full", "&phase=checkpointbound");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast checkpoint-bound stock profile: every stored full proof is above the checkpoint -> 'Paused or blocked — checkpoint limit', no fill ETA invented", q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "paused_blocked" && /Paused or blocked — checkpoint limit/.test(txt(q("#view [data-saver-phase-chip]"))) && /nothing stored can ever be pruned in this profile, so no fill forecast exists/.test(txt(q("#view [data-saver-summary]"))) && /every stored full proof is above the assume-valid checkpoint 56,400/.test(txt(q("#view [data-saver-elig]").closest(".saver-metric"))) && !q("#view [data-saver-scenario]"), txt(q("#view [data-saver-summary]")).slice(0, 200));
    await setState("full", "&phase=archive");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("forecast archive (off): 'Storage Saver off (archive)', nothing pruned, no retention forecast", q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "off" && /Storage Saver off \(archive\)/.test(txt(q("#view [data-saver-phase-chip]"))) && /nothing is pruned, so no retention forecast is produced/.test(txt(q("#view [data-saver-summary]"))) && txt(q("#view [data-saver-headline]")) === "No forecast" && !q("#view [data-saver-scenario]"));

    // ---- five setup states with forecast phases
    await setState("full", "&saver=waiting");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    let svW = txt("#view");
    step("saver: fresh-install default shows 🔵 Waiting for initial sync with the switch ON; forecast 'Insufficient data — node not synced yet' and Calculating after synchronisation", q("#view [data-storage-saver]").getAttribute("data-saver-state") === "waiting" && /🔵\s*Waiting for initial sync/.test(txt(q("#view [data-saver-status]"))) && q("#view [data-saver-dot]").textContent === "🔵" && q("#view [data-saver-switch]").getAttribute("aria-checked") === "true" && /Waiting for initial sync — the node has not caught up with the network yet\./.test(txt(q("#view [data-saver-explain]"))) && q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "insufficient_data" && /Insufficient data — node not synced yet/.test(txt(q("#view [data-saver-phase-chip]"))) && /Calculating after synchronisation/.test(txt(q("#view [data-saver-growth]"))) && !/6\.5 GB/.test(svW) && !/[0-9.]+ GB\/day/.test(txt(q("#view [data-saver-growth]"))), svW.slice(0, 200));
    await setState("full", "&saver=pending");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("saver: verified and saved profile awaiting the graceful restart shows 🟡 Activation pending and 'Paused or blocked — restart pending'", q("#view [data-storage-saver]").getAttribute("data-saver-state") === "pending" && /🟡\s*Activation pending/.test(txt(q("#view [data-saver-status]"))) && q("#view [data-saver-dot]").textContent === "🟡" && /one graceful node restart applies the saved Storage Saver profile/.test(txt(q("#view [data-saver-explain]"))) && q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "paused_blocked" && /Paused or blocked — restart pending/.test(txt(q("#view [data-saver-phase-chip]"))) && /20,160/.test(txt(q("#view [data-storage-saver]"))));
    await setState("full", "&saver=active");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    let svA = txt("#view");
    let saverA = q("#view [data-storage-saver]");
    step("saver: active without finality shows 🟢 Active and Network finality · Inactive separately; phase chip 'Eligible for pruning'", !!saverA && saverA.getAttribute("data-saver-state") === "active" && saverA.getAttribute("data-saver-sub") === "active" && /🟢\s*Active/.test(txt(q("#view [data-saver-status]"))) && q("#view [data-saver-dot]").textContent === "🟢" && /Network finality · Inactive/.test(txt(q("#view [data-saver-finality]"))) && saverA.getAttribute("data-saver-phase") === "eligible" && /Eligible for pruning/.test(txt(q("#view [data-saver-phase-chip]"))) && /Storage Saver is active and keeps 20,160 blocks of full proofs \(seven days\)/.test(txt(q("#view [data-saver-summary]"))) && !/Not ready/.test(svA) && !/Experimental pruning/i.test(svA), txt(saverA).slice(0, 220));
    step("saver: active metrics show measured allocated growth 8.05 GB/day (60 min window), cache 192.0 / 256 MiB (75.0 %), prune-log bytes 600 MB separately and no linear lifespan headline", /Measured allocated growth \(app-wide\)/.test(svA) && /8\.05 GB\/day/.test(txt(q("#view [data-saver-growth]"))) && /measured allocated growth \(app-wide\) · 60 min window/.test(txt(q("#view [data-saver-growth]").closest(".saver-metric"))) && /192\.0 \/ 256 MiB/.test(txt(q("#view [data-saver-cache]"))) && /75\.0% of limit/.test(txt(q("#view [data-saver-cache]").closest(".saver-metric"))) && /600 MB/.test(txt(q("#view [data-saver-logged]"))) && /never added to punched bytes/.test(txt(q("#view [data-saver-logged]").closest(".saver-metric"))) && !/Estimated remaining lifespan/.test(svA) && !/Optimised growth/.test(svA) && !q("#view [data-saver-lifespan]"), txt(q("#view [data-saver-postfill]").closest(".saver-metric")));
    step("saver: active details carry exact CLI flags, z0d.json keys, forecast cutoff, configured-vs-running and recovery risk", /--prune-depth 20160 --statements-cache-mb 256/.test(txt(saverA)) && /prune_depth/.test(txt(saverA)) && /prune_without_finality/.test(txt(saverA)) && /statements_cache_mb/.test(txt(saverA)) && /Eligible height/.test(txt(saverA)) && /≤ 27,451 \(tip 47,611\)/.test(txt(saverA)) && /Configured vs running/.test(txt(saverA)) && /running node matches the saved profile/.test(txt(saverA)) && /Disabling Storage Saver cannot restore proofs that were already removed/.test(txt(saverA)) && /ON\/OFF switch/.test(txt(saverA)) && /not required for Storage Saver/.test(txt(saverA)));
    sub("Pruning");
    await sleep(250);
    let pvA = txt("#view");
    step("saver: Pruning tab shows the switch and the same card without enabling anything by itself", /Gabara Storage Saver/.test(pvA) && q("#view [data-storage-saver]").getAttribute("data-saver-state") === "active" && !!q("#view [data-saver-switch]") && /20,160/.test(pvA) && /256 MiB/.test(pvA) && /--statements-cache-mb 256/.test(pvA) && !/Not ready/.test(pvA) && !/Experimental pruning/i.test(pvA) && !/banner bad/.test(q("#view").innerHTML));
    await setState("full", "&saver=error");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("saver: activation failure shows 🔴 Error with the reason and never claims Active", q("#view [data-storage-saver]").getAttribute("data-saver-state") === "error" && /🔴\s*Error/.test(txt(q("#view [data-saver-status]"))) && q("#view [data-saver-dot]").textContent === "🔴" && /could not be applied after two graceful restarts/.test(txt(q("#view [data-saver-explain]"))) && ![...qa("#view .saver-badges .chip")].some((c) => c.textContent.trim() === "Active"));
    await setState("full", "&saver=disabled-user");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("saver: user-disabled state shows ⚪ Disabled with the switch OFF and the user decision kept", q("#view [data-storage-saver]").getAttribute("data-saver-state") === "disabled" && /⚪\s*Disabled/.test(txt(q("#view [data-saver-status]"))) && q("#view [data-saver-switch]").getAttribute("aria-checked") === "false" && /Gabara Storage Saver is disabled\./.test(txt(q("#view [data-saver-explain]"))));
    // ON/OFF switch interaction (confirm dialogs, POST /api/storage/saver, resulting state)
    await setState("full", "&saver=base");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    await reset();
    click(q("#saverSwitch"));
    await until(() => q("#cfYes"), 2500);
    step("saver switch: enabling asks for confirmation and explains irreversible removal", /Enable Gabara Storage Saver\?/.test(mtext()) && /Older proofs may be permanently removed/.test(mtext()) && /cannot restore proofs that were already removed/.test(mtext()) && /20,160 blocks/.test(mtext()) && /256 MiB/.test(mtext()) && /graceful node restart/.test(mtext()) && !(await hasAction("storage_saver:on")));
    click(btn(modal(), "Cancel"));
    await sleep(250);
    step("saver switch: cancelling leaves the switch OFF and sends nothing", !!q("#saverSwitch") && q("#saverSwitch").getAttribute("aria-checked") === "false" && !(await hasAction("storage_saver:on")) && q("#view [data-storage-saver]").getAttribute("data-saver-state") === "disabled");
    click(q("#saverSwitch"));
    await until(() => q("#cfYes"), 2500);
    click(q("#cfYes"));
    await until(() => hasAction("storage_saver:on"), 3000);
    await sleep(500);
    step("saver switch: confirming sends storage_saver on and shows 🟡 Activation pending", (await hasAction("storage_saver:on")) && q("#view [data-storage-saver]").getAttribute("data-saver-state") === "pending" && /🟡\s*Activation pending/.test(txt(q("#view [data-saver-status]"))) && q("#view [data-saver-switch]").getAttribute("aria-checked") === "true");
    await reset();
    click(q("#saverSwitch"));
    await until(() => q("#cfYes"), 2500);
    step("saver switch: disabling warns that removed proofs cannot be restored and is remembered", /Disable Gabara Storage Saver\?/.test(mtext()) && /already removed cannot be restored/.test(mtext()) && /automatic activation will not turn it back on/.test(mtext()));
    click(q("#cfYes"));
    await until(() => hasAction("storage_saver:off"), 3000);
    await sleep(500);
    step("saver switch: confirming sends storage_saver off and shows ⚪ Disabled (switch OFF)", (await hasAction("storage_saver:off")) && q("#view [data-storage-saver]").getAttribute("data-saver-state") === "disabled" && q("#view [data-saver-switch]").getAttribute("aria-checked") === "false");
    // v3.0.0: optional storage retention profiles (explicit, consented choices posted to
    // /api/storage/profile) — seven days (20,160), one day (2,880, upstream default), stock.
    // WP1 (F003/F075): owner-managed custom policy — Storage Saver stands down, never rewrites or restarts.
    await setState("full", "&saver=custom");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    await reset();
    step("saver: owner-managed custom policy shows Disabled/custom, switch OFF, never Active", q("#view [data-storage-saver]").getAttribute("data-saver-state") === "disabled" && q("#view [data-storage-saver]").getAttribute("data-saver-sub") === "custom" && q("#view [data-saver-dot]").textContent === "⚪" && q("#view [data-saver-switch]").getAttribute("aria-checked") === "false" && /Storage Saver stood down/.test(txt(q("#view [data-saver-explain]"))) && /kept and is not overwritten/.test(txt(q("#view [data-saver-explain]"))) && /no restart is requested/.test(txt(q("#view [data-saver-explain]"))) && !/🟢/.test(txt(q("#view [data-saver-status]"))) && /Configured vs running/.test(txt(q("#view [data-storage-saver]"))) && /running node matches the custom policy/.test(txt(q("#view [data-storage-saver]"))), txt(q("#view [data-storage-saver]")).slice(0, 260));
    click(q("#saverSwitch"));
    await until(() => q("#cfYes"), 2500);
    step("saver switch: enabling over a custom policy states that it replaces the custom storage configuration", /Enable Gabara Storage Saver\?/.test(mtext()) && /A custom storage configuration is in data\/z0d\.json\./.test(mtext()) && /replaces those storage keys with the Storage Saver profile/.test(mtext()) && !(await hasAction("storage_saver:on")));
    click(btn(modal(), "Cancel"));
    await sleep(250);
    click(q("#view [data-profile='stock']"));
    await until(() => q("#cfYes"), 2500);
    step("storage profiles: Stock over a custom policy says the custom configuration is kept unchanged", /Use the stock retention profile\?/.test(mtext()) && /kept unchanged/.test(mtext()) && /without modifying data\/z0d\.json/.test(mtext()) && !(await hasAction("storage_profile:stock")));
    click(btn(modal(), "Cancel"));
    await sleep(200);
    // Running node differs from the hand-edited custom policy: the row says so without promising a restart.
    await setState("full", "&saver=custom-diff");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    const customDiffTxt = txt(q("#view details.saver-details"));
    step("saver: a running node that differs from a custom policy is reported honestly (no automatic restart)", q("#view [data-storage-saver]").getAttribute("data-saver-state") === "disabled" && /Configured vs running/.test(customDiffTxt) && /different — Storage Saver does not restart the node; restart it yourself to apply the hand-edited policy/.test(customDiffTxt) && /no restart is requested/.test(txt(q("#view [data-saver-explain]"))), customDiffTxt.slice(0, 260));
    await setState("full", "&saver=base");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    await reset();
    step("storage profiles: three retention profile buttons (seven-day 20,160, one-day 2,880 upstream default, stock 40,320 checkpoint-only) are shown", !!q("#view [data-saver-profiles]") && !!q("#view [data-profile='seven-day']") && !!q("#view [data-profile='one-day']") && !!q("#view [data-profile='stock']") && /2,880/.test(txt(q("#view [data-saver-profiles]"))) && /upstream default/.test(txt(q("#view [data-saver-profiles]"))) && /checkpoint only/.test(txt(q("#view [data-saver-profiles]"))));
    click(q("#view [data-profile='one-day']"));
    await until(() => q("#cfYes"), 2500);
    step("storage profiles: choosing one day asks for confirmation and explains the shorter reorganisation window", /Use the one-day storage profile\?/.test(mtext()) && /This prunes more than Storage Saver/.test(mtext()) && /2,880 blocks/.test(mtext()) && /reorganisation deeper than 2,880 blocks is not followed/.test(mtext()) && !(await hasAction("storage_profile:one-day")));
    click(btn(modal(), "Cancel"));
    await sleep(200);
    step("storage profiles: cancelling sends nothing", !(await hasAction("storage_profile:one-day")));
    click(q("#view [data-profile='one-day']"));
    await until(() => q("#cfYes"), 2500);
    click(q("#cfYes"));
    await until(() => hasAction("storage_profile:one-day"), 3000);
    await sleep(400);
    step("storage profiles: confirming posts the one-day profile and shows Activation pending", (await hasAction("storage_profile:one-day")) && q("#view [data-storage-saver]").getAttribute("data-saver-state") === "pending" && /🟡\s*Activation pending/.test(txt(q("#view [data-saver-status]"))));
    // v3.0.0: first-replay progress banner (real percent from the z0d log via /api/status) and
    // storage estimates held at "Calculating after synchronisation" during the replay.
    await setState("full", "&replay=37");
    z.stopPolling();
    sub("Overview");
    await sleep(250);
    const rb0 = txt(q("#view [data-core-replay]"));
    step("replay: replay banner shows the reported percentage (37%) and the running core version", !!q("#view [data-core-replay]") && /Replaying saved blocks — 37%/.test(rb0) && /z0d log/.test(rb0) && /The z0 3\.0\.2 \(g634501b\) core/.test(rb0) && /last checkpoint/.test(rb0) && /Proofs already verified are not checked again/.test(rb0) && !/3\.0\.0 core/.test(rb0) && !/validates every stored block/.test(rb0) && !/after the upgrade/.test(rb0) && !/First replay after the core update/.test(rb0), rb0.slice(0, 280));
    sub("Storage");
    await sleep(200);
    step("replay: during the replay the forecast shows 'Paused or blocked — replaying' and growth stays Calculating after synchronisation", /Calculating after synchronisation/.test(txt(q("#view [data-saver-growth]"))) && q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "paused_blocked" && /Paused or blocked — replaying/.test(txt(q("#view [data-saver-phase-chip]"))) && txt(q("#view [data-saver-headline]")) === "No forecast", txt(q("#view [data-saver-growth]")));
    // WP2 C1 (D1): one synchronisation state drives the Overview Node Sync tile, the Node panel
    // chip/rows, the storage phase, the wallet banner and the voting-only hero. A late tip
    // while catching up is "Catching up", never "Stalled"; a frozen height (900 s) or a stalled
    // tip within 600 s is "Stalled — no progress"; missing stall data is "Sync state unknown";
    // the low-storage hold is "Paused — low storage" (before offline).
    // WP2 C1 review (G3): the labels are an explicit literal map (never syncLabel() itself), so a
    // wrong or missing label cannot hide behind the helper under test.
    const syncStates = { catchup: "catching_up", tipconflict: "stalled", progress: "stalled", nopeers: "no_peers", unknown: "unknown", paused: "paused", replaying: "replaying", offline: "offline" };
    const SYNC_LITERALS = { catching_up: "Catching up", stalled: "Stalled — no progress", no_peers: "Waiting for peers", unknown: "Sync state unknown", paused: "Paused — low storage", replaying: "Replaying saved blocks", offline: "Stopped", synced: "Synchronized" };
    step("sync state (D1): paused label is literally 'Paused — low storage'", SYNC_LITERALS.paused === "Paused — low storage" && typeof SYNC_LABELS === "object" && SYNC_LABELS.paused === "Paused — low storage" && syncLabel("paused") === "Paused — low storage" && syncTone("paused") === "amber");
    // WP2 C1 review (G3): the D1 truth table — the same 31 rows in the same order as the Rust
    // sync_tests and Java SyncPolicyTest — fed directly to the global JS mirror syncEvaluate().
    const d1Truth = [
      [false, false, 0, false, false, null, null, null, false, "offline"],
      [false, true, 100, false, false, 2, 5, false, false, "offline"],
      [true, false, 0, true, false, null, null, null, false, "replaying"],
      [true, false, 0, false, false, null, null, null, false, "starting"],
      [true, true, 0, false, false, 2, 5, false, false, "starting"],
      [true, false, 0, false, true, null, null, null, false, "paused"],
      [true, true, 100, false, true, 2, 5, false, false, "paused"],
      [true, true, 100, false, false, 0, 5, false, false, "no_peers"],
      [true, true, 100, false, false, 0, null, null, false, "no_peers"],
      [true, true, 100, false, false, 2, 5, false, true, "stalled"],
      [true, true, 100, false, false, 2, 300, true, false, "stalled"],
      [true, true, 100, false, false, 2, 600, true, false, "stalled"],
      [true, true, 100, false, false, 2, 601, true, false, "catching_up"],
      [true, true, 100, false, false, 2, 3600, true, false, "catching_up"],
      [true, true, 100, false, false, 2, 900, true, false, "catching_up"],
      [true, true, 100, false, false, 2, null, null, false, "unknown"],
      [true, true, 100, false, false, null, 5, false, false, "unknown"],
      [true, true, 100, false, false, 2, 5, null, false, "unknown"],
      [true, true, 100, false, false, 2, -1, false, false, "unknown"],
      [true, true, 100, false, false, 2, -1, true, false, "unknown"],
      [true, true, 100, false, false, 2, 5, false, false, "synced"],
      [true, true, 100, false, false, 1, 600, false, false, "synced"],
      [true, true, 100, false, false, 1, 601, false, false, "catching_up"],
      [true, true, 100, false, false, 2, 120, false, false, "synced"],
      [true, true, 100, false, false, 2, 180, false, false, "synced"],
      [true, true, 100, false, false, 1, 0, false, false, "synced"],
      [true, true, 100, false, false, 2, 5, true, false, "stalled"],
      [true, true, 100, false, true, 2, 5, false, true, "paused"],
      [true, true, 100, false, false, 0, 5, false, true, "no_peers"],
      [true, true, 100, true, false, 2, 5, false, true, "replaying"],
      [false, false, 0, false, true, null, null, null, false, "paused"],
    ];
    const d1Bad = [];
    d1Truth.forEach((r, i) => {
      const got = syncEvaluate({ running: r[0], rpc_ok: r[1], height: r[2], replay_active: r[3], low_storage_stop: r[4], peers_out: r[5], tip_age: r[6], tip_stalled: r[7], progress_stalled: r[8] });
      if (got !== r[9]) d1Bad.push("row " + i + " got " + got + " want " + r[9]);
    });
    step("sync state (D1): the 31-row truth table matches syncEvaluate() on the JS mirror", typeof syncEvaluate === "function" && d1Truth.length === 31 && d1Bad.length === 0, d1Bad.join("; "));
    const d1NonFinite = [NaN, Infinity, -Infinity].map((a) => syncEvaluate({ running: true, rpc_ok: true, height: 100, replay_active: false, low_storage_stop: false, peers_out: 2, tip_age: a, tip_stalled: false, progress_stalled: false }));
    const d1StalledNaN = syncEvaluate({ running: true, rpc_ok: true, height: 100, replay_active: false, low_storage_stop: false, peers_out: 2, tip_age: NaN, tip_stalled: true, progress_stalled: false });
    step("sync state (D1): non-finite tip ages are unknown on the JS mirror (same as Rust sync_state)", d1NonFinite.every((s) => s === "unknown") && d1StalledNaN === "unknown", d1NonFinite.join(",") + " | stalledNaN=" + d1StalledNaN);
    // WP2 C1 review (G9): every &sync= fixture payload is internally consistent: evaluated through
    // syncInputsOf(status) + syncEvaluate() it yields the variant's state (paused carries
    // storage_est.low_storage_stop true; offline clears the node fields; replaying sets the flag).
    const variantStates = { catchup: "catching_up", tipconflict: "stalled", progress: "stalled", nopeers: "no_peers", unknown: "unknown", paused: "paused", replaying: "replaying", offline: "offline" };
    const variantBad = [];
    for (const sv of Object.keys(variantStates)) {
      await setState("full", "&sync=" + sv);
      const st = await (await fetch("/api/status")).json();
      const got = syncEvaluate(syncInputsOf(st));
      if (got !== variantStates[sv]) variantBad.push(sv + ": got " + got + " want " + variantStates[sv]);
      if (sv === "paused" && !(st && st.system && st.system.storage_est && st.system.storage_est.low_storage_stop === true)) variantBad.push("paused: storage_est.low_storage_stop is not true");
      if (sv === "replaying" && !(st && st.core_replay_active === true)) variantBad.push("replaying: core_replay_active is not true");
      if (sv === "offline" && st && st.node) {
        const nd = st.node;
        if (nd.running !== false || nd.rpc_ok !== false || nd.peers !== null || nd.tip_age_secs !== null || nd.tip_lane_age_secs !== null || nd.stalled !== null || nd.stall_reasons !== null || nd.tip_lanes_late !== null || nd.progress_stalled !== false || nd.height_unchanged_secs !== null || nd.height !== null || nd.pid !== null || nd.uptime_secs !== null) variantBad.push("offline: node fields not cleared");
      }
    }
    step("sync state (D1): every &sync= fixture payload evaluates to its state through syncEvaluate(syncInputsOf())", variantBad.length === 0, variantBad.join("; "));
    // WP2 C1 review (G3): nodeSyncState() falls back to syncEvaluate(syncInputsOf()) when the
    // payload has no or an empty node.sync_state (covers the fallback for old/partial payloads).
    const fallbackBad = [];
    for (const [sv, wantFb] of [["catchup", "catching_up"], ["unknown", "unknown"], ["paused", "paused"], ["offline", "offline"]]) {
      await setState("full", "&sync=" + sv);
      const st = await (await fetch("/api/status")).json();
      if (st && st.node) delete st.node.sync_state;
      const a = nodeSyncState(st);
      if (st && st.node) st.node.sync_state = "";
      const b = nodeSyncState(st);
      if (a !== wantFb || b !== wantFb) fallbackBad.push(sv + ": deleted=" + a + " empty=" + b + " want " + wantFb);
    }
    step("sync state (D1): nodeSyncState falls back to syncEvaluate(syncInputsOf()) without node.sync_state", fallbackBad.length === 0, fallbackBad.join("; "));
    for (const sv of Object.keys(syncStates)) {
      await setState("full", "&sync=" + sv);
      z.stopPolling();
      click(nav("Overview"));
      await sleep(230);
      const tile = qa("#view .stats .stat")[0];
      const want = SYNC_LITERALS[syncStates[sv]];
      const tileV = tile ? txt(tile.querySelector(".st-v")) : "";
      const tileCls = tile ? String(tile.className || "") : "";
      step("sync state (D1): " + sv + " — Overview Node Sync tile shows " + want + ", never Synchronized", !!tile && /Node Sync/.test(txt(tile)) && tileV === want && want !== "Synchronized" && !/Synchronized/.test(txt(tile)) && !tileCls.split(/\s+/).includes("ok") && /amber|red/.test(tileCls), tileV + " | " + tileCls);
      click(nav("Node & Storage"));
      await sleep(200);
      sub("Node");
      await sleep(220);
      const syncCard = qa("#view .card").find((c) => { const h = c.querySelector("h2"); return h && h.textContent.trim() === "Synchronization"; });
      const chipTxt = syncCard ? txt(syncCard.querySelector(".card-h .chip")) : "";
      step("sync state (D1): " + sv + " — Node panel chip agrees with the Overview tile", !!syncCard && chipTxt === want && !/Synchronized/.test(txt(syncCard)), chipTxt + " | " + want);
    }
    // WP2 C1 review (G8): Height progress is state-neutral: a recent last change with the
    // 15-minute no-progress threshold named; never the word "moving".
    await setState("full", "&sync=catchup");
    await sleep(230);
    const hpRow = qa("#view .krow").find((r) => { const k = r.querySelector(".kk"); return k && k.textContent === "Height progress"; });
    const hpVal = hpRow ? txt(hpRow.querySelector(".kv")) : "";
    step("sync state (D1): Height progress says 'last change X ago (no-progress stall at 15m)', never 'moving'", !!hpRow && hpVal === "last change 4s ago (no-progress stall at 15m)" && !/moving/i.test(hpVal) && !!hpRow.querySelector(".kv span.ok"), hpVal);
    await setState("full", "&sync=progress");
    await sleep(230);
    const hpRow2 = qa("#view .krow").find((r) => { const k = r.querySelector(".kk"); return k && k.textContent === "Height progress"; });
    const hpVal2 = hpRow2 ? txt(hpRow2.querySelector(".kv")) : "";
    step("sync state (D1): Height progress during a progress stall says 'no new block height for X'", !!hpRow2 && hpVal2 === "no new block height for 20m 00s" && !!hpRow2.querySelector(".kv span.bad") && !/moving/i.test(hpVal2), hpVal2);
    await setState("full", "&sync=catchup");
    await sleep(230);
    const cuTxt = txt("#view");
    step("sync state (D1): catch-up with old tip shows Catching up, not Stalled", /Catching up/.test(cuTxt) && /Tip older than expected[\s\S]{0,80}yes/.test(cuTxt) && /Freshest tip lane age[\s\S]{0,40}1h 00m/.test(cuTxt) && /Stall report detail[\s\S]{0,80}last block 3600 s ago/.test(cuTxt) && !/Stalled — no progress/.test(cuTxt) && !/Stalled[\s\S]{0,20}yes/.test(cuTxt), cuTxt.slice(0, 260));
    await setState("full", "&sync=progress");
    await sleep(230);
    const prTxt = txt("#view");
    step("sync state (D1): progress stall shows Stalled — no progress with the frozen height", /Stalled — no progress/.test(prTxt) && /no new block height for 20m 00s/i.test(prTxt), prTxt.slice(0, 260));
    await setState("full", "&sync=tipconflict");
    await sleep(230);
    const tcTxt = txt("#view");
    step("sync state (D1): tip conflict shows Stalled — no progress and the finality conflict reason", /Stalled — no progress/.test(tcTxt) && /finality conflict/.test(tcTxt), tcTxt.slice(0, 260));
    await setState("full", "&sync=nopeers");
    await sleep(230);
    const npTxt = txt("#view");
    step("sync state (D1): zero outbound peers shows Waiting for peers", /Waiting for peers/.test(npTxt) && /1 \(in 1 \/ out 0\)/.test(npTxt) && !/Synchronized/.test(npTxt), npTxt.slice(0, 260));
    await setState("full", "&sync=unknown");
    await sleep(230);
    const unTxt = txt("#view");
    step("sync state (D1): missing stall data is unknown, never 0s or Synchronized", /Sync state unknown/.test(unTxt) && /Last block age[\s\S]{0,60}—/.test(unTxt) && /unknown \(stall report unavailable\)/.test(unTxt) && !/Last block age[\s\S]{0,30}0s/.test(unTxt) && !/Synchronized/.test(unTxt), unTxt.slice(0, 260));
    for (const sv of ["catchup", "unknown"]) {
      await setState("full", "&sync=" + sv);
      z.stopPolling();
      sub("Storage");
      await sleep(230);
      const sgT = txt("#view [data-saver-growth]");
      step("sync state (D1): Storage card stays Calculating after synchronisation while " + sv, /Calculating after synchronisation/.test(sgT) && q("#view [data-storage-saver]").getAttribute("data-saver-phase") === "insufficient_data" && /Insufficient data — node not synced yet/.test(txt(q("#view [data-saver-phase-chip]"))) && txt(q("#view [data-saver-headline]")) === "No forecast" && !/[0-9.]+ GB\/day/.test(sgT), sgT);
    }
    await setState("full", "&sync=catchup");
    z.stopPolling();
    click(nav("Overview"));
    await sleep(230);
    const wbs = q("#walletSyncStatus[data-sync='catching-up']");
    step("sync state (D1): wallet summary reports the chain state (Wallet scan OK + Catching up, not Wallet synced)", !!wbs && /Wallet scan OK/.test(txt(wbs)) && /Catching up/.test(txt(wbs)) && !/Wallet synced/.test(txt("#view")), wbs ? txt(wbs).slice(0, 240) : "");
    await setState("full", "&sync=base");
    await sleep(200);
    const wok = q("#walletSyncStatus[data-sync='ok']");
    step("sync state (D1): base fixture restores Wallet synced", !!wok && /Wallet synced/.test(txt(wok)) && /Last successful wallet scan/.test(txt(wok)), wok ? txt(wok).slice(0, 200) : "");
    // WP2 C1 review (G7): the wallet catch-up row's trailing text is state-specific — only
    // catching_up/starting say new blocks are still arriving.
    const walletTails = {
      catchup: ["Catching up", "new blocks are still arriving."],
      nopeers: ["Waiting for peers", "waiting for peers — the wallet scan may lag behind the chain tip."],
      offline: ["Stopped", "the node is offline — the wallet scan may lag behind the chain tip."],
      paused: ["Paused — low storage", "low-storage stop active — the wallet scan may lag behind the chain tip."],
      progress: ["Stalled — no progress", "no new block height for 15 minutes — the wallet scan may lag behind the chain tip."],
      unknown: ["Sync state unknown", "chain state unknown — the wallet scan may lag behind the chain tip."],
      replaying: ["Replaying saved blocks", "the node is replaying its stored chain — new blocks resume when it finishes."],
    };
    for (const sv of Object.keys(walletTails)) {
      await setState("full", "&sync=" + sv);
      z.stopPolling();
      click(nav("Overview"));
      await sleep(230);
      const wb = q("#walletSyncStatus[data-sync='catching-up']");
      const wbt = wb ? txt(wb) : "";
      const lab = walletTails[sv][0];
      const tail = walletTails[sv][1];
      step("sync state (D1): wallet banner for " + sv + " tails with '" + tail + "'", !!wb && wbt.includes("Wallet scan OK") && wbt.includes("Chain: " + lab + " — " + tail) && !wbt.includes("Wallet synced"), wbt.slice(0, 280));
    }
    await setState("full", "&sync=base");
    await sleep(230);
    await setState("voting-only", "&sync=catchup");
    z.stopPolling();
    click(nav("Overview"));
    await sleep(230);
    const voTxt = txt("#view");
    step("sync state (D1): voting-only hero shows Local chain height and the real state", /Local chain height/.test(voTxt) && /Catching up/.test(voTxt) && !/synchronized/i.test(voTxt) && !/Node verified height/.test(voTxt), voTxt.slice(0, 240));
    // WP2 C1 (F107): a plain restart replay vs the first replay after the core update
    // (run/replay-pending.json -> core_replay_kind "first_after_update").
    await setState("full", "&replay=37&replaykind=restart&sync=replaying");
    z.stopPolling();
    click(nav("Overview"));
    await sleep(250);
    let rpBanner = q("#view [data-core-replay]");
    let rpTxt = txt(rpBanner);
    step("replay: a plain replay says Replaying saved blocks, not first replay after update", !!rpBanner && !rpBanner.hasAttribute("data-replay-kind") && /Replaying saved blocks — 37%/.test(rpTxt) && /The z0 3\.0\.2 \(g634501b\) core/.test(rpTxt) && /last checkpoint/.test(rpTxt) && /not checked again/.test(rpTxt) && !/First replay after the core update/.test(rpTxt) && !/3\.0\.0/.test(rpTxt), rpTxt.slice(0, 260));
    const ovReplayTile = txt(qa("#view .stats .stat")[0]);
    step("replay: Overview Node Sync tile shows Replaying saved blocks during the replay", /Replaying saved blocks/.test(ovReplayTile) && !/Synchronized/.test(ovReplayTile), ovReplayTile.slice(0, 160));
    await setState("full", "&replay=37&replaykind=first&sync=replaying");
    await sleep(250);
    rpBanner = q("#view [data-core-replay]");
    rpTxt = txt(rpBanner);
    step("replay: first replay after the core update uses the marker and version", !!q("#view [data-core-replay][data-replay-kind='first_after_update']") && /First replay after the core update — 37%/.test(rpTxt) && /The z0 3\.0\.2 \(g634501b\) core/.test(rpTxt) && /reopening the stored chain from the last checkpoint/.test(rpTxt) && /not checked again/.test(rpTxt) && /proofs already verified/i.test(rpTxt) && !/once/.test(rpTxt) && !/upgrade/.test(rpTxt) && !/3\.0\.0/.test(rpTxt), rpTxt.slice(0, 280));
    await setState("full", "&sync=base");
    // ---------------------------------------------------------------- WP2 C2: watchdog, keeper, CPU, miner, migration
    // C2 (D3, F043/F014/F030/F059/F082): the keeper watchdog is a tri-state from the heartbeat
    // (true running / false NOT running / null unknown (not reported), never red for unknown).
    const c2Row = (label) => qa("#view .krow").find((r) => { const k = r.querySelector(".kk"); return k && k.textContent === label; });
    await setState("full", "");
    z.stopPolling();
    click(nav("Node & Storage"));
    await sleep(300);
    sub("Node");
    await sleep(200);
    let c2K = c2Row("Keeper watchdog");
    const c2NodeTxt = txt("#view");
    step("keeper: default Node panel shows Keeper watchdog running with the heartbeat age (3s ago)", !!c2K && txt(c2K.querySelector(".kv")) === "running · 3s ago" && !!c2K.querySelector(".kv span.ok") && !/NOT running/.test(txt(c2K)), c2K ? txt(c2K) : "no row");
    step("keeper: Node panel labels 'Watchdog restarts (z0d, since service start)' and Node Uptime '0 watchdog restart(s) since service start'", /Watchdog restarts \(z0d, since service start\)/.test(c2NodeTxt) && /0 watchdog restart\(s\) since service start/.test(c2NodeTxt) && !/restart\(s\) by the watchdog/.test(c2NodeTxt), c2NodeTxt.slice(0, 220));
    z.openTab("system", "services");
    await sleep(350);
    let c2S = c2Row("Keeper watchdog");
    step("keeper: System → Services shows Keeper watchdog running", !!c2S && txt(c2S.querySelector(".kv")) === "running" && !!c2S.querySelector(".kv span.ok"), c2S ? txt(c2S) : "no row");
    await setState("full", "&keeper=unknown");
    z.stopPolling();
    click(nav("Node & Storage"));
    await sleep(300);
    sub("Node");
    await sleep(200);
    c2K = c2Row("Keeper watchdog");
    step("keeper: keeper=unknown Node panel shows 'unknown (not reported)' (grey) and never 'NOT running'", !!c2K && txt(c2K.querySelector(".kv")) === "unknown (not reported)" && !!c2K.querySelector(".kv span.mut") && !/NOT running/.test(txt(c2K)), c2K ? txt(c2K) : "no row");
    z.openTab("system", "services");
    await sleep(350);
    c2S = c2Row("Keeper watchdog");
    step("keeper: keeper=unknown Services row shows 'unknown (not reported)' and never 'NOT running'", !!c2S && txt(c2S.querySelector(".kv")) === "unknown (not reported)" && !!c2S.querySelector(".kv span.mut") && !/NOT running/.test(txt(c2S)), c2S ? txt(c2S) : "no row");
    z.openTab("system", "resources");
    await sleep(250);
    await z.ensureHistory(true);
    await sleep(250);
    let c2Kd = c2Row("Keeper-down samples");
    step("keeper: keeper=unknown with default history -> Keeper-down samples 0 and the unknown-not-counted note", !!c2Kd && txt(c2Kd.querySelector(".kv")) === "0" && /unknown \(not reported\) samples are not counted/.test(txt("#view")), c2Kd ? txt(c2Kd) : "no row");
    await setState("full", "&keeper=false&keeperhist=down");
    z.stopPolling();
    click(nav("Node & Storage"));
    await sleep(300);
    sub("Node");
    await sleep(200);
    c2K = c2Row("Keeper watchdog");
    step("keeper: keeper=false Node panel shows NOT running in red with the last heartbeat age", !!c2K && txt(c2K.querySelector(".kv")) === "NOT running · 37s ago" && !!c2K.querySelector(".kv span.bad"), c2K ? txt(c2K) : "no row");
    z.openTab("system", "services");
    await sleep(350);
    c2S = c2Row("Keeper watchdog");
    step("keeper: keeper=false Services row shows NOT running", !!c2S && txt(c2S.querySelector(".kv")) === "NOT running" && !!c2S.querySelector(".kv span.bad"), c2S ? txt(c2S) : "no row");
    z.openTab("system", "resources");
    await sleep(250);
    await z.ensureHistory(true);
    await sleep(300);
    c2Kd = c2Row("Keeper-down samples");
    const c2KdVal = c2Kd ? txt(c2Kd.querySelector(".kv")) : "";
    const c2DownCnt = ((S.history && S.history.points) || []).filter((p) => p.keeper_alive === false).length;
    step("keeper: keeperhist=down -> Keeper-down samples counts the false samples (> 0, red)", !!c2Kd && c2DownCnt > 0 && Number(c2KdVal.replace(/,/g, "")) === c2DownCnt && !!c2Kd.querySelector(".kv.bad"), c2KdVal + " | down=" + c2DownCnt);
    await setState("full", "&keeper=false&keeperhist=unknown");
    z.stopPolling();
    z.openTab("system", "resources");
    await sleep(250);
    await z.ensureHistory(true);
    await sleep(300);
    c2Kd = c2Row("Keeper-down samples");
    const c2KdUnk = c2Kd ? txt(c2Kd.querySelector(".kv")) : "";
    const c2NullCnt = ((S.history && S.history.points) || []).filter((p) => p.keeper_alive === null).length;
    step("keeper: keeperhist=unknown -> Keeper-down samples 0 (null samples are not counted)", !!c2Kd && c2KdUnk === "0" && c2NullCnt > 0 && !!c2Kd.querySelector(".kv.ok"), c2KdUnk + " | null=" + c2NullCnt);
    // C2 (F083): CPU source label and non-clipped z0d CPU charts.
    await setState("full", "");
    z.stopPolling();
    z.openTab("system", "resources");
    await sleep(300);
    await z.ensureHistory(true);
    await sleep(250);
    let c2Cpu = qa("#view .stats .stat").find((c) => /CPU Usage/.test(txt(c)));
    step("cpu: default (z0d source) CPU card says 'z0d CPU (one core = 100 %)'", !!c2Cpu && /z0d CPU \(one core = 100 %\)/.test(txt(c2Cpu)), c2Cpu ? txt(c2Cpu) : "no card");
    await setState("full", "&cpu=device");
    z.stopPolling();
    z.openTab("system", "resources");
    await sleep(250);
    c2Cpu = qa("#view .stats .stat").find((c) => /CPU Usage/.test(txt(c)));
    step("cpu: cpu=device CPU card says 'device CPU (all cores)'", !!c2Cpu && /device CPU \(all cores\)/.test(txt(c2Cpu)), c2Cpu ? txt(c2Cpu) : "no card");
    await setState("full", "&histcpu=180");
    z.stopPolling();
    z.openTab("system", "resources");
    await sleep(250);
    await z.ensureHistory(true);
    await sleep(250);
    const c2SyCpuMax = S.charts.syCpu && S.charts.syCpu.spec ? S.charts.syCpu.spec.leftMax : null;
    z.openTab("overview");
    await sleep(400);
    const c2OvMax = S.charts.ovHealth && S.charts.ovHealth.spec ? S.charts.ovHealth.spec.leftMax : null;
    step("cpu: history CPU 180 % on the z0d source scales syCpu and ovHealth axes to >= 200 (never clipped)", c2SyCpuMax != null && c2SyCpuMax >= 200 && c2OvMax != null && c2OvMax >= 200, "syCpu=" + c2SyCpuMax + " ovHealth=" + c2OvMax);
    // WP2 C2 review (G9): with the live source unreported (null) the axis still scales from the
    // plotted history values, so a z0d sample above 100 % is never clipped.
    await setState("full", "&histcpu=180&cpu=none");
    z.stopPolling();
    z.openTab("system", "resources");
    await sleep(250);
    await z.ensureHistory(true);
    await sleep(250);
    const c2NullCpuMax = S.charts.syCpu && S.charts.syCpu.spec ? S.charts.syCpu.spec.leftMax : null;
    c2Cpu = qa("#view .stats .stat").find((c) => /CPU Usage/.test(txt(c)));
    z.openTab("overview");
    await sleep(400);
    const c2NullOvMax = S.charts.ovHealth && S.charts.ovHealth.spec ? S.charts.ovHealth.spec.leftMax : null;
    step("cpu: unreported live source (null) still scales syCpu and ovHealth from the history values (>= 200, never clipped)", c2NullCpuMax != null && c2NullCpuMax >= 200 && c2NullOvMax != null && c2NullOvMax >= 200 && !!c2Cpu && /source not reported/.test(txt(c2Cpu)), "syCpu=" + c2NullCpuMax + " ovHealth=" + c2NullOvMax + " | " + (c2Cpu ? txt(c2Cpu) : "no card"));
    await setState("full", "");
    await z.ensureHistory(true);
    await sleep(150);
    // C2 (F034): miner guard paused state (charging-only, rate limit, thermal app reason).
    await setState("mining", "&minerpaused=charging");
    z.stopPolling();
    click(nav("Mining"));
    await sleep(350);
    let c2Mp = q("#view [data-miner-paused]");
    step("mining: enabled + paused (not charging) shows 'Mining is enabled — paused (not charging)' with the guard detail, auto-resume and Stop explanation", !!c2Mp && /Mining is enabled — paused \(not charging\)\./.test(txt(c2Mp)) && /not charging \(charging-only mining\)/.test(txt(c2Mp)) && /resumes automatically when the condition clears/.test(txt(c2Mp)) && /Stop miner<\/b> to cancel/.test(c2Mp.innerHTML), c2Mp ? txt(c2Mp) : "no banner");
    c2Mp = qa("#view .stats .stat").find((c) => /Miner Process/.test(txt(c)));
    step("mining: Miner Process card shows Paused with the 'enabled — paused (not charging)' detail", !!c2Mp && /Paused/.test(txt(c2Mp)) && /enabled — paused \(not charging\)/.test(txt(c2Mp)), c2Mp ? txt(c2Mp) : "no card");
    await setState("mining", "&minerpaused=rate_limited");
    await sleep(300);
    c2Mp = q("#view [data-miner-paused]");
    step("mining: rate-limited miner shows 'Mining is enabled — paused (restart rate limit)' with the rate-limit note", !!c2Mp && /Mining is enabled — paused \(restart rate limit\)\./.test(txt(c2Mp)) && /automatic restarts are rate-limited/.test(txt(c2Mp)) && /press Start to retry now/.test(txt(c2Mp)), c2Mp ? txt(c2Mp) : "no banner");
    await setState("mining", "&minerpaused=thermal");
    await sleep(300);
    c2Mp = qa("#view .stats .stat").find((c) => /Thermal Protection/.test(txt(c)));
    step("mining: Thermal Protection card shows Paused (thermal) with the app's thermal detail and the effective limit", !!c2Mp && /Paused \(thermal\)/.test(txt(c2Mp)) && /thermal status 3/.test(txt(c2Mp)) && /effective limit 40 °C/.test(txt(c2Mp)), c2Mp ? txt(c2Mp) : "no card");
    await setState("full", "");
    z.stopPolling();
    // C2 (F032): migration pending / blocked banners on Node & Storage and Overview.
    await setState("full", "&migration=pending");
    z.stopPolling();
    click(nav("Node & Storage"));
    await sleep(300);
    sub("Node");
    await sleep(200);
    let c2Mig = q("#view [data-migration]");
    const c2MigTxt = c2Mig ? txt(c2Mig) : "";
    step("migration: pending shows an amber 'Updating app files' banner with the note on Node & Storage", !!c2Mig && c2Mig.classList.contains("warn") && !c2Mig.hasAttribute("data-migration-blocked") && /Updating app files/.test(c2MigTxt) && /waiting for the running services \/ wallet operation to finish before the v3\.0\.0 update/.test(c2MigTxt), c2MigTxt.slice(0, 240));
    click(nav("Overview"));
    await sleep(300);
    const c2MigOv = q("#view [data-migration]");
    step("migration: pending banner also shows on Overview", !!c2MigOv && c2MigOv.classList.contains("warn") && /Updating app files/.test(txt(c2MigOv)), c2MigOv ? txt(c2MigOv).slice(0, 200) : "no banner");
    await setState("full", "&migration=blocked");
    z.stopPolling();
    click(nav("Node & Storage"));
    await sleep(300);
    const c2MigB = q("#view [data-migration][data-migration-blocked='true']");
    const c2MigBTxt = c2MigB ? txt(c2MigB) : "";
    step("migration: blocked shows a red 'Update blocked' banner with the reason on Node & Storage", !!c2MigB && c2MigB.classList.contains("bad") && /Update blocked/.test(c2MigBTxt) && /unknown modification of required network file\(s\) data\/genesis\.json/.test(c2MigBTxt), c2MigBTxt.slice(0, 240));
    click(nav("Overview"));
    await sleep(300);
    const c2MigBOv = q("#view [data-migration][data-migration-blocked='true']");
    step("migration: blocked banner also shows on Overview with the reason", !!c2MigBOv && /Update blocked/.test(txt(c2MigBOv)) && /data\/genesis\.json/.test(txt(c2MigBOv)), c2MigBOv ? txt(c2MigBOv).slice(0, 200) : "no banner");
    await setState("full", "");
    z.stopPolling();
    click(nav("Node & Storage"));
    await sleep(300);
    sub("Node");
    await sleep(200);
    step("migration: normal state shows no migration banner on Node & Storage", !q("#view [data-migration]") && !/Updating app files|Update blocked/.test(txt("#view")));
    click(nav("Overview"));
    await sleep(250);
    step("migration: normal state shows no migration banner on Overview", !q("#view [data-migration]"));
    // ---------------------------------------------------------------- WP2 C3: Storage Saver reliability, punch tri-state, migration note
    // C3 (F076): tiny fractional measured growth and a lifespan under a day are shown in words.
    await setState("full", "&phys=tiny&saver=active");
    z.stopPolling();
    click(nav("Node & Storage"));
    await sleep(300);
    sub("Storage");
    await sleep(200);
    let c3g = txt("#view [data-saver-growth]");
    const c3gm = txt(q("#view [data-saver-growth]").closest(".saver-metric"));
    step("phys=tiny: measured allocated growth shows 'Below 1 MB/day' (not 0 MB/day, never Collecting samples)", /Below 1 MB\/day/.test(c3g) && /measured allocated growth \(app-wide\)/.test(c3gm) && !/Collecting samples/.test(c3gm) && !/0(\.0+)? (MB|GB)\/day/.test(c3gm), c3g + " | " + c3gm.slice(0, 120));
    step("phys=tiny: a tiny measured rate is never turned into a sub-day expiry headline (no ~0.0 days; headline is Not estimable yet)", txt(q("#view [data-saver-headline]")) === "Not estimable yet" && !/~0\.0 days/.test(txt(q("#view [data-storage-saver]"))) && !/Estimated remaining lifespan/.test(txt(q("#view [data-storage-saver]"))), txt(q("#view [data-saver-headline]")));
    await setState("full", "&phys=flat&saver=active");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    c3g = txt("#view [data-saver-growth]");
    step("phys=flat: flat allocated growth shows 'Not growing' (no Collecting samples), no constant-rate scenario, stays Active", /Not growing/.test(c3g) && !/Collecting samples/.test(c3g) && !q("#view [data-saver-scenario]") && q("#view [data-storage-saver]").getAttribute("data-saver-state") === "active", c3g);
    // C3 (F077): tri-state hole-punch probe: unknown is shown as "unknown (checking)", never unsupported.
    await setState("full", "&punch=unknown&saver=active");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    const c3sv = q("#view [data-storage-saver]");
    const c3sd = txt("#view .saver-details");
    step("punch=unknown: saver details row says 'hole punch unknown (checking)' and the saver stays Active (no Error)", /f2fs · hole punch unknown \(checking\)/.test(c3sd) && !!c3sv && c3sv.getAttribute("data-saver-state") === "active" && !/hole punch unsupported/.test(c3sd) && !q("#view [data-saver-error]"), c3sd.slice(0, 260));
    step("punch=unknown: Database & Filesystem row says 'hole punch unknown (checking)'", /f2fs · hole punch unknown \(checking\)/.test(cardRow("Database & Filesystem", "Filesystem")) && !/hole punch supported/.test(txt("#view")) && !/hole punch unsupported/.test(txt("#view")));
    await setState("full", "&punch=false&saver=error");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    step("punch=false: the Database & Filesystem row says 'hole punch unsupported'", /f2fs · hole punch unsupported/.test(cardRow("Database & Filesystem", "Filesystem")) && /hole punch unsupported/.test(txt("#view")));
    // Function-level tri-state rules (pure helpers).
    step("punchText: true/false/null/undefined -> supported / unsupported / unknown (checking)", punchText(true) === "supported" && punchText(false) === "unsupported" && punchText(null) === "unknown (checking)" && punchText(undefined) === "unknown (checking)");
    const c3lg = saverGrowthPhysical({ growth_measured_physical_state: "estimate", growth_measured_physical_mb_per_day: 0.05 }, {}, "synced");
    const c3rate = c3lg.text === "Below 1 MB/day" && fcRate(0.05 * 1048576) === "Below 1 MB/day" && fcRate(6_630_000_000) === "6.63 GB/day" && fcRate(0) === "Below 1 MB/day";
    const c3days = fcDays(0) === "Reserve reached" && fcDays(0.4) === "Less than a day" && fcDays(5.336) === "~5.34 days" && fcDays(10.5025) === "~10.5 days" && fcDays(218.525) === "~218.5 days";
    step("forecast formatters: tiny measured rate -> Below 1 MB/day; days 0 -> Reserve reached, 0.4 -> Less than a day, 5.34 / 10.5 / 218.5 -> ~ days", c3rate && c3days, c3lg.text + " | " + fcDays(0.4) + " | " + fcDays(10.5025));
    const c3fcv = saverForecastView({ forecast: { phase: "filling", phase_label: "Filling retention window", reason: "", summary: "s", headline: "h", policy: {}, fill: {}, time_to_reserve: { state: "unknown", basis: "none" }, scenario: {}, post_fill: {}, app_wide: {}, prune: {}, reorg: {}, checkpoint: {}, cache: {}, free_bytes: 75000000000, reserve_bytes: 5368709120, eligibility_height: 73161, first_whole_height: 53001, eligibility_blocks: 15368, eligibility_eta_days: 5.336 } }, {});
    step("saverForecastView: while filling without a post-fill rate the headline time is 'Not estimable yet' (never the linear 10.5 days)", !!c3fcv && c3fcv.timeText === "Not estimable yet" && /post-fill rate unknown/.test(c3fcv.timeSub) && /fills in ≈5\.34 days/.test(c3fcv.timeSub) && c3fcv.scenarioHtml === "", c3fcv ? c3fcv.timeText + " | " + c3fcv.timeSub : "null");
    const c3sFalse = JSON.parse(JSON.stringify(S.status));
    delete c3sFalse.storage_saver;
    c3sFalse.storage.punch_supported = false;
    const c3iFalse = saverInfo(c3sFalse.storage, c3sFalse);
    const c3sNull = JSON.parse(JSON.stringify(c3sFalse));
    c3sNull.storage.punch_supported = null;
    const c3iNull = saverInfo(c3sNull.storage, c3sNull);
    step("saverInfo: punch_supported false -> Error unsupported; null (unknown) -> never unsupported", c3iFalse.state === "error" && c3iFalse.sub === "unsupported" && c3iNull.state !== "error" && c3iNull.sub !== "unsupported", c3iFalse.state + "/" + c3iFalse.sub + " | " + c3iNull.state + "/" + c3iNull.sub);
    // C3 (F131): the recovery details explain that slashing evidence for pruned blocks needs an archive node or a peer.
    step("saver details: How pruning affects recovery explains equivocation evidence for pruned blocks", /Equivocation evidence:/.test(txt(qa("#view details.saver-details")[1])) && /cannot be built from this node's store/.test(txt(qa("#view details.saver-details")[1])) && /run an archive node or obtain the proofs from a peer/.test(txt(qa("#view details.saver-details")[1])) && /Attesting, claiming, exiting and withdrawing are unaffected/.test(txt(qa("#view details.saver-details")[1])));
    // C3 fix (F135/F025 review): Active one-day profile whose startup statements-cache compaction
    // failed: the node runs the unbounded index (statements_cache_running_mb null) and the
    // configured 256 MiB cache still matches. The card stays Active, the details row says the
    // running node matches the saved profile (never "different — restart required"), and the
    // explanation is the one-day profile with the unbounded-cache note (never "Storage Saver is off").
    await setState("full", "&saver=cachefail");
    z.stopPolling();
    click(nav("Node & Storage"));
    await sleep(200);
    sub("Storage");
    await sleep(200);
    const c3cf = q("#view [data-storage-saver]");
    const c3cfExpl = txt("#view [data-saver-explain]");
    const c3cfVs = rowIn("#view .saver-details", "Configured vs running");
    const c3cfInfo = saverInfo(S.status.storage, S.status);
    step("saver cache-failed: Active one-day profile with the confirmed unbounded-cache fallback explains itself as the one-day profile with the unbounded index (not 'Storage Saver is off', never 'bounded to 256 MiB')", !!c3cf && c3cf.getAttribute("data-saver-state") === "active" && /one-day profile/.test(c3cfExpl) && /2,880 blocks of full proofs/.test(c3cfExpl) && /startup compaction failed: running unbounded until the next node start/.test(txt(c3cf)) && /Unbounded \(fallback\)/.test(txt(q("#view [data-saver-cache]"))) && !/Gabara Storage Saver is off/.test(c3cfExpl) && !/bounded to 256 MiB/i.test(txt(c3cf)), c3cfExpl + " | " + txt(q("#view [data-saver-cache]")));
    step("saver cache-failed: configured 256 MiB cache matches the confirmed fallback (details row 'running node matches the saved profile', no 'different — restart required')", /running node matches the saved profile/.test(c3cfVs) && !/different/.test(c3cfVs) && c3cfInfo.known === true && c3cfInfo.pending === false && c3cfInfo.run.cacheFailed === true && c3cfInfo.run.cacheMb === null && c3cfInfo.state === "active" && c3cfInfo.sub === "active", c3cfVs + " | " + JSON.stringify({ pending: c3cfInfo.pending, cacheMb: c3cfInfo.run.cacheMb, cacheFailed: c3cfInfo.run.cacheFailed }));
    // C3 fix (F025 review): a pending card whose running policy is unconfirmed (prune_running_known
    // false) shows "not confirmed yet" for the running node, never the saved profile echoed as running.
    await setState("full", "&saver=pending-unconfirmed");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    const c3pu = q("#view [data-storage-saver]");
    const c3puRun = rowIn("#view .saver-details", "Running node");
    const c3puSaved = rowIn("#view .saver-details", "Saved profile");
    step("saver pending-unconfirmed: Running node row is 'not confirmed yet' (never the saved profile presented as the running policy)", !!c3pu && c3pu.getAttribute("data-saver-state") === "pending" && c3pu.getAttribute("data-saver-sub") === "pending-unconfirmed" && c3puRun === "not confirmed yet (no current startup banner / replaying)" && !/depth/.test(c3puRun) && /depth 20,160 blocks/.test(c3puSaved) && /not yet loaded by the node/.test(c3puSaved), c3puSaved + " | " + c3puRun);
    // C3 fix (F076 review): the Device Detection → Storage Sizing row formats 1-5 MB/day with the
    // byte formatter too (2 MiB/day must never render as "0.00 GB/day").
    await setState("full", "&phys=small");
    z.stopPolling();
    click(nav("System"));
    await sleep(300);
    sub("Device");
    await sleep(250);
    const c3dsGrow = cardRow("Storage Sizing", "Measured daily growth");
    step("device sizing: 2 MiB/day measured physical growth renders '2.10 MB/day (measured physical)' (never '0.00 GB/day')", c3dsGrow === "2.10 MB/day (measured physical)" && !/0\.00 GB\/day/.test(cardText("Storage Sizing")), c3dsGrow);
    // Leave the System tab on its default subtab (the later system section expects Resources).
    sub("Resources");
    await sleep(150);
    // C3 (F146): a persisted migration marker that is not complete and carries a note shows the
    // update-migration banner with the recovery action on Overview and Node & Storage.
    await setState("full", "&migration=note");
    z.stopPolling();
    click(nav("Overview"));
    await sleep(300);
    const c3mn = q("#view [data-migration-note]");
    const c3mnTxt = c3mn ? txt(c3mn) : "";
    step("migration note: Overview shows the note with its native + web recovery wording (no duplicated 'Recovery: System → Services' tail)", !!c3mn && /Update migration:/.test(c3mnTxt) && /leftover wallet\/prover process still running/.test(c3mnTxt) && /did not stop within 15 s of SIGTERM/.test(c3mnTxt) && /Recovery: tap Stop all services in the Gabara Z0 Node app \(web dashboard: System -> Services -> Stop all services\), or restart the device, then open the app again; nothing was changed\./.test(c3mnTxt) && !/Stop all services, then reopen the app\./.test(c3mnTxt) && !/open Gabara Z0 Node -> System/.test(c3mnTxt), c3mnTxt.slice(0, 300));
    click(nav("Node & Storage"));
    await sleep(300);
    sub("Node");
    await sleep(150);
    step("migration note: Node & Storage shows the same update-migration banner", !!q("#view [data-migration-note]") && /Update migration:/.test(txt(q("#view [data-migration-note]"))) && /Recovery: tap Stop all services in the Gabara Z0 Node app/.test(txt(q("#view [data-migration-note]"))));
    await setState("full", "&saver=base&phys=&punch=&migration=");
    z.stopPolling();
    await setState("full", "&sync=base");
    z.stopPolling();
    click(nav("Node & Storage"));
    await sleep(200);
    sub("Storage");
    await sleep(150);
    await setState("full", "&saver=base");
    z.stopPolling();
    sub("Storage");
    await sleep(200);
    // restore the base fixture state before leaving the storage section
    S.status.storage = JSON.parse(JSON.stringify(_stOrig));
    S.status.system.storage_est = JSON.parse(JSON.stringify(_estOrig));
    await setState("full", "&saver=base");
    z.stopPolling();
    sub("Storage");
    await sleep(150);
    step("saver: restore base fixture shows stock ⚪ Disabled again (no leaked test state)", q("#view [data-storage-saver]").getAttribute("data-saver-state") === "disabled" && /⚪\s*Disabled/.test(txt(q("#view [data-saver-status]"))) && !/Experimental pruning/i.test(txt("#view")));
    z.startPolling();
    sub("Updates");
    await sleep(300);
    step("updates: Gabara app updates card (not configured) + separate official upstream releases + app build", /Gabara App Updates/.test(txt("#view")) && /Update source not configured/.test(txt("#view")) && /Official z0 Upstream Releases/.test(txt("#view")) && /Up to date/.test(txt("#view")) && /App Build/.test(txt("#view")));

    // ---------------------------------------------------------------- system
    click(nav("System"));
    await sleep(800);
    let syv = txt("#view");
    step("system: resources stats (CPU/RAM/battery/uptime/network)", qa("#view .stats .stat").length === 6 && /CPU Usage/.test(syv) && /RAM Available/.test(syv) && /Battery Temperature/.test(syv) && /Battery Charge/.test(syv), "sub=" + S.sub.system + " n=" + qa("#view .stats .stat").length + " | " + syv.slice(0, 160));
    await sleep(400);
    step("system: CPU history chart drawn", canvasDrawn("canvas[data-chart='syCpu']"));
    step("system: memory/temp/battery/storage charts rendered", ["syMem", "syTemp", "syBat", "syStor"].every((id) => !!q("canvas[data-chart='" + id + "']") || !!q("#view .chart-empty")));
    step("system: reliability counters from history", /Reliability \(last 24 h\)/.test(syv) && /RPC unreachable samples/.test(syv) && /z0d restarts/.test(syv));
    // WP2 C1 review (G10): the Reliability "No-progress stall samples" row counts only samples
    // with progress_stalled true (the fixture's &histprogress=1 adds one stalled:true/
    // progress_stalled:false point and one progress_stalled:true point -> the row must show 1).
    await setState("full", "&histprogress=1");
    z.stopPolling();
    click(nav("System"));
    await sleep(250);
    await ensureHistory(true);
    await sleep(300);
    const relRow = qa("#view .krow").find((r) => { const k = r.querySelector(".kk"); return k && k.textContent === "No-progress stall samples"; });
    const relVal = relRow ? txt(relRow.querySelector(".kv")) : "";
    const histPts = (S.history && S.history.points) || [];
    const stalledOnly = histPts.filter((p) => p.stalled === true && p.progress_stalled === false).length;
    const progStalled = histPts.filter((p) => p.progress_stalled === true).length;
    step("system: Reliability No-progress stall samples counts only progress_stalled points", !!relRow && relVal === "1" && stalledOnly === 1 && progStalled === 1 && !!relRow.querySelector(".kv.warn"), relVal + " | stalledOnly=" + stalledOnly + " progress=" + progStalled + " pts=" + histPts.length);
    await setState("full", "");
    await ensureHistory(true);
    await sleep(200);
    z.startPolling();
    step("system: unavailable Android metrics are identified", /Unavailable on Android/.test(syv) && /Not available on the Android app sandbox/.test(syv));
    sub("Services");
    await sleep(400);
    let svv = txt("#view");
    step("services: centralized controls + process table", /Service Controls/.test(svv) && /Processes/.test(svv) && qa("#view .tbl tbody tr").length >= 6);
    await reset();
    click(btn(q("#view"), "Restart", true));
    await until(() => q("#cfYes"), 2500);
    click(q("#cfYes"));
    await until(() => hasAction("control:restart"), 3000);
    step("services: node restart control works", await hasAction("control:restart"));
    sub("Diagnostics & Logs");
    await until(() => qa("#logViewer .log-line").length > 5, 5000);
    step("diagnostics: log viewer lists lines", qa("#logViewer .log-line").length > 5, qa("#logViewer .log-line").length);
    const lq = q("#logQ");
    if (lq) {
      lq.value = "peer";
      lq.dispatchEvent(new Event("input", { bubbles: true }));
      click(btn(q("#view"), "Search"));
    }
    await until(() => /match/.test(txt("#logViewer")) && qa("#logViewer .log-line").length > 0 && qa("#logViewer .log-line").every((l) => /peer/i.test(txt(l))), 4000);
    step("diagnostics: search filters the log (case-insensitive)", qa("#logViewer .log-line").length > 0 && qa("#logViewer .log-line").every((l) => /peer/i.test(txt(l))), qa("#logViewer .log-line").length);
    const lq2 = q("#logQ");
    if (lq2) {
      lq2.value = "";
      lq2.dispatchEvent(new Event("input", { bubbles: true }));
      click(btn(q("#view"), "Search"));
    }
    await until(() => qa("#logViewer .log-line").length > 3 && !/peer/i.test(txt(qa("#logViewer .log-line")[0] || document.body)), 4000);
    const lvl = q("#view select[aria-label='Severity']");
    if (lvl) {
      lvl.value = "error";
      lvl.dispatchEvent(new Event("change", { bubbles: true }));
    }
    await sleep(600);
    step("diagnostics: severity filter (errors) applied", qa("#logViewer .log-line").length > 0 && qa("#logViewer .log-line").every((l) => /error|fail|refus|unreach|stalled/i.test(txt(l))), qa("#logViewer .log-line").length + " :: " + txt("#logViewer").slice(0, 140));
    const lf = q("#view select[aria-label='Log file']");
    if (lf) {
      lf.value = "wallet-daemon";
      lf.dispatchEvent(new Event("change", { bubbles: true }));
    }
    await sleep(600);
    step("diagnostics: file selector switches logs", S.logs.file === "wallet-daemon" && /Staking daemon/.test(txt("#logViewer")) || qa("#logViewer .log-line").length > 0);
    // reset filters
    fetch("/__state?set=full");
    S.logs.file = "z0d";
    S.logs.q = "";
    S.logs.level = "all";
    sub("Device");
    await sleep(500);
    const devv = txt("#view");
    step("device: hardware detection (manufacturer/model/Android/CPU/RAM/WebView)", /Device Detection/.test(devv) && /gabara DemoTab A11/i.test(devv) && /16 · API 36/.test(devv) && /arm64-v8a/.test(devv) && /RAM total \/ available/.test(devv) && /Android WebView/.test(devv) && /Chromium/.test(devv));
    step("device: feature compatibility verdicts computed", /Feature Compatibility/.test(devv) && /Full node \(z0d\)/.test(devv) && /Supported/.test(devv) && /External storage/.test(devv) && /Not in this build/.test(devv) && /x86_64 emulators/.test(devv) && /Unsupported/.test(devv));
    step("device: storage sizing from measured physical chain size/growth + forecast time to the stop reserve (no linear lifespan)", /Storage Sizing/.test(devv) && /Chain data now/.test(devv) && /Measured daily growth/.test(devv) && /8\.05 GB\/day \(measured physical\)/.test(devv) && /Time to the stop reserve/.test(devv) && /Not estimable yet/.test(cardRow("Storage Sizing", "Time to the stop reserve")) && /constant-rate scenario ~5\.64 days \(not a forecast or an expiry date\)/.test(cardRow("Storage Sizing", "Time to the stop reserve")) && /Available storage/.test(devv) && /60 GB or more/.test(devv) && !/Estimated remaining lifespan/.test(devv) && !/6\.5 GB/.test(devv), cardRow("Storage Sizing", "Time to the stop reserve"));
    step("device: manufacturer-specific background guide for detected brand", /Background Reliability — Other Android devices/.test(devv) && /Unrestricted/.test(devv));

    // ---------------------------------------------------------------- settings
    click(nav("Settings"));
    await sleep(400);
    step("settings: thirteen grouped sections as secondary tabs", qa("#view .subtab").length === 13);
    step("settings: responsive navigation list markup (settings-nav) with icon+label subtabs; desktop keeps the pill row", !!q("#view .subtabs.settings-nav") && qa("#view .subtab").length === 13 && qa("#view .subtab .ic").length === 13 && getComputedStyle(q("#view .subtabs.settings-nav")).display === "flex");
    step("settings/wallet: mode options + auto-lock + fresh auth + device lock", /Wallet Mode/.test(txt("#view")) && /Automatic Wallet Lock/.test(txt("#view")) && /Fresh Authentication/.test(txt("#view")) && /Device Lock/.test(txt("#view")));
    await reset();
    setVal("st.lockmin", "30");
    click(btn(q("#view"), "Save"));
    await until(() => hasAction("lock_minutes:30"), 3000);
    step("settings/wallet: auto-lock minutes saved", await hasAction("lock_minutes:30"));
    // ---- Phase 22: Access & security (token show/hide/copy/regenerate, device lock, stop all)
    await reset();
    sub("Access & security");
    await sleep(350);
    let acv = txt("#view");
    step("settings/access: token card, device lock and stop-all sections", /Dashboard Access Token/.test(acv) && /256-bit/.test(acv) && /Show token/.test(acv) && /Copy token/.test(acv) && /Regenerate token/.test(acv) && /Device Lock Protection/.test(acv) && /Stop All Services/.test(acv) && /CSRF protection/.test(acv) && /Log out/.test(acv));
    step("settings/access: token is masked until Show is pressed", /•{16}/.test(acv) && !/f1c7[0-9a-f]{12}/.test(txt("#cardToken")) && S.sec.shown === false);
    await reset();
    click(q("#tokShow"));
    await until(() => S.sec.shown && S.sec.token, 3000);
    step("settings/access: Show token fetches the full 64-hex (256-bit) token", /^[0-9a-f]{64}$/.test(S.sec.token || "") && txt(q("#cardToken .token-box")).trim() === S.sec.token && await hasAction("auth:token"), (S.sec.token || "").length + " chars");
    window.__copied = null;
    try { Object.defineProperty(navigator, "clipboard", { value: { writeText: (t) => { window.__copied = t; return Promise.resolve(); } }, configurable: true }); } catch (e) {}
    click(q("#tokCopy"));
    await sleep(250);
    step("settings/access: Copy token copies the complete token", window.__copied === S.sec.token && /Token copied/.test(txt("#toasts")));
    click(q("#tokShow"));
    await sleep(250);
    step("settings/access: Hide token masks it again and clears the copy from memory", S.sec.shown === false && S.sec.token === null && /•{16}/.test(txt("#cardToken")));
    await reset();
    click(q("#tokRegen"));
    await until(() => q("#cfYes"), 2500);
    step("settings/access: regenerate asks for confirmation first", /old token stops working immediately/i.test(mtext()) && /Wallet passphrases, funds, bonds and voter keys are not affected/.test(mtext()) && !(await hasAction("auth:regenerate")));
    q("#cfYes").click();
    await until(() => hasAction("auth:regenerate"), 3000);
    await sleep(300);
    step("settings/access: regenerate creates a new token and hides it until shown", await hasAction("auth:regenerate") && S.sec.shown === false && S.sec.bits === 256 && /new 256-bit token/i.test(txt("#toasts")));
    await reset();
    const lockSw = qa("#cardLock .switch")[0];
    if (lockSw) lockSw.click();
    await until(() => hasAction("applock:off"), 3000);
    // F5/R1: the switch label/description cover the lock-on-leaving trigger, the re-lock after an
    // app-launched system prompt, the own screens that return without an extra lock and that OFF
    // disables all of it.
    const lockCardTxt = txt(q("#cardLock"));
    step("settings/access: device-lock toggle saves off via /api/app-lock", await hasAction("applock:off") && S.appLock && S.appLock.lock_on_screen_off === false && /Lock the dashboard when the device locks or the app is left/.test(lockCardTxt) && /app is left \(Home \/ Recents \/ another app\)/.test(lockCardTxt) && /app-launched system prompt/.test(lockCardTxt) && /own screens \(Node screen, QR scanner\) return without an extra lock/.test(lockCardTxt) && /Turning this switch off disables all of this/.test(lockCardTxt), lockCardTxt.slice(0, 200));
    const lockSw2 = qa("#cardLock .switch")[0];
    if (lockSw2) lockSw2.click();
    await until(() => hasAction("applock:on"), 3000);
    step("settings/access: device-lock toggle saves back on", await hasAction("applock:on") && S.appLock && S.appLock.lock_on_screen_off === true);
    await reset();
    click(q("#stopAllBtn"));
    await until(() => q("#cfYes"), 2500);
    step("settings/access: Stop All Services asks for confirmation", /Stop the node, voter, wallet \/ staking, dashboard and miner/.test(mtext()) && /open the Gabara Z0 Node app again \(bring it back to the screen\) to restart the node service/.test(mtext()) && !(await hasAction("control:stop-all")));
    q("#cfYes").click();
    await until(() => hasAction("control:stop-all"), 3000);
    step("settings/access: Stop All Services sends the stop-all control action", await hasAction("control:stop-all"));
    sub("Staking automation");
    await sleep(250);
    step("settings/staking: opt-in explanation, restricted signing, start/stop", /Staking Automation/.test(txt("#view")) && /explicit opt-in/i.test(txt("#view")) && /restricted staking key/i.test(txt("#view")) && !!anyBtn(q("#view"), "Stop daemon"));
    sub("Node");
    await sleep(250);
    step("settings/node: node configuration + controls", /Node Configuration & Controls/.test(txt("#view")) && !!anyBtn(q("#view"), "Restart"));
    sub("Storage");
    await sleep(250);
    step("settings/storage: ON/OFF switch, profile row, phase + time-to-reserve summary and links", /Storage Settings & Estimator/.test(txt("#view")) && !!q("#view [data-saver-switch-card]") && !!q("#view [data-saver-switch]") && q("#view [data-saver-switch]").getAttribute("aria-checked") === "false" && /prune_depth 40320/.test(txt("#view")) && /prune_without_finality false/.test(txt("#view")) && /statements_cache_mb unbounded/.test(txt("#view")) && /Low-storage stop threshold/.test(txt("#view")) && /Gabara Storage Saver/.test(txt("#view")) && /Gabara Storage Saver is off/.test(txt("#view")) && /Time to the stop reserve/.test(txt("#view")) && /Not estimable yet/.test(txt("#view")) && /Eligible for pruning/.test(txt("#view")) && !!anyBtn(q("#view"), "Gabara Storage Saver") && !/Experimental pruning/i.test(txt("#view")) && !/No storage\/estimator knobs are writable/.test(txt("#view")));
    // WP4 F079: the Storage Saver profile row is rendered from the actual configured profile
    // (no hardcoded 20,160 string) and states the v3 OFF semantics (stock profile written, keys
    // not removed). The fresh-install one-day profile and the seven-day switch profile render
    // their own values.
    step("WP4 F079: Storage Saver profile row is dynamic (stock 40,320 / checkpoint-only / unbounded) and says OFF writes the stock profile instead of removing the keys", /prune_depth 40320/.test(txt("#view")) && /stock retention profile \(Storage Saver OFF\)/.test(txt("#view")) && /instead of removing the keys/.test(txt("#view")) && !/prune_depth 20160/.test(txt("#view")), txt("#view").match(/prune_depth[^—]*—[^.]{0,60}/) ? txt("#view").match(/prune_depth[^—]*—[^.]{0,60}/)[0] : "");
    await fetch("/__state?saver=active"); await window.__z0.refreshStatus(true); await sleep(220);
    step("WP4 F079: active seven-day profile row shows prune_depth 20160 + statements_cache_mb 256 applied on the running node", /prune_depth 20160/.test(txt("#view")) && /prune_without_finality true/.test(txt("#view")) && /statements_cache_mb 256/.test(txt("#view")) && /applied on the running node/.test(txt("#view")));
    await fetch("/__state?saver=cachefail"); await window.__z0.refreshStatus(true); await sleep(220);
    step("WP4 F079: active one-day profile row shows prune_depth 2880 + statements_cache_mb 256 and notes the unbounded cache fallback", /prune_depth 2880/.test(txt("#view")) && /statements_cache_mb 256/.test(txt("#view")) && /startup compaction failed/.test(txt("#view")));
    await fetch("/__state?saver=base"); await window.__z0.refreshStatus(true); await sleep(220);
    sub("Mining");
    await sleep(250);
    step("settings/mining: off by default + honest enabled/limits summary", /Mining Settings/.test(txt("#view")) && /off by default/.test(txt("#view")) && /mining stays enabled until you press Stop miner/.test(txt("#view")) && /hard ceiling 45 °C/.test(txt("#view")) && !/never starts automatically/.test(txt("#view")));
    sub("Appearance");
    await sleep(250);
    click(btn(q("#view"), "Light"));
    await sleep(250);
    step("settings/appearance: light theme applies (data-theme=light)", document.documentElement.getAttribute("data-theme") === "light");
    click(btn(q("#view"), "Dark"));
    await sleep(200);
    step("settings/appearance: dark theme restores", document.documentElement.getAttribute("data-theme") === "dark");
    sub("Alerts");
    await sleep(250);
    const sw = q("#view .switch");
    step("settings/alerts: toggles for storage/offline/daemon alerts", qa("#view .switch").length === 3 && /Notifications & In-app Alerts/.test(txt("#view")));
    if (sw) sw.click();
    await sleep(200);
    step("settings/alerts: toggle persists in prefs", S.prefs.alerts.storage === false);
    const sw2 = q("#view .switch");
    if (sw2) sw2.click();
    await sleep(200);
    sub("Updates");
    await sleep(500);
    let upv = txt("#view");
    step("settings/updates: Gabara app updates card shows installed version and 'Update source not configured'", /Gabara App Updates/.test(upv) && /3\.2\.0 \(36\)/.test(upv) && /Update source not configured/.test(upv) && /Update source not configured\./.test(upv) && /No update check|no update check is made/.test(upv) && /gabara88\/gabara-z0-android/.test(upv));
    step("settings/updates: official z0 upstream releases kept separate", /Official z0 Upstream Releases/.test(upv) && /Separate from app updates/.test(upv) && /z0-Network\/z0/.test(upv) && !/Update available/.test(txt(q("#view .card:last-of-type"))));
    await reset();
    setVal("upd.src", "https://github.com/gabara88/gabara-z0-android");
    click(btn(q("#view"), "Save"));
    await until(() => hasAction("appupdate:source:gabara88/gabara-z0-android"), 3000);
    await sleep(300);
    upv = txt("#view");
    step("settings/updates: saving a GitHub repository configures the update source", (await hasAction("appupdate:source:gabara88/gabara-z0-android")) && S.appUpdate && S.appUpdate.configured === true && /gabara88\/gabara-z0-android/.test(upv) && !!anyBtn(q("#view"), "Check for Updates") && !/Update source not configured\./.test(upv));
    await reset();
    click(btn(q("#view"), "Check for Updates"));
    await until(() => hasAction("appupdate:check") && /2\.2\.1/.test(txt("#view")), 4000);
    upv = txt("#view");
    step("settings/updates: Check for Updates shows latest version, release notes, download size and update status", (await hasAction("appupdate:check")) && /Latest available version/.test(upv) && /2\.2\.1/.test(upv) && /v2\.2\.1/.test(upv) && !/pre-release/.test(upv) && /Update available/.test(upv) && /Security fixes, mining hashrate reporting fix/.test(upv) && /Release notes/.test(upv) && /Download size/.test(upv) && /57\.7 MB/.test(upv) && /GabaraZ0Node-v2\.2\.1-release\.apk/.test(upv));
    step("settings/updates: verification rules explained and browser cannot self-install", /SHA-256 checksum, package name \(com\.gabara\.z0node\), strictly newer versionCode and signing identity/.test(upv) && /done inside the Gabara Z0 Node app/.test(upv) && !anyBtn(q("#view"), "Install update"));
    {
      const wlS = S.status.wallet || {};
      const prevBusy = wlS.busy_job, prevName = wlS.busy_name;
      const prevNative = window.Z0Native, prevDl = S.appUpdateDl;
      // Simulate the in-app bridge and a downloaded, verified update so the native Install button renders.
      window.Z0Native = Object.assign({}, prevNative || {}, { downloadAppUpdate: function () {}, installAppUpdate: function () {} });
      S.appUpdateDl = { kind: "update", done: true, msg: "Update downloaded and verified" };
      renderView(true);
      const idleView = txt("#view");
      const idleBtn = q('#view button[onclick="installAppUpdate()"]');
      const idleEnabled = !!(idleBtn && !idleBtn.disabled);
      const idleReason = typeof updateInstallBlockReason === "function" ? updateInstallBlockReason() : "missing";
      wlS.busy_job = 4242; wlS.busy_name = "send";
      renderView(true);
      const busyView = txt("#view");
      const busyBtn = q('#view button[onclick="installAppUpdate()"]');
      const busyDisabled = !!(busyBtn && busyBtn.disabled);
      const busyReason = typeof updateInstallBlockReason === "function" ? updateInstallBlockReason() : "";
      wlS.busy_job = prevBusy == null ? null : prevBusy;
      wlS.busy_name = prevName == null ? null : prevName;
      S.appUpdateDl = prevDl;
      window.Z0Native = prevNative;
      renderView(true);
      step("settings/updates: installing an update is blocked while a wallet operation is active", idleEnabled && !/wallet operation/i.test(idleView) && /wallet operation/i.test(busyReason) && /wait for it to finish/i.test(busyReason) && /wallet operation/i.test(busyView) && busyDisabled && idleReason === "");
    }
    await reset();
    click(btn(q("#view"), "Automatic checks: on"));
    await until(() => hasAction("appupdate:auto:off"), 3000);
    step("settings/updates: optional automatic update checks toggle off", (await hasAction("appupdate:auto:off")) && S.appUpdate && S.appUpdate.auto === false && !!anyBtn(q("#view"), "Automatic checks: off"));
    click(btn(q("#view"), "Automatic checks: off"));
    await until(() => hasAction("appupdate:auto:on"), 3000);
    step("settings/updates: automatic update checks toggle back on", (await hasAction("appupdate:auto:on")) && S.appUpdate && S.appUpdate.auto === true);
    // WP2 C4 (F097/F098): comparison failures and an unreadable installed version are never
    // rendered as "Up to date"/"Configured"; a pre-release-only newer version keeps the
    // Configured header chip with the neutral "Pre-release only" status; a failed check shows
    // the "Check failed" header chip. The native bridge is stubbed with no-op
    // downloadAppUpdate/installAppUpdate functions for these checks (restored afterwards, as in
    // the install-block step above) so the "no download button" assertions can fail: with the
    // bridge present an offered update would render the Download & verify update button.
    const auChip = () => { const c = q("#view #appUpdateCard .card-h .chip"); return c ? { t: c.textContent.trim(), cls: c.className } : { t: "", cls: "" }; };
    // Toast emitted by the check that just finished (toasts from earlier steps may still be fading).
    const auToast = () => { const l = document.querySelectorAll("#toasts .toast"); return l.length ? l[l.length - 1].textContent.replace(/\s+/g, " ").trim() : ""; };
    // No download/install control and no download-button label in the app-updates card.
    const auNoDownload = () => !q('#view button[onclick^="downloadAppUpdate"]') && !q('#view button[onclick^="installAppUpdate"]') && !/Download & verify update/.test(txt("#appUpdateCard"));
    {
      const prevAuNative = window.Z0Native;
      window.Z0Native = Object.assign({}, prevAuNative || {}, { downloadAppUpdate: function () {}, installAppUpdate: function () {} });
      await fetch("/__state?update=uptodate"); await reset();
      click(btn(q("#view"), "Check for Updates"));
      await until(() => /Up to date/.test(txt("#appUpdateCard")), 4000);
      { const a = txt("#appUpdateCard");
        step("settings/updates (F097): an up-to-date report (update_available false) stays 'Up to date' with the Configured chip and no download button",
          (await hasAction("appupdate:check")) && /Up to date/.test(a) && /3\.0\.3/.test(a) && !/Update available/.test(a) && !/Cannot compare versions/.test(a) && !/Download & verify update/.test(a) && auNoDownload() && /already have the latest version/i.test(auToast()) && auChip().t === "Configured", auChip().t + " | " + auToast().slice(0, 160)); }
      await fetch("/__state?update=cannot_compare"); await reset();
      click(btn(q("#view"), "Check for Updates"));
      await until(() => /Cannot compare versions/.test(txt("#view")), 4000);
      { const a = txt("#appUpdateCard"), c = auChip(), tt = auToast();
        step("settings/updates (F098): an unparsable release tag shows 'Cannot compare versions', names the tag, never 'Up to date'/'Configured'",
          (await hasAction("appupdate:check")) && /Cannot compare versions/.test(a) && /nightly-2026-12-31/.test(a) && /could not be read as a version/.test(a) && !/Up to date/.test(a) && !/Configured/.test(a)
          && c.t === "Cannot compare versions" && /warn/.test(c.cls) && /Cannot compare versions/.test(tt) && /could not be read as a version/.test(tt) && !/already have the latest version/i.test(tt) && auNoDownload(), c.t + " | " + tt.slice(0, 160)); }
      await fetch("/__state?update=installed_unreadable"); await reset();
      click(btn(q("#view"), "Check for Updates"));
      await until(() => /android-v3\.1\.0/.test(txt("#view")), 4000);
      { const a = txt("#appUpdateCard");
        step("settings/updates (F098): an unreadable installed version is a comparison warning naming the tag; no update is offered",
          (await hasAction("appupdate:check")) && /Cannot compare versions/.test(a) && /android-v3\.1\.0/.test(a) && /installed version could not be read/i.test(a) && /Latest available version/.test(a) && /3\.1\.0/.test(a)
          && !/Update available/.test(a) && !/Download & verify update/.test(a) && auNoDownload() && auChip().t === "Cannot compare versions" && /cannot compare versions/i.test(auToast()), auChip().t + " | " + auToast().slice(0, 160) + " | dl=" + !!q('#view button[onclick^="downloadAppUpdate"]')); }
      await fetch("/__state?update=prerelease_only"); await reset();
      click(btn(q("#view"), "Check for Updates"));
      await until(() => /4\.0\.0-rc1/.test(txt("#view")), 4000);
      { const a = txt("#appUpdateCard");
        step("settings/updates (F097): a pre-release-only newer version is shown as pre-release and not offered to a stable installation",
          (await hasAction("appupdate:check")) && /4\.0\.0-rc1/.test(a) && /pre-release/.test(a) && /Pre-release only/.test(a) && !/Update available/.test(a) && !/Download & verify update/.test(a) && auNoDownload() && /No stable update/.test(auToast()) && auChip().t === "Configured", auChip().t + " | " + auToast().slice(0, 160) + " | dl=" + !!q('#view button[onclick^="downloadAppUpdate"]')); }
      await fetch("/__state?update=failed"); await reset();
      click(btn(q("#view"), "Check for Updates"));
      await until(() => /check failed/.test(txt("#view")), 4000);
      { const badT = Array.from(document.querySelectorAll("#toasts .toast.bad")).map((t) => t.textContent).join(" | ");
        step("settings/updates (F098): a failed check shows a 'Check failed' header chip, not Configured", (await hasAction("appupdate:check")) && auChip().t === "Check failed" && /bad/.test(auChip().cls) && /network error: fixture/.test(txt("#appUpdateCard")) && !!q("#toasts .toast.bad") && /network error: fixture/.test(badT) && /network error: fixture/.test(auToast()) && auNoDownload(), auChip().t + " | " + badT.slice(0, 160)); }
      window.Z0Native = prevAuNative;
      renderView(true);
    }
    await fetch("/__state?update=available");
    // ---- WP4 (F140 F141 F142 F144 F100): app update card fixes ----
    {
      const prevNative = window.Z0Native;
      const prevDl = S.appUpdateDl;
      window.Z0Native = Object.assign({}, prevNative || {}, { downloadAppUpdate: function () {}, installAppUpdate: function () {} });
      await reset();
      setVal("upd.src", "https://github.com/gabara88/gabara-z0-android");
      click(btn(q("#view"), "Save"));
      await until(() => hasAction("appupdate:source:gabara88/gabara-z0-android"), 3000);
      await sleep(200);
      S.appUpdateDl = null;
      click(btn(q("#view"), "Check for Updates"));
      await until(() => hasAction("appupdate:check") && /2\.2\.1/.test(txt("#view")), 4000);
      renderView(true);
      // F140: failed and finished downloads clear the busy flag (retry / Download again).
      S.appUpdateDl = { kind: "update", busy: true, pct: 30, msg: "Downloading update… 30%", done: false };
      renderView(true);
      const f140BusyBtn = q('#view button[onclick^="downloadAppUpdate"]');
      window.z0NativeCb("appUpdate", true, JSON.stringify({ stage: "error", done: false, msg: "Checksum mismatch — the downloaded file does not match the published SHA-256. Update refused." }));
      const f140ErrBtn = q('#view button[onclick^="downloadAppUpdate"]');
      const f140ErrTxt = txt("#appUpdateCard");
      step("WP4 F140: a failed update download clears busy so Download & verify update is enabled again without a reload", !!f140BusyBtn && f140BusyBtn.disabled === true && !!f140ErrBtn && !f140ErrBtn.disabled && S.appUpdateDl.busy === false && S.appUpdateDl.done === false && /Checksum mismatch/.test(f140ErrTxt) && /Download & verify update/.test(f140ErrTxt), JSON.stringify({ busy: S.appUpdateDl.busy, done: S.appUpdateDl.done }));
      window.z0NativeCb("appUpdate", true, JSON.stringify({ stage: "done", done: true, pct: 100, msg: "Update downloaded and verified — SHA-256 matches.", version_name: "2.2.1" }));
      const f140DoneBtn = q('#view button[onclick^="downloadAppUpdate"]');
      const f140InstBtn = q('#view button[onclick^="installAppUpdate"]');
      step("WP4 F140: a finished update download clears busy (Download again enabled, Install update enabled)", S.appUpdateDl.busy === false && S.appUpdateDl.done === true && !!f140DoneBtn && !f140DoneBtn.disabled && /Download again/.test(f140DoneBtn.textContent) && !!f140InstBtn && !f140InstBtn.disabled, JSON.stringify({ busy: S.appUpdateDl.busy, done: S.appUpdateDl.done }));
      // F141: the busy slot of a create/create-watch/restore job blocks Install.
      const wlS = S.status.wallet || {};
      const prevBusy = wlS.busy_job, prevName = wlS.busy_name, prevDaemonRun = wlS.daemon_running;
      wlS.busy_job = 31; wlS.busy_name = "create";
      renderView(true);
      const f141Btn = q('#view button[onclick^="installAppUpdate"]');
      const f141Reason = updateInstallBlockReason();
      step("WP4 F141: a create/restore wallet job holding busy_job disables Install update with the wallet-operation reason", !!f141Btn && f141Btn.disabled && /wallet operation/i.test(f141Reason) && /create/.test(f141Reason) && /wallet operation/i.test(txt("#appUpdateCard")), f141Reason);
      wlS.busy_job = prevBusy == null ? null : prevBusy;
      wlS.busy_name = prevName == null ? null : prevName;
      // F142: the running staking daemon warns but does not block the install.
      wlS.daemon_running = true; wlS.busy_job = null; wlS.busy_name = null;
      renderView(true);
      const F142_SENT = "Automatic attestations (the staking daemon) are running: installing stops automatic attestations, and they must be started again after unlocking the wallet.";
      const f142Card = txt("#appUpdateCard");
      const f142Btn = q('#view button[onclick^="installAppUpdate"]');
      const f142Notice = updateDaemonNotice();
      step("WP4 F142: a running staking daemon adds the explicit automatic-attestations stop warning banner without blocking Install", f142Card.includes(F142_SENT) && !!q("#appUpdateDaemonNotice") && !!f142Btn && !f142Btn.disabled && f142Notice === F142_SENT, f142Notice);
      wlS.daemon_running = false;
      renderView(true);
      const f142Off = updateDaemonNotice() === "" && !/Automatic attestations \(the staking daemon\)/.test(txt("#appUpdateCard"));
      step("WP4 F142: no attestations warning when the staking daemon is not running", f142Off);
      const prevConfirm = window.confirmDlg;
      let f142DialogBody = "";
      window.confirmDlg = async function (o) { f142DialogBody = String((o && o.body) || ""); return false; };
      wlS.daemon_running = true;
      await installAppUpdate();
      window.confirmDlg = prevConfirm;
      wlS.daemon_running = prevDaemonRun == null ? true : prevDaemonRun;
      renderView(true);
      step("WP4 F142: the Install update confirmation dialog carries the automatic-attestations stop sentence", f142DialogBody.includes(F142_SENT), f142DialogBody.slice(0, 220));
      // F144: install outcome banner from run/app-update-install.json.
      await fetch("/__state?install=cancelled");
      await ensureAppUpdate();
      await sleep(150);
      const f144Cancel = txt("#appUpdateCard");
      step("WP4 F144: a cancelled Android install shows a red 'Update not installed' banner with the receiver's reason", !!q("#appUpdateInstallOutcome") && /Update not installed\./.test(f144Cancel) && /cancelled or aborted/.test(f144Cancel) && /Installation aborted by user/.test(f144Cancel), f144Cancel.slice(0, 220));
      await fetch("/__state?install=pending");
      await ensureAppUpdate();
      await sleep(120);
      const f144PendingHidden = !q("#appUpdateInstallOutcome") && !/Update not installed\./.test(txt("#appUpdateCard"));
      await fetch("/__state?install=ok");
      await ensureAppUpdate();
      await sleep(120);
      const f144OkHidden = !q("#appUpdateInstallOutcome");
      await fetch("/__state?install=failed");
      await ensureAppUpdate();
      await sleep(120);
      const f144Fail = txt("#appUpdateCard");
      step("WP4 F144: pending and success outcomes show no banner; a failed install shows the failure banner with Android's message", f144PendingHidden && f144OkHidden && !!q("#appUpdateInstallOutcome") && /android reported an install failure/i.test(f144Fail) && /INSTALL_FAILED_VERIFICATION_FAILURE/.test(f144Fail), f144Fail.slice(0, 220));
      click(btn(q("#view"), "Check for Updates"));
      await until(() => hasAction("appupdate:check"), 4000);
      await sleep(250);
      step("WP4 F144: a new update check clears the install outcome banner", !q("#appUpdateInstallOutcome") && !/Update not installed\./.test(txt("#appUpdateCard")));
      // F100: verified update state survives a page reload (re-validated by the native side).
      await sleep(150);
      const F100_URL = "https://github.com/gabara88/gabara-z0-android/releases/download/v2.2.1/GabaraZ0Node-v2.2.1-release.apk";
      let f100Discarded = 0;
      window.Z0Native = Object.assign({}, prevNative || {}, { downloadAppUpdate: function () {}, installAppUpdate: function () {},
        appUpdatePending: function () { return JSON.stringify({ pending: true, version_code: 30, version_name: "2.2.1", apk_url: F100_URL, sha_url: F100_URL + ".sha256", apk_name: "GabaraZ0Node-v2.2.1-release.apk" }); },
        discardAppUpdate: function () { f100Discarded++; return true; } });
      S.appUpdateDl = null;
      await ensureAppUpdate();
      await sleep(150);
      const f100Inst = q('#view button[onclick^="installAppUpdate"]');
      const f100Card = txt("#appUpdateCard");
      step("WP4 F100: after a reload the verified update on disk re-enables Install update without downloading again", !!f100Inst && !f100Inst.disabled && !!S.appUpdateDl && S.appUpdateDl.done === true && S.appUpdateDl.busy === false && /downloaded and verified on this device/.test(f100Card), JSON.stringify({ done: S.appUpdateDl && S.appUpdateDl.done, dis: f100Inst && f100Inst.disabled }));
      window.Z0Native.appUpdatePending = function () { return JSON.stringify({ pending: true, version_code: 30, version_name: "2.2.2", apk_url: "https://github.com/gabara88/gabara-z0-android/releases/download/v2.2.2/GabaraZ0Node-v2.2.2-release.apk" }); };
      S.appUpdateDl = null;
      await ensureAppUpdate();
      await sleep(150);
      const f100DiscBtn = q('#view button[onclick^="installAppUpdate"]');
      step("WP4 F100: a verified file for a different release/source is discarded and Install stays disabled", f100Discarded === 1 && (!S.appUpdateDl || !S.appUpdateDl.done) && !!f100DiscBtn && f100DiscBtn.disabled, "discarded=" + f100Discarded);
      window.Z0Native.appUpdatePending = function () { return JSON.stringify({ pending: false }); };
      S.appUpdateDl = { kind: "update", done: true, busy: false, msg: "old" };
      await ensureAppUpdate();
      await sleep(150);
      const f100GoneBtn = q('#view button[onclick^="downloadAppUpdate"]');
      const f100InstGone = q('#view button[onclick^="installAppUpdate"]');
      step("WP4 F100: a vanished verified file clears the done state (Download enabled, Install disabled)", S.appUpdateDl == null && !!f100GoneBtn && !f100GoneBtn.disabled && !!f100InstGone && f100InstGone.disabled, JSON.stringify(S.appUpdateDl));
      // WP4 review #11 (F100 regression): a failed Check for Updates, a failed report refreshed on
      // the Updates tab (the 12 h auto-check), a missing report and saving the UNCHANGED update
      // source must NOT discard the verified download; Install update stays available.
      window.Z0Native.appUpdatePending = function () { return JSON.stringify({ pending: true, version_code: 30, version_name: "2.2.1", apk_url: F100_URL, sha_url: F100_URL + ".sha256", apk_name: "GabaraZ0Node-v2.2.1-release.apk" }); };
      await fetch("/__state?update=failed");
      const f100FailChecks = (await actions()).filter((x) => x === "appupdate:check").length;
      click(btn(q("#view"), "Check for Updates"));
      for (let i = 0; i < 80 && (await actions()).filter((x) => x === "appupdate:check").length <= f100FailChecks; i++) await sleep(50);
      await sleep(250);
      const f100FailCheckCard = txt("#appUpdateCard");
      step("WP4 F100 review: a failed Check for Updates does not discard the verified download", f100Discarded === 1 && !!S.appUpdate && S.appUpdate.report && S.appUpdate.report.ok === false && /network error: fixture/.test(f100FailCheckCard) && !(S.appUpdateDl && S.appUpdateDl.done), "discarded=" + f100Discarded + " ok=" + !!(S.appUpdate && S.appUpdate.report && S.appUpdate.report.ok));
      await ensureAppUpdate();
      await sleep(150);
      const f100FailBtn = q('#view button[onclick^="installAppUpdate"]');
      const f100FailCard = txt("#appUpdateCard");
      step("WP4 F100 review: a failed update report (12 h auto-check) keeps the verified download (no discard) and Install update stays enabled", f100Discarded === 1 && !!f100FailBtn && !f100FailBtn.disabled && !!S.appUpdateDl && S.appUpdateDl.done === true && /network error: fixture/.test(f100FailCard) && /downloaded and verified on this device/.test(f100FailCard), JSON.stringify({ discarded: f100Discarded, done: S.appUpdateDl && S.appUpdateDl.done, btn: !!f100FailBtn, dis: f100FailBtn && f100FailBtn.disabled }));
      S.appUpdate = Object.assign({}, S.appUpdate, { report: null });
      await restoreVerifiedUpdateState();
      renderView(true);
      await sleep(80);
      const f100NoRepBtn = q('#view button[onclick^="installAppUpdate"]');
      step("WP4 F100 review: a missing report (null) keeps the verified download and Install update enabled", f100Discarded === 1 && !!S.appUpdateDl && S.appUpdateDl.done === true && !!f100NoRepBtn && !f100NoRepBtn.disabled && /downloaded and verified on this device/.test(txt("#appUpdateCard")), "discarded=" + f100Discarded + " btn=" + !!f100NoRepBtn + " done=" + !!(S.appUpdateDl && S.appUpdateDl.done));
      await fetch("/__state?update=available");
      const f100OkChecks = (await actions()).filter((x) => x === "appupdate:check").length;
      click(btn(q("#view"), "Check for Updates"));
      for (let i = 0; i < 80 && (await actions()).filter((x) => x === "appupdate:check").length <= f100OkChecks; i++) await sleep(50);
      await sleep(250);
      const f100PreSaveSrc = S.appUpdate && S.appUpdate.source;
      const f100SrcBefore = (await actions()).filter((x) => x === "appupdate:source:gabara88/gabara-z0-android").length;
      setVal("upd.src", "gabara88/gabara-z0-android");
      click(btn(q("#view"), "Save"));
      for (let i = 0; i < 80 && (await actions()).filter((x) => x === "appupdate:source:gabara88/gabara-z0-android").length <= f100SrcBefore; i++) await sleep(50);
      await sleep(250);
      const f100SameBtn = q('#view button[onclick^="installAppUpdate"]');
      step("WP4 F100 review: saving the unchanged update source keeps the verified download (no discard) and Install update enabled", f100PreSaveSrc === "gabara88/gabara-z0-android" && f100Discarded === 1 && !!f100SameBtn && !f100SameBtn.disabled && !!S.appUpdateDl && S.appUpdateDl.done === true && !!S.appUpdate && !!S.appUpdate.report && S.appUpdate.report.ok === true && /downloaded and verified on this device/.test(txt("#appUpdateCard")), "discarded=" + f100Discarded + " btn=" + !!f100SameBtn + " src=" + f100PreSaveSrc + " ok=" + !!(S.appUpdate && S.appUpdate.report && S.appUpdate.report.ok));
      // WP4 F029 review (dashboard wording): the upstream-release banner and the update-policy
      // row of Node -> Updates (nodeUpdates()) no longer claim the official release build goes
      // through the PC verified flow. (The Settings -> Updates view shows the compact upstream
      // card; the banner lives in nodeUpdates(), rendered here as HTML text.)
      S.status.updates.update_available = true;
      const f029Banner = String(nodeUpdates()).replace(/<[^>]*>/g, " ").replace(/\s+/g, " ");
      S.status.updates.update_available = false;
      renderView(true);
      step("WP4 F029 review: the upstream banner and update policy say the PC verified flow deploys debuggable test-signed builds only (official releases: in-app update or adb install -r)", /deploys only debuggable test-signed builds/.test(f029Banner) && /Z0_RELEASE=0/.test(f029Banner) && /refuses release-signed APKs/.test(f029Banner) && /adb install -r/.test(f029Banner) && /is for debuggable test-signed builds only/.test(f029Banner) && !/is produced on a PC with/.test(f029Banner) && /A newer official release exists/.test(f029Banner), f029Banner.slice(Math.max(0, f029Banner.indexOf("A newer official release")), f029Banner.indexOf("A newer official release") + 300));
      window.Z0Native = prevNative;
      S.appUpdateDl = prevDl;
      await fetch("/__state?install=");
      renderView(true);
    }
    sub("Backup & recovery");
    await sleep(250);
    const bkv = txt("#view");
    step("settings/backup: backup/phrase/view-key controls", /Backup &amp; Recovery|Backup & Recovery/.test(bkv) && !!anyBtn(q("#view"), "Export backup + recovery key") && !!anyBtn(q("#view"), "Show recovery phrase"));
    step("settings/backup: full app backup card explains contents, encryption and restore gating", /Full App Backup \(device migration\)/.test(bkv) && /Voter key and vote journal|voter key and vote journal/.test(bkv) && /PBKDF2-HMAC-SHA256 \+ AES-256-GCM/.test(bkv) && /only on a fresh installation|fresh installation/.test(bkv));
    step("settings/backup: export/restore buttons are disabled in a browser (in-app only)", !!q("#bkExport") && q("#bkExport").disabled === true && !!q("#bkImport") && q("#bkImport").disabled === true);
    // TEST 20: sensitive phrase / view-key dialogs — secure clipboard only, no generic Copy/Download
    {
      const prevN = window.Z0Native;
      window.__sens = null;
      try { window.Z0Native = Object.assign({}, prevN || {}, { copySensitive: function (t, l) { window.__sens = { t: String(t), l: String(l) }; } }); } catch (e) {}
      click(anyBtn(q("#view"), "Show recovery phrase"));
      await until(() => q("#cfYes"), 2500);
      click(q("#cfYes"));
      await waitJobDone(6000);
      const mb = Array.from(document.querySelectorAll("#overlay .modal-foot button"));
      const phOut = ((q("#jobOut") || {}).textContent) || "";
      const phCopy = mb.find((b) => /Copy securely/.test(b.textContent));
      window.__copied = null;
      if (phCopy) phCopy.click();
      await sleep(150);
      step("settings/backup: recovery phrase dialog is sensitive: no generic Copy/Download, Copy securely uses copySensitive", /sensitive output is shown once/i.test(mtext()) && !!phCopy && !mb.some((b) => /Download/.test(b.textContent)) && !mb.some((b) => /copyText\(|download\(/.test(b.getAttribute("onclick") || "")) && !!window.__sens && window.__sens.t === phOut && window.__sens.t.length > 10 && window.__sens.l === "Recovery phrase" && window.__copied == null, mb.map((b) => b.textContent.trim()).join(" | "));
      await closeTop();
      window.__sens = null;
      click(anyBtn(q("#view"), "Export view key", true));
      await until(() => q("#cfYes"), 2500);
      click(q("#cfYes"));
      await waitJobDone(6000);
      const mb2 = Array.from(document.querySelectorAll("#overlay .modal-foot button"));
      const vkOut = ((q("#jobOut") || {}).textContent) || "";
      const vkCopy = mb2.find((b) => /Copy securely/.test(b.textContent));
      window.__copied = null;
      if (vkCopy) vkCopy.click();
      await sleep(150);
      step("settings/backup: view key dialog has no Download button and 'Copy securely' uses copySensitive", /View key.*complete/.test(mtext()) && !!vkCopy && !mb2.some((b) => /Download/.test(b.textContent)) && !mb2.some((b) => /copyText\(|download\(/.test(b.getAttribute("onclick") || "")) && !!window.__sens && window.__sens.t === vkOut && window.__sens.t.length > 10 && window.__sens.l === "View key" && window.__copied == null, mb2.map((b) => b.textContent.trim()).join(" | "));
      await closeTop();
      window.Z0Native = prevN;
    }
    // TEST 20b (F15): browser fallback for 'Copy securely' — an armed two-click confirm on the
    // SAME button; the one-time output dialog is never replaced by a confirmation modal.
    {
      const hadNative = window.Z0Native;
      if (window.Z0Native && window.Z0Native.copySensitive) {
        window.Z0Native = Object.assign({}, window.Z0Native);
        delete window.Z0Native.copySensitive;
      }
      window.__copied = null;
      click(anyBtn(q("#view"), "Show recovery phrase"));
      await until(() => q("#cfYes"), 2500);
      click(q("#cfYes"));
      await waitJobDone(6000);
      const out1 = ((q("#jobOut") || {}).textContent) || "";
      const modalNode = modal();
      const b1 = Array.from(document.querySelectorAll("#overlay .modal-foot button")).find((b) => /Copy securely/.test(b.textContent));
      if (b1) b1.click();
      await sleep(150);
      const b1b = Array.from(document.querySelectorAll("#overlay .modal-foot button")).find((b) => /Click again to copy/.test(b.textContent));
      step("TEST 20b: browser 'Copy securely' first click arms the same button and keeps the one-time output dialog", !!b1 && !!b1b && !!modalNode && modal() === modalNode && ((q("#jobOut") || {}).textContent) === out1 && out1.length > 10 && window.__copied == null && /general system clipboard/.test(txt("#toasts")), (b1b ? b1b.textContent : "no armed button") + " | " + out1.slice(0, 40));
      if (b1b) b1b.click();
      await sleep(250);
      const b1c = Array.from(document.querySelectorAll("#overlay .modal-foot button")).find((b) => /Copy securely/.test(b.textContent));
      step("TEST 20b: second click within 8 s copies to the general clipboard, restores the button and keeps the dialog", window.__copied === out1 && ((q("#jobOut") || {}).textContent) === out1 && !!b1c && /Copied to the general clipboard/.test(txt("#toasts")), String((window.__copied || "").length) + " | " + (b1c ? "restored" : "label not restored"));
      await closeTop();
      window.Z0Native = hadNative;
    }
    // TEST 21: export modal UI gate (12 characters, unlock-first, fresh re-auth, native bridge)
    {
      const prevN = window.Z0Native;
      const prevPerm = S.perm;
      window.__exp = [];
      try {
        window.Z0Native = Object.assign({}, prevN || {}, {
          permissionStatus: () => JSON.stringify({ notifications: true, notification_required: true, battery_exempt: true, device_secure: true, abi_supported: true, sdk: 36, fresh_for_restore: false, restore_pending: false, restore_previous_dir: "" }),
          exportAppBackup: function (p) { window.__exp.push(String(p)); },
          importAppBackup: function () {},
          hasSealed: () => false,
          sealedFormat: () => "",
          deviceSecure: () => true,
        });
      } catch (e) {}
      S.perm = fetchPermStatus();
      renderView(true);
      await sleep(150);
      openExportBackupModal();
      await sleep(120);
      const expModal = mtext();
      step("TEST 21: export modal asks for at least 12 characters and warns about content, screen lock and the old device", /at least 12 characters/.test(expModal) && /voter private key/.test(expModal) && /encrypted wallet file/.test(expModal) && /staking state/.test(expModal) && /screen lock/.test(expModal) && /confirm your wallet passphrase/i.test(expModal) && /stop all services on the old device/.test(expModal) && /wipe\/uninstall/.test(expModal) && /tokens/.test(expModal) && /P2P identity/.test(expModal) && /LAN voter address/.test(expModal), expModal.slice(0, 220));
      setVal("bkPass", "12345678");
      await exportAppBackup();
      const err8 = txt("#bkErr");
      setVal("bkPass", "12345678901");
      await exportAppBackup();
      const err11 = txt("#bkErr");
      step("TEST 21: 8- and 11-character passphrases are refused with 'at least 12' and never call the native bridge", /at least 12 characters/.test(err8) && /at least 12 characters/.test(err11) && window.__exp.length === 0, err8 + " | " + err11);
      closeOverlay();
      // Locked signing wallet: unlock-first message, no bridge call.
      await setState("locked");
      z.openTab("settings", "backup");
      await sleep(200);
      openExportBackupModal();
      await sleep(100);
      setVal("bkPass", "correct-horse-battery");
      await exportAppBackup();
      const errLocked = txt("#bkErr");
      step("TEST 21: locked full wallet shows the unlock-first message and does not call the bridge", /Unlock the wallet first, then confirm your wallet passphrase to export the full app backup\./.test(errLocked) && window.__exp.length === 0, errLocked);
      closeOverlay();
      // Unlocked full wallet with fresh_secs_left 0: the passphrase re-auth modal opens FIRST.
      await setState("stale");
      S.freshUntil = 0;
      z.openTab("settings", "backup");
      await sleep(200);
      openExportBackupModal();
      await sleep(100);
      setVal("bkPass", "correct-horse-battery");
      const expPromise = exportAppBackup();
      const reauthShown = await until(() => /Confirm it's you/.test(mtext()), 2500);
      step("TEST 21: unlocked full wallet with fresh_secs_left 0 opens the re-auth modal first (no bridge call yet)", reauthShown && /Confirm your wallet passphrase to export the app backup\./.test(mtext()) && window.__exp.length === 0, mtext().slice(0, 140));
      setVal("reauthPass", "password123");
      click(q("#reauthGo"));
      await until(() => window.__exp.length === 1, 5000);
      await expPromise;
      step("TEST 21: after the fresh passphrase confirmation the export calls Z0Native.exportAppBackup(pass)", window.__exp.length === 1 && window.__exp[0] === "correct-horse-battery" && (await hasAction("auth:fresh")), JSON.stringify(window.__exp));
      // A fresh window registered by the user in the web UI: direct native call, no modal.
      await setState("full");
      S.freshUntil = 0;
      z.openTab("settings", "backup");
      await sleep(200);
      openExportBackupModal();
      await sleep(100);
      setVal("bkPass", "123456789012");
      await exportAppBackup();
      await sleep(100);
      step("TEST 21: a fresh window calls the native bridge directly with a 12+ character passphrase", window.__exp.length === 2 && window.__exp[1] === "123456789012" && !q("#overlay .modal"), JSON.stringify(window.__exp));
      // F2: voting-only with a wallet file on disk is not a signing wallet: export must not
      // dead-end on the unlock-first message; the native bridge is called directly.
      await setState("votingonlywallet");
      S.freshUntil = 0;
      z.openTab("settings", "backup");
      await sleep(200);
      openExportBackupModal();
      await sleep(100);
      setVal("bkPass", "123456789012");
      await exportAppBackup();
      await sleep(100);
      const errVo = txt("#bkErr");
      step("TEST 21: voting-only mode with a wallet file does not dead-end unlock-first (calls the bridge)", window.__exp.length === 3 && window.__exp[2] === "123456789012" && !/Unlock the wallet first/.test(errVo) && !q("#overlay .modal"), JSON.stringify(window.__exp) + " | " + errVo);
      window.Z0Native = prevN;
      S.perm = prevPerm;
    }
    // TEST 21b (F17): offline voter key request — not secret: normal Copy + Download buttons.
    {
      await setState("full");
      const prevDL = window.download;
      window.__dl = null;
      window.download = function (name, text) { window.__dl = { name: String(name), text: String(text) }; };
      window.__copied = null;
      await voterRequest();
      await sleep(200);
      const vrBtns = Array.from(document.querySelectorAll("#overlay .modal-foot button"));
      const vrDl = vrBtns.find((b) => /Download/.test(b.textContent));
      const vrCopy = vrBtns.find((b) => /Copy/.test(b.textContent) && !/Copy securely/.test(b.textContent));
      const vrSec = vrBtns.find((b) => /Copy securely/.test(b.textContent));
      const vrOut = ((q("#jobOut") || {}).textContent) || "";
      if (vrDl) vrDl.click();
      if (vrCopy) vrCopy.click();
      await sleep(200);
      step("TEST 21b: offline voter key request offers Download (voter-key-request.txt) and a normal Copy, not only Copy securely", (await hasAction("cmd:voter-request")) && /Offline key request/.test(mtext()) && /complete/.test(mtext()) && !!vrDl && !!vrCopy && !vrSec && /voter-key-request\.txt/.test(vrDl.getAttribute("onclick") || "") && !!window.__dl && window.__dl.name === "voter-key-request.txt" && window.__dl.text === vrOut && vrOut.length > 0 && window.__copied === vrOut, vrBtns.map((b) => b.textContent.trim()).join(" | ") + " | dl=" + JSON.stringify(window.__dl && window.__dl.name) + " copied=" + (window.__copied === vrOut) + " out=" + vrOut.length);
      window.download = prevDL;
      await closeTop();
    }
    // TEST 22: restore modal warnings and the restored-installation activation card
    {
      const prevN = window.Z0Native;
      const prevPerm = S.perm;
      window.__act = 0;
      try {
        window.Z0Native = Object.assign({}, prevN || {}, {
          permissionStatus: () => JSON.stringify({ notifications: true, notification_required: true, battery_exempt: true, device_secure: true, abi_supported: true, sdk: 36, fresh_for_restore: false, restore_pending: true, restore_previous_dir: "run/previous-device/restore-20260101-120000" }),
          activateRestoredSigning: function () { window.__act++; },
          exportAppBackup: function () {},
          importAppBackup: function () {},
          hasSealed: () => false,
          sealedFormat: () => "",
          deviceSecure: () => true,
        });
      } catch (e) {}
      await setState("restoredpending");
      z.openTab("settings", "backup");
      await sleep(250);
      S.perm = fetchPermStatus();
      renderView(true);
      await sleep(180);
      const bkvPending = txt("#view");
      step("TEST 22: restored-pending card shows 'Restored from backup — signing locked' with #bkActivate, disables restore and disables the backup export with the quarantine note", /Restored from backup — signing locked/.test(bkvPending) && !!q("#bkActivate") && !!q("#bkImport") && q("#bkImport").disabled === true && !!q("#bkExport") && q("#bkExport").disabled === true && /Activate the restored signing \(or reset\) before exporting a backup — the restored vote journals are still quarantined\./.test(bkvPending) && /run\/previous-device\/restore-20260101-120000/.test(bkvPending) && /only on a fresh installation \(existing wallet, used voter identity or pending restore found\)/.test(bkvPending), bkvPending.slice(0, 200));
      openImportBackupModal();
      await sleep(120);
      const impTxt = mtext();
      step("TEST 22: restore modal warns about preserved run/previous-device journals, locked signing and stopping/wiping the old device", /run\/previous-device\//.test(impTxt) && /Signing stays locked after a restore/.test(impTxt) && /Never activate signing while the old device\/installation still runs/.test(impTxt) && /wipe\/uninstall/.test(impTxt) && /Not transferred/.test(impTxt) && /LAN voter address \(run\/voter\.addr\)/.test(impTxt) && /tokens/.test(impTxt) && /P2P identity/.test(impTxt) && /at least 8 characters/.test(impTxt) && /devices/.test(impTxt) && /Recover bonds/.test(impTxt) && !/Only available while no wallet or voter key exists here/.test(impTxt), impTxt.slice(0, 220));
      closeOverlay();
      click(q("#bkActivate"));
      await until(() => /Enable signing after restore/.test(mtext()), 2500);
      const actTxt = mtext();
      step("TEST 22: activation modal explains the previous-device archive, retirement confirmation and Recover bonds", /Enable signing after restore/.test(actTxt) && /run\/previous-device\/restore-20260101-120000/.test(actTxt) && /previous device is retired/.test(actTxt) && /Recover bonds/.test(actTxt) && !!q("#bkActivateGo"), actTxt.slice(0, 180));
      click(q("#bkActivateGo"));
      const actDisabledAfterClick = !!(q("#bkActivateGo") && q("#bkActivateGo").disabled);
      await sleep(180);
      step("TEST 22: confirming the activation modal calls the stubbed Z0Native.activateRestoredSigning", window.__act === 1, String(window.__act));
      step("TEST 22: the activation button is disabled right after the first click (no double-tap prompt)", actDisabledAfterClick && window.__act === 1, String(actDisabledAfterClick));
      clearToasts();
      window.z0NativeCb("restoreActivate", true, "Previous device confirmed retired. Preserved under run/previous-device/restore-20260101-120000.");
      await sleep(250);
      step("TEST 22: restoreActivate success callback shows the confirmation toast", /Previous device confirmed retired/.test(txt("#toasts")), txt("#toasts").slice(0, 120));
      window.z0NativeCb("restoreActivate", false, "Device lock was not confirmed — signing stays locked");
      await sleep(180);
      step("TEST 22: restoreActivate failure callback shows the error toast", /Device lock was not confirmed — signing stays locked/.test(txt("#toasts")), txt("#toasts").slice(0, 120));
      // F18: a failure callback re-enables the button and keeps the activation modal open.
      clearToasts();
      click(q("#bkActivate"));
      await until(() => /Enable signing after restore/.test(mtext()), 2500);
      window.__act = 0;
      click(q("#bkActivateGo"));
      const disarmed1 = !!(q("#bkActivateGo") && q("#bkActivateGo").disabled);
      window.z0NativeCb("restoreActivate", false, "Activation failed");
      await sleep(150);
      step("TEST 22: activation failure re-enables #bkActivateGo and keeps the modal open", disarmed1 && !!q("#bkActivateGo") && q("#bkActivateGo").disabled === false && window.__act === 1 && /Activation failed/.test(txt("#toasts")), String(q("#bkActivateGo") ? q("#bkActivateGo").disabled : "missing"));
      await closeTop();
      clearToasts();
      step("TEST 22: walletState reports restorePending on a restored installation", walletState().restorePending === true);
      startDaemonFlow();
      await sleep(150);
      step("TEST 22: startDaemonFlow refuses on a restored installation with the Backup & recovery message", /Signing is locked on this restored installation/.test(txt("#toasts")) && /Backup & recovery/.test(txt("#toasts")) && !modal(), txt("#toasts").slice(0, 160));
      clearToasts();
      window.Z0Native = prevN;
      S.perm = prevPerm;
      // F16: /__reset clears the server-side restore_pending flag too (nothing leaks to later steps).
      await reset();
      await z.refreshStatus(true);
      await sleep(150);
      step("TEST 22: /__reset clears restore_pending (no stale restored-pending state leaks into later steps)", walletState().restorePending === false, String(S.status && S.status.wallet && S.status.wallet.restore_pending));
      await setState("full");
    }
    // R2 follow-up: format-aware vault wording (v1 old format vs v2 device-lock-bound) and the
    // post-unlock "save again to bind it" dialog. The Z0Native stub's sealedFormat() defaults to
    // "v2" when hasSealed() is true; window.__sealedFmt switches to "v1".
    {
      const prevN = window.Z0Native;
      const prevPerm = S.perm;
      window.__sealed = true;
      window.__sealedFmt = "v1";
      window.__sealCalls = [];
      try {
        window.Z0Native = Object.assign({}, prevN || {}, {
          hasSealed: () => !!window.__sealed,
          sealedFormat: () => (window.__sealed ? (window.__sealedFmt || "v2") : ""),
          deviceSecure: () => true,
          sealPassphrase: function (p) { window.__sealCalls.push(String(p)); },
          unsealPassphrase: function () {},
          forgetPassphrase: function () {},
        });
      } catch (e) {}
      // v1: Settings → Wallet security shows the old-format wording and saved row.
      await setState("locked");
      z.openTab("settings", "wallet");
      renderView(true);
      await sleep(240);
      const v1Card = txt("#view");
      click(nav("Wallet"));
      await sleep(380);
      const v1Wallet = txt("#view");
      step("vault v1: the old-format wording and saved row appear (Settings → Wallet security and the locked wallet page), without device-lock-binding claims", /The saved passphrase was sealed by an older version without device-lock binding\. It is upgraded to a device-lock-bound key the next time you unlock with the device lock \(or save it again\)\. Changing the screen lock does not invalidate the old save\./.test(v1Card) && /saved \(old format — not yet bound to the device lock\)/.test(v1Card) && !/sealed by the Android Keystore key bound to the device lock/.test(v1Card) && !/tap Unlock with device lock once/.test(v1Card) && /The saved passphrase was sealed by an older version without device-lock binding\./.test(v1Wallet), v1Card.slice(0, 200));
      // v1: after a manual unlock the Remember passphrase dialog asks to save again to bind it.
      S.forms["wu.pass"] = "correct-horse";
      await doUnlock();
      const v1Dlg = mtext();
      const v1Yes = q("#cfYes");
      if (v1Yes) v1Yes.click();
      await sleep(160);
      step("vault v1: after a manual unlock the Remember passphrase dialog asks to save again to bind it, and confirming calls sealPassphrase(pass)", /Remember passphrase/.test(v1Dlg) && /Your saved passphrase uses the older format without device-lock binding\. Save it again to bind it to the device lock\?/.test(v1Dlg) && !!v1Yes && window.__sealCalls.length === 1 && window.__sealCalls[0] === "correct-horse", v1Dlg.slice(0, 220));
      try { closeOverlay(); } catch (e) {}
      await sleep(460);
      // v2: current device-lock-bound wording plus the exact lock-change recovery order.
      window.__sealedFmt = "v2";
      await setState("locked");
      z.openTab("settings", "wallet");
      renderView(true);
      await sleep(240);
      const v2Card = txt("#view");
      click(nav("Wallet"));
      await sleep(380);
      S.forms["wu.pass"] = "correct-horse";
      await doUnlock();
      const v2Dlg = mtext();
      const v2Remember = /Remember passphrase/.test(v2Dlg);
      try { closeOverlay(); } catch (e) {}
      await sleep(460);
      step("vault v2: Settings → Wallet security shows the current device-lock-bound wording plus the exact lock-change recovery order, the v2 saved row, and a sealed v2 passphrase shows no Remember passphrase dialog after unlock", /sealed by the Android Keystore key bound to the device lock/.test(v2Card) && /Changing the screen lock invalidates the saved passphrase: tap Unlock with device lock once \(it reports the change and removes the unusable save\) or Forget saved passphrase, then enter the passphrase and save it again — the wallet file is unaffected\./.test(v2Card) && /saved \(sealed by the Android Keystore key bound to the device lock\)/.test(v2Card) && !/old format/.test(v2Card) && !v2Remember && window.__sealCalls.length === 1, v2Card.slice(0, 180) + " | dlg=" + v2Dlg.slice(0, 80));
      window.Z0Native = prevN;
      S.perm = prevPerm;
      await setState("full");
      await z.refreshStatus(true);
      z.openTab("settings", "backup");
      await sleep(220);
    }
    sub("Advanced");
    await sleep(250);
    const advv = txt("#view");
    step("settings/advanced: wizard reset + signing/release card; security facts moved to Access", /Setup Wizard/.test(advv) && !!anyBtn(q("#view"), "Run setup wizard") && /Signing & Release/.test(advv) && /Official release build/i.test(advv) && /production release keystore/i.test(advv) && /Test-signed \/ sideload builds/i.test(advv) && !/CSRF protection/.test(advv));
    sub("Performance");
    await sleep(300);
    const pfv = txt("#view");
    step("settings/performance: six profiles + what each changes", /Performance Profile/.test(pfv) && qa("#view .opt").length === 6 && /Automatic/.test(pfv) && /Low resource/.test(pfv) && /Dedicated 24\/7 server/.test(pfv) && /Custom/.test(pfv));
    click(qa("#view .opt").find((o) => /Low resource/.test(o.textContent)));
    await sleep(250);
    click(btn(q("#view"), "Save profile"));
    await until(() => S.perf && S.perf.profile === "low", 3000);
    step("settings/performance: profile saved via /api/perf and applied (low: 15 s, animations off)", (await hasAction("perf:low")) && S.perf.profile === "low" && perfPollSecs() === 15 && document.body.classList.contains("reduce-anim") === true);
    click(qa("#view .opt").find((o) => /Automatic/.test(o.textContent)));
    await sleep(250);
    click(btn(q("#view"), "Save profile"));
    await until(() => S.perf && S.perf.profile === "auto", 3000);
    step("settings/performance: back to Automatic applies 5 s polling and animations on", (await hasAction("perf:auto")) && perfPollSecs() === 5 && !document.body.classList.contains("reduce-anim"));
    sub("About");
    await sleep(300);
    const abv = txt("#view");
    step("settings/about: About the Developer — name, role, Made by Gabara, bio", /About the Developer|GABARA/.test(abv) && /Independent Developer & Z0 Enthusiast/.test(abv) && /Made by Gabara/.test(abv) && /independent investor and enthusiast/.test(abv) && /not affiliated with the official Z0 development team/.test(abv) && /easier on Android devices/.test(abv));
    const logo = q("#view img.about-logo");
    await until(() => logo && logo.complete && logo.naturalWidth > 100, 3000);
    step("settings/about: custom G logo loaded from local /brand/logo.jpg", !!logo && /\/brand\/logo\.jpg$/.test(logo.getAttribute("src") || "") && logo.complete && logo.naturalWidth > 100, logo ? ("natural " + logo.naturalWidth + "x" + logo.naturalHeight) : "missing");
    step("settings/about: Support my work text + optional-donation note", /Support my work/.test(abv) && /any Z0 donation is greatly appreciated/.test(abv) && /Donations are completely optional/.test(abv));
    const addrEl = q("#donAddr");
    step("settings/about: full short address shown (click-to-copy element)", !!addrEl && txt(addrEl).trim() === DONATION_ADDR && DONATION_ADDR.length === 62, (addrEl ? txt(addrEl).trim().length : 0) + "/" + DONATION_ADDR.length);
    window.__copied = null;
    try { Object.defineProperty(navigator, "clipboard", { value: { writeText: (t) => { window.__copied = t; return Promise.resolve(); } }, configurable: true }); } catch (e) {}
    click(q("#copyDonAddr"));
    await sleep(300);
    step("settings/about: Copy address copies the complete address and shows 'Address copied!'", window.__copied === DONATION_ADDR && /Address copied!/.test(txt("#toasts")), String(window.__copied || "").length + " chars");
    window.__copied = null;
    click(addrEl);
    await sleep(300);
    step("settings/about: clicking the address copies the complete address too", window.__copied === DONATION_ADDR);
    click(q("#donQrBtn"));
    await until(() => q("#donQr svg") || /Could not|failed/i.test(txt("#donQr")), 3000);
    await sleep(250);
    step("settings/about: optional donation QR modal renders a QR", /Donation QR code/.test(mtext()) && !!q("#donQr svg") && /Copy address/.test(mtext()));
    await closeTop();
    // wizard — 5-step first-time setup, re-run on an existing installation
    sub("Advanced");
    await sleep(300);
    await reset();
    click(btn(q("#view"), "Run setup wizard"));
    await until(() => modal() && /Welcome/.test(mtext()), 2500);
    wv = mtext();
    step("wizard: step 1 welcome + device compatibility (arm64 supported, RAM/storage shown)", /Step 1 of 5 · Welcome/.test(wv) && /Welcome/.test(wv) && /Device Compatibility/.test(wv) && /gabara DemoTab A11/.test(wv) && /arm64-v8a/.test(wv) && /Compatible/.test(wv) && /60 GB or more/.test(wv) && /Get started/.test(wv) && /Skip setup/.test(wv), wv.slice(0, 240));
    // rc11: background polling must not recreate the wizard overlay (flicker fix)
    const wizNode = q("#overlay .wiz-modal");
    await z.refreshStatus(true);
    await sleep(200);
    step("wizard: status refresh keeps the same wizard modal DOM node (no flicker, no animation replay, single modal)", !!wizNode && q("#overlay .wiz-modal") === wizNode && qa("#overlay .wiz-modal").length === 1 && /Step 1 of 5/.test(mtext()) && S.wizard.step === 0);
    await reset();
    click(btn(modal(), "Skip setup"));
    await until(() => q("#cfYes"), 2500);
    step("wizard: the skip confirmation opens as a dialog over the wizard", /Skip the first-time setup\?/.test(mtext()) && !q("#overlay .wiz-modal"));
    click(btn(modal(), "Continue setup"));
    await until(() => q("#overlay .wiz-modal") && /Step 1 of 5/.test(mtext()), 2500);
    step("wizard: cancelling the dialog restores the wizard at the same step (one window, nothing sent)", qa("#overlay .wiz-modal").length === 1 && S.wizard.step === 0 && S.wizard.open === true && !(await hasAction("onboarding:node-voter")));
    click(btn(modal(), "Get started"));
    await until(() => /Permissions & background settings/.test(mtext()), 2500);
    wv = mtext();
    step("wizard: step 2 permissions & background settings with automatic protections and manufacturer guide", /Step 2 of 5/.test(wv) && /Notifications/.test(wv) && /Battery optimisation exemption/.test(wv) && /Device screen lock/.test(wv) && /Foreground service/.test(wv) && /After reboot/.test(wv) && /Watchdog/.test(wv) && /Thermal protection/.test(wv) && /Low-storage protection/.test(wv) && /Background reliability — Other Android devices/.test(wv));
    click(btn(modal(), "Next"));
    await until(() => /Step 3 of 5/.test(mtext()), 2500);
    wv = mtext();
    step("wizard: step 3 wallet recognises the existing wallet and leaves it untouched", /Step 3 of 5/.test(wv) && /A wallet already exists on this device/.test(wv) && /mode: full, unlocked/.test(wv) && !anyBtn(modal(), "Create wallet"));
    click(btn(modal(), "Next"));
    await until(() => /Step 4 of 5/.test(mtext()), 2500);
    wv = mtext();
    step("wizard: step 4 dashboard security — token options, device-lock switch, forgot-token explanation", /Step 4 of 5/.test(wv) && /Dashboard security/.test(wv) && /Access token/.test(wv) && /Show token/.test(wv) && /Copy token/.test(wv) && /Regenerate token/.test(wv) && /Lock the dashboard when the device locks or the app is left/.test(wv) && /turning this switch off disables all of this/i.test(wv) && /Forgot access token\?/.test(wv) && qa("#overlay .modal .switch").length === 1);
    click(btn(modal(), "Next"));
    await until(() => /Step 5 of 5/.test(mtext()), 2500);
    wv = mtext();
    step("wizard: step 5 services — node & voter on, staking deferred, miner optional and off", /Step 5 of 5/.test(wv) && /Z0 node & finality voter/.test(wv) && /Running/.test(wv) && /Wallet, staking & automatic attestations/.test(wv) && /Set up later/.test(wv) && /Pool miner \(optional, off by default\)/.test(wv) && /Setup profile/.test(wv));
    click(btn(modal(), "Finish setup"));
    await until(() => hasAction("onboarding:node-wallet-staking"), 3000);
    step("wizard: finish saves the onboarding profile and closes", (await hasAction("onboarding:node-wallet-staking")) && !modal());
    await sleep(300);

    // ---------------------------------------------------------------- state variants
    const variants = [
      ["locked", () => /Wallet locked|Unlock wallet/.test(txt("#view")) && /Wallet locked/.test(txt("#topbar")), () => /Wallet locked|cached snapshot/.test(txt("#view"))],
      ["restricted", () => /Staking active/.test(txt("#topbar")) && /spending is locked|Automatic attestations are running/.test(txt("#view")), () => /Automatic attestations are running/.test(txt("#view")) && /Unlock to send/.test(txt("#view"))],
      ["voting-only", () => /Voting-only mode/.test(txt("#view")) && /no spending keys exist on this device/.test(txt("#view")), () => /Local chain height/.test(txt("#view")) && !/Node verified height/.test(txt("#view")) && /voting-only/.test(txt("#view"))],
      ["external", () => /Watch-only|watch-only/.test(txt("#view")) && /Import a view key/.test(txt("#view")), () => /No wallet on this device yet/.test(txt("#view")) || /Watch-only/.test(txt("#view"))],
      ["nowallet", () => /Create a new wallet/.test(txt("#view")) && /Import an existing wallet/.test(txt("#view")), () => /No wallet on this device yet/.test(txt("#view"))],
    ];
    for (const [name, check, ovCheck] of variants) {
      await setState(name);
      click(nav("Wallet"));
      await sleep(700);
      step("variant " + name + ": wallet page renders expected state", !!check(), txt("#view").slice(0, 160));
      click(nav("Overview"));
      await sleep(500);
      step("variant " + name + ": overview renders expected state without error", !!ovCheck() && txt("#view").length > 150 && !/undefined|NaN/.test(txt("#view")), txt("#view").slice(0, 180));
    }
    // empty history -> collecting state (not fake data)
    await setState("empty");
    await z.ensureHistory(true);
    click(nav("Overview"));
    await sleep(600);
    step("variant empty: charts show a collecting-data state instead of fabricated data", /Collecting storage data|Collecting system data/.test(txt("#view")) && !q("canvas[data-chart='ovStorage']"), txt("#view").slice(0, 200));
    // first-run setup on a fresh installation (voting-only, no wallet) with a stubbed native bridge
    await setState("fresh");
    await reset();
    const prevPermFresh = S.perm;
    window.Z0Native = {
      permissionStatus: () => JSON.stringify({ notifications: false, notification_required: true, battery_exempt: false, device_secure: true, abi_supported: true, sdk: 36, fresh_for_restore: true }),
      requestNotifications: () => { window.__permReq = "notif"; },
      requestBatteryExemption: () => { window.__permReq = "batt"; },
      openSecuritySettings: () => { window.__permReq = "sec"; },
      importAppBackup: () => {},
      openNodeScreen: () => { window.__nodeScreen = true; },
    };
    z.startWizard(false);
    await until(() => modal() && /Step 1 of 5/.test(mtext()), 2500);
    step("fresh: first-run setup opens automatically on a new installation", /Step 1 of 5 · Welcome/.test(mtext()) && /Get started/.test(mtext()), mtext().slice(0, 240));
    step("fresh: wizard step 1 offers restoring an existing installation while no wallet or voter is in use", /Restoring an existing installation\?/.test(mtext()) && /Restore from backup/.test(mtext()) && /Available only while this installation has no existing wallet or used voter identity; journals are kept aside until you confirm the previous device is retired/.test(mtext()), mtext().slice(-300));
    click(btn(modal(), "Get started"));
    await until(() => /Step 2 of 5/.test(mtext()), 2500);
    wv = mtext();
    step("fresh: permissions step reads the native status (notifications not allowed, battery optimised, screen lock set)", /Not allowed/.test(wv) && /Optimised/.test(wv) && /Set/.test(wv) && /Background reliability — Other Android devices/.test(wv));
    click(btn(modal(), "Allow"));
    await sleep(150);
    step("fresh: permission buttons call the native bridge", window.__permReq === "notif", window.__permReq);
    click(btn(modal(), "Next"));
    await until(() => /Step 3 of 5/.test(mtext()), 2500);
    wv = mtext();
    step("fresh: wallet step offers create, import or skip", /Create a new wallet on this device/.test(wv) && /Import an existing wallet/.test(wv) && /Skip for now — voting-only/.test(wv) && /Voting-only keeps the node and finality voter running/.test(wv));
    click(qa("#overlay .opt").find((o) => /Create a new wallet/.test(o.textContent)));
    await sleep(200);
    step("fresh: create wallet asks for a passphrase twice and refuses short ones", !!q("#wzPass") && !!q("#wzPass2") && !!q("#wizCreateBtn"), txt("#overlay .modal").slice(-200));
    click(q("#wizCreateBtn"));
    await sleep(250);
    step("fresh: create wallet validates the passphrase length", /Passphrase must be at least 8 characters/.test(txt("#toasts")));
    // rc11: polling preserves the current step and entered fields; progress is remembered without secrets
    setVal("wzPass", "correct-horse");
    setVal("wzPass2", "correct-horse");
    const wizFreshNode = q("#overlay .wiz-modal");
    await z.refreshStatus(true);
    await sleep(200);
    step("fresh: status polling keeps step 3 and the entered passphrase field (same modal, not recreated)", q("#overlay .wiz-modal") === wizFreshNode && S.wizard.step === 2 && String(S.forms["wz.pass"]) === "correct-horse" && !!q("#wzPass") && q("#wzPass").value === "correct-horse" && qa("#overlay .wiz-modal").length === 1);
    const wizCookieDecoded = decodeURIComponent((document.cookie.match(/z0wiz=([^;]*)/) || ["", ""])[1] || "");
    step("fresh: wizard progress is remembered in z0wiz without any secret (step + wallet choice only)", /"step":2/.test(wizCookieDecoded) && /"wallet":"create"/.test(wizCookieDecoded) && !/correct-horse/.test(wizCookieDecoded) && !/pass|phrase/i.test(wizCookieDecoded), wizCookieDecoded.slice(0, 160));
    click(qa("#overlay .opt").find((o) => /Import an existing wallet/.test(o.textContent)));
    await sleep(200);
    step("fresh: import wallet asks for the 24-word phrase, new passphrase and optional birthday", !!q("#wzPhrase") && !!q("#wzIpass") && !!q("#wzBirthday") && !!q("#wizImportBtn"));
    click(q("#wizImportBtn"));
    await sleep(250);
    step("fresh: import wallet validates the 24-word phrase", /recovery phrase must be 24 words/.test(txt("#toasts")));
    click(qa("#overlay .opt").find((o) => /Skip for now/.test(o.textContent)));
    await sleep(200);
    click(btn(modal(), "Next"));
    await until(() => /Step 4 of 5/.test(mtext()), 2500);
    step("fresh: dashboard security step shown", /Dashboard security/.test(mtext()) && /Access token/.test(mtext()) && /Lock the dashboard when the device locks or the app is left/.test(mtext()));
    click(btn(modal(), "Next"));
    await until(() => /Step 5 of 5/.test(mtext()), 2500);
    wv = mtext();
    step("fresh: services step — miner needs a reward address before it can start", /No reward address configured/.test(wv) && /Pool miner \(optional, off by default\)/.test(wv));
    const minerSw = qa("#overlay .modal .switch").pop();
    if (minerSw) minerSw.click();
    await sleep(200);
    wv = mtext();
    step("fresh: enabling mining without a reward address warns and keeps it stopped", /needs a reward address first — not started/.test(wv) && /Setup profile/.test(wv) && /node-mining/.test(wv));
    const minerSw2 = qa("#overlay .modal .switch").pop();
    if (minerSw2) minerSw2.click();
    await sleep(200);
    await reset();
    click(btn(modal(), "Finish setup"));
    await until(() => hasAction("onboarding:node-voter"), 3000);
    step("fresh: finish saves voting-only profile, requests no staking or miner start, closes", (await hasAction("onboarding:node-voter")) && !(await hasAction("control:miner-start")) && !(await hasAction("wallet:daemon")) && !modal());
    const wizDoneCookie = decodeURIComponent((document.cookie.match(/z0wiz=([^;]*)/) || ["", ""])[1] || "");
    step("fresh: completed setup is remembered (z0wiz done + onboarding saved) and a refresh does not reopen it", /"done":1/.test(wizDoneCookie) && !S.wizard.open && !modal() && await (async () => { await z.refreshStatus(true); await sleep(150); return !S.wizard.open && !q("#overlay .wiz-modal"); })());
    step("fresh: Storage Saver is enabled by default on a fresh install (Waiting for initial sync, switch ON, sync phase syncing)", S.status.storage_saver && S.status.storage_saver.state === "waiting" && S.status.storage_saver.switch_on === true && S.status.storage_saver.user === "auto" && S.status.storage.sync_phase === "syncing");
    await sleep(300);
    // v3.0.1: the native "Node screen" entry lives in the sidebar directly below "System" (the
    // old native top-left toolbar is gone) and calls Z0Native.openNodeScreen. The bottom bar
    // keeps its 8 items; without the native bridge (PC browser) the entry is hidden.
    z.openTab("overview");
    await sleep(150);
    const sideLinks = qa("#sideNav .side-link");
    const sideLabels = sideLinks.map((b) => b.textContent.trim());
    const iSys = sideLabels.indexOf("System");
    step("nav: Node screen entry sits in the sidebar directly below System", sideLinks.length === 9 && iSys >= 0 && sideLabels[iSys + 1] === "Node screen" && sideLabels[iSys + 2] === "Settings", sideLabels.join(" | "));
    const nodeEntry = sideLinks[iSys + 1];
    step("nav: Node screen entry uses the same side-link style as the other items", !!nodeEntry && nodeEntry.className === "side-link" && !!nodeEntry.querySelector(".lbl") && !!nodeEntry.querySelector("svg.ic"), nodeEntry ? nodeEntry.className : "missing");
    window.__nodeScreen = false;
    if (nodeEntry) nodeEntry.click();
    await sleep(120);
    step("nav: Node screen entry calls the native bridge (Z0Native.openNodeScreen)", window.__nodeScreen === true);
    step("nav: bottom navigation keeps its 8 items (no native entry on the phone bottom bar)", qa("#bottomNav .bn-item").length === 8);
    z.openTab("system", "services");
    await sleep(250);
    const nsBtn = qa("#view button").find((b) => /Open node screen/.test(b.textContent));
    window.__nodeScreen = false;
    if (nsBtn) nsBtn.click();
    await sleep(120);
    step("system/services: Open node screen button calls the native bridge (phone entry)", !!nsBtn && window.__nodeScreen === true);
    delete window.Z0Native.openNodeScreen;
    z.openTab("overview");
    await sleep(150);
    step("nav: without the native bridge entry the sidebar stays at 8 items (PC browser)", qa("#sideNav .side-link").length === 8);
    delete window.Z0Native;
    S.perm = prevPermFresh;
    await setState("full");
    click(nav("Overview"));
    await sleep(500);

    // ---------------------------------------------------------------- WP3: functionality, navigation, accessibility, mining UX, bonds
    // (F001 Back bridge, F004/F005/F033/F035/F036/F086-F088 mining, F010/F011/F012/F013/F015/F051/F053/F054, F021/F074 bonds)
    S.navStack = [];
    z.openTab("overview");
    await sleep(150);
    step("WP3 F001 back: at the top level (Overview) window.z0Back() returns false so Android may fall back to WebView history / leave", typeof window.z0Back === "function" && window.z0Back() === false);
    S.navStack = [];
    click(nav("Wallet"));
    await sleep(180);
    const wp3TabBefore = S.tab;
    const wp3Wk = window.z0Back();
    step("WP3 F001 back: Overview -> Wallet returns to Overview on Back (consumed by the page)", wp3TabBefore === "wallet" && wp3Wk === true && S.tab === "overview", "before=" + wp3TabBefore + " tab=" + S.tab + " ret=" + wp3Wk);
    S.navStack = [];
    z.openTab("settings", "wallet");
    await sleep(90);
    z.openSub("access");
    await sleep(90);
    const wp3Bk1 = window.z0Back();
    const wp3Sub1 = S.sub.settings;
    const wp3Bk2 = window.z0Back();
    const wp3Tab2 = S.tab;
    const wp3Bk3 = window.z0Back();
    step("WP3 F001 back: a sub-page returns to its tab's default sub, then the tab to Overview, then Back is not consumed", wp3Bk1 === true && wp3Sub1 === "wallet" && wp3Bk2 === true && wp3Tab2 === "overview" && wp3Bk3 === false, JSON.stringify({ wp3Bk1, wp3Sub1, wp3Bk2, wp3Tab2, wp3Bk3 }));
    let wp3DlgResult = null;
    const wp3Dlg = confirmDlg({ title: "Back probe", body: "Close me with Back" }).then((v) => { wp3DlgResult = v; });
    await sleep(140);
    const wp3HadDlg = !!q("#overlay .modal");
    const wp3BkDlg = window.z0Back();
    await sleep(90);
    await wp3Dlg;
    step("WP3 F001 back: an open dialog is closed by Back (same as Cancel: overlay cleared, confirm resolves false)", wp3HadDlg && wp3BkDlg === true && !q("#overlay .modal") && !q("#overlay .overlay") && wp3DlgResult === false, JSON.stringify({ wp3HadDlg, wp3BkDlg, r: wp3DlgResult }));
    S.wizard.open = true;
    S.wizard.step = 2;
    renderWizard();
    await sleep(140);
    const wp3Wb1 = window.z0Back();
    const wp3Wst1 = S.wizard.step;
    const wp3Wb2 = window.z0Back();
    const wp3Wst2 = S.wizard.step;
    const wp3Wb3 = window.z0Back();
    const wp3Wopen = S.wizard.open && !!q("#overlay .wiz-modal");
    step("WP3 F001 back: the wizard steps back on Back (step 3 -> 2 -> 1) and Back at step 1 keeps the wizard open (never exits the app)", wp3Wb1 === true && wp3Wst1 === 1 && wp3Wb2 === true && wp3Wst2 === 0 && wp3Wb3 === true && wp3Wopen, JSON.stringify({ wp3Wb1, wp3Wst1, wp3Wb2, wp3Wst2, wp3Wb3, wp3Wopen }));
    closeWizard();
    S.wizard.open = false;
    await sleep(100);

    // (2) F013 wizard step 1 wording; F012 step 4 controls update the wizard; F015 semantic radio cards.
    await setState("full");
    z.stopPolling();
    z.startWizard(true);
    await sleep(260);
    const wp3W1 = txt("#overlay .wiz-modal");
    step("WP3 F013: wizard step 1 fresh-install wording = one-day 2,880-block profile by default, seven-day 20,160 opt-in in Storage retention profiles", /one-day profile \(2,880 blocks, about one day/.test(wp3W1) && /seven-day profile \(20,160 blocks\)/.test(wp3W1) && /Storage retention profiles/.test(wp3W1) && !/older proofs beyond 20,160 blocks may be pruned/.test(wp3W1), wp3W1.slice(0, 180));
    await setState("nowallet");
    z.stopPolling();
    S.wizard.step = 2;
    renderWizard();
    await sleep(220);
    const wp3WOpts = qa("#overlay .wiz-modal .opt");
    step("WP3 F015: wizard wallet-choice cards are semantic radio buttons with aria-checked (one checked)", wp3WOpts.length === 3 && wp3WOpts.every((b) => b.tagName === "BUTTON" && b.getAttribute("role") === "radio" && (b.getAttribute("aria-checked") === "true" || b.getAttribute("aria-checked") === "false")) && wp3WOpts.filter((b) => b.getAttribute("aria-checked") === "true").length === 1, wp3WOpts.map((b) => b.tagName + ":" + b.getAttribute("aria-checked")).join(","));
    const wp3WCreate = wp3WOpts.find((b) => /Create a new wallet/.test(txt(b)));
    const wp3SkipOpt = wp3WOpts.find((b) => /Skip for now/.test(txt(b)));
    if (wp3SkipOpt) wp3SkipOpt.click();
    await sleep(120);
    const wp3SkipChecked = qa("#overlay .wiz-modal .opt").find((b) => /Skip for now/.test(txt(b)));
    if (wp3WCreate) qa("#overlay .wiz-modal .opt").find((b) => /Create a new wallet/.test(txt(b))).click();
    await sleep(120);
    step("WP3 F015: activating a wallet-choice radio button (click = keyboard activation of a real button) moves aria-checked and shows the choice's form", !!wp3SkipChecked && wp3SkipChecked.getAttribute("aria-checked") === "true" && qa("#overlay .wiz-modal .opt").find((b) => /Create a new wallet/.test(txt(b))).getAttribute("aria-checked") === "true" && !!q("#wizCreateBtn"), "");
    S.wizard.step = 3;
    renderWizard();
    await sleep(220);
    const wp3TokBefore = txt("#overlay .wiz-modal .token-box .a");
    click(q("#tokShow"));
    await sleep(400);
    const wp3TokAfter = txt("#overlay .wiz-modal .token-box .a");
    step("WP3 F012: wizard step 4 'Show token' reveals the 64-hex token inside the wizard overlay itself", /^•/.test(wp3TokBefore.replace(/\s/g, "")) && /^[0-9a-f]{64}$/.test(wp3TokAfter) && /Hide token/.test(txt(q("#overlay .wiz-modal #tokShow"))), wp3TokAfter.slice(0, 10) + "... (" + wp3TokAfter.length + ")");
    const wp3LockSw0 = q("#overlay .wiz-modal .switch");
    const wp3Lock0 = wp3LockSw0 ? wp3LockSw0.getAttribute("aria-checked") : null;
    if (wp3LockSw0) wp3LockSw0.click();
    await sleep(400);
    const wp3LockSw1 = q("#overlay .wiz-modal .switch");
    const wp3Lock1 = wp3LockSw1 ? wp3LockSw1.getAttribute("aria-checked") : null;
    if (wp3LockSw1) wp3LockSw1.click();
    await sleep(400);
    const wp3LockSw2 = q("#overlay .wiz-modal .switch");
    const wp3Lock2 = wp3LockSw2 ? wp3LockSw2.getAttribute("aria-checked") : null;
    const wp3LockActs = await actions();
    step("WP3 F012: the device-lock switch updates the wizard overlay and toggles both ways (true -> false -> true; POST app-lock off then on)", wp3Lock0 === "true" && wp3Lock1 === "false" && wp3Lock2 === "true" && wp3LockActs.includes("applock:off") && wp3LockActs.includes("applock:on") && !!wp3LockSw2 && wp3LockSw2.classList.contains("on"), JSON.stringify({ wp3Lock0, wp3Lock1, wp3Lock2 }));
    closeWizard();
    S.wizard.open = false;
    await sleep(120);
    await setState("full");
    z.stopPolling();

    // (3) F010 in-app session links; F015 settings cards/targets/aria; F054 Advanced release text.
    const wp3PrevNative = window.Z0Native;
    window.Z0Native = { setSensitiveScreen: function () {}, openNodeScreen: function () {} };
    z.openTab("settings", "access");
    await sleep(300);
    const wp3AcvIn = txt("#view");
    step("WP3 F010: in the app Settings -> Access & security hides Log out and the classic dashboard link and explains the kept device session", !q('#view a[href="/logout"]') && !q('#view a[href="/classic"]') && !!q("#view [data-inapp-session]") && /You stay signed in on this device/.test(wp3AcvIn) && !/Log out/.test(wp3AcvIn), wp3AcvIn.length + " chars");
    window.Z0Native = wp3PrevNative;
    z.openTab("settings", "access");
    await sleep(300);
    step("WP3 F010: in a desktop browser the classic dashboard and Log out links stay available", !!q('#view a[href="/logout"]') && !!q('#view a[href="/classic"]') && !q("#view [data-inapp-session]"), "");
    z.openTab("settings", "wallet");
    await sleep(260);
    const wp3ModeOpts = qa("#view .opt");
    step("WP3 F015: Settings -> Wallet security mode cards are semantic radio buttons with aria-checked matching the current mode", wp3ModeOpts.length === 3 && wp3ModeOpts.every((b) => b.tagName === "BUTTON" && b.getAttribute("role") === "radio" && (b.getAttribute("aria-checked") === "true") === b.classList.contains("on")) && wp3ModeOpts.filter((b) => b.getAttribute("aria-checked") === "true").length === 1, wp3ModeOpts.map((b) => b.tagName + ":" + b.getAttribute("aria-checked")).join(","));
    z.openTab("settings", "performance");
    await sleep(260);
    const wp3PerfOpts = qa("#view .opt");
    step("WP3 F015: Performance profile cards are semantic radio buttons with aria-checked matching the active choice", wp3PerfOpts.length >= 5 && wp3PerfOpts.every((b) => b.tagName === "BUTTON" && b.getAttribute("role") === "radio" && (b.getAttribute("aria-checked") === "true") === b.classList.contains("on")), wp3PerfOpts.length + " cards");
    z.openTab("settings", "advanced");
    await sleep(260);
    const wp3Adv = txt("#view");
    step("WP3 F054: Settings -> Advanced names the official release APK with the current app version (no stale 'v2.2.0 APK')", /the official release APK \(app 3\.2\.0 \(36\)\) is non-debuggable/.test(wp3Adv) && !/v2\.2\.0 APK/.test(wp3Adv), "");
    const wp3H = (el) => (el ? Math.round(el.getBoundingClientRect().height) : 0);
    const wp3SubBtn = q("#view .subtab");
    const wp3LinkBtn = q("#view .link-btn");
    const wp3TopIcon = q("#topbar .icon-btn");
    // The topbar's own status chip is display:none at the 1440 px harness width (it shows in
    // the narrow layout), so measure a `.status-chip` button probe here; the real wallet
    // page-head status-chip button is measured on the Wallet tab below.
    const wp3ChipProbe = document.createElement("button");
    wp3ChipProbe.className = "status-chip";
    wp3ChipProbe.innerHTML = "<span>chip</span>";
    document.body.appendChild(wp3ChipProbe);
    const wp3ChipProbeH = wp3H(wp3ChipProbe);
    document.body.removeChild(wp3ChipProbe);
    const wp3ChkProbe = document.createElement("label");
    wp3ChkProbe.className = "check";
    wp3ChkProbe.innerHTML = '<input type="checkbox">x';
    document.body.appendChild(wp3ChkProbe);
    const wp3ChkProbeH = wp3H(wp3ChkProbe);
    document.body.removeChild(wp3ChkProbe);
    const wp3BnCur = q('#bottomNav .bn-item[aria-current="page"]');
    step("WP3 F015: sub-tabs, link buttons, the topbar icon button, a status-chip button and a .check label are >= 40 px tall and the active bottom-nav item carries aria-current=page", wp3H(wp3SubBtn) >= 40 && wp3H(wp3TopIcon) >= 40 && wp3ChipProbeH >= 40 && wp3ChkProbeH >= 40 && !!wp3BnCur && /Settings/.test(txt(wp3BnCur)) && (!wp3LinkBtn || wp3H(wp3LinkBtn) >= 40), JSON.stringify({ sub: wp3H(wp3SubBtn), link: wp3H(wp3LinkBtn), top: wp3H(wp3TopIcon), chip: wp3ChipProbeH, check: wp3ChkProbeH, cur: wp3BnCur ? txt(wp3BnCur) : "" }));
    z.openTab("settings", "alerts");
    await sleep(240);
    const wp3Sw = q("#view .switch");
    let wp3SwHit = false;
    if (wp3Sw) {
      const r = wp3Sw.getBoundingClientRect();
      const hit = document.elementFromPoint(r.left + r.width / 2, r.top - 4);
      wp3SwHit = hit === wp3Sw || (!!hit && wp3Sw.contains(hit));
    }
    step("WP3 F015: switches have an enlarged invisible hit area (a point 4 px above the 24 px track still hits the switch)", !!wp3Sw && wp3SwHit, "");

    // (4) F011 More menu unclipped; F015 wallet icon buttons; F051 contrast; F053 circle icon.
    z.openTab("wallet");
    await until(() => q("#view .addr-chip .icon-mini"), 4000);
    await sleep(200);
    const wp3MoreBtn = q("#view .qa-more > button");
    if (wp3MoreBtn) wp3MoreBtn.click();
    await sleep(180);
    const wp3Menu = q("#moreMenu");
    const wp3MenuBtns = wp3Menu ? Array.from(wp3Menu.querySelectorAll("button")) : [];
    const wp3Hero = q("#view .hero");
    const wp3HeroOv = wp3Hero ? getComputedStyle(wp3Hero).overflow : "";
    let wp3MenuOk = !!wp3Menu && !wp3Menu.classList.contains("hidden") && wp3MenuBtns.length === 7;
    const wp3MenuInfo = [];
    if (wp3MenuOk) {
      let clippedBy = "";
      for (let a = wp3Menu.parentElement; a && a !== document.body; a = a.parentElement) {
        const cs = getComputedStyle(a);
        if (cs.overflow === "hidden" || cs.overflowY === "hidden" || cs.overflow === "clip") { clippedBy = String(a.className || a.tagName); break; }
      }
      if (clippedBy) { wp3MenuOk = false; wp3MenuInfo.push("clipped by " + clippedBy); }
      for (const b of wp3MenuBtns) {
        const r = b.getBoundingClientRect();
        const cx = r.left + r.width / 2, cy = r.top + r.height / 2;
        const hit = document.elementFromPoint(cx, cy);
        const inside = r.width > 0 && r.height > 0 && r.top >= 0 && r.left >= 0 && r.bottom <= window.innerHeight && r.right <= window.innerWidth;
        const hitOk = !!hit && (hit === b || b.contains(hit));
        if (!inside || !hitOk) { wp3MenuOk = false; wp3MenuInfo.push(txt(b).slice(0, 16) + ":in=" + inside + ",hit=" + hitOk + ",top=" + Math.round(r.top)); }
      }
      wp3MenuInfo.push("heroOverflow=" + wp3HeroOv + ",vw=" + window.innerWidth + ",menuTop=" + Math.round(wp3Menu.getBoundingClientRect().top) + ",heroTop=" + Math.round(wp3Hero ? wp3Hero.getBoundingClientRect().top : -1));
    }
    step("WP3 F011: the Wallet More menu opens unclipped (hero overflow visible) and all 7 items are inside the viewport and hit-testable", wp3MenuOk && wp3HeroOv === "visible", wp3MenuInfo.join(" | "));
    const wp3MenuBk = window.z0Back();
    step("WP3 F001 back: an open More menu closes on Back before any navigation", wp3MenuBk === true && !!wp3Menu && wp3Menu.classList.contains("hidden"), "");
    const wp3Mini = q("#view .addr-chip .icon-mini");
    const wp3MiniR = wp3Mini ? wp3Mini.getBoundingClientRect() : null;
    const wp3MiniAll = qa("#view .icon-mini");
    step("WP3 F015: copy icon buttons are >= 40 px and every icon-only button carries an aria-label", !!wp3MiniR && wp3MiniR.width >= 40 && wp3MiniR.height >= 40 && wp3MiniAll.length > 0 && wp3MiniAll.every((b) => (b.getAttribute("aria-label") || "").length > 0), wp3MiniR ? Math.round(wp3MiniR.width) + "x" + Math.round(wp3MiniR.height) : "no icon-mini");
    const wp3Sm = qa("#view .btn-sm").map((b) => Math.round(b.getBoundingClientRect().height));
    const wp3WalChipBtn = q("#view .page-head button.status-chip");
    step("WP3 F015: wallet small buttons (QR etc.) and the wallet status-chip dropdown button are >= 40 px tall", wp3Sm.length > 0 && wp3Sm.every((h) => h >= 40) && !!wp3WalChipBtn && wp3H(wp3WalChipBtn) >= 40, JSON.stringify({ sm: wp3Sm, chip: wp3H(wp3WalChipBtn) }));
    // F051: WCAG AA contrast for the --dim / .ok token pairs in both themes.
    const wp3Hex = (h) => { h = String(h || "").trim(); if (h[0] !== "#") return null; if (h.length === 4) h = "#" + h[1] + h[1] + h[2] + h[2] + h[3] + h[3]; return [parseInt(h.slice(1, 3), 16), parseInt(h.slice(3, 5), 16), parseInt(h.slice(5, 7), 16)]; };
    const wp3Lum = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); }; return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]); };
    const wp3Cr = (a, b) => { const la = wp3Lum(wp3Hex(a)), lb = wp3Lum(wp3Hex(b)); const hi = Math.max(la, lb), lo = Math.min(la, lb); return (hi + 0.05) / (lo + 0.05); };
    const wp3Tok = (n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim();
    const wp3PrevTheme = S.prefs.theme;
    S.prefs.theme = "dark"; applyTheme();
    const wp3DarkPairs = [["dim/bg", wp3Cr(wp3Tok("--dim"), wp3Tok("--bg"))], ["dim/surface", wp3Cr(wp3Tok("--dim"), wp3Tok("--surface"))], ["dim/surface-2", wp3Cr(wp3Tok("--dim"), wp3Tok("--surface-2"))], ["dim/surface-3", wp3Cr(wp3Tok("--dim"), wp3Tok("--surface-3"))]];
    S.prefs.theme = "light"; applyTheme();
    const wp3LightPairs = [["light dim/surface", wp3Cr(wp3Tok("--dim"), wp3Tok("--surface"))], ["light dim/bg", wp3Cr(wp3Tok("--dim"), wp3Tok("--bg"))], ["light dim/surface-2", wp3Cr(wp3Tok("--dim"), wp3Tok("--surface-2"))], ["light deep-emerald/surface", wp3Cr(wp3Tok("--emerald-deep"), wp3Tok("--surface"))]];
    const wp3OkProbe = document.createElement("span"); wp3OkProbe.className = "ok"; wp3OkProbe.textContent = "ok"; document.body.appendChild(wp3OkProbe);
    const wp3OkColor = getComputedStyle(wp3OkProbe).color;
    document.body.removeChild(wp3OkProbe);
    const wp3OkM = wp3OkColor.match(/rgb\((\d+),\s*(\d+),\s*(\d+)\)/);
    const wp3OkHex = wp3OkM ? "#" + [1, 2, 3].map((i) => Number(wp3OkM[i]).toString(16).padStart(2, "0")).join("") : "";
    const wp3OkCr = wp3OkHex ? wp3Cr(wp3OkHex, wp3Tok("--surface")) : 0;
    // WP3 review fix (F051): every status colour used on TEXT must meet AA in BOTH themes —
    // probe the real classes over their real backgrounds (.op-stage.done/.bad and the saver
    // metrics sit on --surface-2; status chips, .chip.on and .ok/.bad/.warn/.blue on --surface;
    // tinted backgrounds are composited over the surface beneath them).
    const wp3Rgb = (s) => {
      const m = String(s || "").match(/rgba?\(([^)]+)\)/);
      if (!m) return null;
      const p = m[1].split(",").map((x) => Number(x.trim()));
      return { r: p[0], g: p[1], b: p[2], a: p.length > 3 ? p[3] : 1 };
    };
    const wp3BlendRgb = (fg, bg) => ({ r: fg.r * fg.a + bg.r * (1 - fg.a), g: fg.g * fg.a + bg.g * (1 - fg.a), b: fg.b * fg.a + bg.b * (1 - fg.a), a: 1 });
    const wp3CrRgb = (a, b) => { const la = wp3Lum([a.r, a.g, a.b]), lb = wp3Lum([b.r, b.g, b.b]); const hi = Math.max(la, lb), lo = Math.min(la, lb); return (hi + 0.05) / (lo + 0.05); };
    const wp3VarRgb = (name) => { const d = document.createElement("div"); d.style.background = "var(" + name + ")"; document.body.appendChild(d); const c = wp3Rgb(getComputedStyle(d).backgroundColor); document.body.removeChild(d); return c; };
    const wp3ProbeHost = document.createElement("div");
    document.body.appendChild(wp3ProbeHost);
    const wp3StatusCr = (theme, cls, inner, baseVar) => {
      S.prefs.theme = theme; applyTheme();
      const el = document.createElement("div");
      el.className = cls;
      wp3ProbeHost.appendChild(el);
      let target = el;
      if (inner) { const c = document.createElement("span"); c.className = inner; el.appendChild(c); target = c; }
      const col = wp3Rgb(getComputedStyle(target).color);
      const under = wp3VarRgb(baseVar || "--surface");
      const b = wp3Rgb(getComputedStyle(el).backgroundColor);
      const base = b && b.a >= 0.999 ? b : (b && b.a > 0 ? wp3BlendRgb(b, under) : under);
      const r = wp3CrRgb(col, base);
      wp3ProbeHost.removeChild(el);
      return r;
    };
    const wp3StatusProbes = [
      ["op-stage.done", "op-stage done", "", "--surface-2"],
      ["op-stage.bad", "op-stage bad", "", "--surface-2"],
      ["saver-metric.ok .sv", "saver-metric ok", "sv", "--surface-2"],
      ["saver-metric.warn .sv", "saver-metric warn", "sv", "--surface-2"],
      ["saver-metric.bad .sv", "saver-metric bad", "sv", "--surface-2"],
      ["saver-metric.info .sv", "saver-metric info", "sv", "--surface-2"],
      ["status-chip.warn", "status-chip warn", "", "--surface"],
      ["status-chip.bad", "status-chip bad", "", "--surface"],
      ["status-chip.blue", "status-chip blue", "", "--surface"],
      ["chip.on", "chip on", "", "--surface"],
      [".ok", "ok", "", "--surface"],
      [".bad", "bad", "", "--surface"],
      [".warn", "warn", "", "--surface"],
      [".blue", "blue", "", "--surface"],
    ];
    const wp3StatusRes = [];
    for (const th of ["dark", "light"]) for (const p of wp3StatusProbes) wp3StatusRes.push([th + " " + p[0], wp3StatusCr(th, p[1], p[2], p[3])]);
    document.body.removeChild(wp3ProbeHost);
    S.prefs.theme = "light"; applyTheme();
    const wp3PairsAll = wp3DarkPairs.concat(wp3LightPairs);
    step("WP3 F051: WCAG AA contrast (>= 4.5:1) for --dim on every surface in dark and light themes; light-theme .ok resolves to the deep emerald (#065f46); every status text colour (op stages, saver metrics, status chips, .chip.on, .ok/.bad/.warn/.blue) meets AA in both themes", wp3PairsAll.every((p) => p[1] >= 4.5) && wp3OkCr >= 4.5 && wp3OkColor.replace(/\s/g, "") === "rgb(6,95,70)" && wp3StatusRes.every((p) => p[1] >= 4.5), wp3PairsAll.map((p) => p[0] + "=" + p[1].toFixed(2)).join(" ") + " lightOk=" + wp3OkColor + "=" + wp3OkCr.toFixed(2) + " status=" + wp3StatusRes.map((p) => p[0] + "=" + p[1].toFixed(2)).join(" "));
    S.prefs.theme = wp3PrevTheme; applyTheme();
    const wp3ChipsHtml = (typeof opStageChips === "function") ? opStageChips("proving") : "";
    const wp3ChipUses = (wp3ChipsHtml.match(/href="#([^"]+)"/g) || []).map((x) => x.slice(7, -1));
    step("WP3 F053: pending wallet-operation stage chips render the i-circle glyph and every chip icon resolves in the sprite", wp3ChipUses.length >= 2 && wp3ChipUses.indexOf("i-circle") >= 0 && wp3ChipUses.every((id) => !!document.getElementById(id)), wp3ChipUses.join(",") + " symbols=" + qa("svg symbol").length);

    // (5) WP3 mining: one-shot want (F004), pending-restart config (F005), validation (F033/F087),
    // thermal card (F035), hashrate freshness/chart (F036), wording (F086), effective workers (F088).
    await setState("mining", "&minerpaused=charging");
    z.stopPolling();
    z.openTab("mining");
    await sleep(320);
    let wp3Mv = txt("#view");
    const wp3StopPaused = qa("#view button").find((b) => /Stop miner/.test(b.textContent));
    const wp3StartPaused = qa("#view button").find((b) => /Start miner/.test(b.textContent));
    step("WP3 F004: enabled + paused (want=true, running=false) — Stop miner is enabled to cancel the enable request; Start stays available for a manual retry", !!wp3StopPaused && wp3StopPaused.disabled === false && !!wp3StartPaused && !/Mining is stopped\./.test(wp3Mv) && /Mining is enabled — paused \(not charging\)/.test(wp3Mv), JSON.stringify({ stop: wp3StopPaused ? wp3StopPaused.disabled : null, start: wp3StartPaused ? wp3StartPaused.disabled : null }));
    const wp3Tp = qa("#view .stats .stat").find((c) => /Thermal Protection/.test(txt(c)));
    step("WP3 F035: Thermal Protection says Paused (not charging) with the service's detail and effective limit (never 'OK' while paused)", !!wp3Tp && /Paused \(not charging\)/.test(txt(wp3Tp)) && /not charging \(charging-only mining\)/.test(txt(wp3Tp)) && /effective limit 40 °C/.test(txt(wp3Tp)) && !/Thermal Protection\s*OK/.test(txt(wp3Tp)), wp3Tp ? txt(wp3Tp) : "no card");
    await reset();
    if (wp3StopPaused) wp3StopPaused.click();
    await until(() => q("#cfYes"), 2500);
    const wp3StopDlg = mtext();
    await confirmYes();
    await until(() => hasAction("control:miner-stop"), 3000);
    step("WP3 F004: Stop miner on a paused miner confirms ('will not restart by itself') and sends control:miner-stop", /will not restart by itself/.test(wp3StopDlg) && (await hasAction("control:miner-stop")), wp3StopDlg.slice(0, 120));
    await setState("mining", "&minerwaiting=1");
    z.stopPolling();
    await sleep(300);
    const wp3Wait = q("#view [data-miner-paused]");
    const wp3StopWait = qa("#view button").find((b) => /Stop miner/.test(b.textContent));
    step("WP3 F004: enabled but waiting to start (want=true, paused=false, no telemetry yet) shows 'Mining is enabled — waiting to start.' and keeps Stop miner enabled", !!wp3Wait && /Mining is enabled — waiting to start\./.test(txt(wp3Wait)) && /waiting for the first battery\/thermal sample/.test(txt(wp3Wait)) && !!wp3StopWait && wp3StopWait.disabled === false, wp3Wait ? txt(wp3Wait) : "no banner");
    await setState("mining");
    z.stopPolling();
    await sleep(300);
    wp3Mv = txt("#view");
    const wp3RunStop = qa("#view button").find((b) => /Stop miner/.test(b.textContent));
    const wp3RunStart = qa("#view button").find((b) => /Start miner/.test(b.textContent));
    step("WP3 F004/F086: running miner — Stop enabled, Start disabled, and the truthful wording about shared CPU and the ~30 s guard sampling (no 'always take priority')", !!wp3RunStop && wp3RunStop.disabled === false && !!wp3RunStart && wp3RunStart.disabled === true && /Mining shares the tablet's CPU with the node, voter and dashboard/.test(wp3Mv) && /sampled every 30 s/.test(wp3Mv) && /up to about 30 s to react/.test(wp3Mv) && !/always take priority/.test(wp3Mv), "stop=" + (wp3RunStop ? wp3RunStop.disabled : "?") + " start=" + (wp3RunStart ? wp3RunStart.disabled : "?"));
    step("WP3 F035: config form states the 30–45 °C range and 45 °C hard ceiling; the limit row shows the effective limit; F036 live hashrate labelled live log (last 60 s)", /30–45; hard ceiling 45 °C/.test(wp3Mv) && /40 °C effective \(hard ceiling 45 °C\)/.test(wp3Mv) && /0\.42 MH\/s/.test(wp3Mv) && /reported by z0-miner \(live log, last 60 s\)/.test(wp3Mv), "");
    await reset();
    setVal("mc.site", "http://pool.example");
    click(btn(q("#view"), "Save configuration"));
    for (let i = 0; i < 60 && !/must start with https:\/\//.test(txt("#toasts")); i++) await sleep(50);
    const wp3HttpToast = txt("#toasts");
    step("WP3 F087: saving an http:// pool site is refused with the https-only message and nothing is stored", /must start with https:\/\/ — http:\/\/ is not accepted/.test(wp3HttpToast) && (await hasAction("miner_config:rejected")) && !(await actions()).includes("miner_config"), wp3HttpToast.slice(0, 140));
    await reset();
    setVal("mc.site", "https://pool.z0.network");
    setVal("mc.addr", "hello");
    click(btn(q("#view"), "Save configuration"));
    for (let i = 0; i < 60 && !/not a complete z0 mainnet address/.test(txt("#toasts")); i++) await sleep(50);
    const wp3AddrToast = txt("#toasts");
    step("WP3 F033: saving an invalid reward address ('hello') is refused with a clear message and nothing is stored", /not a complete z0 mainnet address/.test(wp3AddrToast) && (await hasAction("miner_config:rejected")) && !(await actions()).includes("miner_config"), wp3AddrToast.slice(0, 140));
    // WP3 review fix (F033): the wallet's Receive QR carries the address in UPPER case (QR
    // alphanumeric mode); z0-miner's "z01" prefix check is case-sensitive, so the save is
    // accepted and the config is stored in canonical lower case (mirrored by the fixture).
    await reset();
    await setState("mining");
    z.stopPolling();
    await sleep(260);
    const wp3AddrLower = String((S.status.miner.config || S.status.miner.active || {}).address || "");
    setVal("mc.site", "https://pool.z0.network");
    setVal("mc.addr", wp3AddrLower.toUpperCase());
    click(btn(q("#view"), "Save configuration"));
    for (let i = 0; i < 60 && !(await actions()).some((x) => x === "miner_config" || x === "miner_config:rejected"); i++) await sleep(50);
    const wp3UpperActs = await actions();
    const wp3CfgStored = await api("/api/miner/config");
    // The fixture records `miner_config` server-side before the client finishes refreshStatus() and
    // shows its toast; poll for the toast text instead of checking once and racing the render.
    const wp3UpperToastOk = await until(() => /Miner configuration saved/.test(txt("#toasts")), 3000);
    const wp3UpperToast = txt("#toasts");
    step("WP3 F033 fix: an all-upper reward address (Receive QR form) is accepted and stored in canonical lower case (z0-miner's z01 prefix check is case-sensitive)", /^z01/.test(wp3AddrLower) && wp3AddrLower === wp3AddrLower.toLowerCase() && wp3UpperActs.includes("miner_config") && !wp3UpperActs.includes("miner_config:rejected") && wp3CfgStored.address === wp3AddrLower && wp3UpperToastOk, JSON.stringify({ sent: wp3AddrLower.toUpperCase().slice(0, 8), stored: String(wp3CfgStored.address || "").slice(0, 8), len: String(wp3CfgStored.address || "").length, acts: wp3UpperActs, toast: wp3UpperToast.slice(0, 120) }));
    await reset();
    setVal("mc.addr", String((S.status.miner.active || S.status.miner.config || {}).address || ""));
    setVal("mc.workers", "2");
    click(btn(q("#view"), "Save configuration"));
    await until(() => hasAction("miner_config"), 3000);
    await sleep(500);
    const wp3PendBanner = q("#view [data-miner-pending]");
    const wp3PendToast = txt("#toasts");
    step("WP3 F005: saving CPU workers while running does not restart silently — the toast says press Restart, a pending banner appears and no control:miner-restart is sent", /press Restart on the Mining page to apply/.test(wp3PendToast) && !!wp3PendBanner && /Saved miner settings are pending — press Restart to apply them/.test(txt(wp3PendBanner)) && (await hasAction("miner_config")) && !(await hasAction("control:miner-restart")), wp3PendToast.slice(0, 140));
    const wp3RestartBtn = qa("#view button").find((b) => /^Restart/.test(txt(b)));
    step("WP3 F005: the pending state marks the saved value on the CPU workers row, keeps the active address shown and offers 'Restart to apply'", /saved: 2 \(pending restart\)/.test(txt("#view")) && !!wp3RestartBtn && /Restart to apply/.test(txt(wp3RestartBtn)) && !!q("#view .card .chip.warn"), wp3RestartBtn ? txt(wp3RestartBtn) : "no restart button");
    await setState("mining", "&minerpending=1");
    z.stopPolling();
    await sleep(320);
    wp3Mv = txt("#view");
    const wp3Pend2 = q("#view [data-miner-pending]");
    step("WP3 F005/F088: pending fixture — saved config (tab-b22, 8 threads) is marked pending while the active args (tab-a11) stay shown; Restart to apply", !!wp3Pend2 && /saved: tab-b22 \(pending restart\)/.test(wp3Mv) && /tab-a11/.test(wp3Mv) && /Restart to apply/.test(wp3Mv), wp3Pend2 ? txt(wp3Pend2).slice(0, 120) : "no banner");
    step("WP3 F088: effective CPU workers show the Performance profile cap (1 thread, capped by profile low, from 8 configured) and the pending saved value", /1 thread\(s\) · capped to 1 by performance profile low \(configured 8\)/.test(wp3Mv) && /saved: 8 \(pending restart\)/.test(wp3Mv), "");
    z.openTab("settings", "mining");
    await sleep(240);
    const wp3Smv = txt("#view");
    step("WP3 F005/F088 settings/mining: pending banner, effective workers with the profile cap, enabled+running state, off-by-default explanation", /Mining Settings/.test(wp3Smv) && /Saved settings are pending/.test(wp3Smv) && /1 effective — capped by performance profile low from 8 configured/.test(wp3Smv) && /mining is enabled \(run\/miner.want\) · running/.test(wp3Smv) && !!q("#view [data-miner-pending]") && !/never starts automatically/.test(wp3Smv), "");
    await setState("full", "&minerlastrun=1");
    z.stopPolling();
    z.openTab("mining");
    await sleep(300);
    wp3Mv = txt("#view");
    const wp3Cards = qa("#view .stats .stat");
    const wp3CHr = wp3Cards.find((c) => /Hashrate/.test(txt(c)));
    const wp3CSh = wp3Cards.find((c) => /Shares/.test(txt(c)));
    const wp3CBlk = wp3Cards.find((c) => /z0 Blocks Found/.test(txt(c)));
    const wp3CTp = wp3Cards.find((c) => /Thermal Protection/.test(txt(c)));
    const wp3StopOff = qa("#view button").find((b) => /Stop miner/.test(b.textContent));
    step("WP3 F036: stopped miner (last run) — Hashrate is “—” (last run only), Shares/z0 Blocks carry the 'last run' label, Thermal Protection says Not mining (not paused), Stop miner is disabled", !!wp3CHr && /—/.test(txt(wp3CHr)) && /last run only/.test(txt(wp3CHr)) && !!wp3CSh && /124 accepted/.test(txt(wp3CSh)) && /last run/.test(txt(wp3CSh)) && !!wp3CBlk && /last run/.test(txt(wp3CBlk)) && !!wp3CTp && /Not mining/.test(txt(wp3CTp)) && /miner stopped/.test(txt(wp3CTp)) && !!wp3StopOff && wp3StopOff.disabled === true && /Mining is stopped\./.test(wp3Mv) && /hard ceiling 45 °C/.test(wp3Mv), (wp3CHr ? txt(wp3CHr) : "") + " | " + (wp3CSh ? txt(wp3CSh) : ""));
    await setState("full", "&minerlastrun=1&notel=1");
    z.stopPolling();
    await sleep(280);
    const wp3CTp2 = qa("#view .stats .stat").find((c) => /Thermal Protection/.test(txt(c)));
    step("WP3 F035: missing thermal/battery telemetry shows '—' instead of 0 °C", !!wp3CTp2 && /thermal — · battery —/.test(txt(wp3CTp2)) && !/battery 0(\.0)? °C/.test(txt(wp3CTp2)), wp3CTp2 ? txt(wp3CTp2) : "no card");
    await setState("mining", "&minerlow=1&minerhist=mixed");
    z.stopPolling();
    await z.ensureHistory(true);
    await sleep(220);
    z.openTab("mining");
    await sleep(320);
    const wp3CHrLow = qa("#view .stats .stat").find((c) => /Hashrate/.test(txt(c)));
    const wp3Sp = S.charts.mineHash && S.charts.mineHash.spec;
    const wp3Ser = wp3Sp && wp3Sp.series && wp3Sp.series[0] ? wp3Sp.series[0].points : [];
    const wp3Pts = (S.history && S.history.points) || [];
    const wp3RunningPts = wp3Pts.filter((p) => p && p.miner === true && p.hashrate != null);
    const wp3StalePts = wp3Pts.filter((p) => p && p.miner === false && p.hashrate != null);
    const wp3LastRunT = wp3RunningPts.length ? Math.max.apply(null, wp3RunningPts.map((p) => p.t)) : Infinity;
    step("WP3 F036: a 0.004 MH/s CPU rate reads 4.00 KH/s on the card and the chart axis uses the adaptive formatter (0.42 MH/s stays MH/s)", !!wp3CHrLow && /4\.00 KH\/s/.test(txt(wp3CHrLow)) && !!wp3Sp && String(wp3Sp.leftFmt(0.004)) === "4.00 KH/s" && String(wp3Sp.leftFmt(0.42)) === "0.42 MH/s", wp3CHrLow ? txt(wp3CHrLow) : "no card");
    step("WP3 F036: the Hashrate History chart plots only samples recorded while mining (miner===true), ends at the stop and ignores stale stopped samples", wp3Pts.length > 20 && wp3StalePts.length === 8 && wp3RunningPts.length > 5 && wp3Ser.length === wp3RunningPts.length && wp3Ser.every((p) => p[0] <= wp3LastRunT) && canvasDrawn("canvas[data-chart='mineHash']"), JSON.stringify({ all: wp3Pts.length, running: wp3RunningPts.length, stale: wp3StalePts.length, series: wp3Ser.length }));

    // (6) WP3 bonds: status classification (F021) and the empty bond list (F074).
    const wp3ClsCases = [
      ["active", "active"], ["pending activation", "pending"], ["submitted", "submitted"],
      ["unlocking", "unbonding"], ["exiting (exit from epoch 18, height 50000)", "unbonding"],
      ["exitable (exit from epoch 18, height 50000)", "exitable"], ["exited (exit from epoch 18, height 50000)", "exited"],
      ["unstake requested", "unstake_requested"], ["ejected (unstake to get the coins back)", "ejected"], ["slashed", "slashed"], ["something else", "unknown"],
    ].map(([s, want]) => [s, want, classifyBondStatus(s)]);
    step("WP3 F021: bond states are classified from the CLI's leading label (exitable/exited are not Unbonding, unstake requested is not Active, ejected is not Slashed)", wp3ClsCases.every((c) => c[1] === c[2]), JSON.stringify(wp3ClsCases.filter((c) => c[1] !== c[2])));
    const wp3Btxt = [
      "note: fixture",
      "height 47546 epoch 16; window 46140..48959 (open); eligible weight 161600.00000000 Z0",
      "#0   100.00000000 Z0 open  from epoch 16  active                                       claims 1 (1.42000000 Z0)  missed 0  ~0.69200000 Z0/epoch",
      "#1   100.00000000 Z0 open  from epoch 16  exitable (exit from epoch 16, height 47000)    claims 0 (0.00000000 Z0)  missed 0  ~0.69200000 Z0/epoch",
      "#2   100.00000000 Z0 open  from epoch 16  exited (exit from epoch 16, height 47000)      claims 0 (0.00000000 Z0)  missed 0  ~0.69200000 Z0/epoch",
      "#3   100.00000000 Z0 open  from epoch 16  unstake requested                              claims 0 (0.00000000 Z0)  missed 0  ~0.69200000 Z0/epoch",
      "#4   100.00000000 Z0 open  from epoch 16  exiting (exit from epoch 16, height 48000)      claims 0 (0.00000000 Z0)  missed 0  ~0.69200000 Z0/epoch",
      "#5   100.00000000 Z0 open  from epoch 16  ejected (unstake to get the coins back)        claims 0 (0.00000000 Z0)  missed 0  ~0.69200000 Z0/epoch",
      "#6   100.00000000 Z0 open  from epoch 16  slashed                                        claims 0 (0.00000000 Z0)  missed 0  ~0.69200000 Z0/epoch",
      "#7   100.00000000 Z0 open  from epoch 17  pending activation                             claims 0 (0.00000000 Z0)  missed 0  ~0.69200000 Z0/epoch",
      "#8   100.00000000 Z0 term   4  epochs 16..19  exit from 20  active            claims 1 (1.42000000 Z0)  missed 0  ~0.69200000 Z0/epoch",
    ].join("\n");
    const wp3Pb = parseBonds(wp3Btxt);
    step("WP3 F021: parseBonds totals separate active / pending / unbonding (exit wait) / exitable / exited / unbond-requested / ejected / slashed (2 active, 1 each of the others, 900 Z0)", !!wp3Pb && wp3Pb.valid && wp3Pb.count === 9 && wp3Pb.total === 900e8 && wp3Pb.active === 200e8 && wp3Pb.pending === 100e8 && wp3Pb.unbonding === 100e8 && wp3Pb.exitable === 100e8 && wp3Pb.exited === 100e8 && wp3Pb.unstakeRequested === 100e8 && wp3Pb.ejected === 100e8 && wp3Pb.slashed === 100e8, wp3Pb ? JSON.stringify({ total: wp3Pb.total / 1e8, a: wp3Pb.active / 1e8, p: wp3Pb.pending / 1e8, u: wp3Pb.unbonding / 1e8, x: wp3Pb.exitable / 1e8, e: wp3Pb.exited / 1e8, r: wp3Pb.unstakeRequested / 1e8, j: wp3Pb.ejected / 1e8, s: wp3Pb.slashed / 1e8 }) : "null");
    await setState("full");
    z.stopPolling();
    const wp3RealBonds = S.bonds;
    S.bonds = wp3Pb;
    S.bondsAt = Date.now() / 1000;
    z.openTab("staking", "bonds");
    await sleep(320);
    const wp3Bc = qa("#view .bond");
    const wp3BySt = (st) => qa('#view .bond[data-bond-status="' + st + '"]');
    const wp3ChipOf = (el) => (el && el.querySelector(".chip") ? txt(el.querySelector(".chip")) : "");
    step("WP3 F021: bonds page chips — Exitable says ready to withdraw, Exited says Exited, unmined unbond request has its own state, ejected is Ejected (not Slashed), slashed is Slashed", wp3Bc.length === 9 && wp3BySt("exitable").length === 1 && /Exitable — ready to withdraw/.test(wp3ChipOf(wp3BySt("exitable")[0])) && /ready — withdraw below/.test(txt(wp3BySt("exitable")[0])) && wp3BySt("exited").length === 1 && wp3ChipOf(wp3BySt("exited")[0]) === "Exited" && /exited — withdraw below/.test(txt(wp3BySt("exited")[0])) && wp3BySt("unstake_requested").length === 1 && /Unbond request submitted/.test(wp3ChipOf(wp3BySt("unstake_requested")[0])) && wp3BySt("ejected").length === 1 && wp3ChipOf(wp3BySt("ejected")[0]) === "Ejected" && wp3BySt("slashed").length === 1 && wp3ChipOf(wp3BySt("slashed")[0]) === "Slashed" && wp3BySt("unbonding").length === 1 && wp3ChipOf(wp3BySt("unbonding")[0]) === "Unbonding", wp3Bc.map((c) => c.getAttribute("data-bond-status") + "=" + wp3ChipOf(c)).join(", "));
    step("WP3 F021: Unbond is offered for active and ejected bonds, never for an unmined unbond request, exitable, exited or slashed bonds", !!btn(wp3BySt("ejected")[0], "Unbond") && !!btn(wp3BySt("active")[0], "Unbond") && !btn(wp3BySt("unstake_requested")[0], "Unbond") && !btn(wp3BySt("exitable")[0], "Unbond") && !btn(wp3BySt("exited")[0], "Unbond") && !btn(wp3BySt("slashed")[0], "Unbond"), "");
    z.openTab("staking", "overview");
    await sleep(280);
    const wp3OvB = txt("#view");
    step("WP3 F021: overview 'Unbonding' counts only the exit-wait bond (100 Z0) and the composition legend has separate Exitable and Exited slices", /Unbonding/.test(wp3OvB) && /1 bond in the exit wait/.test(wp3OvB) && /Exitable — ready to withdraw/.test(wp3OvB) && /Exited/.test(wp3OvB) && /Ejected/.test(wp3OvB) && /Unbond request submitted/.test(wp3OvB), "");
    // F074: a wallet with zero bonds stores a valid empty list and shows "No bonds yet"; reopening the tab does not re-run the CLI.
    await setState("full", "&bonds=empty");
    z.stopPolling();
    S.bonds = null;
    S.bondsAt = 0;
    S.bondsErr = null;
    await z.ensureBonds(true);
    await sleep(180);
    const wp3BEmpty = S.bonds;
    step("WP3 F074: a wallet with zero bonds stores the valid empty list (count 0, valid, empty flag) instead of leaving S.bonds unset", !!wp3BEmpty && wp3BEmpty.count === 0 && wp3BEmpty.valid === true && wp3BEmpty.empty === true, wp3BEmpty ? JSON.stringify({ c: wp3BEmpty.count, v: wp3BEmpty.valid, e: wp3BEmpty.empty }) : "null");
    z.openTab("staking", "bonds");
    await sleep(280);
    const wp3EmptyTxt = txt("#view");
    step("WP3 F074: My Bonds shows the 'No bonds yet' empty state for a valid empty list (not 'No bond data yet')", /No bonds yet/.test(wp3EmptyTxt) && !/No bond data yet/.test(wp3EmptyTxt), wp3EmptyTxt.slice(0, 80));
    z.openTab("overview");
    await sleep(140);
    await reset();
    z.openTab("staking", "bonds");
    await sleep(360);
    step("WP3 F074: re-opening My Bonds with the stored empty list does not re-run the bonds CLI", !(await hasAction("cmd:bonds")) && !!S.bonds && S.bonds.count === 0 && /No bonds yet/.test(txt("#view")), JSON.stringify(await actions()));
    // restore the fixture bond list and the overview state for the final report steps.
    await setState("full");
    S.bonds = wp3RealBonds && wp3RealBonds.count === 5 ? wp3RealBonds : null;
    S.bondsAt = 0;
    if (!S.bonds) await z.ensureBonds(true);
    z.startPolling();
    click(nav("Overview"));
    await sleep(400);

    // ---------------------------------------------------------------- v3.2.0 vote-journal recovery UI
    z.stopPolling();
    await sleep(120);
    const vjDigestWallet = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
    const vjDigestVoter = "b2c3d4e5f60718293a4b5c6d7e8f90b2c3d4e5f60718293a4b5c6d7e8f90b2c3";
    const vjDigestAside = "c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2";
    const vjTitle = "Automatic attestations stopped";
    const vjBody = "This wallet's voting history belongs to another device. Confirm the previous signer has stopped before reviewing recovery.";
    const vjPrevNative = window.Z0Native;
    window.__vjPrep = [];
    window.__vjRec = [];
    window.__vjBackup = [];
    window.Z0Native = Object.assign({}, vjPrevNative || {}, {
      deviceSecure: () => true,
      preflightVoteJournal: (kind) => {
        window.__vjPrep.push(kind);
        return fetch("/api/wallet/vote-journal/prepare", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ kind }) }).then((r) => r.text());
      },
      recoverVoteJournal: (kind, digest) => {
        window.__vjRec.push([kind, digest]);
        return fetch("/api/wallet/vote-journal/recover", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ kind, expect_digest: digest, confirm: true }) }).then((r) => r.text());
      },
      exportAppBackup: (pass) => {
        window.__vjBackup.push(pass);
      },
    });
    const vjState = async (qs) => {
      await fetch("/__state?" + qs);
      await z.refreshStatus(true);
      await sleep(220);
    };
    const vjOpenWallet = async () => {
      z.openTab("wallet");
      await until(() => S.extra.balance && S.extra.transfers && S.extra.addr, 6000);
      await sleep(220);
    };
    const vjModalIs = () => {
      const m = modal();
      return !!m && m.getAttribute("role") === "dialog" && m.getAttribute("aria-modal") === "true";
    };
    const vjWaitReview = () =>
      until(() => {
        const pf = q("#vjPreflight");
        return !!pf && txt(pf).length > 0 && !/Checking the recovery preflight/.test(txt(pf));
      }, 5000);
    const vjTick = async () => {
      const c = q("#vjConfirm");
      if (c && !c.checked) c.click();
      await sleep(60);
    };
    const vjPre = (k) => {
      const m = modal();
      const r = m && m.querySelector('[data-vj-pre="' + k + '"]');
      return r ? txt(r.querySelector(".kv")) : "";
    };
    const vjReviewReopen = async (kind) => {
      if (modal()) await closeTop();
      const b = q(kind === "voter" ? "#vjBannerVoter" : "#vjBannerWallet");
      const rb = b && btn(b, "Review recovery", true);
      if (!rb) return false;
      rb.click();
      await until(() => modal() && /Review recovery/.test(mtext()), 3000);
      await vjWaitReview();
      return !!modal() && /Review recovery/.test(mtext());
    };

    // (1) wallet recoverable + typed status only + banner copy/placement + cached hero + status lines
    await reset();
    await vjState("vj=wallet&vjleak=1&vjlast=1&fresh=92");
    await vjOpenWallet();
    const vb = q("#vjBannerWallet");
    const vbBtns = vb ? Array.from(vb.querySelectorAll("button")) : [];
    const vbBtnTxt = vbBtns.map((b) => b.textContent.replace(/\s+/g, " ").trim());
    step("recovery: wallet screen shows the blocker banner from typed status with the exact copy and three real buttons",
      !!vb && visible(vb) && !!vb.querySelector("b") && txt(vb.querySelector("b")) === vjTitle && txt(vb.querySelector(".vj-banner-body")) === vjBody && vbBtns.length === 3 && vbBtns.every((b) => b.tagName === "BUTTON" && b.type === "button") && vbBtnTxt.join("|") === "Review recovery|View redacted details|Cancel" && vb.getAttribute("role") === "alert" && !!vb.getAttribute("aria-labelledby") && !!q("#" + vb.getAttribute("aria-labelledby")),
      vb ? vbBtnTxt.join("|") + " :: " + txt(vb).slice(0, 200) : "no banner");
    const vjViewTxt = txt("#view");
    const vjPosBanner = vjViewTxt.indexOf(vjTitle);
    const vjPosHero = vjViewTxt.indexOf("Total Holdings");
    step("recovery: banner comes before any diagnostic output and the raw Wallet service error is not shown for the typed blocker",
      vjPosBanner >= 0 && vjPosHero > vjPosBanner && !/Wallet service:/.test(vjViewTxt) && !/move it aside/.test(vjViewTxt) && !/another machine/.test(vjViewTxt),
      JSON.stringify({ bannerAt: vjPosBanner, heroAt: vjPosHero }));
    const vjHero = q("#view .hero");
    step("recovery: the hero shows the cached balance while the voting history is recoverable (even unlocked)",
      !!vjHero && /cached/.test(txt(vjHero.querySelector(".hero-label"))) && /Balance shown as cached — automatic attestations are stopped and the voting history needs review/.test(txt(vjHero)) && /513\.4600 Z0/.test(txt(vjHero)),
      vjHero ? txt(vjHero).slice(0, 220) : "no hero");
    const vjStat = q("#vjStatusWallet");
    const vjStatTxt = txt(vjStat);
    step("recovery: independent status lines render on the wallet screen (bonds, spending, node, voter, daemon, eligibility)",
      !!vjStat && /Recovery & signing status/.test(vjStatTxt) && /Wallet voting history/.test(vjStatTxt) && /needs review — belongs to another device/.test(vjStatTxt) && /active \/ 5 total/.test(rowIn(vjStat, "Bonds")) && /unlocked — sending allowed/.test(rowIn(vjStat, "Spending")) && /synced · height 47,611/.test(rowIn(vjStat, "Node")) && /running · voting history: ok/.test(rowIn(vjStat, "Finality voter")) && /running — no attestation recorded this epoch yet/.test(rowIn(vjStat, "Staking daemon")) && /blocked: wallet voting history belongs to another device/.test(rowIn(vjStat, "Signing eligibility")) && !/attesting now|is attesting|attested this epoch/.test(vjStatTxt),
      vjStatTxt.slice(0, 480));

    // (2) daemon progress: running vs registration pending vs attested this epoch
    await fetch("/__state?vjdaemon=pending"); await z.refreshStatus(true); await sleep(200);
    const vjD1 = txt(q("#vjStatusWallet"));
    await fetch("/__state?vjdaemon=attested"); await z.refreshStatus(true); await sleep(200);
    const vjD2 = txt(q("#vjStatusWallet"));
    await fetch("/__state?vjdaemon=running"); await z.refreshStatus(true); await sleep(200);
    const vjD3 = txt(q("#vjStatusWallet"));
    step("recovery: daemon health distinguishes process running, registration pending and attested this epoch from wallet.daemon_progress (never attesting from the process alone)",
      /registration pending — the new installation can vote from the next registration window/.test(vjD1) && !/attested this epoch/.test(vjD1) && /attested this epoch \(16\)/.test(vjD2) && /running — last attested epoch 15 \(current epoch 16\) — not yet attested this epoch/.test(vjD3),
      JSON.stringify([rowIn(q("#vjStatusWallet"), "Staking daemon")]));
    await fetch("/__state?vjdaemon="); await z.refreshStatus(true); await sleep(180);

    // (3) signing eligibility reason labels
    const vjLabels = {
      wallet_locked: "wallet locked", wallet_not_full: "wallet mode is not full", restore_pending: "restore pending", update_pending: "update pending",
      busy_job: "wallet operation running", daemon_starting: "staking daemon starting", daemon_running: "staking daemon running",
      journal_host_mismatch_wallet: "wallet voting history belongs to another device", journal_host_mismatch_voter: "voter voting history belongs to another device",
      journal_not_verified: "voting history not verified", node_not_synced: "node not synced", node_offline: "node offline",
      wallet_sync_stale: "wallet scan stale", keystore_missing: "staking keystore missing", archive_pre_existing: "a different preserved archive exists",
      backup_not_current: "backup not current", recovery_running: "recovery in progress",
    };
    const vjBadLabels = Object.keys(vjLabels).filter((k) => vjSignReasonLabel(k) !== vjLabels[k]);
    step("recovery: signing_eligibility.reasons map to short readable labels (unknown codes sanitized)",
      vjBadLabels.length === 0 && vjSignReasonLabel("weird Reason!") === "weird_reason" && vjSignReasonLabel("x") === "x",
      JSON.stringify(vjBadLabels));

    // (4) redacted details modal: whitelisted fields only, no digest/path/log/error, accessible, Esc, focus trap, narrow wrap
    const vbNow = q("#vjBannerWallet");
    const vjDetailOpen = vbNow && btn(vbNow, "View redacted details", true);
    if (vjDetailOpen) vjDetailOpen.click();
    await until(() => modal() && /View redacted details/.test(mtext()), 2500);
    const vjDetail = modal();
    const vjDetailTxt = mtext();
    const vjDRow = (k) => rowIn("#overlay .modal", k);
    step("recovery: View redacted details opens an accessible modal (role=dialog, aria-modal, labelled title, focusable dialog)",
      vjModalIs() && !!vjDetail && !!vjDetail.querySelector(".modal-h h2") && vjDetail.getAttribute("aria-labelledby") === vjDetail.querySelector(".modal-h h2").id && txt(vjDetail.querySelector(".modal-h h2")) === "View redacted details" && vjDetail.getAttribute("tabindex") === "-1",
      vjDetail ? JSON.stringify({ role: vjDetail.getAttribute("role"), modal: vjDetail.getAttribute("aria-modal"), lbl: vjDetail.getAttribute("aria-labelledby") }) : "no modal");
    step("recovery: redacted details list the whitelisted probe fields only (no digest, path, raw log, last_error or unrelated extra fields)",
      /Written on a different device\/installation \(host_mismatch\)/.test(vjDRow("Status")) && vjDRow("Confirmed") === "yes" && /written on a different device/.test(vjDRow("Reason")) && /\[redacted\]/.test(vjDRow("Reason")) && /different device\/installation/.test(vjDRow("This device's binding")) && /matches this wallet's chain/.test(vjDRow("Chain")) && /^7 \(bond-tagged: 7, untagged: 0\)/.test(vjDRow("Records")) && vjDRow("Finality floor") === "slot 420" && vjDRow("History consistency") === "consistent" && vjDRow("Writer") === "stopped" && /no preserved archive yet/.test(vjDRow("Preserved archive")) && vjDRow("Archive status") === "absent" && vjDRow("Recovery") === "not started" && /verified current/.test(vjDRow("Last app backup")) && !new RegExp(vjDigestWallet).test(vjDetailTxt) && !new RegExp(vjDigestAside).test(vjDetailTxt) && !/[0-9a-f]{64}/.test(vjDetailTxt) && !/\/data\//.test(vjDetailTxt) && !/raw helper error/.test(vjDetailTxt) && !/synthetic raw helper log/.test(vjDetailTxt) && !/another machine/.test(vjDetailTxt) && !/move it aside/.test(vjDetailTxt) && /The full diary, file names and hashes are not shown here; the redacted daemon log is under Staking & Voting → Advanced\./.test(vjDetailTxt),
      vjDetailTxt.slice(0, 420));
    const vjNarrowOk = await (async () => {
      const m = modal();
      if (!m) return false;
      const prev = m.style.width, prevMax = m.style.maxWidth;
      m.style.width = "320px"; m.style.maxWidth = "320px";
      void m.offsetWidth;
      const fits = m.scrollWidth <= m.clientWidth + 1;
      m.style.width = prev; m.style.maxWidth = prevMax;
      return fits;
    })();
    step("recovery: redacted details wrap the long reason text at phone width (320 px) without horizontal overflow", vjNarrowOk, "");
    const vjForbidden = /\b(mv|adb|rm|sed|cp|rename)\b|move it aside|shell command|command line/i;
    const vjScanDet = vjDetailTxt + " " + txt(vjDetail);
    step("recovery: redacted details contain no generic rename button, shell command or manual-file-move hint",
      !vjForbidden.test(vjScanDet) && !anyBtn(modal(), "Rename"), (vjScanDet.match(vjForbidden) || [""])[0]);
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await sleep(140);
    step("recovery: Esc closes the redacted details modal", !modal() && !q("#overlay .modal"), txt(q("#overlay")).slice(0, 60));
    const vb2 = q("#vjBannerWallet");
    if (vb2) { const db = btn(vb2, "View redacted details", true); if (db) db.click(); }
    await until(() => modal() && /View redacted details/.test(mtext()), 2500);
    const vjTrapM = modal();
    const vjTrapF = vjTrapM ? Array.from(vjTrapM.querySelectorAll("button")).filter((b) => !b.disabled) : [];
    let vjTrapOk = false;
    if (vjTrapF.length >= 2) {
      vjTrapF[vjTrapF.length - 1].focus();
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", bubbles: true, cancelable: true }));
      const a1 = document.activeElement === vjTrapF[0];
      vjTrapF[0].focus();
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", shiftKey: true, bubbles: true, cancelable: true }));
      const a2 = document.activeElement === vjTrapF[vjTrapF.length - 1];
      vjTrapOk = a1 && a2;
    }
    step("recovery: the modal traps keyboard focus (Tab wraps last→first, Shift+Tab wraps first→last)", vjTrapOk, "buttons=" + vjTrapF.length);
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await sleep(120);

    // (5) Review recovery modal: structure, copy, checkbox gate, preflight, precondition rows, health rows, export backup flow
    const vjRevOpen = await vjReviewReopen("wallet");
    const vjRev = modal();
    const vjRevTxt = mtext();
    const vjIdx = (s) => vjRevTxt.indexOf(s);
    step("recovery: Review recovery opens on the blocker first, then confirmation, changes, preconditions, preflight and health",
      vjRevOpen && vjModalIs() && txt(vjRev.querySelector(".modal-h h2")) === "Review recovery" && vjIdx(vjTitle) >= 0 && vjIdx(vjTitle) < vjIdx("Owner confirmation") && vjIdx("Owner confirmation") < vjIdx("What will change") && vjIdx("What will change") < vjIdx("What does not change") && vjIdx("What does not change") < vjIdx("Preconditions") && vjIdx("Preconditions") < vjIdx("Preflight check") && vjIdx("Preflight check") < vjIdx("Current health"),
      JSON.stringify({ open: vjRevOpen, iTitle: vjIdx(vjTitle), iOwner: vjIdx("Owner confirmation"), iPre: vjIdx("Preconditions"), iPf: vjIdx("Preflight check"), iHealth: vjIdx("Current health") }));
    step("recovery: Review explains what changes and what does not (new installation id, records + floor, .old kept, nothing started automatically, current-period key, no reward promise)",
      /new installation id/i.test(vjRevTxt) && /Every vote record and the finality floor are carried over unchanged/.test(vjRevTxt) && /kept byte-for-byte under its z0-wallet\.votes\.old name/.test(vjRevTxt) && /Automatic attestations stay stopped/.test(vjRevTxt) && /current-period key remains the old registration until the next registration window/.test(vjRevTxt) && /No reward is promised/.test(vjRevTxt) && /Epochs without an attestation or vote earn nothing/.test(vjRevTxt) && /The wallet, staking keystore, staking journal \(\.stakesign\), registrations, staking log, voter key and journal/.test(vjRevTxt) && /Recovery never unlocks spending and never moves funds/.test(vjRevTxt),
      vjRevTxt.slice(1000, 1700));
    const vjCb = q("#vjConfirm");
    step("recovery: the previous-signer confirmation checkbox states closing the window is not enough and Recover stays disabled until ticked",
      !!vjCb && vjCb.type === "checkbox" && !!vjCb.closest("label") && vjCb.closest("label").htmlFor === "vjConfirm" && /The previous signer has stopped and automatic restart mechanisms are retired/.test(txt(vjCb.closest("label"))) && /closing its window only is not enough/i.test(txt(vjCb.closest("label"))) && /autostart, service, scheduled task or auto-launch/.test(txt(vjCb.closest("label"))) && q("#vjRecoverBtn").disabled === true,
      txt(vjCb && vjCb.closest("label")).slice(0, 240));
    step("recovery: Review runs the prepare preflight on open (bridge preflightVoteJournal) and shows the would result",
      window.__vjPrep.length === 1 && window.__vjPrep[0] === "wallet" && /Preflight passed: ready to migrate/.test(txt(q("#vjPreflight"))) && /7 record\(s\), floor slot 420/.test(txt(q("#vjPreflight"))) && /6 period\(s\) checked/.test(txt(q("#vjPreflight"))) && (await hasAction("vj:prepare:wallet")),
      txt(q("#vjPreflight")).slice(0, 220));
    step("recovery: Review precondition rows show device credential, wallet + fresh passphrase, verified backup with Export app backup, node synced, writers, storage and the spending-lock note",
      /ready — device lock confirmed when you tap Recover/.test(vjPre("device")) && /unlocked/.test(vjPre("wallet")) && /fresh — \d+ s left/.test(vjPre("fresh")) && /verified for this journal/.test(vjPre("backup")) && !!btn(vjRev.querySelector('[data-vj-pre="backup"]'), "Export app backup", true) && /synced · height 47,611/.test(vjPre("node")) && /running — it will be stopped before recovery/.test(vjPre("writers")) && /none running/.test(vjPre("busy")) && /none pending/.test(vjPre("pending")) && /enough free space/.test(vjPre("storage")) && /Starting automatic attestations locks spending and blocks sends while restricted attestation continues/.test(vjRevTxt),
      ["device:" + vjPre("device"), "backup:" + vjPre("backup"), "node:" + vjPre("node"), "storage:" + vjPre("storage")].join(" | "));
    const vjHR = q("#vjHealthRows");
    step("recovery: Review shows independent health rows (bonds, spending, node, finality voter, staking daemon, signing eligibility)",
      !!vjHR && /active \/ 5 total/.test(rowIn(vjHR, "Bonds")) && /unlocked — sending allowed/.test(rowIn(vjHR, "Spending")) && /synced · height 47,611/.test(rowIn(vjHR, "Node")) && /running · voting history: ok/.test(rowIn(vjHR, "Finality voter")) && /running — no attestation recorded this epoch yet/.test(rowIn(vjHR, "Staking daemon")) && /blocked: wallet voting history belongs to another device/.test(rowIn(vjHR, "Signing eligibility")),
      vjHR ? ["Bonds:" + rowIn(vjHR, "Bonds"), "Daemon:" + rowIn(vjHR, "Staking daemon"), "Elig:" + rowIn(vjHR, "Signing eligibility")].join(" | ") : "no health rows");
    const vjDis0 = q("#vjRecoverBtn").disabled;
    vjCb.click(); await sleep(60);
    const vjEn1 = !q("#vjRecoverBtn").disabled;
    q("#vjConfirm").click(); await sleep(60);
    const vjDis2 = q("#vjRecoverBtn").disabled;
    q("#vjConfirm").click(); await sleep(60);
    const vjEn3 = !q("#vjRecoverBtn").disabled;
    step("recovery: Recover stays disabled until the confirmation is ticked and preflight is ok (tick enables, untick disables)",
      vjDis0 && vjEn1 && vjDis2 && vjEn3, JSON.stringify([vjDis0, vjEn1, vjDis2, vjEn3]));
    step("recovery: no generic rename button, shell command or manual-file-move hint appears in the Review dialog",
      !vjForbidden.test(vjRevTxt) && !anyBtn(vjRev, "Rename") && !anyBtn(vjRev, "Move"), (vjRevTxt.match(vjForbidden) || [""])[0]);
    // Export app backup reuses the existing app backup flow (modal -> Z0Native.exportAppBackup)
    const vjExpBtn = btn(vjRev.querySelector('[data-vj-pre="backup"]'), "Export app backup", true);
    if (vjExpBtn) vjExpBtn.click();
    await until(() => modal() && !!q("#bkPass"), 2500);
    const vjExpModal = modal();
    const vjExpOk = !!vjExpModal && !!vjExpModal.querySelector(".modal-h h2") && txt(vjExpModal.querySelector(".modal-h h2")) === "Export app backup" && !!q("#bkPass") && !!btn(vjExpModal, "Choose location & export", true);
    setVal("bkPass", "correct-horse-battery");
    const vjExpGo = btn(modal(), "Choose location & export", true);
    if (vjExpGo) vjExpGo.click();
    await until(() => !modal() && window.__vjBackup.length === 1, 2500);
    step("recovery: Export app backup reuses the existing app backup flow (Export app backup modal → Z0Native.exportAppBackup with the passphrase)",
      vjExpOk && window.__vjBackup.length === 1 && window.__vjBackup[0] === "correct-horse-battery" && !modal(),
      JSON.stringify(window.__vjBackup));

    // (6) backup manifest missing / not current vs matching gates Recover
    await vjState("vjbackup=missing");
    await vjReviewReopen("wallet");
    const vjBkMissRow = vjPre("backup");
    await vjTick();
    const vjBkTap = (function () { var s = modal().querySelector('[data-vj-pre="backup"] .vj-export-tap'); return s ? (s.getAttribute("role") + "|" + s.innerText) : ""; })();
    const vjMissDisabled = q("#vjRecoverBtn").disabled && /missing — export an app backup/.test(vjBkMissRow) && !!btn(modal().querySelector('[data-vj-pre="backup"]'), "Export app backup", true) && /^button\|missing — export an app backup/.test(vjBkTap);
    await vjState("vjbackup=mismatch");
    await vjReviewReopen("wallet");
    const vjMisRow = vjPre("backup");
    await vjTick();
    const vjMisTap = (function () { var s = modal().querySelector('[data-vj-pre="backup"] .vj-export-tap'); return s ? (s.getAttribute("role") + "|" + s.innerText) : ""; })();
    const vjMisDisabled = q("#vjRecoverBtn").disabled && /not current — export an app backup/.test(vjMisRow) && /^button\|not current — export an app backup/.test(vjMisTap);
    await vjState("vjbackup=");
    await vjReviewReopen("wallet");
    await vjTick();
    const vjMatchEnabled = !q("#vjRecoverBtn").disabled && /verified for this journal/.test(vjPre("backup"));
    step("recovery: Recover is disabled while the backup manifest is missing or not current and enabled once the backup is verified current",
      vjMissDisabled && vjMisDisabled && vjMatchEnabled, JSON.stringify({ miss: vjBkMissRow, mis: vjMisRow, enabled: vjMatchEnabled }));
    await closeTop();

    // (7) blocked preflight: code + short safe message + next safe action, never the raw helper message/path
    await vjState("vjprep=blocked_identity");
    await vjReviewReopen("wallet");
    const vjPf1 = txt(q("#vjPreflight"));
    await vjTick();
    const vjPf1Dis = q("#vjRecoverBtn").disabled;
    await vjState("vjprep=blocked_stale");
    await vjReviewReopen("wallet");
    const vjPf2 = txt(q("#vjPreflight"));
    await vjTick();
    const vjPf2Dis = q("#vjRecoverBtn").disabled;
    await vjState("vjprep=error");
    await vjReviewReopen("wallet");
    const vjPf3 = txt(q("#vjPreflight"));
    await vjTick();
    const vjPf3Dis = q("#vjRecoverBtn").disabled;
    step("recovery: blocked preflight shows the code, short safe message and next safe action (never the raw helper message/path) and keeps Recover disabled",
      /Preflight blocked \(identity_unavailable\)/.test(vjPf1) && /staking keys needed to verify/.test(vjPf1) && /Run Recover bonds \(Staking → My Bonds\) first, then retry/.test(vjPf1) && !/\/data\//.test(vjPf1) && !/synthetic raw helper message/.test(vjPf1) && vjPf1Dis &&
      /Preflight blocked \(stale_history\)/.test(vjPf2) && /older than what the network has already counted/.test(vjPf2) && /Keep the device as it is and seek help/.test(vjPf2) && !/\/data\//.test(vjPf2) && vjPf2Dis &&
      /Preflight blocked \(preflight_failed\)/.test(vjPf3) && /Preflight could not run: prepare did not answer \(synthetic\)/.test(vjPf3) && vjPf3Dis,
      JSON.stringify([vjPf1.slice(0, 150), vjPf2.slice(0, 150), vjPf3.slice(0, 150)]));
    await vjState("vjprep=");
    await closeTop();

    // (8) wallet path: fresh passphrase re-auth first when fresh_secs_left is 0, then the native recover call, success state
    window.__vjRec.length = 0; window.__vjPrep.length = 0;
    S.freshUntil = 0;
    await reset();
    await vjState("vj=wallet&fresh=0&vjleak=1");
    await vjOpenWallet();
    await vjReviewReopen("wallet");
    await vjTick();
    const vjFreshRow = vjPre("fresh");
    q("#vjRecoverBtn").click();
    await until(() => q("#reauthPass") && /Confirm it's you/.test(mtext()), 3000);
    const vjReauthShown = !!q("#reauthPass") && /Confirm your wallet passphrase to recover the voting history/.test(mtext());
    setVal("reauthPass", "wrongpass");
    click(q("#reauthGo"));
    await sleep(320);
    const vjReauthErr = /passphrase is incorrect/.test(txt(q("#reauthErr")));
    const vjNoCallYet = window.__vjRec.length === 0;
    setVal("reauthPass", "correct-horse-battery");
    click(q("#reauthGo"));
    await until(() => modal() && /Voting history recovered/.test(mtext()), 6000);
    step("recovery: wallet path asks for the fresh passphrase first when fresh_secs_left is 0 (wrong passphrase refused, native bridge not called early)",
      /needs confirmation/.test(vjFreshRow) && vjReauthShown && vjReauthErr && vjNoCallYet, JSON.stringify({ fresh: vjFreshRow, shown: vjReauthShown, err: vjReauthErr, early: vjNoCallYet }));
    const vjSuccTxt = mtext();
    const vjCall = window.__vjRec[0] || [];
    step("recovery: Recover calls Z0Native.recoverVoteJournal once with wallet and the reviewed live digest (fixture receives it)",
      window.__vjRec.length === 1 && vjCall[0] === "wallet" && vjCall[1] === vjDigestWallet && (await hasAction("vj:recover:wallet")) && (await hasAction("vj:digest:wallet:" + vjDigestWallet)) && (await hasAction("auth:fresh")),
      JSON.stringify(window.__vjRec));
    step("recovery: success state shows the exact reminder, preserved .old name, records and floor, not started, no reward promise, and no daemon start",
      /Recovered\. Start automatic attestations from Staking & Voting when ready\./.test(vjSuccTxt) && /kept byte-for-byte as z0-wallet\.votes\.old/.test(vjSuccTxt) && /7/.test(rowIn(modal(), "Records carried")) && /slot 420/.test(rowIn(modal(), "Finality floor carried")) && /not started — start them from Staking & Voting when ready/.test(vjSuccTxt) && /No reward is promised/.test(vjSuccTxt) && !/already recovered/.test(vjSuccTxt) && !(await hasAction("daemon:start")) && !/guaranteed|will earn|earning rewards/i.test(vjSuccTxt),
      vjSuccTxt.slice(0, 420));
    await closeTop();
    await z.refreshStatus(true); await sleep(240);
    const vjPostW = (S.status.wallet.vote_journal || {});
    step("recovery: after success the refreshed status is recovered (phase done, recoverable false, no banner) and the status block shows recovered + eligible",
      vjPostW.recovery_phase === "done" && vjPostW.recoverable === false && !q("#vjBannerWallet") && !/Automatic attestations stopped/.test(txt("#view")) && !!q("#vjStatusWallet") && /recovered at/.test(txt(q("#vjStatusWallet"))) && /^eligible$/.test(rowIn(q("#vjStatusWallet"), "Signing eligibility")),
      JSON.stringify({ phase: vjPostW.recovery_phase, rec: vjPostW.recoverable, elig: rowIn(q("#vjStatusWallet"), "Signing eligibility"), block: txt(q("#vjStatusWallet")).slice(0, 140) }));
    const vjHeroPost = q("#view .hero");
    const vjHeroPostTxt = txt(vjHeroPost);
    step("recovery: after recovery the balance stays marked cached (cached — refreshes at the next scan) until a successful scan",
      !!vjHeroPost && /cached/.test(txt(vjHeroPost.querySelector(".hero-label"))) && /Balance cached — refreshes at the next scan/.test(vjHeroPostTxt) && /Balance cached — refreshes at the next scan/.test(txt(q("#view"))) && /513\.4600 Z0/.test(vjHeroPostTxt),
      vjHeroPostTxt.slice(0, 220));
    await fetch("/__state?vjbal=fresh"); await z.refreshStatus(true); await sleep(240);
    const vjHeroFresh = txt(q("#view .hero"));
    step("recovery: after a successful scan newer than recovery_at the hero shows verified on chain — scanned after recovery (no cached chip)",
      /Verified on chain \(height 47,611\) — scanned after recovery/.test(vjHeroFresh) && !/cached/.test(txt(q("#view .hero .hero-label"))) && !/refreshes at the next scan/.test(vjHeroFresh),
      vjHeroFresh.slice(0, 220));

    // (9) blocked helper results: short safe message + next safe action, never a success claim or raw helper text
    window.__vjRec.length = 0;
    await reset();
    await vjState("vj=wallet&vjleak=1&vjrec=blocked_identity&fresh=92");
    await vjOpenWallet();
    await vjReviewReopen("wallet");
    await vjTick();
    q("#vjRecoverBtn").click();
    await until(() => modal() && /Recovery not completed/.test(mtext()), 5000);
    const vjFail1 = mtext();
    step("recovery: blocked helper result (identity_unavailable) shows the short safe message and next safe action (Recover bonds → retry), no success claim, no raw helper text/path",
      /Recovery not completed/.test(vjFail1) && /staking keys needed to verify this voting history are not available on this device/.test(vjFail1) && /Run Recover bonds \(Staking → My Bonds\) first, then retry\./.test(vjFail1) && /Nothing was changed/.test(vjFail1) && /identity_unavailable/.test(vjFail1) && !/Recovered\./.test(vjFail1) && !/\/data\//.test(vjFail1) && !/synthetic raw helper message/.test(vjFail1) && window.__vjRec.length === 1 && window.__vjRec[0][0] === "wallet",
      vjFail1.slice(0, 360));
    const vjCodeCases = [
      ["blocked_stale", "stale_history", "older than what the network has already counted", "Keep the device as it is and seek help"],
      ["blocked_archive", "pre_existing_archive", "A different preserved copy already exists", "Nothing was changed. Seek help before trying again."],
      ["blocked_untagged", "untagged_history", "older records that cannot be verified", "Keep the device as it is and seek help"],
      ["blocked_backup", "backup_not_current", "The current backup is missing or out of date", "Tap Export app backup on the Review recovery screen, then retry."],
      ["blocked_node", "node_not_synced", "The node is not synced yet", "Wait for the node to finish syncing, then retry."],
    ];
    let vjCodeOk = true;
    const vjCodeBad = [];
    for (const [vjMode, vjCode, vjMsg, vjNext] of vjCodeCases) {
      if (modal()) await closeTop();
      await fetch("/__state?vj=wallet&vjrec=" + vjMode + "&fresh=92"); await z.refreshStatus(true); await sleep(160);
      await vjReviewReopen("wallet");
      await vjTick();
      const vjBefore = window.__vjRec.length;
      q("#vjRecoverBtn").click();
      await until(() => modal() && /Recovery not completed/.test(mtext()) && window.__vjRec.length > vjBefore, 5000);
      const t = mtext();
      const okCase = t.includes(vjCode) && t.includes(vjMsg) && t.includes(vjNext) && !/Recovered\./.test(t) && !/raw hidden message/.test(t) && !/\/data\//.test(t) && !/\b(rename|reset|delete|mv|rm|cp|adb|move)\b|move it aside|shell command|command line/i.test(t);
      if (!okCase) { vjCodeOk = false; vjCodeBad.push(vjCode + " :: " + t.slice(0, 160)); }
    }
    step("recovery: stale_history, pre_existing_archive, untagged_history, backup_not_current and node_not_synced each show their code, safe message and next action (no manual file moves)",
      vjCodeOk, vjCodeBad.join(" | ") || ("cases=" + vjCodeCases.length));

    // (10) reauth-required bridge error opens the passphrase confirmation; cancelling returns to Review
    if (modal()) await closeTop();
    await fetch("/__state?vj=wallet&vjrec=reauth&fresh=92"); await z.refreshStatus(true); await sleep(180);
    await vjReviewReopen("wallet");
    await vjTick();
    q("#vjRecoverBtn").click();
    await until(() => q("#reauthPass") && /Confirm it's you/.test(mtext()), 4000);
    const vjReauth2 = !!q("#reauthPass");
    await closeTop();
    await sleep(320);
    const vjAfterCancel = !!modal() && /Review recovery/.test(mtext());
    step("recovery: a reauth-required bridge error opens the passphrase confirmation; cancelling returns to Review recovery",
      vjReauth2 && vjAfterCancel, JSON.stringify({ shown: vjReauth2, back: vjAfterCancel }));

    // (11) voter path: banner on Staking & Voting, voter Review + direct native recover without passphrase prompt
    if (modal()) await closeTop();
    window.__vjRec.length = 0; window.__vjPrep.length = 0;
    await reset();
    await fetch("/__state?vj=voter&vjleak=1&fresh=92"); await z.refreshStatus(true); await sleep(220);
    z.openTab("staking", "overview"); await sleep(360);
    const vjOvVoter = q("#vjBannerVoter");
    const vjOvTxt = txt("#view");
    step("recovery: voter recoverable shows the exact-copy banner on Staking & Voting → Overview before the card content (no wallet banner on Overview)",
      !!vjOvVoter && visible(vjOvVoter) && txt(vjOvVoter.querySelector("b")) === vjTitle && txt(vjOvVoter.querySelector(".vj-banner-body")) === vjBody && ["Review recovery", "View redacted details", "Cancel"].every((t) => !!btn(vjOvVoter, t, true)) && vjOvTxt.indexOf(vjTitle) >= 0 && vjOvTxt.indexOf(vjTitle) < vjOvTxt.indexOf("Epoch & Attestation Window") && !q("#vjBannerWallet"),
      vjOvVoter ? txt(vjOvVoter).slice(0, 200) : "no voter banner");
    z.openSub("voting"); await sleep(320);
    const vjVoteBanner = q("#vjBannerVoter");
    const vjVoteTxt = txt("#view");
    const vjVoteJournalRow = rowIn(cardEl("Voter Process"), "Vote journal");
    step("recovery: Voting tab shows the voter banner above the Voter Process card and marks the vote journal blocked — written on another device",
      !!vjVoteBanner && visible(vjVoteBanner) && vjVoteTxt.indexOf(vjTitle) >= 0 && vjVoteTxt.indexOf(vjTitle) < vjVoteTxt.indexOf("Voter Process") && /blocked — written on another device/.test(vjVoteJournalRow) && !/journal lock held by the voter/.test(vjVoteJournalRow),
      vjVoteJournalRow);
    const vjVoterReview = await vjReviewReopen("voter");
    const vjVoterModal = mtext();
    step("recovery: voter Review marks the wallet passphrase as not applicable and runs preflight for the voter kind",
      vjVoterReview && /not applicable \(no wallet passphrase needed for the voter path\)/.test(vjVoterModal) && window.__vjPrep.includes("voter") && /Preflight passed: ready to migrate — 5 record\(s\), floor slot 410/.test(txt(q("#vjPreflight"))) && (await hasAction("vj:prepare:voter")),
      txt(q("#vjPreflight")).slice(0, 180));
    await vjTick();
    const vjVoterEn = !q("#vjRecoverBtn").disabled;
    q("#vjRecoverBtn").click();
    await until(() => modal() && /Voting history recovered/.test(mtext()), 5000);
    const vjVoterCall = window.__vjRec[0] || [];
    const vjVoterTxt = mtext();
    step("recovery: voter path calls Z0Native.recoverVoteJournal(voter, digest) directly without a passphrase prompt and shows the voter completion (votes.old, 5 records, floor 410)",
      vjVoterEn && window.__vjRec.length === 1 && vjVoterCall[0] === "voter" && vjVoterCall[1] === vjDigestVoter && !/reauthPass/.test(vjVoterTxt) && (await hasAction("vj:recover:voter")) && /Recovered\. Start automatic attestations from Staking & Voting when ready\./.test(vjVoterTxt) && /kept byte-for-byte as votes\.old/.test(vjVoterTxt) && /slot 410/.test(rowIn(modal(), "Finality floor carried")) && /5/.test(rowIn(modal(), "Records carried")),
      JSON.stringify({ calls: window.__vjRec, txt: vjVoterTxt.slice(0, 200) }));
    await closeTop();
    await z.refreshStatus(true); await sleep(240);
    const vjVPost = S.status.voter.vote_journal || {};
    step("recovery: after voter recovery the refreshed status is done, the Voting tab banner disappears and the voter status block shows recovered",
      vjVPost.recovery_phase === "done" && vjVPost.recoverable === false && !q("#vjBannerVoter") && !!q("#vjStatusVoter") && /recovered at/.test(txt(q("#vjStatusVoter"))) && !/blocked — written on another device/.test(rowIn(cardEl("Voter Process"), "Vote journal")),
      JSON.stringify({ phase: vjVPost.recovery_phase, rec: vjVPost.recoverable, row: rowIn(cardEl("Voter Process"), "Vote journal") }));

    // (12) both journals recoverable: each screen shows its own banner
    await reset();
    await fetch("/__state?vj=both&vjleak=1&fresh=92"); await z.refreshStatus(true); await sleep(220);
    z.openTab("wallet"); await sleep(320);
    const vjBothW = q("#vjBannerWallet");
    const vjBothWNoV = !q("#vjBannerVoter");
    z.openTab("staking", "overview"); await sleep(340);
    const vjBothOvW = q("#vjBannerWallet");
    const vjBothOvV = q("#vjBannerVoter");
    const vjBothAlso = !!vjBothOvV && /Also: the finality voter's history belongs to another device\./.test(txt(vjBothOvV));
    z.openSub("voting"); await sleep(300);
    const vjBothVotingV = q("#vjBannerVoter");
    const vjBothVotingW = q("#vjBannerWallet");
    step("recovery: with both journals recoverable each screen shows its own banner (wallet screen → wallet only; Overview → both with the Also line; Voting → voter only)",
      !!vjBothW && vjBothWNoV && !!vjBothOvW && !!vjBothOvV && vjBothAlso && !!vjBothVotingV && !vjBothVotingW,
      JSON.stringify({ w: !!vjBothW, wNoV: vjBothWNoV, ovW: !!vjBothOvW, ovV: !!vjBothOvV, also: vjBothAlso, votingV: !!vjBothVotingV, votingW: !!vjBothVotingW }));

    // (13) damaged / unconfirmed never-recoverable: no banner, no Review, no status block
    await fetch("/__state?vj=damaged&fresh=92"); await z.refreshStatus(true); await sleep(200);
    z.openTab("wallet"); await sleep(280);
    const vjDamTxt = txt("#view");
    const vjDamNoBanner = !q(".vj-banner") && !/Automatic attestations stopped/.test(vjDamTxt) && !anyBtn(q("#view"), "Review recovery") && !q("#vjStatusWallet") && !anyBtn(q("#view"), "View redacted details");
    await fetch("/__state?vj=unconfirmed&fresh=92"); await z.refreshStatus(true); await sleep(200);
    const vjUncNo = !q(".vj-banner") && !/Automatic attestations stopped/.test(txt("#view")) && !anyBtn(q("#view"), "Review recovery");
    step("recovery: damaged and unconfirmed (host_mismatch not confirmed) journals are never recoverable: no banner, no Review button, no status block",
      vjDamNoBanner && vjUncNo, JSON.stringify({ damaged: vjDamNoBanner, unconfirmed: vjUncNo, head: vjDamTxt.slice(0, 120) }));

    // (14) last_error mentioning another machine with typed status ok: no banner, existing wallet error banner kept
    await fetch("/__state?vj=ok&vjlast=1&fresh=92"); await z.refreshStatus(true); await sleep(240);
    const vjOkTxt = txt("#view");
    step("recovery: a wallet last_error containing 'another machine' does NOT trigger the banner when the typed vote_journal status is ok, and the existing Wallet service error banner stays",
      !q(".vj-banner") && !/Automatic attestations stopped/.test(vjOkTxt) && !anyBtn(q("#view"), "Review recovery") && /Wallet service:/.test(vjOkTxt) && /another machine/.test(vjOkTxt) && !!q("#view .banner.bad"),
      vjOkTxt.slice(0, 220));

    // (15) Staking Overview with the wallet journal blocked: daemon card + Start automatic attestations routes to Review
    await reset();
    await fetch("/__state?vj=wallet&vjlast=1&fresh=92&daemon=0"); await z.refreshStatus(true); await sleep(220);
    z.openTab("staking", "overview"); await sleep(360);
    const vjOvTxt2 = txt("#view");
    const vjDaemonCardTxt = cardText("Staking Daemon");
    step("recovery: Staking & Voting → Overview shows the wallet banner and the Staking Daemon card reads Stopped — voting history belongs to another device with Review recovery (no raw Wallet service text)",
      !!q("#vjBannerWallet") && !q("#vjBannerVoter") && /Stopped — voting history belongs to another device/.test(vjDaemonCardTxt) && !!btn(cardEl("Staking Daemon"), "Review recovery", true) && !/Wallet service:/.test(vjOvTxt2) && !/move it aside/.test(vjOvTxt2) && /Stopped — voting history belongs to another device/.test(rowIn(cardEl("Staking Daemon"), "Status")),
      vjDaemonCardTxt.slice(0, 240));
    const vjStartBtn = btn(cardEl("Staking Daemon"), "Start automatic attestations", true);
    if (vjStartBtn) vjStartBtn.click();
    await until(() => modal() && /Review recovery/.test(mtext()), 3000);
    await sleep(220);
    const vjStartOpenedReview = !!modal() && /Review recovery/.test(mtext()) && !/Explicit opt-in/.test(mtext()) && !(await hasAction("daemon:start"));
    step("recovery: Start automatic attestations with a typed wallet blocker opens Review recovery instead of the consent dialog or POST /api/wallet/daemon",
      !!vjStartBtn && vjStartOpenedReview, JSON.stringify({ btn: !!vjStartBtn, actions: (await actions()).slice(-5) }));
    if (modal()) await closeTop();

    // (16) Cancel dismisses the banner for this session only
    const vjB0 = q("#vjBannerWallet");
    const vjCancelBtn = vjB0 && btn(vjB0, "Cancel", true);
    if (vjCancelBtn) vjCancelBtn.click();
    await sleep(180);
    await z.refreshStatus(true); await sleep(180);
    const vjDismissedNow = !q("#vjBannerWallet") && !/Automatic attestations stopped/.test(txt("#view")) && !!S.vjDismissed && S.vjDismissed.wallet === true;
    const vjNoRecoverAction = !(await hasAction("vj:recover"));
    step("recovery: Cancel dismisses the banner for this session only (no recovery call, nothing renamed, stays dismissed across a status refresh)",
      !!vjCancelBtn && vjDismissedNow && vjNoRecoverAction && !/rename/i.test(txt("#view")),
      JSON.stringify({ dismissed: S.vjDismissed, last: (await actions()).slice(-4) }));
    S.vjDismissed = {};
    await z.refreshStatus(true); await sleep(160);

    // (17) resume variant: preserved archive fields + preserved archive digest passed to recoverVoteJournal
    window.__vjRec.length = 0;
    await reset();
    await fetch("/__state?vj=resume&vjleak=1&fresh=92"); await z.refreshStatus(true); await sleep(220);
    await vjOpenWallet();
    const vjResB = q("#vjBannerWallet");
    const vjResDetailsBtn = vjResB && btn(vjResB, "View redacted details", true);
    if (vjResDetailsBtn) vjResDetailsBtn.click();
    await until(() => modal() && /View redacted details/.test(mtext()), 2500);
    const vjResDet = mtext();
    const vjResDtOk = /Missing \(missing\)/.test(vjDRow("Status")) && /a preserved archive exists \(ok\)/.test(vjDRow("Preserved archive")) && vjDRow("Archive status") === "ok" && /different device\/installation/.test(vjDRow("Archive host binding")) && vjDRow("Archive records") === "7" && vjDRow("Archive floor") === "slot 420" && !new RegExp(vjDigestAside).test(vjResDet) && !/[0-9a-f]{64}/.test(vjResDet) && !/\/data\//.test(vjResDet);
    await closeTop();
    await vjReviewReopen("wallet");
    await vjTick();
    const vjResPre = txt(q("#vjPreflight"));
    q("#vjRecoverBtn").click();
    await until(() => modal() && /Voting history recovered/.test(mtext()), 5000);
    const vjResCall = window.__vjRec[0] || [];
    step("recovery: resume variant (live journal missing, preserved archive present) lists the archive fields and passes the preserved archive digest to recoverVoteJournal",
      vjResDtOk && /Preflight passed: ready to migrate/.test(vjResPre) && window.__vjRec.length === 1 && vjResCall[0] === "wallet" && vjResCall[1] === vjDigestAside && /kept byte-for-byte as z0-wallet\.votes\.old/.test(mtext()) && !new RegExp(vjDigestAside).test(mtext()),
      JSON.stringify({ dt: vjResDtOk, pre: vjResPre.slice(0, 120), calls: window.__vjRec }));
    await closeTop();

    // (18) repeated taps: one native call
    window.__vjRec.length = 0;
    await fetch("/__state?vj=wallet&fresh=92"); await z.refreshStatus(true); await sleep(200);
    await vjReviewReopen("wallet");
    await vjTick();
    const vjRB = q("#vjRecoverBtn");
    vjRB.click(); vjRB.click();
    const vjRB2 = q("#vjRecoverBtn");
    if (vjRB2) vjRB2.click();
    await until(() => modal() && /Voting history recovered/.test(mtext()), 5000);
    step("recovery: repeated taps on Recover call the native bridge once (button disabled on first click, single flight)",
      window.__vjRec.length === 1 && (await hasAction("vj:recover:wallet")), JSON.stringify(window.__vjRec));
    await closeTop();

    // (19) already_migrated wording (preflight would + helper result)
    window.__vjRec.length = 0;
    await fetch("/__state?vj=wallet&fresh=92&vjprep=already"); await z.refreshStatus(true); await sleep(200);
    await vjReviewReopen("wallet");
    const vjPrepAlready = txt(q("#vjPreflight"));
    await closeTop();
    await fetch("/__state?vjprep=&vjrec=already"); await z.refreshStatus(true); await sleep(200);
    await vjReviewReopen("wallet");
    await vjTick();
    q("#vjRecoverBtn").click();
    await until(() => modal() && /Voting history recovered/.test(mtext()), 5000);
    const vjAlreadyTxt = mtext();
    step("recovery: already_migrated (preflight would + helper result) says it was already recovered and still shows the start reminder (no reward promise)",
      /already recovered on this device — no changes are needed/.test(vjPrepAlready) && /already recovered on this device — no changes were needed/.test(vjAlreadyTxt) && /Recovered\. Start automatic attestations from Staking & Voting when ready\./.test(vjAlreadyTxt) && /No reward is promised/.test(vjAlreadyTxt),
      JSON.stringify({ prep: vjPrepAlready.slice(0, 100), txt: vjAlreadyTxt.slice(0, 200) }));
    await closeTop();

    // restore the fixture and native bridge for the final report steps
    window.__vjRec.length = 0; window.__vjPrep.length = 0; window.__vjBackup.length = 0;
    S.vj = null;
    S.vjDismissed = {};
    if (vjPrevNative) window.Z0Native = vjPrevNative;
    else { try { delete window.Z0Native; } catch (e) {} }
    await setState("full");
    z.startPolling();
    click(nav("Overview"));
    await sleep(400);

    // ---------------------------------------------------------------- v3.2.0 theme pack (picker, persistence, per-theme eyes, charts, contrast, recovery/saver)
    const thPrevPrefs = JSON.stringify(S.prefs);
    const thCookie = () => { const m = document.cookie.match(/(?:^|;\s*)z0ui=([^;]*)/); return m ? JSON.parse(decodeURIComponent(m[1])) : null; };
    const thSetCookie = (v) => { document.cookie = "z0ui=" + encodeURIComponent(v) + "; path=/; max-age=31536000; SameSite=Strict"; };
    const thRoot = document.documentElement;
    const thPicked = () => qa("#view [data-gz-choice]").filter((b) => b.getAttribute("aria-pressed") === "true").map((b) => b.getAttribute("data-gz-choice"));
    const thChoice = (key) => q('#view [data-gz-choice="' + key + '"]');
    const thPick = async (key) => { const b = thChoice(key); if (!b) return false; b.focus(); b.click(); await sleep(90); return true; };
    const thRgb = (s) => {
      s = String(s == null ? "" : s).trim();
      if (!s) return null;
      if (s[0] === "#") {
        let h = s.slice(1);
        if (h.length === 3) h = h.split("").map((c) => c + c).join("");
        if (h.length === 8) return { r: parseInt(h.slice(0, 2), 16), g: parseInt(h.slice(2, 4), 16), b: parseInt(h.slice(4, 6), 16), a: parseInt(h.slice(6, 8), 16) / 255 };
        if (h.length === 6) return { r: parseInt(h.slice(0, 2), 16), g: parseInt(h.slice(2, 4), 16), b: parseInt(h.slice(4, 6), 16), a: 1 };
        return null;
      }
      const m = s.match(/rgba?\(([^)]+)\)/);
      if (!m) return null;
      const p = m[1].split(",").map((x) => Number(x.trim()));
      return { r: p[0], g: p[1], b: p[2], a: p.length > 3 ? p[3] : 1 };
    };
    const thBlend = (fg, bg) => ({ r: fg.r * fg.a + bg.r * (1 - fg.a), g: fg.g * fg.a + bg.g * (1 - fg.a), b: fg.b * fg.a + bg.b * (1 - fg.a), a: 1 });
    const thLum = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); }; return 0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b); };
    const thCr = (a, b) => { const la = thLum(a), lb = thLum(b); const hi = Math.max(la, lb), lo = Math.min(la, lb); return (hi + 0.05) / (lo + 0.05); };
    const thTok = (name) => getComputedStyle(thRoot).getPropertyValue(name).trim();
    const thColorList = (s) => { const out = []; const re = /#[0-9a-fA-F]{3,8}\b|rgba?\([^)]+\)/g; let m; while ((m = re.exec(String(s || "")))) { const c = thRgb(m[0]); if (c) out.push(c); } return out; };
    const thSameColor = (a, b) => !!a && !!b && Math.abs(a.r - b.r) < 1.5 && Math.abs(a.g - b.g) < 1.5 && Math.abs(a.b - b.b) < 1.5;
    const thVarColor = (name) => { const d = document.createElement("div"); d.style.backgroundColor = "var(" + name + ")"; document.body.appendChild(d); const c = thRgb(getComputedStyle(d).backgroundColor); document.body.removeChild(d); return c; };
    await setThemeChoice("dark");
    z.stopPolling();
    await sleep(120);
    click(nav("Settings"));
    await sleep(280);
    sub("Appearance");
    await sleep(320);
    // (1) picker structure, aria state, painted previews and CSS-gradient fallback
    const thChoices = qa("#view .gz-choice");
    const thClassics = qa("#view .gz-classic");
    const thLegend = q("#view .gz-options legend");
    step("theme: Settings → Appearance renders a Theme fieldset with five choices — illustrated Eclipse/Nineveh/Kyoto cards and classic Dark/Light toggles",
      !!q("#view fieldset.gz-options") && !!thLegend && txt(thLegend) === "Theme" &&
      thChoices.length === 3 && thClassics.length === 2 &&
      thChoices.map((b) => b.getAttribute("data-gz-choice")).join(",") === "eclipse,nineveh,kyoto" &&
      thClassics.map((b) => b.getAttribute("data-gz-choice")).join(",") === "dark,light" &&
      thChoices.concat(thClassics).every((b) => b.tagName === "BUTTON" && b.type === "button" && visible(b) && b.getBoundingClientRect().height >= 48) &&
      /Eclipse/.test(txt(thChoices[0])) && /Turquoise iris/.test(txt(thChoices[0])) && /Nineveh/.test(txt(thChoices[1])) && /Kyoto/.test(txt(thChoices[2])) &&
      thClassics.every((b) => /^(Dark|Light)/.test(txt(b).trim())),
      JSON.stringify({ choices: thChoices.map((b) => txt(b)), classics: thClassics.map((b) => txt(b)) }));
    step("theme: exactly one choice is aria-pressed=true (Dark by default); all five choices are native button toggles with aria-pressed true/false",
      thPicked().join(",") === "dark" && thChoices.concat(thClassics).length === 5 &&
      thChoices.concat(thClassics).every((b) => b.getAttribute("aria-pressed") === "true" || b.getAttribute("aria-pressed") === "false"),
      JSON.stringify(thPicked()));
    const thThumbs = qa("#view [data-gz-mini]").map((slot) => {
      const k = slot.getAttribute("data-gz-mini");
      const c = slot.querySelector("canvas");
      return { key: k, has: !!c, w: c ? c.width : 0, h: c ? c.height : 0, drawn: c ? canvasDrawn('#view .gz-thumb[data-gz-mini="' + k + '"] canvas') : false, fallback: slot.getAttribute("data-fallback"), gradient: /gradient/.test(getComputedStyle(slot).backgroundImage), ariaHidden: c ? c.getAttribute("aria-hidden") : "" };
    });
    const thFbHost = document.createElement("div");
    const thFbSlot = document.createElement("span");
    thFbSlot.setAttribute("data-gz-mini", "eclipse");
    thFbSlot.appendChild = () => { throw new Error("canvas unavailable"); };
    thFbHost.appendChild(thFbSlot);
    let thFbFlag = "";
    try { GabaraLooks.thumbnails(thFbHost); thFbFlag = thFbSlot.getAttribute("data-fallback") || ""; } catch (e) { thFbFlag = "throw"; }
    step("theme: Eclipse/Nineveh/Kyoto previews are painted local 296x156 canvases (aria-hidden) over CSS-gradient fallbacks; a failed paint marks data-fallback",
      thThumbs.length === 3 && thThumbs.every((t) => t.has && t.w === 296 && t.h === 156 && t.drawn && t.gradient && t.ariaHidden === "true" && !t.fallback) && thFbFlag === "true",
      JSON.stringify(thThumbs) + " fb=" + thFbFlag);
    // (2) selection: mapping, cookie, focus, re-render
    const thSelOk = await thPick("eclipse");
    step("theme: selecting Eclipse re-renders the view, sets data-theme=dark + data-gabara=eclipse, saves it in the z0ui cookie and returns focus to the chosen button",
      thSelOk && S.prefs.theme === "eclipse" && thRoot.getAttribute("data-theme") === "dark" && thRoot.getAttribute("data-gabara") === "eclipse" &&
      (thCookie() || {}).theme === "eclipse" && thPicked().join(",") === "eclipse" && document.activeElement === thChoice("eclipse"),
      JSON.stringify({ theme: S.prefs.theme, dt: thRoot.getAttribute("data-theme"), dg: thRoot.getAttribute("data-gabara"), cookie: thCookie() && thCookie().theme, focused: document.activeElement === thChoice("eclipse") }));
    await thPick("nineveh");
    const thNine = thRoot.getAttribute("data-theme") === "dark" && thRoot.getAttribute("data-gabara") === "nineveh" && S.prefs.theme === "nineveh" && thPicked().join(",") === "nineveh" && (thCookie() || {}).theme === "nineveh";
    await thPick("kyoto");
    const thKyotoMap = thRoot.getAttribute("data-theme") === "light" && thRoot.getAttribute("data-gabara") === "kyoto" && S.prefs.theme === "kyoto" && thPicked().join(",") === "kyoto" && (thCookie() || {}).theme === "kyoto";
    step("theme: Nineveh maps to the dark base (data-theme=dark + data-gabara=nineveh) and Kyoto to the light base (data-theme=light + data-gabara=kyoto); the picker highlight follows",
      thNine && thKyotoMap, JSON.stringify({ nine: thNine, kyoto: thKyotoMap }));
    await thPick("light");
    const thLightMap = thRoot.getAttribute("data-theme") === "light" && !thRoot.hasAttribute("data-gabara") && S.prefs.theme === "light" && thPicked().join(",") === "light" && (thCookie() || {}).theme === "light";
    await thPick("dark");
    const thDarkMap = thRoot.getAttribute("data-theme") === "dark" && !thRoot.hasAttribute("data-gabara") && S.prefs.theme === "dark" && thPicked().join(",") === "dark" && (thCookie() || {}).theme === "dark";
    step("theme: classic Light and Dark remove data-gabara and set data-theme light/dark (existing selections are unchanged)",
      thLightMap && thDarkMap, JSON.stringify({ light: thLightMap, dark: thDarkMap }));
    const thBadSaved = JSON.stringify(S.prefs);
    await setThemeChoice("neon");
    await setThemeChoice("");
    await setThemeChoice(null);
    step("theme: setThemeChoice rejects unknown keys without changing the theme or the saved cookie",
      S.prefs.theme === "dark" && thRoot.getAttribute("data-theme") === "dark" && !thRoot.hasAttribute("data-gabara") && JSON.stringify(S.prefs) === thBadSaved && (thCookie() || {}).theme === "dark");
    // (3) persistence: existing z0ui cookie, legacy light/dark, invalid fallback
    const thPrefsNow = JSON.parse(JSON.stringify(S.prefs));
    const thLoadTry = (themeVal) => {
      S.prefs.theme = "dark";
      thSetCookie(JSON.stringify(Object.assign({}, thPrefsNow, { theme: themeVal })));
      loadPrefs();
      return S.prefs.theme;
    };
    const thLoads = { eclipse: thLoadTry("eclipse"), nineveh: thLoadTry("nineveh"), kyoto: thLoadTry("kyoto"), light: thLoadTry("light"), dark: thLoadTry("dark"), bogus: thLoadTry("neon"), num: thLoadTry(42) };
    S.prefs.theme = "dark";
    thSetCookie(JSON.stringify({ collapsed: false, alerts: { storage: true, offline: true, daemon: true } }));
    loadPrefs();
    thLoads.missing = S.prefs.theme;
    thSetCookie(JSON.stringify(thPrefsNow));
    S.prefs.theme = "dark"; loadPrefs(); applyTheme();
    let thNoWebStorage = false;
    try { thNoWebStorage = localStorage.length === 0 && sessionStorage.length === 0; } catch (e) {}
    step("theme: stored preferences reload Eclipse/Nineveh/Kyoto and legacy light/dark from the existing z0ui cookie; an invalid or missing stored theme falls back to Dark; no new browser storage is used",
      thLoads.eclipse === "eclipse" && thLoads.nineveh === "nineveh" && thLoads.kyoto === "kyoto" && thLoads.light === "light" && thLoads.dark === "dark" && thLoads.bogus === "dark" && thLoads.num === "dark" && thLoads.missing === "dark" && thNoWebStorage,
      JSON.stringify(thLoads) + " noWebStorage=" + thNoWebStorage);
    // (4) collapsed sidebar + alert toggles independent of the theme
    toggleSidebar();
    toggleAlert("storage");
    await sleep(140);
    await setThemeChoice("kyoto");
    await sleep(140);
    const thInd1 = S.prefs.collapsed === true && S.prefs.alerts.storage === false && S.prefs.theme === "kyoto" && q("#app").classList.contains("collapsed") && (thCookie() || {}).collapsed === true && thCookie().alerts.storage === false && thCookie().theme === "kyoto";
    toggleSidebar();
    toggleAlert("storage");
    await setThemeChoice("eclipse");
    await sleep(140);
    const thInd2 = S.prefs.collapsed === false && S.prefs.alerts.storage === true && S.prefs.theme === "eclipse" && !q("#app").classList.contains("collapsed") && thCookie().theme === "eclipse" && thCookie().collapsed === false && thCookie().alerts.storage === true;
    step("theme: collapsed sidebar and alert toggles are independent of the theme preference and share the z0ui cookie", thInd1 && thInd2, JSON.stringify({ ind1: thInd1, ind2: thInd2 }));
    // (5) top-bar toggle alternates the base theme
    await thPick("eclipse");
    await sleep(90);
    const thBtnTitleEclipse = q("#themeBtn").getAttribute("title");
    q("#themeBtn").click();
    await sleep(140);
    const thTog1 = S.prefs.theme === "light" && thRoot.getAttribute("data-theme") === "light" && !thRoot.hasAttribute("data-gabara") && thPicked().join(",") === "light" && thBtnTitleEclipse === "Switch to light theme" && (thCookie() || {}).theme === "light";
    await thPick("nineveh");
    q("#themeBtn").click();
    await sleep(140);
    const thTog2 = S.prefs.theme === "light" && thRoot.getAttribute("data-theme") === "light" && !thRoot.hasAttribute("data-gabara") && thPicked().join(",") === "light";
    await thPick("kyoto");
    q("#themeBtn").click();
    await sleep(140);
    const thTog3 = S.prefs.theme === "dark" && thRoot.getAttribute("data-theme") === "dark" && !thRoot.hasAttribute("data-gabara") && thPicked().join(",") === "dark" && q("#themeBtn").getAttribute("title") === "Switch to light theme";
    step("theme: the top-bar sun/moon button alternates the base theme — Eclipse/Nineveh → Light, Kyoto → Dark — updates its title and the Appearance highlight",
      thTog1 && thTog2 && thTog3, JSON.stringify({ eclipseTitle: thBtnTitleEclipse, tog1: thTog1, tog2: thTog2, tog3: thTog3 }));
    // (6) ?theme= boot parameter accepts custom themes in memory only (iframe boot against the same fixture)
    await thPick("dark");
    const thCookieBefore = document.cookie;
    const thFrame = document.createElement("iframe");
    thFrame.style.cssText = "position:absolute;left:-9999px;top:0;width:1024px;height:700px;visibility:hidden";
    thFrame.src = "/?theme=eclipse&shot=1";
    document.body.appendChild(thFrame);
    let thBootOk = false, thBootInfo = "";
    try {
      thBootOk = await until(() => { try { const d = thFrame.contentDocument; return !!(d && d.documentElement && d.documentElement.getAttribute("data-gabara") === "eclipse" && thFrame.contentWindow && thFrame.contentWindow.__z0 && thFrame.contentWindow.__z0.S); } catch (e) { return false; } }, 9000);
      if (thBootOk) {
        const w = thFrame.contentWindow;
        thBootInfo = w.document.documentElement.getAttribute("data-theme") + "/" + w.document.documentElement.getAttribute("data-gabara") + "/" + w.__z0.S.prefs.theme + "/eye=" + !!w.document.querySelector(".gz-real-eye");
        thBootOk = w.document.documentElement.getAttribute("data-theme") === "dark" && w.document.documentElement.getAttribute("data-gabara") === "eclipse" && w.__z0.S.prefs.theme === "eclipse";
      }
    } catch (e) { thBootInfo = "err:" + e.message; }
    thFrame.remove();
    const thCookieAfter = document.cookie;
    const thFrameBad = document.createElement("iframe");
    thFrameBad.style.cssText = "position:absolute;left:-9999px;top:0;width:800px;height:500px;visibility:hidden";
    thFrameBad.src = "/?theme=neon&shot=1";
    document.body.appendChild(thFrameBad);
    let thBootBadOk = false;
    try {
      await until(() => { try { const w = thFrameBad.contentWindow; return !!(w && w.__z0 && w.__z0.S && w.document.documentElement.getAttribute("data-theme") === "dark"); } catch (e) { return false; } }, 9000);
      const w = thFrameBad.contentWindow;
      thBootBadOk = !!w && !!w.__z0 && w.__z0.S.prefs.theme === "dark" && w.document.documentElement.getAttribute("data-theme") === "dark" && !w.document.documentElement.hasAttribute("data-gabara");
    } catch (e) {}
    thFrameBad.remove();
    await sleep(160);
    step("theme: the ?theme= boot parameter accepts a custom theme (eclipse) in memory only — the z0ui cookie is not rewritten — and an invalid ?theme= falls back to the saved Dark theme",
      thBootOk && thCookieBefore === thCookieAfter && (thCookie() || {}).theme === "dark" && thBootBadOk,
      JSON.stringify({ boot: thBootInfo, sameCookie: thCookieBefore === thCookieAfter, bad: thBootBadOk }));
    // (7) Eclipse kit eye: geometry, gating (pixel probe), background, teardown
    const thKit = () => { const h = q("#view [data-wallet-eye-host]"); return { host: h, canvas: h && h.querySelector("canvas.gz-real-eye"), label: q("#view [data-wallet-eye-label]"), ring: q("#view .hero-ring") }; };
    const thKitDrawn = () => renderedEye(thKit().canvas);
    await setState("full");
    S.prefs.theme = "eclipse"; applyTheme();
    z.openTab("overview");
    await sleep(380);
    await until(() => thKit().canvas, 3000);
    await until(() => thKitDrawn() === "open", 2500);
    await sleep(350);
    let thK = thKit();
    const thRingR = thK.ring.getBoundingClientRect();
    const thHeroLR = q("#view .hero-left").getBoundingClientRect();
    const thCanR = thK.canvas.getBoundingClientRect();
    step("theme: Eclipse mounts the large local kit eye (canvas.gz-real-eye, 924x528) in the 54%-wide hero ring, contained and non-interactive, with the existing screen-reader status label",
      !!thK.host && !!thK.canvas && thK.canvas.width === 924 && thK.canvas.height === 528 &&
      qa("#view [data-wallet-eye-host] canvas").length === 1 && !thK.host.querySelector(".gabara-iris") && !thK.host.querySelector("svg") &&
      thK.canvas.getAttribute("aria-hidden") === "true" && getComputedStyle(thK.canvas).pointerEvents === "none" && !thK.host.hasAttribute("onclick") && !thK.canvas.hasAttribute("onclick") &&
      !!thK.label && thK.label.className === "sr-only" && thK.label.getAttribute("role") === "status" && !thK.host.contains(thK.label) &&
      Math.abs(thRingR.width - thHeroLR.width * 0.54) <= 2 && Math.abs(thRingR.height - thHeroLR.height) <= 2 && Math.abs(thRingR.right - thHeroLR.right) <= 2 &&
      thCanR.left >= thRingR.left - 1 && thCanR.right <= thRingR.right + 1 && thCanR.top >= thRingR.top - 1 && thCanR.bottom <= thRingR.bottom + 1 &&
      getComputedStyle(thK.ring).backgroundImage === "none" && getComputedStyle(thK.ring).backgroundColor === "rgba(0, 0, 0, 0)" &&
      qa("#view .hero-left .gz-scenery").length === 1 && getComputedStyle(q("#view .hero-left .gz-scenery")).zIndex === "-1",
      JSON.stringify({ ring: [Math.round(thRingR.width), Math.round(thRingR.height)], heroL: [Math.round(thHeroLR.width), Math.round(thHeroLR.height)], can: [Math.round(thCanR.width), Math.round(thCanR.height)], state: thK.host && thK.host.dataset.eyeState }));
    step("theme: Eclipse eye — unlocked wallet opens the kit eye (rendered pixel probe) with the existing unlocked status text",
      thK.host.dataset.eyeState === "unlocked" && thKitDrawn() === "open" && /Wallet unlocked — spending session open, eye open/.test(txt(thK.label)),
      JSON.stringify({ state: thK.host.dataset.eyeState, drawn: thKitDrawn() }));
    await setState("locked");
    await sleep(700);
    await until(() => thKitDrawn() === "closed", 2200);
    thK = thKit();
    step("theme: Eclipse eye — locked wallet shows closed lids (rendered pixel probe) and the locked label",
      thK.host.dataset.eyeState === "locked" && thKitDrawn() === "closed" && /Wallet locked — spending locked, eye closed/.test(txt(thK.label)),
      JSON.stringify({ state: thK.host.dataset.eyeState, drawn: thKitDrawn() }));
    await setState("restricted");
    await sleep(700);
    await until(() => thKitDrawn() === "closed", 2200);
    thK = thKit();
    step("theme: Eclipse eye — attestation-only (restricted signer) keeps the kit eye closed with the attestation label",
      thK.host.dataset.eyeState === "attest-only" && thKitDrawn() === "closed" && /Automatic attestations running — spending locked, eye closed/.test(txt(thK.label)),
      JSON.stringify({ state: thK.host.dataset.eyeState, drawn: thKitDrawn() }));
    const thRealFetch = window.fetch;
    window.fetch = (u, o) => (String(u).indexOf("/api/status") === 0 ? Promise.reject(new Error("offline")) : thRealFetch.call(window, u, o));
    await z.refreshStatus(true);
    await sleep(160);
    thK = thKit();
    const thOfflineClosed = !S.connected && thK.host.dataset.eyeState === "unknown" && thKitDrawn() === "closed" && /Wallet status unknown — eye closed/.test(txt(thK.label));
    window.fetch = thRealFetch;
    await setState("full");
    await sleep(750);
    await until(() => thKitDrawn() === "open", 2500);
    step("theme: Eclipse eye — lost connection marks the wallet unknown and closes the kit eye; reconnect refreshes and reopens",
      thOfflineClosed && thKit().host.dataset.eyeState === "unlocked" && thKitDrawn() === "open",
      JSON.stringify({ offline: thOfflineClosed, state: thKit().host && thKit().host.dataset.eyeState, drawn: thKitDrawn() }));
    const thHiddenBox = { v: true };
    Object.defineProperty(document, "hidden", { configurable: true, get: () => thHiddenBox.v });
    const thBgHost = thKit().host;
    const thBgStates = [];
    const thMo = new MutationObserver(() => thBgStates.push(thBgHost.dataset.eyeState || ""));
    thMo.observe(thBgHost, { attributes: true, attributeFilter: ["data-eye-state"] });
    document.dispatchEvent(new Event("visibilitychange"));
    await sleep(150);
    const thClosedHidden = thKitDrawn() === "closed" && thBgHost.dataset.eyeState === "unknown";
    await fetch("/__state?set=locked");
    thHiddenBox.v = false;
    document.dispatchEvent(new Event("visibilitychange"));
    await sleep(850);
    const thRetLocked = thKitDrawn() === "closed" && thBgHost.dataset.eyeState === "locked" && thBgStates.indexOf("unlocked") < 0 && /Wallet locked — spending locked, eye closed/.test(txt(thKit().label));
    step("theme: Eclipse eye — backgrounding closes the kit eye; returning refreshes the locked state before opening (no stale reopen)",
      thClosedHidden && thRetLocked, JSON.stringify(thBgStates));
    thHiddenBox.v = true;
    document.dispatchEvent(new Event("visibilitychange"));
    await sleep(150);
    const thClosedHidden2 = thKitDrawn() === "closed" && thBgHost.dataset.eyeState === "unknown";
    await fetch("/__state?set=full");
    await z.refreshStatus(true);
    await sleep(120);
    thHiddenBox.v = false;
    document.dispatchEvent(new Event("visibilitychange"));
    await sleep(900);
    delete document.hidden;
    step("theme: Eclipse eye — returning while still unlocked refreshes then reopens the kit eye",
      thClosedHidden2 && thKitDrawn() === "open" && thBgHost.dataset.eyeState === "unlocked",
      JSON.stringify({ closed: thClosedHidden2, drawn: thKitDrawn(), state: thBgHost.dataset.eyeState }));
    thMo.disconnect();
    z.stopPolling();
    const thOrigRaf = window.requestAnimationFrame, thOrigCaf = window.cancelAnimationFrame;
    let thRafCalls = 0;
    const thRafPending = new Set();
    window.requestAnimationFrame = (cb) => { thRafCalls++; let id = 0; id = thOrigRaf.call(window, (t) => { thRafPending.delete(id); cb(t); }); thRafPending.add(id); return id; };
    window.cancelAnimationFrame = (id) => { thRafPending.delete(id); return thOrigCaf.call(window, id); };
    z.openTab("staking");
    await sleep(360);
    const thTeardown = !q("#view [data-wallet-eye-host]") && z.walletEyeDebug().mounted === false && qa("canvas.gz-real-eye").length === 0;
    thRafCalls = 0;
    z.openTab("overview");
    await sleep(260);
    await until(() => thKit().canvas, 3000);
    step("theme: Eclipse eye — leaving hero pages destroys the kit eye (no orphan canvas or mounted instance) and a fresh mount snaps to the confirmed open state without rAF",
      thTeardown && thKitDrawn() === "open" && qa("canvas.gz-real-eye").length === 1 && thRafCalls === 0 && thRafPending.size === 0,
      JSON.stringify({ teardown: thTeardown, raf: thRafCalls, drawn: thKitDrawn() }));
    // theme-change remounts: one canvas, no orphan instances, no leaked visibilitychange listeners
    const thOrigAdd = EventTarget.prototype.addEventListener;
    const thOrigRem = EventTarget.prototype.removeEventListener;
    let thVisNet = 0;
    EventTarget.prototype.addEventListener = function (type, fn, opts) { if (this === document && type === "visibilitychange") thVisNet++; return thOrigAdd.call(this, type, fn, opts); };
    EventTarget.prototype.removeEventListener = function (type, fn, opts) { if (this === document && type === "visibilitychange") thVisNet--; return thOrigRem.call(this, type, fn, opts); };
    const thSeq = ["nineveh", "eclipse", "kyoto", "eclipse", "dark", "eclipse"];
    const thSeqOk = [];
    for (const thKey of thSeq) {
      await setThemeChoice(thKey);
      await sleep(280);
      if (thKey === "eclipse") thSeqOk.push(qa("#view [data-wallet-eye-host] canvas").length === 1 && !!thKit().canvas && !q("#view .gabara-iris") && thKitDrawn() === "open" && qa("canvas.gz-real-eye").length === 1);
      else thSeqOk.push(qa("#view [data-wallet-eye-host] canvas.gabara-iris").length === 1 && qa("canvas.gz-real-eye").length === 0 && renderedEye(q("#view [data-wallet-eye-host] canvas.gabara-iris")) === "open");
    }
    EventTarget.prototype.addEventListener = thOrigAdd;
    EventTarget.prototype.removeEventListener = thOrigRem;
    step("theme: changing themes on a hero page remounts the right eye (classic .gabara-iris for Dark/Nineveh/Kyoto, kit .gz-real-eye for Eclipse) with one canvas, no orphan instances and no leaked visibilitychange listeners",
      thSeqOk.every(Boolean) && thSeqOk.length === 6 && thVisNet === 0 && qa("canvas.gz-real-eye, canvas.gabara-iris").length === 1 && z.walletEyeDebug().mounted === true && z.walletEyeDebug().hostConnected === true,
      JSON.stringify({ seq: thSeqOk, visNet: thVisNet }));
    const thIdle0 = thRafCalls;
    await sleep(700);
    step("theme: no animation frames run while the Eclipse kit eye is idle", thRafCalls === thIdle0 && thRafPending.size === 0, "raf=" + (thRafCalls - thIdle0));
    // classic eye in the other four themes (104 px in Dark/Light; round 55 px accent badge in Nineveh/Kyoto)
    const thClassicGeo = {};
    for (const thKey of ["dark", "light", "nineveh", "kyoto"]) {
      await setThemeChoice(thKey);
      await sleep(280);
      const thRing = q("#view .hero-ring");
      const thCs = getComputedStyle(thRing);
      const thRr = thRing.getBoundingClientRect();
      const thCvs = q("#view [data-wallet-eye-host] canvas.gabara-iris");
      thClassicGeo[thKey] = { w: Math.round(thRr.width), h: Math.round(thRr.height), r: thCs.borderRadius, ov: thCs.overflow, bg: thCs.backgroundColor, accent: thVarColor("--gz-accent"), canvas: !!thCvs, drawn: renderedEye(thCvs), kit: qa("canvas.gz-real-eye").length };
    }
    step("theme: Dark and Light keep the classic 104 px eye; Nineveh and Kyoto show the classic eye in a round 55 px accent badge (border-radius 50%, clipped)",
      thClassicGeo.dark.w === 104 && thClassicGeo.dark.h === 104 && thClassicGeo.light.w === 104 && thClassicGeo.light.h === 104 &&
      ["dark", "light", "nineveh", "kyoto"].every((k) => thClassicGeo[k].canvas && thClassicGeo[k].drawn === "open" && thClassicGeo[k].kit === 0) &&
      thClassicGeo.nineveh.w === 55 && thClassicGeo.nineveh.h === 55 && thClassicGeo.nineveh.r === "50%" && thClassicGeo.nineveh.ov === "hidden" &&
      thClassicGeo.kyoto.w === 55 && thClassicGeo.kyoto.h === 55 && thClassicGeo.kyoto.r === "50%" && thClassicGeo.kyoto.ov === "hidden" &&
      thSameColor(thRgb(thClassicGeo.nineveh.bg), thClassicGeo.nineveh.accent) && thSameColor(thRgb(thClassicGeo.kyoto.bg), thClassicGeo.kyoto.accent),
      JSON.stringify(thClassicGeo));
    // fallback: kit mount throws under Eclipse -> classic .gabara-iris, contained and centred; flag false until a kit mount succeeds
    await setThemeChoice("eclipse");
    await sleep(280);
    const thOrigGetCtx = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function () { if (this.className === "gz-real-eye") throw new Error("forced kit canvas failure"); return thOrigGetCtx.apply(this, arguments); };
    await setThemeChoice("dark");
    await sleep(240);
    await setThemeChoice("eclipse");
    await sleep(320);
    HTMLCanvasElement.prototype.getContext = thOrigGetCtx;
    const thFbHostEl = q("#view [data-wallet-eye-host]");
    const thFbRing = q("#view .hero-ring");
    const thFbCanvas = thFbHostEl && thFbHostEl.querySelector("canvas.gabara-iris");
    const thFbKitN = qa("canvas.gz-real-eye").length;
    let thFbGeo = null;
    if (thFbCanvas) {
      const cr = thFbCanvas.getBoundingClientRect(), rr = thFbRing.getBoundingClientRect(), cs = getComputedStyle(thFbCanvas);
      thFbGeo = { cw: Math.round(cr.width), ch: Math.round(cr.height), rw: Math.round(rr.width), rh: Math.round(rr.height), fit: cs.objectFit, tr: cs.transform, inside: cr.left >= rr.left - 1 && cr.right <= rr.right + 1 && cr.top >= rr.top - 1 && cr.bottom <= rr.bottom + 1, cx: Math.round((cr.left + cr.right) / 2 - (rr.left + rr.right) / 2), cy: Math.round((cr.top + cr.bottom) / 2 - (rr.top + rr.bottom) / 2) };
    }
    const thFbDrawn = renderedEye(thFbCanvas);
    // with the kit working again, a forced sync now replaces the classic fallback with the kit eye (the fallback flag was false)
    z.syncWalletEye({ force: true });
    await sleep(260);
    const thFbRecovered = !!thKit().canvas && qa("canvas.gz-real-eye").length === 1 && !q("#view .gabara-iris") && qa("#view [data-wallet-eye-host] canvas").length === 1 && thKitDrawn() === "open";
    step("theme: if the kit eye mount throws, Eclipse falls back to the classic .gabara-iris eye contained and centred in the large ring, and the next sync (canvas healthy again) swaps it for the kit eye",
      !!thFbCanvas && thFbKitN === 0 && !!thFbGeo && thFbGeo.fit === "contain" && thFbGeo.tr === "none" && thFbGeo.inside && Math.abs(thFbGeo.cx) <= 2 && Math.abs(thFbGeo.cy) <= 2 && thFbGeo.cw <= thFbGeo.rw + 1 && thFbGeo.ch <= thFbGeo.rh + 1 && thFbDrawn === "open" && thFbRecovered,
      JSON.stringify({ geo: thFbGeo, drawn: thFbDrawn, recovered: thFbRecovered, kits: thFbKitN }));
    const thKitNode = thKit().canvas;
    z.syncWalletEye({ force: true }); await sleep(140);
    z.syncWalletEye({ force: true }); await sleep(140);
    step("theme: repeated syncs with a healthy kit eye keep the same mounted .gz-real-eye canvas (no remount)",
      !!thKitNode && thKit().canvas === thKitNode && qa("canvas.gz-real-eye").length === 1 && thKitDrawn() === "open");
    // (8) theme switching: no network request, balances/locks/staking/previews untouched
    await setState("full");
    z.openTab("wallet");
    await until(() => S.extra.balance && S.extra.transfers, 6000);
    await sleep(260);
    S.sendPreview = { ok: true, to: "z01fixturepreview", amount: "1.5", fee: "default", max_inputs: 1, out: "synthetic preview" };
    const thSnap = () => JSON.stringify({ bal: S.extra.balance, tx: (S.extra.transfers.transfers || []).length, bonds: S.bonds && S.bonds.count, wallet: S.status.wallet, alerts: S.prefs.alerts, collapsed: S.prefs.collapsed, sp: S.sendPreview, forms: S.forms });
    const thSnapBefore = thSnap();
    const thHeroBefore = txt(q("#view .hero"));
    let thFetchCount = 0;
    const thRealFetch2 = window.fetch;
    window.fetch = function (u, o) { thFetchCount++; return thRealFetch2.apply(window, arguments); };
    z.stopPolling();
    for (const thKey of ["eclipse", "nineveh", "kyoto", "light", "dark", "eclipse"]) { await setThemeChoice(thKey); await sleep(220); }
    window.fetch = thRealFetch2;
    const thSnapAfter = thSnap();
    const thHeroAfter = txt(q("#view .hero"));
    S.sendPreview = null;
    step("theme: switching themes issues no network request and leaves balances, lock state, staking data, forms and previews untouched",
      thFetchCount === 0 && thSnapBefore === thSnapAfter && thHeroAfter === thHeroBefore && /513\.4600 Z0/.test(thHeroAfter) && z.walletEyeDebug().mounted === true,
      JSON.stringify({ fetches: thFetchCount, same: thSnapBefore === thSnapAfter, hero: thHeroAfter === thHeroBefore }));
    // (9) charts redraw from the theme tokens
    z.openTab("overview");
    await sleep(380);
    await until(() => q("canvas[data-chart='ovRewards']"), 3000);
    const thChartOrig = CanvasRenderingContext2D.prototype.fillText;
    for (const thKey of ["dark", "light", "eclipse", "nineveh", "kyoto"]) {
      await setThemeChoice(thKey);
      await sleep(240);
      const thFills = [];
      CanvasRenderingContext2D.prototype.fillText = function (t, x, y) { if (this.canvas && this.canvas.getAttribute && this.canvas.getAttribute("data-chart")) thFills.push(String(this.fillStyle)); return thChartOrig.apply(this, arguments); };
      try { z.paintCharts(); } finally { CanvasRenderingContext2D.prototype.fillText = thChartOrig; }
      const thMut = thTok("--mut");
      const thMutRgb = thRgb(thMut);
      const thDrawn = canvasDrawn("canvas[data-chart='ovRewards']") && canvasDrawn("canvas[data-chart='ovStorage']") && canvasDrawn("canvas[data-chart='ovHealth']");
      const thMatch = thFills.some((f) => thSameColor(thRgb(f), thMutRgb));
      step("theme: Overview charts redraw from the " + thKey + " theme tokens (axis/label colour --mut " + thMut + ", all three charts non-blank)",
        thDrawn && thFills.length > 0 && thMatch,
        JSON.stringify({ drawn: thDrawn, fills: Array.from(new Set(thFills)).slice(0, 4), mut: thMut, match: thMatch }));
    }
    // (10) WCAG AA contrast probe for all five themes (computed colours over the surfaces where they occur)
    const thProbeHost = document.createElement("div");
    document.body.appendChild(thProbeHost);
    const thStyleOf = (cls, inner) => {
      const el = document.createElement("div");
      el.className = cls;
      let target = el;
      if (inner) { const c = inner === "small" ? document.createElement("small") : document.createElement("span"); if (inner !== "small") c.className = inner; el.appendChild(c); target = c; }
      thProbeHost.appendChild(el);
      const cs = getComputedStyle(target), ce = getComputedStyle(el);
      const out = { color: thRgb(cs.color), bg: thRgb(ce.backgroundColor), img: ce.backgroundImage };
      thProbeHost.removeChild(el);
      return out;
    };
    const thWorst = (color, st, unders) => {
      const stops = thColorList(st.img);
      let worst = 99, where = "";
      for (const u of unders) {
        const bases = stops.length ? stops.map((c) => (c.a >= 0.999 ? c : thBlend(c, u.c))) : [st.bg && st.bg.a > 0.001 ? thBlend(st.bg, u.c) : u.c];
        for (const b of bases) { const r = thCr(color, b); if (r < worst) { worst = r; where = u.name; } }
      }
      return { worst, where };
    };
    const thContrast = (themeKey) => {
      S.prefs.theme = themeKey; applyTheme();
      const bg = thRgb(thTok("--bg"));
      const mk = (n, c) => ({ name: n, c: c || bg });
      const surf = { bg: mk("bg"), bg2: mk("bg-2", thRgb(thTok("--bg-2"))), sidebar: mk("sidebar", thRgb(thTok("--sidebar"))), surface: mk("surface", thRgb(thTok("--surface"))), surface2: mk("surface-2", thRgb(thTok("--surface-2"))), surface3: mk("surface-3", thRgb(thTok("--surface-3"))) };
      const thGlass = thRgb(thTok("--surface-glass"));
      const glassOverBg = mk("glass", thGlass && thGlass.a < 0.999 ? thBlend(thGlass, bg) : (thGlass || bg));
      const cards = thColorList(thTok("--grad-card")).map((c, i) => mk("card" + (i + 1), c.a >= 0.999 ? c : thBlend(c, bg)));
      const allText = [surf.bg, surf.bg2, surf.sidebar, surf.surface, surf.surface2, surf.surface3];
      const chipSurfs = [surf.surface, surf.surface2].concat(cards, [glassOverBg]);
      const chipCats = [surf.surface, surf.surface2, surf.bg, glassOverBg];
      const fails = [], worst = {};
      let pairs = 0;
      const add = (group, label, color, st, unders) => {
        pairs++;
        if (!color) { fails.push(label + ":no-colour"); return; }
        const w = thWorst(color, st, unders);
        if (!worst[group] || w.worst < worst[group].r) worst[group] = { r: w.worst, l: label + "@" + w.where };
        if (w.worst < 4.5) fails.push(label + "=" + w.worst.toFixed(2));
      };
      const plain = { bg: null, img: "none" };
      for (const tok of ["--fg", "--fg-2", "--mut", "--dim"]) for (const s of allText) add("text", tok + "/" + s.name, thRgb(thTok(tok)), plain, [s]);
      for (const cls of ["chip ok", "chip blue", "chip warn", "chip bad", "chip violet"]) { const st = thStyleOf(cls); for (const s of chipSurfs) add("chip", "." + cls.replace(" ", ".") + "/" + s.name, st.color, st, [s]); }
      for (const cls of ["status-chip ok", "status-chip warn", "status-chip bad", "status-chip blue"]) { const st = thStyleOf(cls); for (const s of chipCats) add("status-chip", "." + cls.replace(" ", ".") + "/" + s.name, st.color, st, [s]); }
      for (const cls of ["op-stage done", "op-stage on", "op-stage bad"]) { const st = thStyleOf(cls); for (const s of [surf.surface, surf.surface2]) add("op-stage", "." + cls.replace(" ", ".") + "/" + s.name, st.color, st, [s]); }
      for (const cls of ["ok", "warn", "bad", "info"]) { const st = thStyleOf("saver-metric " + cls, "sv"); add("saver-metric", ".saver-metric." + cls + " .sv/surface-2", st.color, plain, [surf.surface2]); }
      for (const cls of ["warn", "bad", "info"]) { const st = thStyleOf("saver-reason " + cls); add("saver-reason", ".saver-reason." + cls + "/surface", st.color, plain, [surf.surface]); }
      { const st = thStyleOf("banner bad", "vj-also"); for (const s of [surf.bg, surf.surface].concat(cards)) add("vj-also", ".vj-also/.banner.bad/" + s.name, st.color, st, [s]); }
      { const st = thStyleOf("gz-copy", "small"); for (const s of [surf.surface2].concat(cards)) add("picker", ".gz-copy small/" + s.name, st.color, plain, [s]); }
      { const st = thStyleOf("gz-classic"); for (const s of [surf.surface2].concat(cards)) add("picker", ".gz-classic/" + s.name, st.color, st, [s]); }
      { const st = thStyleOf("gz-tick"); add("picker", ".gz-tick/accent", st.color, st, [surf.bg]); }
      {
        const st = thStyleOf("btn btn-primary");
        const stops = thColorList(st.img);
        for (const c of stops) { pairs++; const r = thCr(st.color, c); if (!worst.button || r < worst.button.r) worst.button = { r, l: ".btn-primary/stop" }; if (r < 4.5) fails.push(".btn-primary/stop=" + r.toFixed(2)); }
      }
      // hero text: fg on hero-left surface (custom: --surface-2; dark/light: --bg-2 approximation of --grad-hero)
      add("hero", ".hero-total/fg on surface-2", thRgb(thTok("--fg")), plain, [surf.surface2]);
      return { fails, worst, pairs };
    };
    const thContrastLabels = { dark: "Dark", light: "Light", eclipse: "Eclipse", nineveh: "Nineveh", kyoto: "Kyoto" };
    for (const thKey of ["dark", "light", "eclipse", "nineveh", "kyoto"]) {
      const thRes = thContrast(thKey);
      const thWorstTxt = Object.keys(thRes.worst).map((g) => g + "=" + thRes.worst[g].r.toFixed(2) + " (" + thRes.worst[g].l + ")").join("; ");
      step("theme: WCAG AA contrast probe — " + thContrastLabels[thKey] + ": all " + thRes.pairs + " computed pairs >= 4.5:1 (worst per group: " + thWorstTxt + ")",
        thRes.fails.length === 0, thRes.fails.slice(0, 12).join(" ") || "ok");
    }
    document.body.removeChild(thProbeHost);
    S.prefs.theme = "dark"; applyTheme();
    // (11) custom themes stay within the viewport on Overview, Wallet and Settings → Appearance
    const thOvRes = [];
    for (const thKey of ["eclipse", "nineveh", "kyoto"]) {
      await setThemeChoice(thKey);
      await sleep(220);
      z.openTab("overview"); await sleep(340);
      const thA = document.documentElement.scrollWidth <= window.innerWidth + 1 && q("#view .hero-left").getBoundingClientRect().right <= window.innerWidth + 1;
      z.openTab("wallet"); await sleep(340);
      const thB = document.documentElement.scrollWidth <= window.innerWidth + 1 && q("#view .hero-left").getBoundingClientRect().right <= window.innerWidth + 1;
      click(nav("Settings")); await sleep(280); sub("Appearance"); await sleep(320);
      const thC = document.documentElement.scrollWidth <= window.innerWidth + 1 && qa("#view .gz-choice").every((x) => x.getBoundingClientRect().right <= window.innerWidth + 1);
      thOvRes.push([thKey, thA && thB && thC]);
    }
    step("theme: custom themes render Overview, Wallet and Settings → Appearance within the viewport without horizontal overflow", thOvRes.every((x) => x[1]), JSON.stringify(thOvRes));
    // (12) v3.2.0 recovery banner/modal and Storage Saver panel render in the custom themes without overflow
    const thPrevNative2 = window.Z0Native;
    window.Z0Native = Object.assign({}, thPrevNative2 || {}, {
      deviceSecure: () => true,
      preflightVoteJournal: (kind) => fetch("/api/wallet/vote-journal/prepare", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ kind }) }).then((r) => r.text()),
      recoverVoteJournal: (kind, digest) => fetch("/api/wallet/vote-journal/recover", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ kind, expect_digest: digest, confirm: true }) }).then((r) => r.text()),
    });
    for (const thKey of ["eclipse", "nineveh", "kyoto"]) {
      S.prefs.theme = thKey; applyTheme();
      S.vj = null; S.vjDismissed = {};
      z.stopPolling();
      await vjState("set=full");
      await vjState("vj=wallet&vjlast=1&fresh=92&daemon=0");
      z.openTab("staking", "overview"); await sleep(380);
      const thB1 = q("#vjBannerWallet");
      const thStCard = cardEl("Staking Daemon");
      const thOv1 = !!thB1 && visible(thB1) && thB1.getBoundingClientRect().right <= window.innerWidth + 1 && thB1.scrollWidth <= thB1.clientWidth + 1 && document.documentElement.scrollWidth <= window.innerWidth + 1 && !!thStCard && thStCard.getBoundingClientRect().right <= window.innerWidth + 1 && /voting history belongs to another device/.test(cardText("Staking Daemon"));
      z.openTab("wallet");
      await until(() => S.extra.balance && S.extra.transfers && S.extra.addr, 6000);
      await sleep(300);
      const thB2 = q("#vjBannerWallet");
      const thBannerRed = thRgb(thTok(thRoot.getAttribute("data-theme") === "light" ? "--red-deep" : "--red"));
      const thOv2 = !!thB2 && visible(thB2) && thB2.getBoundingClientRect().right <= window.innerWidth + 1 && thB2.scrollWidth <= thB2.clientWidth + 1 && document.documentElement.scrollWidth <= window.innerWidth + 1 && !!q("#vjStatusWallet") && thSameColor(thRgb(getComputedStyle(thB2).color), thBannerRed);
      const thRb = thB2 && btn(thB2, "Review recovery", true);
      if (thRb) thRb.click();
      let thModalOk = false, thModInfo = "";
      try {
        await until(() => modal() && /Review recovery/.test(mtext()) && q("#vjPreflight") && txt(q("#vjPreflight")).length > 0 && !/Checking the recovery preflight/.test(txt(q("#vjPreflight"))), 6000);
        const thM = modal();
        if (thM) {
          const mr = thM.getBoundingClientRect();
          const ow = getComputedStyle(thM).overflowWrap;
          thModalOk = thM.scrollWidth <= thM.clientWidth + 1 && mr.left >= -1 && mr.right <= window.innerWidth + 1 && mr.top >= -1 && /anywhere|break-word/.test(ow) && qa("#overlay .modal button").filter(visible).length >= 2 && /vj-/.test(thM.className + " " + qa("#overlay .modal .vj-h, #overlay .modal .vj-check, #overlay .modal [id^=vj]").length);
          thModInfo = JSON.stringify({ ow, sw: thM.scrollWidth, cw: thM.clientWidth, lr: [Math.round(mr.left), Math.round(mr.right)], vw: window.innerWidth, cls: thM.className });
        }
      } catch (e) { thModInfo = "err:" + (e && e.message); }
      if (modal()) await closeTop();
      step("theme: recovery banner (Wallet + Staking & Voting) and the Review recovery modal render without overflow in " + thContrastLabels[thKey] + " and inherit the theme text tokens",
        thOv1 && thOv2 && thModalOk, JSON.stringify({ staking: thOv1, wallet: thOv2, modal: thModalOk, info: thModInfo }));
    }
    if (thPrevNative2) window.Z0Native = thPrevNative2; else { try { delete window.Z0Native; } catch (e) {} }
    S.vj = null; S.vjDismissed = {};
    for (const thKey of ["eclipse", "nineveh", "kyoto"]) {
      S.prefs.theme = thKey; applyTheme();
      await vjState("set=full");
      await fetch("/__state?saver=active");
      await z.refreshStatus(true);
      await sleep(240);
      z.openTab("node", "storage"); await sleep(380);
      const thSc = q("#view .saver-card");
      let thSaverOk = false, thSaverInfo = "";
      if (thSc) {
        const thCs2 = getComputedStyle(thSc);
        const thSr = thSc.getBoundingClientRect();
        const thMetrics = qa("#view .saver-metric");
        const thScRight = thSr.right;
        thSaverOk = visible(thSc) && thSc.scrollWidth <= thSc.clientWidth + 1 && thScRight <= window.innerWidth + 1 && document.documentElement.scrollWidth <= window.innerWidth + 1 &&
          thMetrics.length >= 6 && thMetrics.every((m) => { const r = m.getBoundingClientRect(); return r.left >= thSr.left - 1 && r.right <= thScRight + 1; }) &&
          thSameColor(thRgb(thCs2.backgroundColor), thRgb(thTok("--surface"))) && !!q("#view .saver-details") && /Active/.test(txt(thSc));
        thSaverInfo = JSON.stringify({ sw: thSc.scrollWidth, cw: thSc.clientWidth, bg: thCs2.backgroundColor, surface: thTok("--surface"), metrics: thMetrics.length });
      }
      step("theme: Storage Saver panel renders on the " + thContrastLabels[thKey] + " surface tokens without overflow", thSaverOk, thSaverInfo);
    }
    await fetch("/__state?set=full&saver=base");
    window.requestAnimationFrame = thOrigRaf;
    window.cancelAnimationFrame = thOrigCaf;
    Object.assign(S.prefs, JSON.parse(thPrevPrefs));
    savePrefs();
    applyTheme();
    renderTopbar();
    await setState("full");
    z.startPolling();
    z.openTab("overview");
    await sleep(400);
    // final: report
    R.ok = R.errors.length === 0;
    R.total = R.steps.length;
    R.passed = R.steps.filter((s) => s.ok).length;
    R.failed = R.total - R.passed;
  }

  try {
    await run();
  } catch (e) {
    R.errors.push("selftest-exception: " + (e && e.stack ? e.stack.split("\n").slice(0, 3).join(" | ") : e));
    R.ok = false;
    R.total = R.steps.length;
    R.passed = R.steps.filter((s) => s.ok).length;
    R.failed = R.total - R.passed;
  }
  try {
    const pre = document.createElement("pre");
    pre.id = "selftestReport";
    pre.textContent = JSON.stringify({ ok: R.ok, total: R.total, passed: R.passed, failed: R.failed, errors: R.errors, steps: R.steps });
    document.body.appendChild(pre);
    document.title = "SELFTEST " + (R.ok ? "PASS" : "FAIL");
  } catch (e) {}
})();
