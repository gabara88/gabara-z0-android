//! UI fixture server for the Phase 18 dashboard tests and screenshots (NOT part of the release
//! build; it lives in tests/ and is compiled with rustc directly — std only).
//!
//!   rustc -O tests/ui/fixture_server.rs -o tests/ui/fixture_server.exe
//!   tests/ui/fixture_server.exe 18120
//!
//! It serves the real composed dashboard page (dashboard/src/ui.html + ui.css + ui.js +
//! ui_icons.svg, exactly as compose_ui() in main.rs does) against fixture API responses built
//! from sanitized fictitious fixtures (tests/ui/fixtures/, synthetic placeholder data, no secrets). The
//! page's JavaScript is the production one; only the dashboard backend is simulated here.
//!
//! Test control endpoints (not present in the real dashboard):
//!   GET  /__state?set=full|locked|restricted|voting-only|external|nowallet|mining|wizard|syncerror|syncerrorlocked|checking|empty
//!        &wrpc=fail|ok (wallet RPC answers with an error), &starting=1|0 (daemon_starting)
//!        &history=empty toggles the history-empty state
//!        &update=available|uptodate|cannot_compare|installed_unreadable|prerelease_only|failed
//!        selects the app-update report variant returned by /api/app-update/check (WP2 C4
//!        F097/F098; default "available" = the original 2.2.1 update-available fixture;
//!        "uptodate" 3.0.3 current/latest; "cannot_compare" unparsable release tag;
//!        "installed_unreadable" unreadable run/app-version with release android-v3.1.0;
//!        "prerelease_only" newer v4.0.0-rc1 not offered to a stable install;
//!        "failed" a network error report). Both &history= and &update= are query parameters
//!        of GET /__state (there is no /__config route).
//!        WP4 update fixtures (query parameters of GET /__state, reset by &set=):
//!        &install=failed|cancelled|pending|ok selects the `install` outcome returned by
//!        /api/app-update (run/app-update-install.json, F144; cleared by a new check) and
//!        &daemon=0|1 sets wallet.daemon_running (F142 staking-daemon install notice).
//!        WP3 mining/bond fixtures (also query parameters of GET /__state, reset by &set=):
//!        &minerpending=1 (running miner whose saved config — new address, rig tab-b22,
//!        8 threads — differs from the active args; perf cap low), &minerwaiting=1 (want=true,
//!        not running, no telemetry yet), &minerlastrun=1 (stopped with the last run's share
//!        counters and no hashrate), &minerlow=1 (0.004 MH/s CPU rate), &minerhist=mixed (the
//!        last 8 history samples are stopped-period samples with a stale hashrate),
//!        &bonds=empty (zero bonds: the cached list and the `bonds` CLI print the header and
//!        "no bonds") and &notel=1 (no thermal/battery telemetry). POST /api/miner/config
//!        mirrors the dashboard validation (the synthetic fixtures/address-valid*.txt
//!        addresses only, https:// pool site only; a rejected save logs
//!        "miner_config:rejected" and stores nothing).
//!        v3.2.0 additional-scope synthetic fixtures (also query parameters of GET /__state,
//!        reset by &set=; normal mode only — ACC_MODE=1 keeps its own routes):
//!        &auto=off|waiting|approval|pending|prep_paid|unknown|confirmed|failed selects the
//!        deterministic synthetic /api/autostake/status object (approval: one queued 100 Z0 bond
//!        proposal with a 60 + 50 Z0 same-wallet preparing plan; prep_paid/unknown: unresolved
//!        intent with Reconcile/Dismiss evidence) and the fixed /api/autostake/approve/prepare
//!        preview used by the approval dialog; &watch=off|live|locked selects /api/watch/status
//!        (live/locked: Live/Green full-view snapshot, locked adds spending_locked +
//!        screen_locked); &alerts=off|on|blocked selects /api/alerts/status (on: notifications
//!        enabled with category toggles + a small synthetic history; blocked: permission denied
//!        + system_blocked); &contract=1 adds storage_saver.forecast.contract to /api/status
//!        (the real forecast::contract_eval over the same forecast inputs) and serves
//!        /api/storage/forecast. Without the parameter the route answers 404 (legacy fallback).
//!   GET  /__log            -> {"actions":[...]}  what the page asked the backend to do
//!   POST /__reset          -> clear the action log and jobs

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

// v3.2.0: the fixture serves the REAL Storage Saver forecast model (dashboard/src/forecast.rs,
// pure std) for every status payload, so the UI self-test exercises the production model.
#[path = "../../dashboard/src/forecast.rs"]
#[allow(dead_code)]
mod forecast;

// v3.2.0 release-checks acceptance harness (TEST-ONLY synthetic-chain adapter; the adapter
// includes the frozen production modules autobond/viewwatch/alerts/forecast). It is only
// reachable when the server is started with ACC_MODE=1; every other run is unchanged.
#[path = "../acceptance/acc_adapter.rs"]
#[allow(dead_code)]
mod acc;

const CSRF: &str = "fixture-csrf-0123456789abcdef0123456789";

const UI_HTML: &str = include_str!("../../dashboard/src/ui.html");
const UI_CSS: &str = include_str!("../../dashboard/src/ui.css");
const UI_JS: &str = include_str!("../../dashboard/src/ui.js");
const UI_EYE: &str = include_str!("../../dashboard/src/gabara-wallet-eye.js");
const UI_ICONS: &str = include_str!("../../dashboard/src/ui_icons.svg");
const SELFTEST_JS: &str = include_str!("selftest.js");
const ACCEPTANCE_JS: &str = include_str!("../acceptance/acceptance.js");

const STATUS_BASE: &str = include_str!("fixtures/status.json");
const HISTORY_JSON: &str = include_str!("fixtures/history.json");
const BONDS_TXT: &str = include_str!("fixtures/bonds.txt");
const W_BALANCE: &str = include_str!("fixtures/wrpc-get_balance.json");
const W_ADDRESS: &str = include_str!("fixtures/wrpc-get_address.json");
const W_ADDRESSES: &str = include_str!("fixtures/wrpc-list_addresses.json");
const W_TRANSFERS: &str = include_str!("fixtures/wrpc-get_transfers.json");
const W_REWARD: &str = include_str!("fixtures/wrpc-get_reward_account.json");
const N_STAKING: &str = include_str!("fixtures/nrpc-getstakinginfo.json");
const N_FINALITY: &str = include_str!("fixtures/nrpc-getfinality.json");
const N_VOTEKEYS: &str = include_str!("fixtures/nrpc-getvotekeys.json");
const LOG_Z0D: &str = include_str!("fixtures/z0d.log");
const LOG_WALLETD: &str = include_str!("fixtures/wallet-daemon.log");
const LOG_SERVICE: &str = include_str!("fixtures/service.log");
const LOGO_JPG: &[u8] = include_bytes!("../../dashboard/src/ui_logo.jpg");
const PERF_DEFAULT: &str = r#"{"profile":"auto","poll_secs":null,"reduce_anim":false,"miner_max_workers":null}"#;
const PERF_DEFAULT_VALUE: &str = r#"{"profile":"auto","poll_secs":null,"reduce_anim":false,"miner_max_workers":null}"#;
/// WP3 F033: synthetic well-formed z0 mainnet addresses (fixtures/address-valid*.txt; Bech32m,
/// z01…, 2873 characters, synthetic content — never a real wallet address).
const ADDRESS_VALID: &str = include_str!("fixtures/address-valid.txt");
const ADDRESS_VALID2: &str = include_str!("fixtures/address-valid2.txt");
/// WP3 F004/F005/F035/F088: the running-miner status (official z0-miner output values), with
/// the saved config, the active spawn arguments (run/miner.active.json), pending_restart and
/// the effective CPU workers the dashboard now reports.
fn miner_on_json() -> String {
    let a = ADDRESS_VALID.trim();
    format!(
        concat!(
            r#"{{"running":true,"pid":22222,"uptime_secs":5400,"configured":true,"hashrate_mh":0.42,"hashrate_fresh":true,"shares_sent":128,"shares_ok":124,"shares_bad":4,"z0_blocks":0,"#,
            r#""config":{{"address":"{a}","pool_site":"https://pool.z0.network","rig":"tab-a11","cpu_workers":1,"temp_limit_c":40,"charging_only":true}},"#,
            r#""active":{{"address":"{a}","pool_site":"https://pool.z0.network","rig":"tab-a11","cpu_workers":1,"effective_workers":1,"perf_cap":null,"perf_profile":null,"pid":22222,"at":1798460000}},"#,
            r#""pending_restart":false,"effective_workers":1,"perf_cap":null,"perf_profile":null,"temp_limit_effective":40,"#,
            r#""want":true,"paused":false,"paused_reason":null,"paused_detail":null,"paused_since":null,"rate_limited":false}}"#
        ),
        a = a
    )
}
const MINER_OFF: &str = r#"{"running":false,"pid":null,"uptime_secs":null,"configured":false,"hashrate_mh":null,"shares_sent":null,"shares_ok":null,"shares_bad":null,"z0_blocks":null,"config":null,"want":false,"paused":false,"paused_reason":null,"paused_detail":null,"paused_since":null,"rate_limited":false}"#;
const ADDR_DEFAULT: &str = r#"[{"label":"Pool payout","address":"z01poolfixtureaddress0000000000000000000000000000000000000000000000"},{"label":"Alice (example)","address":"z01alicefixtureaddress000000000000000000000000000000000000000000000"}]"#;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn jstr(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Extract a top-level-ish JSON string field from a small request body (naive but sufficient
/// for the fixture server: requests come from our own JSON.stringify calls).
fn jstr_field(body: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\":");
    let i = body.find(&pat)? + pat.len();
    let rest = body[i..].trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut it = rest[1..].chars();
    while let Some(c) = it.next() {
        match c {
            '"' => break,
            '\\' => match it.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'u' => {
                    let h: String = it.by_ref().take(4).collect();
                    if let Ok(n) = u32::from_str_radix(&h, 16) {
                        if let Some(ch) = char::from_u32(n) {
                            out.push(ch);
                        }
                    }
                }
                o => out.push(o),
            },
            c => out.push(c),
        }
    }
    Some(out)
}

fn jbool_field(body: &str, key: &str) -> Option<bool> {
    let pat = format!("\"{key}\":");
    let i = body.find(&pat)? + pat.len();
    let rest = body[i..].trim_start();
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn jnum_field(body: &str, key: &str) -> Option<f64> {
    let pat = format!("\"{key}\":");
    let i = body.find(&pat)? + pat.len();
    let rest = body[i..].trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

fn parse_query(q: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for kv in q.split('&') {
        if kv.is_empty() {
            continue;
        }
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        m.insert(pct(k), pct(v));
    }
    m
}
fn pct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16) {
                    out.push(v);
                    i += 2;
                } else {
                    out.push(b'%');
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

#[derive(Clone)]
struct Wallet {
    mode: String, // full | voting-only | external
    exists: bool,
    unlocked: bool,
    rpc: bool,
    daemon: bool,
    staking_locked: bool,
    pairing: bool,
    watch: bool,
    fresh: u64,
}
struct St {
    w: Wallet,
    miner_on: bool,
    wizard: bool,
    history_empty: bool,
    sync_error: bool,
    /// WP1 sync variants: "" (default), "checking" (first scan pending: synced_unix 0, old
    /// last_ok) or "histlocked" (an error recorded while unlocked, kept while locked).
    sync_extra: &'static str,
    /// WP1: /api/wallet/rpc answers {"error":"wallet RPC did not answer"} while true.
    rpc_fail: bool,
    /// WP1: /api/wallet/rpc answers {"error":"wallet is locked"} while the status still says
    /// unlocked (the wallet auto-locked mid-poll).
    rpc_locked: bool,
    /// WP1: status reports daemon_starting (the staking daemon start window).
    daemon_starting: bool,
    addr_contacts: String,
    miner_cfg: String,
    lock_minutes: f64,
    perf: String,
    token: String,
    app_lock: bool,
    update_source: String,
    update_auto: bool,
    update_report: String,
    /// WP2 C4 (F097/F098): app-update report variant for /api/app-update/check
    /// ("available" | "uptodate" | "cannot_compare" | "installed_unreadable" |
    /// "prerelease_only" | "failed"); set with /__state?update=..., reset by /__state?set=.
    update_mode: String,
    /// WP4 F144: app-update install outcome fixture ("failed" | "cancelled" | "pending" | "ok")
    /// returned as `install` by /api/app-update and cleared by a new check; &install=...
    update_install: String,
    actions: Vec<String>,
    next_job: u64,
    jobs: HashMap<u64, String>,
    // RC10.1 progress simulation for the UI self-test.
    slow_job: bool,
    slow_started: u64,
    job_polls: HashMap<u64, u32>,
    fake_busy: Option<u64>,
    fake_busy_name: String,
    fake_busy_stage: String,
    fake_daemon_paused: bool,
    // rc11: Storage Saver state override ("waiting" | "pending" | "active" | "error" |
    // "disabled-user" | "disabled"). None = the fixture base (disabled, stock profile).
    saver: Option<String>,
    // v3.0.0 first-replay progress fixture ("&replay=N"): core_replay_active true, percent N.
    replay: Option<u64>,
    // WP2 C1 D1 sync-state fixture ("&sync=<state>"): catchup | tipconflict | progress | nopeers |
    // unknown | paused | replaying | offline. None = the base (synced).
    sync: Option<String>,
    // WP2 C1 F107 replay marker fixture ("&replaykind=first|restart"): core_replay_kind.
    replay_kind: Option<String>,
    // WP2 C1 review (G10) Reliability fixture ("&histprogress=1"): the last two history points
    // carry stalled=true/progress_stalled=false and progress_stalled=true respectively, so the
    // "No-progress stall samples" counter must be 1.
    hist_progress: bool,
    // WP2 C2 fixtures (D3/F083/F034/F032): keeper tri-state (&keeper=unknown|false: 0 alive,
    // 1 unknown/null, 2 NOT running), CPU source (&cpu=device or &cpu=none for an unreported
    // source), miner guard pause
    // (&minerpaused=charging|thermal|rate_limited), history keeper samples
    // (&keeperhist=unknown|down) and a scaled history CPU sample (&histcpu=180).
    keeper: u8,
    cpu_source: &'static str,
    miner_paused: Option<&'static str>,
    // WP3 fixture flags (F004/F005/F035/F036/F088): enabled-waiting (want, no telemetry yet),
    // pending-restart saved config differing from the active args, stopped-with-last-run
    // counters, low CPU hashrate (0.004 MH/s) and a history with stopped stale samples.
    miner_waiting: bool,
    miner_pending: bool,
    miner_lastrun: bool,
    miner_low: bool,
    miner_hist_mixed: bool,
    /// WP3 F005: saved config posted via POST /api/miner/config while the miner runs
    /// (compared with the active args -> pending_restart); None = the fixture config.
    miner_saved: Option<String>,
    /// WP3 F074: the wallet has zero bonds (`&bonds=empty`): the bonds CLI and the cached list
    /// return the header and "no bonds".
    bonds_empty: bool,
    /// WP3 F035: no thermal/battery telemetry yet (`&notel=1`): thermal_status and
    /// battery_temp_c are null in the status (the Thermal Protection card must show "—").
    notel: bool,
    keeper_hist: &'static str,
    hist_cpu: Option<u32>,
    // WP2 C2 (F032) migration fixture ("&migration=pending|blocked"): the status reports a
    // pending (amber) or blocked (red) v3 migration with a note/reason.
    migration: Option<&'static str>,
    // WP2 C3 fixtures (F076/F077): fractional physical forecast (&phys=tiny|flat) and a
    // tri-state hole-punch probe (&punch=unknown|false).
    phys: &'static str,
    punch: u8,
    // v3.2.0 Storage Saver forecast fixtures (&phase=filling|eligible|reclaiming|steady|
    // postfillcollect|paused|pruneerror|unsupported|pending|replaying|syncing|nodeoffline|
    // saver_enabled|insufficient|truncated|stale|norate|reservefirst|reservefirstunknown|
    // cachesat|projection|archive|checkpointbound). "" = derived from the saver/sync fixtures.
    phase: &'static str,
    // WP1: an unfinished stake queue in the wallet (`&stakequeue=1`): `bonds` lists it, a new
    // stake without `resume` is refused, and a real resume job clears it.
    stake_queue: bool,
    // WP1 review fix: with `stakequeue=1`, the wallet also holds bond #0 of 100 Z0
    // (`&stakeambig=1`): a resume is refused as ambiguous unless it picks `reconcile_existing`
    // (drop the stale queued entry, queue cleared, no bond) or `resume_existing` (create the
    // queued bond anyway).
    stake_ambig: bool,
    /// WP1 D5: a restored installation waiting for activation (run/restore.pending.json):
    /// status reports restore_pending true and the staking daemon start is refused.
    restore_pending: bool,
    // v3.2.0 vote-journal recovery fixtures (synthetic): typed vote_journal status objects for
    // the wallet and the voter journal, backup manifest state, preflight/recover responses.
    //   vj_wallet / vj_voter: "" (absent fields) | "recoverable" | "ok" | "damaged" | "resume" |
    //     "unconfirmed" | "in_progress" | "done"
    //   vj_backup: "" (manifest matches both) | "missing" | "mismatch" | "votermismatch" | "votermissing"
    //   vj_prepare: "" (prepared/migrate) | "already" | "blocked_identity" | "blocked_stale" |
    //     "blocked_archive" | "blocked_node" | "error"
    //   vj_recover: "" (migrated) | "already" | "blocked_identity" | "blocked_stale" |
    //     "blocked_archive" | "blocked_untagged" | "blocked_backup" | "blocked_node" | "reauth" | "error"
    //   vj_last_error: wallet.last_error carries the synthetic "another machine" text (never a
    //     detection source). vj_leak: probe carries extra digest/path/raw-log fields and a reason
    //     with a 64-hex token and a /data/ path that the UI must never render.
    vj_wallet: String,
    vj_voter: String,
    vj_backup: String,
    vj_prepare: String,
    vj_recover: String,
    vj_last_error: bool,
    vj_leak: bool,
    vj_daemon: String,
    vj_balance_fresh: bool,
    vj_at: u64,
    // v3.2.0 additional-scope synthetic fixtures (normal mode only; reset by &set=):
    //   auto:    "" (no /api/autostake/status route, legacy fallback) | "off" | "waiting" |
    //            "approval" | "pending" | "prep_paid" | "unknown" | "confirmed" | "failed"
    //   watch:   "" (route absent) | "off" | "live" | "locked" (Live/Green watch snapshot with
    //            spending_locked + screen_locked true)
    //   alerts:  "" (route absent) | "off" | "on" | "blocked" (permission denied + system_blocked)
    //   contract: true = inject storage_saver.forecast.contract into /api/status and serve
    //            GET /api/storage/forecast (real forecast::contract_eval over the same inputs).
    auto: String,
    watch: String,
    alerts: String,
    contract: bool,
}
fn fixture_token(n: u8) -> String {
    // 64 hex chars (256-bit shape) — clearly a test value, never the real device token.
    let mut s = String::from("f1c7");
    for i in 0..60 {
        s.push(char::from_digit(((i as u8 + n) % 16) as u32, 16).unwrap());
    }
    s
}
/// WP4 F144: synthetic UpdateInstallReceiver outcome (run/app-update-install.json) for the
/// update card banner: "failed" | "cancelled" | "pending" | "ok". Empty/unknown = null.
fn fixture_install_outcome(mode: &str) -> String {
    let at = now();
    match mode {
        "failed" => format!(
            "{{\"ok\":false,\"status\":1,\"status_name\":\"failed\",\"message\":\"INSTALL_FAILED_VERIFICATION_FAILURE\",\"text\":\"The update was not installed — Android reported an install failure. (INSTALL_FAILED_VERIFICATION_FAILURE)\",\"at\":{at}}}"
        ),
        "cancelled" => format!(
            "{{\"ok\":false,\"status\":3,\"status_name\":\"cancelled\",\"message\":\"Installation aborted by user\",\"text\":\"The update was not installed — cancelled or aborted before completion. (Installation aborted by user)\",\"at\":{at}}}"
        ),
        "pending" => format!(
            "{{\"ok\":false,\"status\":-1,\"status_name\":\"pending\",\"message\":\"android.intent.action.INSTALL_PACKAGE\",\"text\":\"Android's install confirmation is open.\",\"at\":{at}}}"
        ),
        "ok" => format!(
            "{{\"ok\":true,\"status\":0,\"status_name\":\"installed\",\"message\":\"\",\"text\":\"The update was installed.\",\"at\":{at}}}"
        ),
        _ => "null".into(),
    }
}

fn app_update_state_json(g: &St) -> String {
    let configured = !g.update_source.is_empty();
    let rep = if configured && !g.update_report.is_empty() { g.update_report.clone() } else { "null".into() };
    let install = if g.update_install.is_empty() { "null".to_string() } else { fixture_install_outcome(&g.update_install) };
    format!(
        "{{\"configured\":{},\"source\":{},\"auto\":{},\"report\":{},\"install\":{}}}",
        configured,
        if configured { jstr(&g.update_source) } else { "null".into() },
        g.update_auto,
        rep,
        install
    )
}
/// WP2 C4 (F097/F098): app-update report variants. `mode` = "available" (default, identical to
/// the original fixture) | "uptodate" | "cannot_compare" | "installed_unreadable" |
/// "prerelease_only" | "failed". Unknown modes fall back to "available".
fn fixture_update_report(source: &str, mode: &str) -> String {
    let src = jstr(source);
    let ts = now();
    match mode {
        "uptodate" => format!(
            "{{\"configured\":true,\"checked_at\":{ts},\"ok\":true,\"error\":null,\"source\":{src},\"current\":\"3.0.3\",\"latest\":\"3.0.3\",\"tag\":\"v3.0.3\",\"update_available\":false,\"release\":{{\"name\":\"Gabara Z0 Android v3.0.3\",\"tag\":\"v3.0.3\",\"published_at\":\"2026-12-30T21:40:20Z\",\"html_url\":\"https://github.com/gabara88/gabara-z0-android/releases/tag/v3.0.3\",\"prerelease\":false,\"notes\":\"Current release.\"}},\"assets\":[{{\"name\":\"GabaraZ0Node-v3.0.3-release.apk\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.3/GabaraZ0Node-v3.0.3-release.apk\",\"size\":48575105}},{{\"name\":\"GabaraZ0Node-v3.0.3-release.apk.sha256\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.3/GabaraZ0Node-v3.0.3-release.apk.sha256\",\"size\":103}}],\"apk\":{{\"name\":\"GabaraZ0Node-v3.0.3-release.apk\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.3/GabaraZ0Node-v3.0.3-release.apk\",\"size\":48575105}},\"checksum\":{{\"name\":\"GabaraZ0Node-v3.0.3-release.apk.sha256\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.3/GabaraZ0Node-v3.0.3-release.apk.sha256\",\"size\":103}},\"version_error\":null,\"ignored_tags\":[],\"candidates\":1,\"prerelease_only\":false,\"message\":null}}"
        ),
        "cannot_compare" => format!(
            "{{\"configured\":true,\"checked_at\":{ts},\"ok\":true,\"error\":null,\"source\":{src},\"current\":\"3.0.3\",\"latest\":null,\"tag\":null,\"update_available\":null,\"release\":null,\"assets\":[],\"apk\":null,\"checksum\":null,\"version_error\":\"could not compare versions: release tag 'nightly-2026-12-31' could not be read as a version\",\"ignored_tags\":[\"nightly-2026-12-31\"],\"candidates\":0,\"prerelease_only\":false,\"message\":\"could not compare versions: release tag 'nightly-2026-12-31' could not be read as a version\"}}"
        ),
        "installed_unreadable" => format!(
            "{{\"configured\":true,\"checked_at\":{ts},\"ok\":true,\"error\":null,\"source\":{src},\"current\":\"\",\"latest\":\"3.1.0\",\"tag\":\"android-v3.1.0\",\"update_available\":null,\"release\":{{\"name\":\"Gabara Z0 Android v3.1.0\",\"tag\":\"android-v3.1.0\",\"published_at\":\"2026-12-31T00:00:00Z\",\"html_url\":\"https://github.com/gabara88/gabara-z0-android/releases/tag/android-v3.1.0\",\"prerelease\":false,\"notes\":\"Android-tagged release.\"}},\"assets\":[{{\"name\":\"GabaraZ0Node-v3.1.0-release.apk\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/android-v3.1.0/GabaraZ0Node-v3.1.0-release.apk\",\"size\":58600000}},{{\"name\":\"GabaraZ0Node-v3.1.0-release.apk.sha256\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/android-v3.1.0/GabaraZ0Node-v3.1.0-release.apk.sha256\",\"size\":103}}],\"apk\":{{\"name\":\"GabaraZ0Node-v3.1.0-release.apk\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/android-v3.1.0/GabaraZ0Node-v3.1.0-release.apk\",\"size\":58600000}},\"checksum\":{{\"name\":\"GabaraZ0Node-v3.1.0-release.apk.sha256\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/android-v3.1.0/GabaraZ0Node-v3.1.0-release.apk.sha256\",\"size\":103}},\"version_error\":\"could not compare versions: installed version could not be read (run/app-version is missing or empty)\",\"ignored_tags\":[],\"candidates\":1,\"prerelease_only\":false,\"message\":\"could not compare versions: installed version could not be read (run/app-version is missing or empty)\"}}"
        ),
        "prerelease_only" => format!(
            "{{\"configured\":true,\"checked_at\":{ts},\"ok\":true,\"error\":null,\"source\":{src},\"current\":\"3.0.3\",\"latest\":\"4.0.0-rc1\",\"tag\":\"v4.0.0-rc1\",\"update_available\":false,\"release\":{{\"name\":\"Gabara Z0 Android v4.0.0-rc1\",\"tag\":\"v4.0.0-rc1\",\"published_at\":\"2026-12-31T02:00:00Z\",\"html_url\":\"https://github.com/gabara88/gabara-z0-android/releases/tag/v4.0.0-rc1\",\"prerelease\":true,\"notes\":\"Pre-release build.\"}},\"assets\":[{{\"name\":\"GabaraZ0Node-v4.0.0-rc1-release.apk\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/v4.0.0-rc1/GabaraZ0Node-v4.0.0-rc1-release.apk\",\"size\":59000000}},{{\"name\":\"GabaraZ0Node-v4.0.0-rc1-release.apk.sha256\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/v4.0.0-rc1/GabaraZ0Node-v4.0.0-rc1-release.apk.sha256\",\"size\":103}}],\"apk\":{{\"name\":\"GabaraZ0Node-v4.0.0-rc1-release.apk\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/v4.0.0-rc1/GabaraZ0Node-v4.0.0-rc1-release.apk\",\"size\":59000000}},\"checksum\":{{\"name\":\"GabaraZ0Node-v4.0.0-rc1-release.apk.sha256\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/v4.0.0-rc1/GabaraZ0Node-v4.0.0-rc1-release.apk.sha256\",\"size\":103}},\"version_error\":null,\"ignored_tags\":[],\"candidates\":1,\"prerelease_only\":true,\"message\":\"Only pre-release versions are newer (v4.0.0-rc1); pre-releases are not offered to a stable installation\"}}"
        ),
        "failed" => format!(
            "{{\"configured\":true,\"checked_at\":{ts},\"ok\":false,\"error\":\"network error: fixture\",\"source\":{src},\"current\":\"3.0.3\"}}"
        ),
        // "available" and any unknown mode: the original fixture report (unchanged).
        _ => format!(
            "{{\"configured\":true,\"checked_at\":{},\"ok\":true,\"error\":null,\"source\":{},\"current\":\"2.2.0\",\"latest\":\"2.2.1\",\"tag\":\"v2.2.1\",\"update_available\":true,\"release\":{{\"name\":\"Gabara Z0 Android v2.2.1\",\"tag\":\"v2.2.1\",\"published_at\":\"2026-12-30T02:00:00Z\",\"html_url\":\"https://github.com/gabara88/gabara-z0-android/releases/tag/v2.2.1\",\"prerelease\":false,\"notes\":\"Security fixes, mining hashrate reporting fix and setup improvements.\\n\\nSHA-256 and signing identity are verified before installation.\"}},\"assets\":[{{\"name\":\"GabaraZ0Node-v2.2.1-release.apk\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/v2.2.1/GabaraZ0Node-v2.2.1-release.apk\",\"size\":57733000}},{{\"name\":\"GabaraZ0Node-v2.2.1-release.apk.sha256\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/v2.2.1/GabaraZ0Node-v2.2.1-release.apk.sha256\",\"size\":103}}],\"apk\":{{\"name\":\"GabaraZ0Node-v2.2.1-release.apk\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/v2.2.1/GabaraZ0Node-v2.2.1-release.apk\",\"size\":57733000}},\"checksum\":{{\"name\":\"GabaraZ0Node-v2.2.1-release.apk.sha256\",\"url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/v2.2.1/GabaraZ0Node-v2.2.1-release.apk.sha256\",\"size\":103}}}}",
            ts, src
        ),
    }
}
impl St {
    fn new() -> St {
        St {
            w: Wallet { mode: "full".into(), exists: true, unlocked: true, rpc: true, daemon: true, staking_locked: false, pairing: true, watch: false, fresh: 92 },
            miner_on: false,
            wizard: false,
            history_empty: false,
            sync_error: false,
            sync_extra: "",
            rpc_fail: false,
            rpc_locked: false,
            daemon_starting: false,
            addr_contacts: ADDR_DEFAULT.into(),
            miner_cfg: "{}".into(),
            lock_minutes: 15.0,
            perf: PERF_DEFAULT_VALUE.into(),
            token: fixture_token(1),
            app_lock: true,
            update_source: String::new(),
            update_auto: true,
            update_report: String::new(),
            update_mode: "available".into(),
            update_install: String::new(),
            actions: Vec::new(),
            next_job: 1,
            jobs: HashMap::new(),
            slow_job: false,
            slow_started: 0,
            job_polls: HashMap::new(),
            fake_busy: None,
            fake_busy_name: "stake".into(),
            fake_busy_stage: "proving".into(),
            fake_daemon_paused: false,
            saver: None,
            replay: None,
            sync: None,
            replay_kind: None,
            hist_progress: false,
            keeper: 0,
            cpu_source: "z0d",
            miner_paused: None,
            miner_waiting: false,
            miner_pending: false,
            miner_lastrun: false,
            miner_low: false,
            miner_hist_mixed: false,
            miner_saved: None,
            bonds_empty: false,
            notel: false,
            keeper_hist: "",
            hist_cpu: None,
            migration: None,
            phys: "",
            punch: 0,
            phase: "",
            stake_queue: false,
            stake_ambig: false,
            restore_pending: false,
            vj_wallet: String::new(),
            vj_voter: String::new(),
            vj_backup: String::new(),
            vj_prepare: String::new(),
            vj_recover: String::new(),
            vj_last_error: false,
            vj_leak: false,
            vj_daemon: String::new(),
            vj_balance_fresh: false,
            vj_at: 0,
            auto: String::new(),
            watch: String::new(),
            alerts: String::new(),
            contract: false,
        }
    }
    fn apply_state(&mut self, name: &str) {
        let w = &mut self.w;
        self.miner_on = false;
        self.wizard = false;
        self.sync_error = false;
        self.sync_extra = "";
        self.rpc_fail = false;
        self.rpc_locked = false;
        self.daemon_starting = false;
        self.saver = None;
        self.replay = None;
        self.sync = None;
        self.replay_kind = None;
        self.hist_progress = false;
        self.keeper = 0;
        self.cpu_source = "z0d";
        self.miner_paused = None;
        self.miner_waiting = false;
        self.miner_pending = false;
        self.miner_lastrun = false;
        self.miner_low = false;
        self.miner_hist_mixed = false;
        self.miner_saved = None;
        self.bonds_empty = false;
        self.notel = false;
        self.keeper_hist = "";
        self.hist_cpu = None;
        self.migration = None;
        self.phys = "";
        self.punch = 0;
        self.phase = "";
        self.stake_queue = false;
        self.stake_ambig = false;
        self.restore_pending = false;
        self.vj_wallet.clear();
        self.vj_voter.clear();
        self.vj_backup.clear();
        self.vj_prepare.clear();
        self.vj_recover.clear();
        self.vj_last_error = false;
        self.vj_leak = false;
        self.vj_daemon.clear();
        self.vj_balance_fresh = false;
        self.vj_at = 0;
        self.auto.clear();
        self.watch.clear();
        self.alerts.clear();
        self.contract = false;
        self.addr_contacts = ADDR_DEFAULT.into();
        self.miner_cfg = "{}".into();
        self.perf = PERF_DEFAULT_VALUE.into();
        self.app_lock = true;
        self.update_source = String::new();
        self.update_auto = true;
        self.update_report = String::new();
        self.update_mode = "available".into();
        self.update_install = String::new();
        match name {
            "full" => {
                *w = Wallet { mode: "full".into(), exists: true, unlocked: true, rpc: true, daemon: true, staking_locked: false, pairing: true, watch: false, fresh: 92 };
            }
            "locked" => {
                *w = Wallet { mode: "full".into(), exists: true, unlocked: false, rpc: false, daemon: false, staking_locked: false, pairing: true, watch: false, fresh: 0 };
            }
            "restricted" => {
                *w = Wallet { mode: "full".into(), exists: true, unlocked: false, rpc: false, daemon: true, staking_locked: true, pairing: true, watch: false, fresh: 0 };
            }
            "voting-only" => {
                *w = Wallet { mode: "voting-only".into(), exists: false, unlocked: false, rpc: false, daemon: false, staking_locked: false, pairing: false, watch: false, fresh: 0 };
            }
            "votingonlywallet" => {
                // WP1 F2: full→voting-only keeps the encrypted wallet file on disk (exists) but
                // voting-only cannot be unlocked; export must not dead-end on unlock-first.
                *w = Wallet { mode: "voting-only".into(), exists: true, unlocked: false, rpc: false, daemon: false, staking_locked: false, pairing: true, watch: false, fresh: 0 };
            }
            "external" => {
                *w = Wallet { mode: "external".into(), exists: false, unlocked: false, rpc: false, daemon: false, staking_locked: false, pairing: false, watch: true, fresh: 0 };
            }
            "nowallet" => {
                *w = Wallet { mode: "full".into(), exists: false, unlocked: false, rpc: false, daemon: false, staking_locked: false, pairing: false, watch: false, fresh: 0 };
            }
            "mining" => {
                *w = Wallet { mode: "full".into(), exists: true, unlocked: true, rpc: true, daemon: true, staking_locked: false, pairing: true, watch: false, fresh: 88 };
                self.miner_on = true;
            }
            "wizard" => {
                *w = Wallet { mode: "full".into(), exists: true, unlocked: true, rpc: true, daemon: true, staking_locked: false, pairing: true, watch: false, fresh: 92 };
                self.wizard = true;
            }
            "fresh" => {
                // Fresh installation: voting-only, no wallet, first-time setup pending, and
                // rc11 Storage Saver armed by default — waiting for the initial sync.
                *w = Wallet { mode: "voting-only".into(), exists: false, unlocked: false, rpc: false, daemon: false, staking_locked: false, pairing: false, watch: false, fresh: 0 };
                self.wizard = true;
                self.saver = Some("waiting".into());
            }
            "empty" => {
                *w = Wallet { mode: "full".into(), exists: true, unlocked: true, rpc: true, daemon: true, staking_locked: false, pairing: true, watch: false, fresh: 92 };
                self.history_empty = true;
            }
            "syncerror" => {
                // RC10: a failing wallet-rpc background sync (d2 owner binder bug) with a stale balance.
                *w = Wallet { mode: "full".into(), exists: true, unlocked: true, rpc: true, daemon: true, staking_locked: false, pairing: true, watch: false, fresh: 92 };
                self.sync_error = true;
            }
            "checking" => {
                // WP1: unlocked and serving, but no successful sync yet this session (synced_unix 0).
                *w = Wallet { mode: "full".into(), exists: true, unlocked: true, rpc: true, daemon: true, staking_locked: false, pairing: true, watch: false, fresh: 92 };
                self.sync_extra = "checking";
            }
            "syncerrorlocked" => {
                // WP1: an error recorded while the wallet was unlocked, now locked: historical.
                *w = Wallet { mode: "full".into(), exists: true, unlocked: false, rpc: false, daemon: false, staking_locked: false, pairing: true, watch: false, fresh: 0 };
                self.sync_error = true;
                self.sync_extra = "histlocked";
            }
            "stale" => {
                // WP1 export gate: full wallet unlocked but the fresh passphrase window expired.
                *w = Wallet { mode: "full".into(), exists: true, unlocked: true, rpc: true, daemon: false, staking_locked: false, pairing: true, watch: false, fresh: 0 };
            }
            "restoredpending" => {
                // WP1 D5: restored installation waiting for activation (run/restore.pending.json).
                *w = Wallet { mode: "full".into(), exists: true, unlocked: false, rpc: false, daemon: false, staking_locked: false, pairing: true, watch: false, fresh: 0 };
                self.restore_pending = true;
            }
            _ => {}
        }
        if name != "empty" {
            self.history_empty = false;
        }
    }
}

/// rc11: synthetic `storage_saver` status object for a given displayed state (v3.0.0 profiles).
fn saver_fixture_json(name: &str) -> String {
    // (json state, label, sub, switch_on, auto, user, verified, caught_up, attempts, detail)
    let (state, label, sub, sw, auto, user, ver, caught, att, detail) = match name {
        "active" => ("active", "Active", "active", true, true, "auto", true, true, 0, "Full proofs are kept for the latest 20,160 blocks (seven days). Older proofs are rewritten to digest form and may be removed; a reorganisation deeper than 20,160 blocks is not followed."),
        "waiting" => ("waiting", "Waiting for initial sync", "waiting-sync", true, true, "auto", false, false, 0, "Waiting for initial sync — the node has not caught up with the network yet."),
        "pending" => ("pending", "Activation pending", "pending-activate", true, true, "auto", true, true, 1, "Activation pending — one graceful node restart applies the saved Storage Saver profile."),
        // WP2 C3 review (F025): the node is running but its policy cannot be confirmed (no current
        // startup banner / replaying): pending-unconfirmed.
        "pending-unconfirmed" => ("pending", "Activation pending", "pending-unconfirmed", true, true, "auto", true, true, 0, "Activation pending — the running node's storage policy cannot be confirmed yet (no startup banner from the current z0d in logs/z0d.log). No restart is requested until it is."),
        // WP2 C3 review (F135): Active one-day profile whose startup cache compaction failed (the
        // node confirms the fallback to the unbounded index; statements_cache_running_mb is null).
        "cachefail" => ("active", "Active", "active", true, true, "auto", true, true, 0, "One-day profile (upstream z0 3.0.0 default): full proofs are kept for the latest 2,880 blocks (about one day). Older proofs are removed; a reorganisation deeper than that is not followed. Statements cache is unbounded: compaction failed at startup and the node continues with the stock index (it retries at the next node start)."),
        "error" => ("error", "Error", "error", true, true, "auto", true, true, 2, "Storage Saver could not be applied after two graceful restarts — check data/z0d.json and the z0d log"),
        // v3.2.0 forecast fixtures: a confirmed profile with a stop/block (forecast paused_blocked)
        "pruneerror" => ("error", "Error", "failing", true, true, "auto", true, true, 1, "z0d: proof pruning: disk error (synthetic fixture)"),
        "unsupported" => ("error", "Error", "unsupported", true, true, "auto", true, true, 0, "The data filesystem does not support hole punching, so pruning cannot release space on this volume."),
        "paused-low" => ("pending", "Activation pending", "pending-restart", true, true, "auto", true, true, 0, "Low-storage stop is active — the node is paused to protect your data; Storage Saver applies when it resumes."),
        "disabled-user" => ("disabled", "Disabled", "disabled", false, true, "off", false, true, 0, "Gabara Storage Saver is disabled."),
        "disabled-on" => ("disabled", "Disabled", "disabled", false, false, "on", false, true, 0, "Gabara Storage Saver is off."),
        // Owner-managed custom policy (F003/F075): Storage Saver stood down, no rewrite, no restart.
        "custom" | "custom-diff" => ("disabled", "Disabled", "custom", false, true, "on", true, true, 0, "Storage Saver stood down: the storage policy in data/z0d.json is not the profile Storage Saver last wrote (custom pruning keys, a hand edit, or a command-line prune flag). The configured policy is kept and is not overwritten; no restart is requested. Edit data/z0d.json by hand, or explicitly choose a Storage Saver profile, to let Storage Saver manage storage again."),
        _ => ("disabled", "Disabled", "stock-legacy", false, false, "auto", false, true, 0, "Gabara Storage Saver is off. Stock retention (z0 2.2.0): full proofs are kept for the latest 40,320 blocks (two weeks) and are only pruned below the assume-valid checkpoint; statements cache unbounded."),
    };
    let err = if state == "error" { jstr(detail) } else { "null".into() };
    let profile = match name {
        "active" | "waiting" | "pending" | "error" | "pruneerror" | "unsupported" | "paused-low" => "{\"prune_depth\":20160,\"prune_without_finality\":true,\"statements_cache_mb\":256}",
        "pending-unconfirmed" => "{\"prune_depth\":20160,\"prune_without_finality\":true,\"statements_cache_mb\":256}",
        "cachefail" => "{\"prune_depth\":2880,\"prune_without_finality\":true,\"statements_cache_mb\":256}",
        "custom" | "custom-diff" => "{\"prune_depth\":10080,\"prune_without_finality\":true,\"statements_cache_mb\":0}",
        _ => "{\"prune_depth\":40320,\"prune_without_finality\":false,\"statements_cache_mb\":0}",
    };
    let custom = name == "custom" || name == "custom-diff";
    format!(
        "{{\"state\":\"{state}\",\"label\":\"{label}\",\"sub\":\"{sub}\",\"detail\":{},\"switch_on\":{sw},\"auto\":{auto},\"user\":\"{user}\",\"verified\":{ver},\"attempts\":{att},\"error\":{err},\"caught_up\":{caught},\"profile\":{profile},\"custom_policy\":{custom},\"saver_managed\":{}}}",
        jstr(detail),
        !custom
    )
}

// ---------------------------------------------------------------------------------------------
// v3.2.0 vote-journal recovery fixtures (synthetic; 64-hex values are test tokens, never real).
// ---------------------------------------------------------------------------------------------
const VJ_DIGEST_WALLET: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
const VJ_DIGEST_VOTER: &str = "b2c3d4e5f60718293a4b5c6d7e8f90b2c3d4e5f60718293a4b5c6d7e8f90b2c3";
const VJ_DIGEST_ASIDE: &str = "c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2";
const VJ_DIGEST_NEW: &str = "d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3";
const VJ_SYNTH_LAST_ERROR: &str = "staking daemon refused vote journal data/wallet/z0-wallet.votes: it was made on another machine; move it aside to continue (synthetic fixture)";
const VJ_SYNTH_PATH: &str = "/data/user/0/com.gabara.z0node/files/z0-wallet.votes";
const VJ_SYNTH_LONG: &str = "synthetic-long-reason-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx";

/// End byte index (the closing brace) of the JSON object whose opening brace is at `start`.
fn json_object_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    let mut i = start;
    while i < bytes.len() {
        let c = bytes[i];
        if in_str {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == b'"' {
                in_str = false;
            }
        } else {
            match c {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

/// Insert `extra` (an object member list without the leading comma) just before the closing brace
/// of the top-level-ish object `"key":{...}`.
fn object_insert(s: &mut String, key: &str, extra: &str) -> bool {
    let needle = format!("\"{key}\":{{");
    let Some(pos) = s.find(&needle) else { return false };
    let start = pos + needle.len() - 1;
    let Some(end) = json_object_end(s.as_bytes(), start) else { return false };
    if end == start + 1 {
        s.insert_str(end, extra);
    } else {
        s.insert_str(end, &format!(",{extra}"));
    }
    true
}

fn vj_aside_json(present: bool, status: &str, identical: Option<bool>, host_state: Option<&str>, records: Option<u64>, floor: Option<u64>, digest: Option<&str>) -> String {
    let b = |v: Option<bool>| v.map(|x| x.to_string()).unwrap_or_else(|| "null".into());
    let n = |v: Option<u64>| v.map(|x| x.to_string()).unwrap_or_else(|| "null".into());
    let d = |v: Option<&str>| v.map(jstr).unwrap_or_else(|| "null".into());
    format!(
        "{{\"present\":{present},\"status\":{},\"identical_to_live\":{},\"host_state\":{},\"records\":{},\"floor\":{},\"digest\":{}}}",
        jstr(status), b(identical), d(host_state), n(records), n(floor), d(digest)
    )
}

/// Synthetic probe object (+ dashboard fields recoverable / recovery_phase / recovery_at) for one
/// journal. `mode`: "ok" | "recoverable" | "resume" | "damaged" | "unconfirmed" | "in_progress" | "done".
fn vj_probe_json(kind: &str, mode: &str, at: u64, nowu: u64, leak: bool) -> String {
    let voter = kind == "voter";
    let digest = if voter { VJ_DIGEST_VOTER } else { VJ_DIGEST_WALLET };
    let (records, floor): (u64, u64) = if voter { (5, 410) } else { (7, 420) };
    let mut status = "ok";
    let mut confirmed = false;
    let mut reason = String::new();
    let mut host_state = "matches";
    let mut chain_matches = "true";
    let mut size = "4096".to_string();
    let mut live_digest: Option<&str> = Some(digest);
    let mut aside = vj_aside_json(false, "absent", None, None, None, None, None);
    let mut recoverable = false;
    let mut phase = "null";
    let mut recovery_at = "null".to_string();
    match mode {
        "recoverable" => {
            status = "host_mismatch";
            confirmed = true;
            reason = "written on a different device".into();
            host_state = "differs";
            recoverable = true;
        }
        "resume" => {
            status = "missing";
            reason = "live journal missing; preserved archive from another device".into();
            host_state = "unbound";
            chain_matches = "null";
            size = "null".into();
            live_digest = None;
            aside = vj_aside_json(true, "ok", None, Some("differs"), Some(records), Some(floor), Some(VJ_DIGEST_ASIDE));
            recoverable = true;
        }
        "damaged" => {
            status = "damaged";
            reason = "internal double vote in record 3".into();
            host_state = "differs";
            chain_matches = "null";
            live_digest = None;
        }
        "unconfirmed" => {
            status = "host_mismatch";
            reason = "written on a different device; chain not verified".into();
            host_state = "differs";
            chain_matches = "null";
        }
        "in_progress" => {
            status = "host_mismatch";
            confirmed = true;
            reason = "written on a different device".into();
            host_state = "differs";
            recoverable = true;
            phase = "\"in_progress\"";
        }
        "done" => {
            status = "ok";
            reason = "recovered for this device".into();
            live_digest = Some(VJ_DIGEST_NEW);
            aside = vj_aside_json(true, "ok", Some(false), Some("differs"), Some(records), Some(floor), Some(digest));
            phase = "\"done\"";
            recovery_at = format!("{}", if at > 0 { at } else { nowu });
        }
        _ => {}
    }
    let reason_val = if leak {
        format!("{reason} {VJ_SYNTH_PATH} {VJ_DIGEST_ASIDE} {VJ_SYNTH_LONG}")
    } else {
        reason
    };
    let leak_fields = if leak {
        format!(
            ",\"path\":{},\"raw_log\":{},\"last_error\":{}",
            jstr(VJ_SYNTH_PATH),
            jstr("synthetic raw helper log line /data/user/0/keystore/secret"),
            jstr("raw helper error at /data/wallet/z0-wallet.votes")
        )
    } else {
        String::new()
    };
    let digest_val = live_digest.map(jstr).unwrap_or_else(|| "null".into());
    format!(
        "{{\"v\":1,\"kind\":{},\"status\":{},\"confirmed\":{},\"reason\":{},\"size\":{},\"records\":{},\"floor\":{},\"bond_tagged\":{},\"untagged\":0,\"chain_matches\":{},\"host_state\":{},\"writer_locked\":false,\"digest\":{},\"aside\":{},\"checked_at\":{nowu},\"recoverable\":{recoverable},\"recovery_phase\":{phase},\"recovery_at\":{recovery_at}{leak_fields}}}",
        jstr(kind), jstr(status), confirmed, jstr(&reason_val), size, records, floor, records, chain_matches, jstr(host_state), digest_val, aside
    )
}

fn vj_backup_json(st: &St, nowu: u64) -> String {
    let at = nowu.saturating_sub(600);
    match st.vj_backup.as_str() {
        "missing" => "{\"last\":null}".into(),
        "mismatch" => format!("{{\"last\":{{\"at\":{at},\"files\":12,\"bytes\":345678,\"manifest_journal_match\":{{\"wallet\":false,\"voter\":true}}}}}}"),
        "votermismatch" => format!("{{\"last\":{{\"at\":{at},\"files\":12,\"bytes\":345678,\"manifest_journal_match\":{{\"wallet\":true,\"voter\":false}}}}}}"),
        "votermissing" => format!("{{\"last\":{{\"at\":{at},\"files\":12,\"bytes\":345678,\"manifest_journal_match\":{{\"wallet\":true,\"voter\":null}}}}}}"),
        _ => format!("{{\"last\":{{\"at\":{at},\"files\":12,\"bytes\":345678,\"manifest_journal_match\":{{\"wallet\":true,\"voter\":true}}}}}}"),
    }
}

fn vj_eligibility_json(st: &St) -> String {
    let w = st.vj_wallet.as_str();
    let v = st.vj_voter.as_str();
    let mut r: Vec<&str> = Vec::new();
    if w == "recoverable" || w == "resume" || w == "in_progress" {
        r.push("journal_host_mismatch_wallet");
    }
    if w == "damaged" || w == "unconfirmed" {
        r.push("journal_not_verified");
    }
    if v == "recoverable" {
        r.push("journal_host_mismatch_voter");
    }
    if v == "damaged" {
        r.push("journal_not_verified");
    }
    if r.is_empty() {
        return format!("{{\"eligible\":true,\"reasons\":[],\"computed_at\":{}}}", now());
    }
    let items: Vec<String> = r.iter().map(|x| jstr(x)).collect();
    format!("{{\"eligible\":false,\"reasons\":[{}],\"computed_at\":{}}}", items.join(","), now())
}

fn vj_prepare_response(st: &St, kind: &str) -> String {
    let digest = if kind == "voter" {
        VJ_DIGEST_VOTER
    } else if st.vj_wallet == "resume" {
        VJ_DIGEST_ASIDE
    } else {
        VJ_DIGEST_WALLET
    };
    let (records, floor): (u64, u64) = if kind == "voter" { (5, 410) } else { (7, 420) };
    let at = now();
    let blocked = |code: &str, msg: &str| {
        format!(
            "{{\"ok\":false,\"result\":{{\"v\":1,\"ok\":false,\"kind\":{},\"status\":\"blocked\",\"error\":{{\"code\":{},\"message\":{}}},\"details\":{{\"records\":null,\"floor\":null,\"phase\":null}}}},\"error\":null,\"kind\":{}}}",
            jstr(kind), jstr(code), jstr(msg), jstr(kind)
        )
    };
    match st.vj_prepare.as_str() {
        "blocked_identity" => blocked("identity_unavailable", "keystore missing: /data/user/0/com.gabara.z0node/files/secret (synthetic raw helper message)"),
        "blocked_stale" => blocked("stale_history", "synthetic raw helper message /data/wallet/z0-wallet.votes"),
        "blocked_archive" => blocked("pre_existing_archive", "synthetic raw helper message"),
        "blocked_node" => blocked("node_not_synced", "synthetic raw helper message"),
        "error" => format!("{{\"ok\":false,\"result\":null,\"error\":\"prepare did not answer (synthetic)\",\"kind\":{}}}", jstr(kind)),
        "already" => format!(
            "{{\"ok\":true,\"result\":{{\"v\":1,\"ok\":true,\"kind\":{},\"status\":\"prepared\",\"would\":\"already_migrated\",\"records\":{records},\"floor\":{floor},\"digest\":{},\"writer_locked\":false,\"continuity\":{{\"mode\":\"node\",\"checked_periods\":6,\"unchecked_periods\":0,\"links_checked\":3}},\"at\":{at}}},\"error\":null,\"kind\":{}}}",
            jstr(kind), jstr(digest), jstr(kind)
        ),
        _ => format!(
            "{{\"ok\":true,\"result\":{{\"v\":1,\"ok\":true,\"kind\":{},\"status\":\"prepared\",\"would\":\"migrate\",\"records\":{records},\"floor\":{floor},\"digest\":{},\"writer_locked\":false,\"continuity\":{{\"mode\":\"node\",\"checked_periods\":6,\"unchecked_periods\":0,\"links_checked\":3}},\"at\":{at}}},\"error\":null,\"kind\":{}}}",
            jstr(kind), jstr(digest), jstr(kind)
        ),
    }
}

/// Synthetic recover response; "ok"/"already" flip the journal to its recovered ("done") state.
fn vj_recover_response(g: &mut St, kind: &str) -> String {
    let v = kind == "voter";
    let digest = if v { VJ_DIGEST_VOTER } else if g.vj_wallet == "resume" { VJ_DIGEST_ASIDE } else { VJ_DIGEST_WALLET };
    let (records, floor): (u64, u64) = if v { (5, 410) } else { (7, 420) };
    let at = now();
    let mode = g.vj_recover.clone();
    let blocked = |code: &str, msg: &str| {
        format!(
            "{{\"ok\":false,\"result\":{{\"v\":1,\"ok\":false,\"kind\":{},\"status\":\"blocked\",\"error\":{{\"code\":{},\"message\":{}}},\"details\":{{\"records\":null,\"floor\":null,\"phase\":null}}}},\"kind\":{}}}",
            jstr(kind), jstr(code), jstr(msg), jstr(kind)
        )
    };
    match mode.as_str() {
        "blocked_identity" => blocked("identity_unavailable", "keystore missing at /data/user/0/secret (synthetic raw helper message)"),
        "blocked_stale" => blocked("stale_history", "raw /data/wallet/z0-wallet.votes"),
        "blocked_archive" => blocked("pre_existing_archive", "raw hidden message"),
        "blocked_untagged" => blocked("untagged_history", "raw hidden message"),
        "blocked_backup" => blocked("backup_not_current", "raw hidden message"),
        "blocked_node" => blocked("node_not_synced", "raw hidden message"),
        "reauth" => format!("{{\"ok\":false,\"result\":null,\"error\":\"reauth required: confirm your wallet passphrase\",\"kind\":{}}}", jstr(kind)),
        "error" => format!("{{\"ok\":false,\"result\":null,\"error\":\"bridge failure (synthetic)\",\"kind\":{}}}", jstr(kind)),
        "already" | "" | "ok" => {
            let already = mode == "already";
            let status = if already { "already_migrated" } else { "migrated" };
            g.vj_at = at;
            if v {
                g.vj_voter = "done".into();
            } else {
                g.vj_wallet = "done".into();
                if g.w.daemon {
                    g.w.daemon = false;
                    g.w.staking_locked = false;
                }
            }
            format!(
                "{{\"ok\":true,\"result\":{{\"v\":1,\"ok\":true,\"kind\":{},\"status\":\"{status}\",\"records\":{records},\"floor\":{floor},\"old_digest\":{},\"new_digest\":{},\"new_installation\":{},\"aside\":\"created\",\"resumed\":false,\"at\":{at},\"continuity\":{{\"mode\":\"node\",\"checked_periods\":6,\"unchecked_periods\":0,\"links_checked\":3}}}},\"kind\":{}}}",
                jstr(kind), jstr(digest), jstr(VJ_DIGEST_NEW), jstr(VJ_DIGEST_NEW), jstr(kind)
            )
        }
        _ => blocked("io", "raw hidden message"),
    }
}

// ---------------------------------------------------------------------------------------------
// v3.2.0 Storage Saver forecast fixture: real model (dashboard/src/forecast.rs) over test inputs
// ---------------------------------------------------------------------------------------------

/// Store scan for the owner-device regression fixture (whole records from `first_whole` up to
/// the tip, digest records below; recent whole mean 2,303,487 B ≈ 2.3035 MB per block).
fn fc_scan(tip: u64, first_whole: Option<u64>, age_secs: u64) -> forecast::ScanInfo {
    let (whole, digest, max_digest) = match first_whole {
        Some(fw) => (tip.saturating_sub(fw) + 1, fw.saturating_sub(1), Some(fw.saturating_sub(1))),
        None => (0, tip, Some(tip)),
    };
    forecast::ScanInfo::Complete(forecast::ScanComplete {
        age_secs,
        first_whole,
        whole_blocks: whole,
        digest_blocks: digest,
        max_digest_height: max_digest,
        recent_whole_count: whole.min(2_880),
        recent_whole_mean_bytes: Some(2_303_487.0),
        recent_digest_count: 0,
        recent_digest_mean_bytes: None,
        recent_digest_seal_mean_bytes: None,
        all_digest_mean_bytes: Some(39_549.5),
        all_digest_seal_mean_bytes: Some(2_925.6),
    })
}

/// Owner-device inputs (REPRO_NOTES A2 / STORAGE_FORECAST_DESIGN §2.6): tip 57,793, depth 20,160,
/// first full proof 53,001, free 75.0 GB, reserve 5 GiB, 6.63 GB/day over 355 min, 0 B prune log.
fn fc_owner(nowu: u64) -> forecast::Inputs {
    forecast::Inputs {
        now: nowu,
        node_running: true,
        rpc_ok: true,
        replaying: false,
        caught_up: true,
        low_storage_stop: false,
        pending_restart: false,
        policy_known: true,
        running_archive: false,
        checkpoint_only: false,
        depth: Some(20_160),
        cache_mb: Some(256),
        cache_failed: false,
        configured_archive: false,
        configured_checkpoint_only: false,
        configured_depth: Some(20_160),
        saver_active: true,
        tip: 57_793,
        finalized: 0,
        block_target_secs: 30.0,
        blocks_per_day_measured: None,
        checkpoint_h: Some(56_400),
        reorg_rpc_horizon: Some(20_160),
        reorg_beyond_horizon: Some(0),
        reorg_deepest: Some(0),
        scan: fc_scan(57_793, Some(53_001), 25),
        free_bytes: 75_000_000_000,
        reserve_bytes: forecast::STOP_RESERVE_BYTES,
        phys_state: "estimate".into(),
        phys_mib_per_day: Some(6_630_000_000.0 / 1_048_576.0),
        phys_window_min: 355,
        phys_samples: 36,
        phys_low_mib_per_day: None,
        phys_high_mib_per_day: None,
        post_fill_state: "insufficient".into(),
        post_fill_mib_per_day: None,
        post_fill_window_min: 0,
        post_fill_samples: 0,
        post_fill_low_mib_per_day: None,
        post_fill_high_mib_per_day: None,
        last_prune_error: String::new(),
        last_prune_event: String::new(),
        punch_supported: Some(true),
        reclaimed_logged_bytes: 0,
        reclaimed_bytes: 0,
        prune_events_in_log: 0,
        last_success_at: None,
        last_reclaim_at: None,
        reclaim_ever: false,
        fill_complete_at: None,
        post_fill_since: None,
        statements_bytes: 235_700_000,
    }
}

/// Base fixture inputs: stock checkpoint-only 40,320 at tip 47,611 (old whole records from 1).
fn fc_base(nowu: u64) -> forecast::Inputs {
    forecast::Inputs {
        now: nowu,
        node_running: true,
        rpc_ok: true,
        replaying: false,
        caught_up: true,
        low_storage_stop: false,
        pending_restart: false,
        policy_known: true,
        running_archive: false,
        checkpoint_only: true,
        depth: Some(40_320),
        cache_mb: None,
        cache_failed: false,
        configured_archive: false,
        configured_checkpoint_only: true,
        configured_depth: Some(40_320),
        saver_active: false,
        tip: 47_611,
        finalized: 0,
        block_target_secs: 30.0,
        blocks_per_day_measured: None,
        checkpoint_h: Some(56_400),
        reorg_rpc_horizon: Some(20_160),
        reorg_beyond_horizon: Some(0),
        reorg_deepest: Some(0),
        scan: forecast::ScanInfo::Complete(forecast::ScanComplete {
            age_secs: 20,
            first_whole: Some(1),
            whole_blocks: 43_451,
            digest_blocks: 4_188,
            max_digest_height: Some(28_698),
            recent_whole_count: 2_880,
            recent_whole_mean_bytes: Some(2_371_661.0),
            recent_digest_count: 0,
            recent_digest_mean_bytes: None,
            recent_digest_seal_mean_bytes: None,
            all_digest_mean_bytes: Some(27_198.0),
            all_digest_seal_mean_bytes: Some(2_925.6),
        }),
        free_bytes: 49_567_464u64 * 1024,
        reserve_bytes: forecast::STOP_RESERVE_BYTES,
        phys_state: "estimate".into(),
        phys_mib_per_day: Some(7680.0),
        phys_window_min: 60,
        phys_samples: 7,
        phys_low_mib_per_day: None,
        phys_high_mib_per_day: None,
        post_fill_state: "insufficient".into(),
        post_fill_mib_per_day: None,
        post_fill_window_min: 0,
        post_fill_samples: 0,
        post_fill_low_mib_per_day: None,
        post_fill_high_mib_per_day: None,
        last_prune_error: String::new(),
        last_prune_event: String::new(),
        punch_supported: Some(true),
        reclaimed_logged_bytes: 0,
        reclaimed_bytes: 0,
        prune_events_in_log: 0,
        last_success_at: None,
        last_reclaim_at: None,
        reclaim_ever: false,
        fill_complete_at: Some(nowu - 86_400),
        post_fill_since: None,
        statements_bytes: 1_273_570_330,
    }
}

/// The "active" Storage Saver seven-day fixture at tip 47,611: eligible window (cutoff 27,451),
/// measured app-wide rate 7680 MiB/day, 192 MiB of 256 MiB cache, 488 MB punched, 600 MB logged.
fn fc_active(nowu: u64) -> forecast::Inputs {
    let mut i = fc_owner(nowu);
    i.tip = 47_611;
    i.free_bytes = 49_567_464u64 * 1024;
    i.phys_mib_per_day = Some(7680.0);
    i.phys_window_min = 60;
    i.phys_samples = 7;
    i.statements_bytes = 201_378_221;
    i.scan = forecast::ScanInfo::Complete(forecast::ScanComplete {
        age_secs: 20,
        first_whole: Some(1),
        whole_blocks: 43_451,
        digest_blocks: 4_188,
        max_digest_height: Some(28_698),
        recent_whole_count: 2_880,
        recent_whole_mean_bytes: Some(2_371_661.0),
        recent_digest_count: 2_880,
        recent_digest_mean_bytes: Some(39_549.5),
        recent_digest_seal_mean_bytes: Some(2_925.6),
        all_digest_mean_bytes: Some(27_198.0),
        all_digest_seal_mean_bytes: Some(2_925.6),
    });
    i.fill_complete_at = Some(nowu - 86_400);
    i.last_prune_event = "z0d: dropped the proofs of 12 stored blocks (572 MiB reclaimed)".into();
    i.reclaimed_logged_bytes = 600_000_000;
    i.reclaimed_bytes = 487_628_800;
    i.prune_events_in_log = 1;
    i.last_reclaim_at = Some(nowu - 3_600);
    i.last_success_at = Some(nowu - 3_600);
    i.reclaim_ever = true;
    i
}

/// The exact forecast inputs of the current fixture state (shared by `forecast_fixture` and the
/// v3.2.0 Storage Saver contract view, exactly as the production status builder passes its final
/// `fin_i` to both `forecast::evaluate` and `forecast::contract_eval`).
fn forecast_inputs(st: &St, nowu: u64) -> forecast::Inputs {
    let mut phys = |i: &mut forecast::Inputs| match st.phys {
        "tiny" => {
            i.phys_mib_per_day = Some(0.05);
            i.phys_window_min = 60;
            i.phys_samples = 7;
        }
        "flat" => {
            i.phys_state = "flat or shrinking".into();
            i.phys_mib_per_day = None;
        }
        "small" => {
            i.phys_mib_per_day = Some(2.0);
        }
        _ => {}
    };
    let mut i = match st.phase {
        "filling" => {
            let mut x = fc_owner(nowu);
            phys(&mut x);
            x
        }
        "eligible" => {
            let mut x = fc_owner(nowu);
            x.tip = 73_161;
            x.fill_complete_at = Some(nowu - 60);
            phys(&mut x);
            x
        }
        "reclaiming" => {
            let mut x = fc_owner(nowu);
            x.tip = 73_200;
            x.scan = fc_scan(73_200, Some(53_002), 20);
            x.fill_complete_at = Some(nowu - 600);
            x.last_reclaim_at = Some(nowu - 120);
            x.last_success_at = Some(nowu - 120);
            x.reclaim_ever = true;
            x.last_prune_event = "z0d: dropped the proofs of 1 stored blocks (2 MiB reclaimed)".into();
            x.reclaimed_logged_bytes = 2_097_152;
            x.prune_events_in_log = 1;
            x
        }
        "steady" => {
            let mut x = fc_owner(nowu);
            x.tip = 80_000;
            x.scan = fc_scan(80_000, Some(59_841), 20);
            x.fill_complete_at = Some(nowu - 3_600);
            x.last_reclaim_at = Some(nowu - 2_400);
            x.last_success_at = Some(nowu - 2_400);
            x.reclaim_ever = true;
            x.free_bytes = 60_000_000_000;
            x.post_fill_state = "estimate".into();
            x.post_fill_mib_per_day = Some(0.25e9 / 1_048_576.0);
            x.post_fill_window_min = 45;
            x.post_fill_samples = 5;
            x.post_fill_low_mib_per_day = Some(0.2e9 / 1_048_576.0);
            x.post_fill_high_mib_per_day = Some(0.3e9 / 1_048_576.0);
            x.post_fill_since = Some(nowu - 3_400);
            x
        }
        "postfillcollect" => {
            let mut x = fc_owner(nowu);
            x.tip = 73_300;
            x.scan = fc_scan(73_300, Some(53_002), 20);
            x.fill_complete_at = Some(nowu - 3_600);
            x.last_reclaim_at = Some(nowu - 2_000);
            x.last_success_at = Some(nowu - 2_000);
            x.reclaim_ever = true;
            x.last_prune_event = "z0d: dropped the proofs of 1 stored blocks (2 MiB reclaimed)".into();
            x.reclaimed_logged_bytes = 2_097_152;
            x.prune_events_in_log = 1;
            x.post_fill_state = "insufficient".into();
            x.post_fill_since = Some(nowu - 1_900);
            x
        }
        "paused" => {
            let mut x = fc_owner(nowu);
            x.low_storage_stop = true;
            x.free_bytes = 4_000_000_000;
            x
        }
        "pruneerror" => {
            let mut x = fc_owner(nowu);
            x.last_prune_error = "z0d: proof pruning: disk error (synthetic fixture)".into();
            x
        }
        "unsupported" => {
            let mut x = fc_owner(nowu);
            x.punch_supported = Some(false);
            x
        }
        "pending" => {
            let mut x = fc_owner(nowu);
            x.pending_restart = true;
            x
        }
        "replaying" => {
            let mut x = fc_owner(nowu);
            x.replaying = true;
            x
        }
        "syncing" => {
            let mut x = fc_owner(nowu);
            x.caught_up = false;
            x
        }
        "nodeoffline" => {
            let mut x = fc_owner(nowu);
            x.node_running = false;
            x
        }
        "saver_enabled" => {
            let mut x = fc_owner(nowu);
            x.scan = forecast::ScanInfo::Pending;
            x
        }
        "insufficient" => {
            let mut x = fc_owner(nowu);
            x.scan = fc_scan(57_793, None, 10);
            x
        }
        "truncated" => {
            let mut x = fc_owner(nowu);
            x.scan = forecast::ScanInfo::Truncated;
            x
        }
        "stale" => {
            let mut x = fc_owner(nowu);
            x.scan = fc_scan(57_793, Some(53_001), 1_200);
            x
        }
        "norate" => {
            let mut x = fc_owner(nowu);
            x.phys_state = "insufficient".into();
            x.phys_mib_per_day = None;
            x.phys_window_min = 0;
            x.phys_samples = 2;
            x
        }
        "reservefirst" => {
            let mut x = fc_owner(nowu);
            x.free_bytes = 30_000_000_000;
            x
        }
        "reservefirstunknown" => {
            let mut x = fc_owner(nowu);
            x.free_bytes = 30_000_000_000;
            x.phys_state = "variable".into();
            x.phys_mib_per_day = None;
            x
        }
        "cachesat" => {
            let mut x = fc_owner(nowu);
            x.statements_bytes = 250_000_000;
            x
        }
        "projection" => {
            let mut x = fc_owner(nowu);
            x.scan = forecast::ScanInfo::Complete(forecast::ScanComplete {
                age_secs: 25,
                first_whole: Some(53_001),
                whole_blocks: 4_793,
                digest_blocks: 2_880,
                max_digest_height: Some(53_000),
                recent_whole_count: 2_880,
                recent_whole_mean_bytes: Some(2_303_487.0),
                recent_digest_count: 2_880,
                recent_digest_mean_bytes: Some(39_549.5),
                recent_digest_seal_mean_bytes: Some(2_925.6),
                all_digest_mean_bytes: Some(39_549.5),
                all_digest_seal_mean_bytes: Some(2_925.6),
            });
            x
        }
        "archive" => {
            let mut x = fc_owner(nowu);
            x.running_archive = true;
            x.configured_archive = true;
            x.checkpoint_only = false;
            x.depth = None;
            x.saver_active = false;
            x
        }
        "checkpointbound" => {
            let mut x = fc_base(nowu);
            x.scan = forecast::ScanInfo::Complete(forecast::ScanComplete {
                age_secs: 20,
                first_whole: Some(57_000),
                whole_blocks: 793,
                digest_blocks: 56_999,
                max_digest_height: Some(56_999),
                recent_whole_count: 793,
                recent_whole_mean_bytes: Some(2_303_487.0),
                recent_digest_count: 0,
                recent_digest_mean_bytes: None,
                recent_digest_seal_mean_bytes: None,
                all_digest_mean_bytes: Some(27_198.0),
                all_digest_seal_mean_bytes: Some(2_925.6),
            });
            x
        }
        _ => {
            let saver = st.saver.as_deref().unwrap_or("");
            let sync = st.sync.as_deref().unwrap_or("");
            if st.replay.is_some() || sync == "replaying" {
                let mut x = fc_active(nowu);
                x.replaying = true;
                x
            } else if sync == "paused" {
                let mut x = fc_owner(nowu);
                x.low_storage_stop = true;
                x.free_bytes = 4_000_000_000;
                x
            } else if sync == "offline" {
                let mut x = fc_owner(nowu);
                x.node_running = false;
                x
            } else if !sync.is_empty() && sync != "base" {
                let mut x = fc_owner(nowu);
                x.caught_up = false;
                x
            } else {
                match saver {
                    "active" => {
                        let mut x = fc_active(nowu);
                        phys(&mut x);
                        x
                    }
                    "cachefail" => {
                        let mut x = fc_active(nowu);
                        x.depth = Some(2_880);
                        x.configured_depth = Some(2_880);
                        x.cache_mb = None;
                        x.cache_failed = true;
                        x.statements_bytes = 1_273_570_330;
                        x.recent_digest_clear();
                        x
                    }
                    "disabled-user" => fc_base(nowu),
                    "waiting" => {
                        // fresh install after update: saved one-day profile (2,880 + 256 MiB cache),
                        // node not caught up yet
                        let mut x = fc_owner(nowu);
                        x.depth = Some(2_880);
                        x.configured_depth = Some(2_880);
                        x.caught_up = false;
                        x
                    }
                    "pending" => {
                        let mut x = fc_base(nowu);
                        x.pending_restart = true;
                        x
                    }
                    "pending-unconfirmed" => {
                        let mut x = fc_base(nowu);
                        x.policy_known = false;
                        x
                    }
                    "error" => {
                        let mut x = fc_base(nowu);
                        x.last_prune_error = "Storage Saver could not be applied after two graceful restarts — check data/z0d.json and the z0d log".into();
                        x
                    }
                    "custom" => {
                        let mut x = fc_base(nowu);
                        x.checkpoint_only = false;
                        x.depth = Some(10_080);
                        x.configured_checkpoint_only = false;
                        x.configured_depth = Some(10_080);
                        x.saver_active = false;
                        x
                    }
                    "custom-diff" => fc_base(nowu),
                    _ => fc_base(nowu),
                }
            }
        }
    };
    // Tri-state hole-punch and app-rate fixtures apply to every scenario that did not set its own.
    if st.punch == 1 && i.punch_supported == Some(true) {
        i.punch_supported = None;
    }
    if st.punch == 2 && i.punch_supported == Some(true) && st.phase.is_empty() {
        // punch=false with &saver=error keeps the prune error (error precedence in the model)
        i.punch_supported = Some(false);
    }
    if st.phys == "flat" && st.phase == "filling" {
        i.phys_state = "flat or shrinking".into();
        i.phys_mib_per_day = None;
    }
    if st.phys == "tiny" && st.phase.is_empty() && i.phys_mib_per_day == Some(7680.0) {
        i.phys_mib_per_day = Some(0.05);
    }
    i
}

fn forecast_fixture(st: &St, nowu: u64) -> forecast::Forecast {
    forecast::evaluate(&forecast_inputs(st, nowu))
}

// ---------------------------------------------------------------------------------------------
// v3.2.0 Storage Saver contract view fixture: mirrors dashboard/src/main.rs
// (acc_gb_cents_from_bytes / acc_gb2_from_mib_per_day / measured_physical_growth /
// acc_storage_contract_input / acc_storage_forecast_json) over the same forecast inputs the
// status forecast evaluates, so the embedded storage_saver.forecast.contract and the normal-mode
// GET /api/storage/forecast endpoint always agree with storage.forecast. Synthetic inputs only.
// ---------------------------------------------------------------------------------------------

/// Bytes -> decimal GB (1 GB = 1e9 B) with 2 decimals, half-up, as an exact string.
fn fc_gb_cents_from_bytes(bytes: u64) -> String {
    let cents = ((bytes as u128) * 100 + 500_000_000) / 1_000_000_000;
    format!("{}.{:02}", cents / 100, cents % 100)
}

/// MiB/day -> decimal GB/day (`mib * 1.048576 / 1000`) with 2 decimals, half-up.
fn fc_gb2_from_mib_per_day(mib: f64) -> Option<String> {
    if !mib.is_finite() || mib <= 0.0 {
        return None;
    }
    let gb = mib * 1_048_576.0 / 1_000_000_000.0;
    let cents = (gb * 100.0).round() as u128;
    Some(format!("{}.{:02}", cents / 100, cents % 100))
}

/// Measured physical growth only for the measured "estimate" state (never a model projection).
fn fc_measured_physical_growth(phys_state: &str, rate_mb_day: Option<f64>) -> Option<f64> {
    if phys_state == "estimate" {
        rate_mb_day.filter(|v| v.is_finite() && *v > 0.0)
    } else {
        None
    }
}

fn contract_input_fixture(fin: &forecast::Inputs, blocks_per_day: f64) -> forecast::ContractInput {
    let first_full = match &fin.scan {
        forecast::ScanInfo::Complete(c) => c.first_whole,
        _ => None,
    };
    let rate = fin.blocks_per_day_measured.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(blocks_per_day);
    let secs = if rate.is_finite() && rate > 0.0 { (86_400.0 / rate).round().max(1.0) as u64 } else { 30 };
    let allocated_gb_day = fc_measured_physical_growth(&fin.phys_state, fin.phys_mib_per_day).and_then(fc_gb2_from_mib_per_day);
    let healthy = fin.last_prune_error.trim().is_empty() && fin.punch_supported != Some(false);
    forecast::ContractInput {
        depth: fin.depth,
        first_full,
        tip: fin.tip,
        seconds_per_block: secs,
        allocated_gb_day,
        logical_gb_day: None,
        free_gb: fc_gb_cents_from_bytes(fin.free_bytes),
        reserve_gb: fc_gb_cents_from_bytes(fin.reserve_bytes),
        observed_seconds: fin.phys_window_min.saturating_mul(60),
        healthy,
        projected_bytes_day: None,
        failed_passes: 0,
        allocated_still_rising: false,
    }
}

fn contract_fixture(st: &St, nowu: u64) -> forecast::ContractView {
    let i = forecast_inputs(st, nowu);
    let bps = i.block_target_secs;
    let blocks_per_day = if bps.is_finite() && bps > 0.0 { 86_400.0 / bps } else { 2_880.0 };
    forecast::contract_eval(&contract_input_fixture(&i, blocks_per_day))
}

trait FcExt {
    fn recent_digest_clear(&mut self);
}
impl FcExt for forecast::Inputs {
    fn recent_digest_clear(&mut self) {
        if let forecast::ScanInfo::Complete(c) = &mut self.scan {
            c.recent_digest_count = 0;
            c.recent_digest_mean_bytes = None;
            c.recent_digest_seal_mean_bytes = None;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// v3.2.0 additional-scope synthetic fixtures (normal mode only; fixture-only values, no real
// wallet, address, key, token or device identifier). Two layers:
//   * Automatic Staking approval mode: GET /api/autostake/status + POST /api/autostake/approve/
//     prepare (the same field names the production dashboard emits: autobond status_json + the
//     Phase 3 `approval` evidence object, and the validated prepare summary with the exact fee /
//     preparing breakdown). One 100 Z0 bond proposal triggered by confirmed spendable >= 110 Z0,
//     prepared from two same-wallet input notes of 60 Z0 + 50 Z0 (preparing fee 0.005 Z0, change
//     9.995 Z0, fee limit 0.01 Z0).
//   * Live balances watch snapshot: GET /api/watch/status (Live/Green full view; synthetic small
//     ledger matching the fixture bonds; recent incoming transfers with no addresses; unclaimed
//     reward-account diagnostics; per-field sources).
//   * Wallet notification settings: GET /api/alerts/status (categories, small synthetic history,
//     granted permission or the blocked variant).
// ---------------------------------------------------------------------------------------------

fn jb(b: bool) -> String {
    if b {
        "true".to_string()
    } else {
        "false".to_string()
    }
}
fn jn<T: ToString>(n: T) -> String {
    n.to_string()
}
fn jnull() -> String {
    "null".to_string()
}
fn jopt<T: ToString>(v: Option<T>) -> String {
    v.map(|x| x.to_string()).unwrap_or_else(jnull)
}
fn jopt_str(v: Option<&str>) -> String {
    v.map(jstr).unwrap_or_else(jnull)
}
fn jopt_bool(v: Option<bool>) -> String {
    v.map(jb).unwrap_or_else(jnull)
}
fn jnum_arr(v: &[u64]) -> String {
    jarr(&v.iter().map(|x| jn(*x)).collect::<Vec<_>>())
}
fn jstr_arr(v: &[&str]) -> String {
    jarr(&v.iter().map(|x| jstr(x)).collect::<Vec<_>>())
}
fn jobj(pairs: &[(&str, String)]) -> String {
    let mut o = String::from("{");
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push('"');
        o.push_str(k);
        o.push_str("\":");
        o.push_str(v);
    }
    o.push('}');
    o
}
fn jarr(items: &[String]) -> String {
    let mut o = String::from("[");
    for (i, it) in items.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(it);
    }
    o.push(']');
    o
}

const AS_BOND_ATOMS: u64 = 10_000_000_000; // 100 Z0 bond
const AS_THRESHOLD_ATOMS: u64 = 11_000_000_000; // 110 Z0 confirmed spendable trigger
const AS_PREP_IN_1: u64 = 6_000_000_000; // 60 Z0 preparing input note
const AS_PREP_IN_2: u64 = 5_000_000_000; // 50 Z0 preparing input note
const AS_PREP_IN_TOTAL: u64 = 11_000_000_000; // 110 Z0 total inputs
const AS_PREP_TO_SELF: u64 = 10_000_000_000; // 100 Z0 same-wallet to-self payment
const AS_PREP_FEE: u64 = 500_000; // 0.005 Z0 preparation fee (= total fee)
const AS_PREP_FLOOR: u64 = 500_000; // 0.005 Z0 chain fee floor
const AS_PREP_CHANGE: u64 = 999_500_000; // 9.995 Z0 change
const AS_FEE_LIMIT: u64 = 1_000_000; // 0.01 Z0 approved fee limit
const AS_REMAINING_AFTER: u64 = 1_049_500_000; // 10.495 Z0 spendable after the bond
const AS_TIP_HEIGHT: u64 = 47_611;
const AS_REF_HEIGHT: u64 = 47_300;
const AS_PREP_IN_1_HEIGHT: u64 = 47_210;
const AS_PREP_IN_2_HEIGHT: u64 = 47_488;
const AS_PREP_FINAL_HEIGHT: u64 = 47_625;
const AS_BOND_REF_HEIGHT: u64 = 47_620;
const AS_PAYMENT_WINDOW: u64 = 10_080;
const AS_DEADLINE_HEIGHT: u64 = 57_700; // 47_620 + 10_080
const AS_PREP_VALID_UNTIL: u64 = 57_705; // 47_625 + 10_080
// Visibly synthetic placeholder identifiers (never hex tokens, hashes, addresses or txids).
const AS_PLAN_DIGEST: &str = "fixture-plan-digest-0001";
const AS_PLAN_DIGEST_OLD: &str = "fixture-plan-digest-0000";
const AS_INPUT_DIGEST: &str = "fixture-input-digest-0001";
const AS_PREP_HASH: &str = "fixture-prep-inputs-hash-0001";
const AS_TIP_HASH: &str = "fixture-tip-hash-47611";
const AS_PREP_PAYMENT_ID: &str = "fixture-prep-payment-0001";
const AS_BOND_ID: &str = "fixture-bond-0005";
const AS_BOND_ID_OLD: &str = "fixture-bond-0002";
const AS_BOND_COMMITMENT: &str = "fixture-bond-commitment-0005";
const AS_RUN_ID: &str = "2:fixture-run-0001";
const AS_IDENTITY: &str = "fixture-wallet-01";

/// Z0 decimal text with trailing zeros trimmed (same rules as autobond::fmt_z0_atoms).
fn z0_trim(a: u128) -> String {
    let whole = a / 100_000_000;
    let frac = a % 100_000_000;
    if frac == 0 {
        return whole.to_string();
    }
    let mut f = format!("{:08}", frac);
    while f.ends_with('0') {
        f.pop();
    }
    format!("{}.{}", whole, f)
}

/// Disclosure text of the approval plan (autostake_plan::approval_disclosure wording with the
/// fixture's 60 + 50 Z0 preparing plan).
fn as_disclosure_text() -> String {
    format!(
        "This approval includes a same-wallet preparing payment: 2 input note(s) totalling {} Z0 are spent to send {} Z0 to this same wallet, paying a preparation fee of {} Z0 (send fee {} + chain fee floor {}) with {} Z0 change. The total fee of this 100 Z0 bond is {} Z0 (bond fee {} Z0 + preparation fee {} Z0 + merge fees {} Z0), within the approved fee limit of {} Z0; about {} Z0 remains after the bond.",
        z0_trim(AS_PREP_IN_TOTAL as u128),
        z0_trim(AS_PREP_TO_SELF as u128),
        z0_trim(AS_PREP_FEE as u128),
        z0_trim(0),
        z0_trim(AS_PREP_FLOOR as u128),
        z0_trim(AS_PREP_CHANGE as u128),
        z0_trim(AS_PREP_FEE as u128),
        z0_trim(0),
        z0_trim(AS_PREP_FEE as u128),
        z0_trim(0),
        z0_trim(AS_FEE_LIMIT as u128),
        z0_trim(AS_REMAINING_AFTER as u128)
    )
}

fn as_recorded_payment_json(id: &str, kind: &str, amount_atoms: u64, fee_atoms: u64, change_atoms: u64, reference_height: u64, valid_until_height: u64, unconfirmed: bool) -> String {
    jobj(&[
        ("id", jstr(id)),
        ("kind", jstr(kind)),
        ("amount_atoms", jn(amount_atoms)),
        ("fee_atoms", jn(fee_atoms)),
        ("change_atoms", jn(change_atoms)),
        ("reference_height", jn(reference_height)),
        ("valid_until_height", jn(valid_until_height)),
        ("unconfirmed", jb(unconfirmed)),
    ])
}

fn as_prep_payment_json() -> String {
    as_recorded_payment_json(
        AS_PREP_PAYMENT_ID,
        "preparing_payment",
        AS_PREP_TO_SELF,
        AS_PREP_FEE,
        AS_PREP_CHANGE,
        AS_PREP_FINAL_HEIGHT,
        AS_PREP_VALID_UNTIL,
        false,
    )
}

fn as_recorded_bond_json(index: u64, id: &str, commitment: &str, reference_height: u64, amount_atoms: u64, fee_atoms: u64, unconfirmed: bool) -> String {
    jobj(&[
        ("index", jn(index)),
        ("id", jstr(id)),
        ("commitment", jstr(commitment)),
        ("reference_height", jn(reference_height)),
        ("amount_atoms", jn(amount_atoms)),
        ("fee_atoms", jn(fee_atoms)),
        ("unconfirmed", jb(unconfirmed)),
    ])
}

/// OutcomeRecord JSON (autobond::outcome_to_j shape).
#[allow(clippy::too_many_arguments)]
fn as_outcome_json(
    ok: bool,
    phase: &str,
    submitted: bool,
    complete: bool,
    error: Option<&str>,
    fees_paid_atoms: u64,
    bonds: Vec<String>,
    prep_payments: Vec<String>,
    merges: Vec<String>,
    bond_deadline_height: Option<u64>,
    prep_final: bool,
    prep_final_height: Option<u64>,
    recorded_at: u64,
    source: &str,
) -> String {
    jobj(&[
        ("ok", jb(ok)),
        ("phase", jstr(phase)),
        ("submitted", jb(submitted)),
        ("complete", jb(complete)),
        ("error", jopt_str(error)),
        ("plan_digest", jopt_str(Some(AS_PLAN_DIGEST))),
        ("fees_paid_atoms", jn(fees_paid_atoms)),
        ("bonds", jarr(&bonds)),
        ("prep_payments", jarr(&prep_payments)),
        ("merges", jarr(&merges)),
        ("bond_deadline_height", jopt(bond_deadline_height)),
        ("prep_final", jb(prep_final)),
        ("prep_final_height", jopt(prep_final_height)),
        ("prep_checked_at", jn(recorded_at)),
        ("recorded_at", jn(recorded_at)),
        ("source", jstr(source)),
        ("conflict", jnull()),
    ])
}

/// BondPlan JSON (autobond::plan_to_j shape) of the 60 + 50 Z0 -> 100 Z0 same-wallet preparing
/// plan with its validated ApprovalTerms.
fn as_plan_json() -> String {
    let inputs = jnum_arr(&[AS_PREP_IN_1, AS_PREP_IN_2]);
    let approval = jobj(&[
        ("chain", jstr("z0-main")),
        ("bond_fee_atoms", jn(0)),
        ("send_fee_atoms", jn(0)),
        ("prep_required", jb(true)),
        ("prep_input_count", jn(2)),
        ("prep_input_atoms", inputs.clone()),
        ("prep_inputs_hash", jstr(AS_PREP_HASH)),
        ("prep_to_self_atoms", jn(AS_PREP_TO_SELF)),
        ("prep_fee_floor_atoms", jn(AS_PREP_FLOOR)),
        ("prep_payment_fee_atoms", jn(AS_PREP_FEE)),
        ("prep_change_atoms", jn(AS_PREP_CHANGE)),
        ("merge_count", jn(0)),
        ("merge_input_count", jn(0)),
        ("merge_fee_atoms", jn(0)),
        ("merge_fee_floor_atoms", jn(0)),
        ("merge_input_total_atoms", jn(0)),
        ("total_fee_atoms", jn(AS_PREP_FEE)),
        ("notes_after_atoms", jnum_arr(&[AS_REMAINING_AFTER])),
        ("remaining_after_atoms", jn(AS_REMAINING_AFTER)),
        ("plan_digest", jstr(AS_PLAN_DIGEST)),
        ("fee_limit_atoms", jn(AS_FEE_LIMIT)),
        ("tip_height", jn(AS_TIP_HEIGHT)),
        ("reference_height", jn(AS_REF_HEIGHT)),
    ]);
    let prep = jobj(&[
        ("input_atoms", inputs),
        ("to_self_atoms", jn(AS_PREP_TO_SELF)),
        ("change_atoms", jn(AS_PREP_CHANGE)),
        ("destination", jstr("same_wallet_only")),
        ("fee_atoms", jn(AS_PREP_FEE)),
        ("fee_floor_atoms", jn(AS_PREP_FLOOR)),
        ("merge_count", jn(0)),
        ("merge_fee_atoms", jn(0)),
        ("merge_input_total_atoms", jn(0)),
        ("inputs_hash", jstr(AS_PREP_HASH)),
    ]);
    jobj(&[
        ("bond_atoms", jn(AS_BOND_ATOMS)),
        ("fee_atoms", jn(0)),
        ("prep", prep),
        ("remaining_after_atoms", jn(AS_REMAINING_AFTER)),
        ("notes_after", jnum_arr(&[AS_REMAINING_AFTER])),
        ("total_fee_atoms", jn(AS_PREP_FEE)),
        ("prep_required", jb(true)),
        ("plan_digest", jstr(AS_PLAN_DIGEST)),
        ("chain", jstr("z0-main")),
        ("approval", approval),
    ])
}

/// The additive `approval` evidence object of GET /api/autostake/status (main.rs
/// acc_approval_aj shape). Default = the no-pending object (acc_no_pending_approval_aj).
#[derive(Default)]
struct AsApproval<'a> {
    intent_id: Option<u64>,
    state: &'a str,
    phase: &'a str,
    reason: &'a str,
    status: &'a str,
    run_id: &'a str,
    approved_at: Option<u64>,
    conflict: Option<&'a str>,
    prep_paid_bond_missing: bool,
    result_present: bool,
    result_valid: bool,
    result_ok: Option<bool>,
    result_phase: Option<&'a str>,
    result_complete: Option<bool>,
    result_submitted: Option<bool>,
    result_plan_digest: Option<&'a str>,
    result_plan_digest_matches: bool,
    result_error: Option<&'a str>,
    result_fees_paid_atoms: Option<u64>,
    prep_payments: Vec<String>,
    prep_payment_ids: Vec<String>,
    prep_fee_atoms: u64,
    merge_fee_atoms: u64,
    fees_paid_atoms: u64,
    prep_to_self_atoms: u64,
    prep_final: bool,
    prep_final_height: Option<u64>,
    prep_status: Vec<String>,
    bond_ids: Vec<String>,
    bond_index: Option<u64>,
    bond_commitment: Option<&'a str>,
    bond_reference_height: Option<u64>,
    bond_unconfirmed: bool,
    bond_deadline_height: Option<u64>,
    node_tip_height: Option<u64>,
    node_payment_window: Option<u64>,
    deadline_passed: bool,
    cache_at: Option<u64>,
    cache_fresh: bool,
    baseline_known: bool,
    baseline_idx: Vec<u64>,
    cache_idx_100: Vec<u64>,
    new_bond_indices: Vec<u64>,
    zero_new_bonds: bool,
    can_reconcile: bool,
    can_dismiss: bool,
    dismiss_state: Option<&'a str>,
    dismiss_reason: Option<&'a str>,
    allowed_actions: Vec<&'a str>,
}
impl<'a> AsApproval<'a> {
    fn to_json(&self) -> String {
        jobj(&[
            ("intent_id", jopt(self.intent_id)),
            ("state", jstr(self.state)),
            ("phase", jstr(self.phase)),
            ("reason", jstr(self.reason)),
            ("status", jstr(self.status)),
            ("plan_digest", jopt_str(Some(AS_PLAN_DIGEST).filter(|_| self.intent_id.is_some()))),
            ("run_id", jstr(self.run_id)),
            ("approved_at", jopt(self.approved_at)),
            ("conflict", jopt_str(self.conflict)),
            ("prep_paid_bond_missing", jb(self.prep_paid_bond_missing)),
            ("result_present", jb(self.result_present)),
            ("result_valid", jb(self.result_valid)),
            ("result_ok", jopt_bool(self.result_ok)),
            ("result_phase", jopt_str(self.result_phase)),
            ("result_complete", jopt_bool(self.result_complete)),
            ("result_submitted", jopt_bool(self.result_submitted)),
            ("result_plan_digest", jopt_str(self.result_plan_digest)),
            ("result_plan_digest_matches", jb(self.result_plan_digest_matches)),
            ("result_error", jopt_str(self.result_error)),
            ("result_fees_paid_atoms", jopt(self.result_fees_paid_atoms)),
            ("prep_payment_ids", jstr_arr(&self.prep_payment_ids.iter().map(|s| s.as_str()).collect::<Vec<_>>())),
            ("merge_payment_ids", jstr_arr(&[])),
            ("prep_payments", jarr(&self.prep_payments)),
            ("merges", jstr_arr(&[])),
            ("prep_fee_atoms", jn(self.prep_fee_atoms)),
            ("merge_fee_atoms", jn(self.merge_fee_atoms)),
            ("fees_paid_atoms", jn(self.fees_paid_atoms)),
            ("prep_to_self_atoms", jn(self.prep_to_self_atoms)),
            ("prep_final", jb(self.prep_final)),
            ("prep_final_height", jopt(self.prep_final_height)),
            ("prep_status", jarr(&self.prep_status)),
            ("bond_ids", jstr_arr(&self.bond_ids.iter().map(|s| s.as_str()).collect::<Vec<_>>())),
            ("bond_index", jopt(self.bond_index)),
            ("bond_commitment", jopt_str(self.bond_commitment)),
            ("bond_reference_height", jopt(self.bond_reference_height)),
            ("bond_unconfirmed", jb(self.bond_unconfirmed)),
            ("bond_deadline_height", jopt(self.bond_deadline_height)),
            ("node_tip_height", jopt(self.node_tip_height)),
            ("node_payment_window", jopt(self.node_payment_window)),
            ("deadline_passed", jb(self.deadline_passed)),
            ("cache_at", jopt(self.cache_at)),
            ("cache_fresh", jb(self.cache_fresh)),
            ("baseline_known", jb(self.baseline_known)),
            ("baseline_idx", jnum_arr(&self.baseline_idx)),
            ("cache_idx_100", jnum_arr(&self.cache_idx_100)),
            ("new_bond_indices", jnum_arr(&self.new_bond_indices)),
            ("zero_new_bonds", jb(self.zero_new_bonds)),
            ("can_reconcile", jb(self.can_reconcile)),
            ("can_dismiss", jb(self.can_dismiss)),
            ("dismiss_state", jopt_str(self.dismiss_state)),
            ("dismiss_reason", jopt_str(self.dismiss_reason)),
            ("allowed_actions", jstr_arr(&self.allowed_actions)),
        ])
    }
}

fn as_prep_status_entry_json(id: &str, found: bool, finalized: bool, in_mempool: bool, height: Option<u64>) -> String {
    jobj(&[
        ("id", jstr(id)),
        ("found", jb(found)),
        ("final", jb(finalized)),
        ("in_mempool", jb(in_mempool)),
        ("height", jopt(height)),
    ])
}

/// Proposed pending intent (autobond::intent_to_j shape) with the 60 + 50 Z0 preparing plan.
fn as_pending_proposed_json(nowu: u64) -> String {
    jobj(&[
        ("id", jn(1)),
        ("created_at", jn(nowu.saturating_sub(180))),
        ("state", jstr("proposed")),
        ("label", jstr("Waiting for approval")),
        ("input_digest", jstr(AS_INPUT_DIGEST)),
        ("tip_hash", jstr(AS_TIP_HASH)),
        ("plan", as_plan_json()),
        ("approved_at", jnull()),
        ("fresh_auth_at_approval", jb(false)),
        ("preview_matches_original", jb(true)),
        ("broadcast_txid", jnull()),
        ("broadcast_at", jnull()),
        ("broadcast_count", jn(0)),
        ("confirmed_at", jnull()),
        ("confirmed_height", jnull()),
        ("failure", jnull()),
        ("next_action", jstr("Review the proposal and approve it with fresh authentication.")),
        ("prep_included", jb(true)),
        ("prep_self_payment_atoms", jn(AS_PREP_TO_SELF)),
        ("run_id", jstr("")),
        ("outcome", jnull()),
        ("conflict", jnull()),
        ("prep_paid_at", jn(0)),
    ])
}

/// In-flight / unresolved pending intent (pending, prep_paid, unknown).
fn as_pending_inflight_json(state: &str, label: &str, approved_at: u64, next_action: &str, outcome: String, prep_paid_at: u64) -> String {
    jobj(&[
        ("id", jn(2)),
        ("created_at", jn(approved_at.saturating_sub(60))),
        ("state", jstr(state)),
        ("label", jstr(label)),
        ("input_digest", jstr(AS_INPUT_DIGEST)),
        ("tip_hash", jstr(AS_TIP_HASH)),
        ("plan", as_plan_json()),
        ("approved_at", jn(approved_at)),
        ("fresh_auth_at_approval", jb(true)),
        ("preview_matches_original", jb(true)),
        ("broadcast_txid", jnull()),
        ("broadcast_at", jnull()),
        ("broadcast_count", jn(1)),
        ("confirmed_at", jnull()),
        ("confirmed_height", jnull()),
        ("failure", jnull()),
        ("next_action", jstr(next_action)),
        ("prep_included", jb(true)),
        ("prep_self_payment_atoms", jn(AS_PREP_TO_SELF)),
        ("run_id", jstr(AS_RUN_ID)),
        ("outcome", outcome),
        ("conflict", jnull()),
        ("prep_paid_at", jn(prep_paid_at)),
    ])
}

fn as_history_entry_json(entry: &AsHistory) -> String {
    jobj(&[
        ("id", jn(entry.id)),
        ("at", jn(entry.at)),
        ("state", jstr(entry.state)),
        ("amount_atoms", jn(entry.amount_atoms)),
        ("fee_atoms", jn(entry.fee_atoms)),
        ("prep_atoms", jn(entry.prep_atoms)),
        ("confirmed_height", jopt(entry.confirmed_height)),
        ("next_action", jstr(entry.next_action)),
        ("note", jstr(entry.note)),
        ("total_fee_atoms", jn(entry.total_fee_atoms)),
        ("prep_fee_atoms", jn(entry.prep_fee_atoms)),
        ("merge_fee_atoms", jn(entry.merge_fee_atoms)),
        ("bond_index", jopt(entry.bond_index)),
        ("bond_id", jopt_str(entry.bond_id)),
        ("bond_reference", jopt(entry.bond_reference)),
        ("plan_digest", jstr(entry.plan_digest)),
        ("prep_payment_ids", jstr_arr(&[])),
        ("merge_payment_ids", jstr_arr(&[])),
    ])
}

struct AsHistory<'a> {
    id: u64,
    at: u64,
    state: &'a str,
    amount_atoms: u64,
    fee_atoms: u64,
    prep_atoms: u64,
    confirmed_height: Option<u64>,
    next_action: &'a str,
    note: &'a str,
    total_fee_atoms: u64,
    prep_fee_atoms: u64,
    merge_fee_atoms: u64,
    bond_index: Option<u64>,
    bond_id: Option<&'a str>,
    bond_reference: Option<u64>,
    plan_digest: &'a str,
}

fn as_history_confirmed_json(nowu: u64) -> String {
    as_history_entry_json(&AsHistory {
        id: 1,
        at: nowu.saturating_sub(86_400),
        state: "confirmed",
        amount_atoms: AS_BOND_ATOMS,
        fee_atoms: 0,
        prep_atoms: 0,
        confirmed_height: Some(47_120),
        next_action: "",
        note: "",
        total_fee_atoms: 0,
        prep_fee_atoms: 0,
        merge_fee_atoms: 0,
        bond_index: Some(2),
        bond_id: Some(AS_BOND_ID_OLD),
        bond_reference: Some(47_040),
        plan_digest: AS_PLAN_DIGEST_OLD,
    })
}

fn as_history_failed_json(nowu: u64) -> String {
    as_history_entry_json(&AsHistory {
        id: 2,
        at: nowu.saturating_sub(3_600),
        state: "failed",
        amount_atoms: AS_BOND_ATOMS,
        fee_atoms: 0,
        prep_atoms: 0,
        confirmed_height: None,
        next_action: "A new proposal is queued when confirmed spendable reaches 110 Z0 and fees are within the limit.",
        note: "stake command failed before broadcast: fee cap exceeded the approved fee limit",
        total_fee_atoms: 0,
        prep_fee_atoms: 0,
        merge_fee_atoms: 0,
        bond_index: None,
        bond_id: None,
        bond_reference: None,
        plan_digest: AS_PLAN_DIGEST,
    })
}

/// GET /api/autostake/status synthetic object for the selected &auto= state.
fn autostake_status_fixture(state: &str, nowu: u64) -> String {
    let disclosure = as_disclosure_text();
    let base_common = |s: &mut Vec<(&'static str, String)>| {
        s.push(("threshold_atoms", jn(AS_THRESHOLD_ATOMS)));
        s.push(("bond_atoms", jn(AS_BOND_ATOMS)));
        s.push(("background_permission", jb(false)));
        s.push(("locked_capability", jb(false)));
        s.push(("seen_manual_conflict", jb(false)));
        s.push(("dismissed_count", jn(0)));
    };
    let (mut f, extra): (Vec<(&'static str, String)>, Vec<(&'static str, String)>) = match state {
        "off" => {
            let mut f: Vec<(&'static str, String)> = vec![
                ("auto", jb(false)),
                ("auto_state", jstr("off")),
                ("state_label", jstr("Off")),
                ("reason", jstr("disabled")),
                ("message", jstr("Automatic staking is off.")),
                ("next_action", jstr("Enable automatic staking in Settings → Staking automation.")),
                ("spending_locked", jb(false)),
                ("confirmed_new_bonds", jn(0)),
                ("confirmed_bond_values_atoms", jstr_arr(&[])),
                ("history", jstr_arr(&[])),
                ("pending", jnull()),
                ("approval_required", jb(false)),
                ("fee_atoms", jn(0)),
                ("max_fee_atoms", jn(0)),
                ("remaining_after_atoms", jnull()),
                ("prep_required", jb(false)),
                ("prep_self_payment_atoms", jn(0)),
                ("authorised", jb(false)),
                ("term_approved", jb(false)),
                ("eligible", jb(false)),
                ("fee_exceeds_limit", jb(false)),
                ("remainder_below_ten", jb(false)),
                ("disclosure_required", jb(false)),
                ("total_fee_atoms", jn(0)),
                ("term", jstr("")),
                ("identity_bound", jb(false)),
                ("prep_paid_bond_missing", jb(false)),
                ("pending_state", jstr("none")),
                ("dismissable", jb(false)),
                ("conflict", jnull()),
            ];
            base_common(&mut f);
            let extra: Vec<(&'static str, String)> = vec![
                ("fee_limit_z0", jstr("0")),
                ("wallet_identity", jstr("")),
                ("identity", jstr("")),
                ("approval", AsApproval::default().to_json()),
                ("can_dismiss", jb(false)),
                ("can_reconcile", jb(false)),
                ("approval_phase", jstr("none")),
                ("disclosure_text", jstr("")),
            ];
            (f, extra)
        }
        "waiting" | "confirmed" | "failed" => {
            let (auto_state, state_label, reason, message, next_action, confirmed_new, hist): (&str, &str, &str, &str, &str, u64, Vec<String>) = match state {
                "waiting" => (
                    "waiting",
                    "Waiting",
                    "below_threshold",
                    "Confirmed spendable funds are below the 110 Z0 trigger threshold.",
                    "No action needed — one proposal is queued automatically when confirmed spendable reaches 110 Z0.",
                    1,
                    vec![as_history_confirmed_json(nowu)],
                ),
                "confirmed" => (
                    "confirmed",
                    "Confirmed",
                    "bond_confirmed",
                    "The automatic bond was confirmed at height 47,120.",
                    "No action needed — automatic staking keeps watching confirmed spendable funds.",
                    2,
                    vec![as_history_confirmed_json(nowu)],
                ),
                _ => (
                    "failed",
                    "Failed",
                    "stake_failed",
                    "The last automatic bond attempt failed before any funds moved.",
                    "Review the history; a new proposal is queued when confirmed spendable reaches 110 Z0.",
                    1,
                    vec![as_history_confirmed_json(nowu), as_history_failed_json(nowu)],
                ),
            };
            let mut f: Vec<(&'static str, String)> = vec![
                ("auto", jb(true)),
                ("auto_state", jstr(auto_state)),
                ("state_label", jstr(state_label)),
                ("reason", jstr(reason)),
                ("message", jstr(message)),
                ("next_action", jstr(next_action)),
                ("spending_locked", jb(false)),
                ("confirmed_new_bonds", jn(confirmed_new)),
                ("confirmed_bond_values_atoms", jnum_arr(&[AS_BOND_ATOMS])),
                ("history", jarr(&hist)),
                ("pending", jnull()),
                ("approval_required", jb(false)),
                ("fee_atoms", jn(0)),
                ("max_fee_atoms", jn(AS_FEE_LIMIT)),
                ("remaining_after_atoms", jnull()),
                ("prep_required", jb(false)),
                ("prep_self_payment_atoms", jn(0)),
                ("authorised", jb(true)),
                ("term_approved", jb(true)),
                ("eligible", jb(false)),
                ("fee_exceeds_limit", jb(false)),
                ("remainder_below_ten", jb(false)),
                ("disclosure_required", jb(false)),
                ("total_fee_atoms", jn(0)),
                ("term", jstr("open")),
                ("identity_bound", jb(true)),
                ("prep_paid_bond_missing", jb(false)),
                ("pending_state", jstr("none")),
                ("dismissable", jb(false)),
                ("conflict", jnull()),
            ];
            base_common(&mut f);
            let extra: Vec<(&'static str, String)> = vec![
                ("fee_limit_z0", jstr("0.01")),
                ("wallet_identity", jstr(AS_IDENTITY)),
                ("identity", jstr(AS_IDENTITY)),
                ("approval", AsApproval::default().to_json()),
                ("can_dismiss", jb(false)),
                ("can_reconcile", jb(false)),
                ("approval_phase", jstr("none")),
                ("disclosure_text", jstr("")),
            ];
            (f, extra)
        }
        "approval" => {
            let mut f: Vec<(&'static str, String)> = vec![
                ("auto", jb(true)),
                ("auto_state", jstr("approval")),
                ("state_label", jstr("Approval required")),
                ("reason", jstr("threshold_reached")),
                ("message", jstr("Confirmed spendable funds reached 110 Z0 — one 100 Z0 bond proposal is waiting for your approval.")),
                ("next_action", jstr("Review the proposal and approve it with fresh authentication.")),
                ("spending_locked", jb(false)),
                ("confirmed_new_bonds", jn(1)),
                ("confirmed_bond_values_atoms", jnum_arr(&[AS_BOND_ATOMS])),
                ("history", jarr(&[as_history_confirmed_json(nowu)])),
                ("pending", as_pending_proposed_json(nowu)),
                ("approval_required", jb(true)),
                ("fee_atoms", jn(0)),
                ("max_fee_atoms", jn(AS_FEE_LIMIT)),
                ("remaining_after_atoms", jn(AS_REMAINING_AFTER)),
                ("prep_required", jb(true)),
                ("prep_self_payment_atoms", jn(AS_PREP_TO_SELF)),
                ("authorised", jb(true)),
                ("term_approved", jb(true)),
                ("eligible", jb(true)),
                ("fee_exceeds_limit", jb(false)),
                ("remainder_below_ten", jb(false)),
                ("disclosure_required", jb(true)),
                ("total_fee_atoms", jn(AS_PREP_FEE)),
                ("term", jstr("open")),
                ("identity_bound", jb(true)),
                ("prep_paid_bond_missing", jb(false)),
                ("pending_state", jstr("proposed")),
                ("dismissable", jb(false)),
                ("conflict", jnull()),
            ];
            base_common(&mut f);
            let ap = AsApproval {
                intent_id: Some(1),
                state: "proposed",
                phase: "proposed",
                reason: "proposed",
                status: "proposed",
                run_id: "",
                prep_payment_ids: vec![],
                prep_fee_atoms: AS_PREP_FEE,
                prep_to_self_atoms: AS_PREP_TO_SELF,
                node_tip_height: Some(AS_TIP_HEIGHT),
                node_payment_window: Some(AS_PAYMENT_WINDOW),
                allowed_actions: vec!["approve", "cancel"],
                ..Default::default()
            };
            let extra: Vec<(&'static str, String)> = vec![
                ("fee_limit_z0", jstr("0.01")),
                ("wallet_identity", jstr(AS_IDENTITY)),
                ("identity", jstr(AS_IDENTITY)),
                ("approval", ap.to_json()),
                ("can_dismiss", jb(false)),
                ("can_reconcile", jb(false)),
                ("approval_phase", jstr("proposed")),
                ("disclosure_text", jstr(&disclosure)),
            ];
            (f, extra)
        }
        "pending" | "prep_paid" | "unknown" => {
            let approved_at = nowu.saturating_sub(900);
            let (intent_state, intent_label, phase, reason, message, next_action, outcome, ap): (&str, &str, &str, &str, &str, &str, String, AsApproval) = match state {
                "pending" => {
                    let outcome = as_outcome_json(
                        true,
                        "done",
                        true,
                        true,
                        None,
                        AS_PREP_FEE,
                        vec![as_recorded_bond_json(5, AS_BOND_ID, AS_BOND_COMMITMENT, AS_BOND_REF_HEIGHT, AS_BOND_ATOMS, 0, true)],
                        vec![as_prep_payment_json()],
                        vec![],
                        Some(AS_DEADLINE_HEIGHT),
                        true,
                        Some(AS_PREP_FINAL_HEIGHT),
                        nowu.saturating_sub(90),
                        "commit",
                    );
                    let ap = AsApproval {
                        intent_id: Some(2),
                        state: "pending",
                        phase: "pending",
                        reason: "pending",
                        status: "pending",
                        run_id: AS_RUN_ID,
                        approved_at: Some(approved_at),
                        result_present: true,
                        result_valid: true,
                        result_ok: Some(true),
                        result_phase: Some("done"),
                        result_complete: Some(true),
                        result_submitted: Some(true),
                        result_plan_digest: Some(AS_PLAN_DIGEST),
                        result_plan_digest_matches: true,
                        result_fees_paid_atoms: Some(AS_PREP_FEE),
                        prep_payments: vec![as_prep_payment_json()],
                        prep_payment_ids: vec![AS_PREP_PAYMENT_ID.to_string()],
                        prep_fee_atoms: AS_PREP_FEE,
                        fees_paid_atoms: AS_PREP_FEE,
                        prep_to_self_atoms: AS_PREP_TO_SELF,
                        prep_final: true,
                        prep_final_height: Some(AS_PREP_FINAL_HEIGHT),
                        prep_status: vec![as_prep_status_entry_json(AS_PREP_PAYMENT_ID, true, true, false, Some(AS_PREP_FINAL_HEIGHT))],
                        bond_ids: vec![AS_BOND_ID.to_string()],
                        bond_index: Some(5),
                        bond_commitment: Some(AS_BOND_COMMITMENT),
                        bond_reference_height: Some(AS_BOND_REF_HEIGHT),
                        bond_unconfirmed: true,
                        bond_deadline_height: Some(AS_DEADLINE_HEIGHT),
                        node_tip_height: Some(AS_TIP_HEIGHT),
                        node_payment_window: Some(AS_PAYMENT_WINDOW),
                        cache_at: Some(nowu.saturating_sub(600)),
                        cache_fresh: false,
                        baseline_known: true,
                        baseline_idx: vec![0, 1, 2, 3, 4],
                        cache_idx_100: vec![0, 1, 2, 3, 4],
                        new_bond_indices: vec![],
                        zero_new_bonds: false,
                        can_reconcile: true,
                        can_dismiss: false,
                        dismiss_state: None,
                        dismiss_reason: Some("no verified evidence that no bond was created: the result does not say submitted:false and no creation deadline has passed"),
                        allowed_actions: vec!["reconcile"],
                        ..Default::default()
                    };
                    (
                        "pending",
                        "Pending confirmation",
                        "pending",
                        "pending",
                        "The automatic bond was submitted and is awaiting confirmation.",
                        "No action needed — confirmation is read from the verified bond cache; reconcile if it stays unresolved.",
                        outcome,
                        ap,
                    )
                }
                "prep_paid" => {
                    let outcome = as_outcome_json(
                        true,
                        "done",
                        false,
                        true,
                        None,
                        AS_PREP_FEE,
                        vec![],
                        vec![as_prep_payment_json()],
                        vec![],
                        None,
                        true,
                        Some(AS_PREP_FINAL_HEIGHT),
                        nowu.saturating_sub(840),
                        "commit",
                    );
                    let ap = AsApproval {
                        intent_id: Some(2),
                        state: "prep_paid",
                        phase: "prep_paid_bond_missing",
                        reason: "prep_paid_bond_missing",
                        status: "prep_paid_bond_missing",
                        run_id: AS_RUN_ID,
                        approved_at: Some(approved_at),
                        prep_paid_bond_missing: true,
                        result_present: true,
                        result_valid: true,
                        result_ok: Some(true),
                        result_phase: Some("done"),
                        result_complete: Some(true),
                        result_submitted: Some(false),
                        result_plan_digest: Some(AS_PLAN_DIGEST),
                        result_plan_digest_matches: true,
                        result_fees_paid_atoms: Some(AS_PREP_FEE),
                        prep_payments: vec![as_prep_payment_json()],
                        prep_payment_ids: vec![AS_PREP_PAYMENT_ID.to_string()],
                        prep_fee_atoms: AS_PREP_FEE,
                        fees_paid_atoms: AS_PREP_FEE,
                        prep_to_self_atoms: AS_PREP_TO_SELF,
                        prep_final: true,
                        prep_final_height: Some(AS_PREP_FINAL_HEIGHT),
                        prep_status: vec![as_prep_status_entry_json(AS_PREP_PAYMENT_ID, true, true, false, Some(AS_PREP_FINAL_HEIGHT))],
                        bond_ids: vec![],
                        bond_deadline_height: None,
                        node_tip_height: Some(AS_TIP_HEIGHT),
                        node_payment_window: Some(AS_PAYMENT_WINDOW),
                        cache_at: Some(nowu.saturating_sub(60)),
                        cache_fresh: true,
                        baseline_known: true,
                        baseline_idx: vec![0, 1, 2, 3, 4],
                        cache_idx_100: vec![0, 1, 2, 3, 4],
                        new_bond_indices: vec![],
                        zero_new_bonds: true,
                        can_reconcile: true,
                        can_dismiss: true,
                        dismiss_state: Some("dismissed"),
                        dismiss_reason: Some("the stake result recorded no bond; preparing/merge payments (funds returned to this wallet minus burned fees) are disclosed"),
                        allowed_actions: vec!["reconcile", "dismiss"],
                        ..Default::default()
                    };
                    (
                        "prep_paid",
                        "Prep paid — bond missing",
                        "prep_paid_bond_missing",
                        "prep_paid_bond_missing",
                        "The preparing payment was paid but no bond was recorded yet.",
                        "Reconcile after the node has the bond list; dismiss only with verified evidence that no bond was created.",
                        outcome,
                        ap,
                    )
                }
                _ => {
                    let outcome = as_outcome_json(
                        false,
                        "result_missing_or_malformed",
                        false,
                        false,
                        Some("the stake result file is missing"),
                        0,
                        vec![],
                        vec![],
                        vec![],
                        None,
                        false,
                        None,
                        nowu.saturating_sub(840),
                        "commit",
                    );
                    let ap = AsApproval {
                        intent_id: Some(2),
                        state: "unknown",
                        phase: "unknown",
                        reason: "unknown",
                        status: "unknown",
                        run_id: AS_RUN_ID,
                        approved_at: Some(approved_at),
                        result_present: false,
                        result_valid: false,
                        bond_ids: vec![],
                        node_tip_height: Some(AS_TIP_HEIGHT),
                        node_payment_window: Some(AS_PAYMENT_WINDOW),
                        cache_at: Some(nowu.saturating_sub(60)),
                        cache_fresh: true,
                        baseline_known: true,
                        baseline_idx: vec![0, 1, 2, 3, 4],
                        cache_idx_100: vec![0, 1, 2, 3, 4],
                        new_bond_indices: vec![],
                        zero_new_bonds: true,
                        can_reconcile: true,
                        can_dismiss: false,
                        dismiss_state: None,
                        dismiss_reason: Some("no verified evidence that no bond was created: the result does not say submitted:false and no creation deadline has passed"),
                        allowed_actions: vec!["reconcile"],
                        ..Default::default()
                    };
                    (
                        "unknown",
                        "Outcome unknown",
                        "unknown",
                        "unknown",
                        "The automatic bond submission outcome is unknown.",
                        "Reconcile after the node has the bond list; never retry a replacement bond.",
                        outcome,
                        ap,
                    )
                }
            };
            let prep_paid_at = if state == "prep_paid" { nowu.saturating_sub(600) } else { 0 };
            let mut f: Vec<(&'static str, String)> = vec![
                ("auto", jb(true)),
                ("auto_state", jstr("pending")),
                ("state_label", jstr("Pending")),
                ("reason", jstr(reason)),
                ("message", jstr(message)),
                ("next_action", jstr(next_action)),
                ("spending_locked", jb(false)),
                ("confirmed_new_bonds", jn(1)),
                ("confirmed_bond_values_atoms", jnum_arr(&[AS_BOND_ATOMS])),
                ("history", jarr(&[as_history_confirmed_json(nowu)])),
                ("pending", as_pending_inflight_json(intent_state, intent_label, approved_at, next_action, outcome, prep_paid_at)),
                ("approval_required", jb(false)),
                ("fee_atoms", jn(0)),
                ("max_fee_atoms", jn(AS_FEE_LIMIT)),
                ("remaining_after_atoms", jn(AS_REMAINING_AFTER)),
                ("prep_required", jb(true)),
                ("prep_self_payment_atoms", jn(AS_PREP_TO_SELF)),
                ("authorised", jb(true)),
                ("term_approved", jb(true)),
                ("eligible", jb(state == "pending")),
                ("fee_exceeds_limit", jb(false)),
                ("remainder_below_ten", jb(false)),
                ("disclosure_required", jb(true)),
                ("total_fee_atoms", jn(AS_PREP_FEE)),
                ("term", jstr("open")),
                ("identity_bound", jb(true)),
                ("prep_paid_bond_missing", jb(state == "prep_paid")),
                ("pending_state", jstr(intent_state)),
                ("dismissable", jb(ap.can_dismiss)),
                ("conflict", jnull()),
            ];
            base_common(&mut f);
            let extra: Vec<(&'static str, String)> = vec![
                ("fee_limit_z0", jstr("0.01")),
                ("wallet_identity", jstr(AS_IDENTITY)),
                ("identity", jstr(AS_IDENTITY)),
                ("approval", ap.to_json()),
                ("can_dismiss", jb(ap.can_dismiss)),
                ("can_reconcile", jb(ap.can_reconcile)),
                ("approval_phase", jstr(phase)),
                ("disclosure_text", jstr(&disclosure)),
            ];
            (f, extra)
        }
        _ => return autostake_status_fixture("off", nowu),
    };
    f.extend(extra);
    jobj(&f)
}

/// POST /api/autostake/approve/prepare synthetic response for the queued proposal: the validated
/// Phase 3 prepare summary with the exact fee and preparing breakdown (main.rs
/// acc_route_autostake_prepare_with / acc_plan_detail_aj field names). Only a Proposed proposal
/// (auto=approval) can be prepared; every other state answers a JSON error like the backend.
fn autostake_prepare_fixture_json(state: &str, nowu: u64) -> String {
    if state != "approval" {
        let why = match state {
            "prep_paid" => "this bond intent is unresolved (prep_paid_bond_missing) — reconcile or dismiss it from the Staking card",
            "pending" => "this bond intent is already awaiting confirmation — it cannot be approved again",
            "unknown" => "this bond intent is unresolved (unknown) — reconcile it from the Staking card",
            _ => "no bond proposal available: no proposal is waiting for approval",
        };
        return jobj(&[("error", jstr(why))]);
    }
    let disclosure = as_disclosure_text();
    let prep_inputs = jarr(&[
        jobj(&[("commitment", jnull()), ("amount_atoms", jn(AS_PREP_IN_1)), ("height", jn(AS_PREP_IN_1_HEIGHT))]),
        jobj(&[("commitment", jnull()), ("amount_atoms", jn(AS_PREP_IN_2)), ("height", jn(AS_PREP_IN_2_HEIGHT))]),
    ]);
    let dry_run = jobj(&[
        ("ok", jb(true)),
        ("dry_run", jb(true)),
        ("phase", jstr("dry_run")),
        ("submitted", jb(false)),
        ("plan_digest", jstr(AS_PLAN_DIGEST)),
    ]);
    let obj = jobj(&[
        ("ok", jb(true)),
        ("intent_id", jn(1)),
        ("run_id", jstr(AS_RUN_ID)),
        ("plan", as_plan_json()),
        ("preview_changed", jb(false)),
        ("fee_disclosure", jb(true)),
        ("disclosure_text", jstr(&disclosure)),
        ("approval_required", jb(true)),
        ("fresh_auth_required", jb(true)),
        ("prepared", jb(true)),
        ("can_commit", jb(true)),
        ("preparation_allowed", jb(true)),
        ("allow_preparation_acknowledged", jb(true)),
        ("prepared_note", jb(false)),
        ("preparation_permitted", jb(true)),
        ("max_fee_atoms", jn(AS_FEE_LIMIT)),
        ("next_action", jstr("Review the proposal and approve it with fresh authentication.")),
        ("dry_run", dry_run),
        ("plan_digest", jstr(AS_PLAN_DIGEST)),
        ("chain", jstr("z0-main")),
        ("bond_atoms", jn(AS_BOND_ATOMS)),
        ("bond_fee_atoms", jn(0)),
        ("send_fee_atoms", jn(0)),
        ("total_fee_atoms", jn(AS_PREP_FEE)),
        ("total_fee_z0", jstr("0.005")),
        ("fee_limit_atoms", jn(AS_FEE_LIMIT)),
        ("fee_limit_z0", jstr("0.01")),
        ("max_total_fee_atoms", jn(AS_FEE_LIMIT)),
        ("prep_required", jb(true)),
        ("prep_input_count", jn(2)),
        ("prep_input_atoms", jnum_arr(&[AS_PREP_IN_1, AS_PREP_IN_2])),
        ("prep_inputs", prep_inputs),
        ("prep_input_total_atoms", jn(AS_PREP_IN_TOTAL)),
        ("prep_to_self_atoms", jn(AS_PREP_TO_SELF)),
        ("prep_payment_fee_atoms", jn(AS_PREP_FEE)),
        ("prep_payment_fee_z0", jstr("0.005")),
        ("prep_fee_floor_atoms", jn(AS_PREP_FLOOR)),
        ("prep_change_atoms", jn(AS_PREP_CHANGE)),
        ("merge_count", jn(0)),
        ("merge_input_count", jn(0)),
        ("merge_fee_atoms", jn(0)),
        ("merge_fee_floor_atoms", jn(0)),
        ("merge_input_total_atoms", jn(0)),
        ("fee_floor_base_atoms", jn(AS_PREP_FLOOR)),
        ("fee_floor_per_item_atoms", jn(0)),
        ("remaining_after_atoms", jn(AS_REMAINING_AFTER)),
        ("notes_after_atoms", jnum_arr(&[AS_REMAINING_AFTER])),
        ("node_height", jn(AS_TIP_HEIGHT)),
        ("tip_height", jn(AS_TIP_HEIGHT)),
        ("reference_height", jn(AS_REF_HEIGHT)),
        ("owner_confirmed_fee_required", jb(true)),
    ]);
    let _ = nowu;
    obj
}

/// GET /api/watch/status synthetic Live/Green read-only full-view snapshot (small synthetic
/// ledger: 10 Z0 spendable, 5.4321 Z0 immature, 500 Z0 bonded in 5 bonds, 515.4321 Z0 total;
/// recent incoming transfers and unclaimed reward-account diagnostics without any address).
fn watch_fixture_json(st: &St, nowu: u64) -> String {
    let spendable: u64 = 1_000_000_000;
    let immature: u64 = 543_210_000;
    let bonded: u64 = 50_000_000_000;
    let total: u64 = spendable + immature + bonded;
    let fields = jarr(&[
        jobj(&[("field", jstr("spendable")), ("source", jstr("full_view"))]),
        jobj(&[("field", jstr("immature")), ("source", jstr("full_view"))]),
        jobj(&[("field", jstr("deposits")), ("source", jstr("full_view"))]),
        jobj(&[("field", jstr("mining_rewards")), ("source", jstr("full_view"))]),
        jobj(&[("field", jstr("bonded")), ("source", jstr("read_only_verified"))]),
        jobj(&[("field", jstr("bond_count")), ("source", jstr("read_only_verified"))]),
        jobj(&[("field", jstr("staking_rewards")), ("source", jstr("read_only_verified"))]),
        jobj(&[("field", jstr("pending_change")), ("source", jstr("separate"))]),
        jobj(&[("field", jstr("pending_out")), ("source", jstr("separate"))]),
    ]);
    let transfers = jarr(&[
        jobj(&[
            ("type", jstr("in")),
            ("direction", jstr("in")),
            ("kind", jstr("mining_reward")),
            ("amount_atoms", jn(25_000_000u64)),
            ("fee_atoms", jn(0)),
            ("height", jn(47_602u64)),
            ("confirmations", jn(9)),
            ("final", jb(false)),
            ("spent", jb(false)),
        ]),
        jobj(&[
            ("type", jstr("in")),
            ("direction", jstr("in")),
            ("kind", jstr("deposit")),
            ("amount_atoms", jn(250_000_000u64)),
            ("fee_atoms", jn(0)),
            ("height", jn(47_560u64)),
            ("confirmations", jn(51)),
            ("final", jb(true)),
            ("spent", jb(false)),
        ]),
        jobj(&[
            ("type", jstr("in")),
            ("direction", jstr("in")),
            ("kind", jstr("staking_reward")),
            ("amount_atoms", jn(426_000_000u64)),
            ("fee_atoms", jn(0)),
            ("height", jn(47_488u64)),
            ("confirmations", jn(123)),
            ("final", jb(true)),
            ("spent", jb(false)),
        ]),
        jobj(&[
            ("type", jstr("in")),
            ("direction", jstr("in")),
            ("kind", jstr("deposit")),
            ("amount_atoms", jn(500_000_000u64)),
            ("fee_atoms", jn(0)),
            ("height", jn(47_310u64)),
            ("confirmations", jn(301)),
            ("final", jb(true)),
            ("spent", jb(false)),
        ]),
        jobj(&[
            ("type", jstr("in")),
            ("direction", jstr("in")),
            ("kind", jstr("deposit")),
            ("amount_atoms", jn(750_000_000u64)),
            ("fee_atoms", jn(0)),
            ("height", jn(47_200u64)),
            ("confirmations", jn(411)),
            ("final", jb(true)),
            ("spent", jb(true)),
        ]),
    ]);
    let rewards = jobj(&[
        ("supported", jb(true)),
        ("registered", jb(true)),
        ("claimable_atoms", jn(120_000_000u64)),
        ("total_atoms", jn(426_000_000u64)),
    ]);
    let on = st.watch == "live" || st.watch == "locked";
    if !on {
        let wl_locked = !(st.w.mode == "full" && st.w.exists && st.w.unlocked);
        return jobj(&[
            ("ok", jb(true)),
            ("watch", jb(false)),
            ("auto", jb(false)),
            ("fallback_seconds", jn(60)),
            ("alerts", jb(st.alerts == "on" || st.alerts == "blocked")),
            ("spending_locked", jb(wl_locked)),
            ("screen_locked", jb(false)),
            ("balance_state", jstr("unavailable")),
            ("indicator", jstr("red")),
            ("status_text", jstr("Monitoring off — live balances while locked are disabled")),
            ("eye_open", jb(false)),
            ("balance_eligible", jb(false)),
            ("stale", jb(false)),
            ("spendable_atoms", jnull()),
            ("immature_atoms", jnull()),
            ("bonded_atoms", jnull()),
            ("total_atoms", jnull()),
            ("bond_count", jnull()),
            ("pending_change_atoms", jnull()),
            ("pending_out_atoms", jnull()),
            ("deposits_atoms", jnull()),
            ("mining_rewards_atoms", jnull()),
            ("staking_rewards_atoms", jnull()),
            ("scan_height", jnull()),
            ("node_height", jnull()),
            ("last_success_at", jnull()),
            ("stale_reason", jnull()),
            ("view_level", jstr("full")),
            ("snapshot_missing", jb(true)),
            ("fields", fields),
            ("permission", jstr("granted")),
            ("background_permission", jb(true)),
            ("secret_accessible", jb(true)),
            ("reference_matches", jb(true)),
            ("bonds_known", jb(false)),
            ("bonds_source", jstr("unavailable")),
            ("bond_cache_at", jnull()),
            ("bond_cache_height", jnull()),
            ("transfers", jstr_arr(&[])),
            ("rewards", jnull()),
        ]);
    }
    let locked = st.watch == "locked";
    jobj(&[
        ("ok", jb(true)),
        ("watch", jb(true)),
        ("auto", jb(false)),
        ("fallback_seconds", jn(60)),
        ("alerts", jb(st.alerts == "on" || st.alerts == "blocked")),
        ("spending_locked", jb(locked)),
        ("screen_locked", jb(locked)),
        ("balance_state", jstr("live")),
        ("indicator", jstr("green")),
        ("status_text", jstr("Live — Green — synced node, fresh canonical full-view scan")),
        ("eye_open", jb(!locked)),
        ("balance_eligible", jb(true)),
        ("stale", jb(false)),
        ("spendable_atoms", jn(spendable)),
        ("immature_atoms", jn(immature)),
        ("bonded_atoms", jn(bonded)),
        ("total_atoms", jn(total)),
        ("bond_count", jn(5)),
        ("pending_change_atoms", jn(0)),
        ("pending_out_atoms", jn(0)),
        ("deposits_atoms", jn(2_500_000_000u64)),
        ("mining_rewards_atoms", jn(25_000_000u64)),
        ("staking_rewards_atoms", jn(426_000_000u64)),
        ("scan_height", jn(AS_TIP_HEIGHT)),
        ("node_height", jn(AS_TIP_HEIGHT)),
        ("last_success_at", jn(nowu.saturating_sub(12))),
        ("stale_reason", jnull()),
        ("view_level", jstr("full")),
        ("snapshot_missing", jb(false)),
        ("fields", fields),
        ("permission", jstr("granted")),
        ("background_permission", jb(true)),
        ("secret_accessible", jb(true)),
        ("reference_matches", jb(true)),
        ("bonds_known", jb(true)),
        ("bonds_source", jstr("verified_cache")),
        ("bond_cache_at", jn(nowu.saturating_sub(40))),
        ("bond_cache_height", jn(AS_TIP_HEIGHT)),
        ("transfers", transfers),
        ("rewards", rewards),
    ])
}

/// GET /api/alerts/status synthetic object (wallet notification settings + small history).
fn alerts_fixture_json(state: &str, nowu: u64) -> String {
    let cats = |on: bool| {
        jobj(&[
            ("deposit", jb(on)),
            ("mining_reward", jb(on)),
            ("mining_mature", jb(on)),
            ("staking_reward", jb(on)),
            ("staking_mature", jb(on)),
            ("autostake_proposal", jb(on)),
            ("bond_confirmed", jb(on)),
            ("bond_failed", jb(false)),
            ("monitor_failed", jb(on)),
            ("monitor_recovered", jb(false)),
        ])
    };
    let hist_entry = |id: &str, kind: &str, title: &str, at: u64| {
        jobj(&[
            ("id", jstr(id)),
            ("kind", jstr(kind)),
            ("title", jstr(title)),
            ("body", jstr(title)),
            ("at", jn(at)),
        ])
    };
    match state {
        "off" => jobj(&[
            ("ok", jb(true)),
            ("notifications", jb(false)),
            ("permission", jstr("granted")),
            ("system_blocked", jb(false)),
            ("system_notifications_blocked", jb(false)),
            ("unique_event_count", jn(0)),
            ("duplicates", jn(0)),
            ("duplicate_attempts", jn(0)),
            ("history", jstr_arr(&[])),
            ("system_alerts", jn(0)),
            ("channel_id", jstr("z0-wallet-alerts")),
            ("categories", cats(true)),
            ("acked_seq", jn(0)),
            ("outbox_seq", jn(0)),
            ("pending", jn(0)),
            ("last_event_at", jnull()),
            ("baseline_pending", jb(false)),
            ("monitor_state", jstr("off")),
            ("permission_at", jn(nowu.saturating_sub(86_400))),
        ]),
        "blocked" => {
            let history = jarr(&[
                hist_entry("fixture-alert-101", "mining_reward", "Mining reward received", nowu.saturating_sub(1_200)),
                hist_entry("fixture-alert-102", "autostake_proposal", "Automatic staking proposal ready", nowu.saturating_sub(3_600)),
                hist_entry("fixture-alert-103", "staking_reward", "Staking reward received", nowu.saturating_sub(9_000)),
            ]);
            jobj(&[
                ("ok", jb(true)),
                ("notifications", jb(true)),
                ("permission", jstr("denied")),
                ("system_blocked", jb(true)),
                ("system_notifications_blocked", jb(true)),
                ("unique_event_count", jn(3)),
                ("duplicates", jn(0)),
                ("duplicate_attempts", jn(0)),
                ("history", history),
                ("system_alerts", jn(0)),
                ("channel_id", jstr("z0-wallet-alerts")),
                ("categories", cats(true)),
                ("acked_seq", jn(3)),
                ("outbox_seq", jn(3)),
                ("pending", jn(3)),
                ("last_event_at", jn(nowu.saturating_sub(1_200))),
                ("baseline_pending", jb(false)),
                ("monitor_state", jstr("live")),
                ("permission_at", jn(nowu.saturating_sub(600))),
            ])
        }
        _ => {
            let history = jarr(&[
                hist_entry("fixture-alert-001", "mining_reward", "Mining reward received", nowu.saturating_sub(600)),
                hist_entry("fixture-alert-002", "autostake_proposal", "Automatic staking proposal ready", nowu.saturating_sub(900)),
                hist_entry("fixture-alert-003", "staking_reward", "Staking reward received", nowu.saturating_sub(3_600)),
                hist_entry("fixture-alert-004", "mining_mature", "Mining reward matured", nowu.saturating_sub(7_200)),
                hist_entry("fixture-alert-005", "staking_mature", "Staking reward matured", nowu.saturating_sub(14_400)),
            ]);
            jobj(&[
                ("ok", jb(true)),
                ("notifications", jb(true)),
                ("permission", jstr("granted")),
                ("system_blocked", jb(false)),
                ("system_notifications_blocked", jb(false)),
                ("unique_event_count", jn(5)),
                ("duplicates", jn(0)),
                ("duplicate_attempts", jn(0)),
                ("history", history),
                ("system_alerts", jn(5)),
                ("channel_id", jstr("z0-wallet-alerts")),
                ("categories", cats(true)),
                ("acked_seq", jn(5)),
                ("outbox_seq", jn(5)),
                ("pending", jn(0)),
                ("last_event_at", jn(nowu.saturating_sub(600))),
                ("baseline_pending", jb(false)),
                ("monitor_state", jstr("live")),
                ("permission_at", jn(nowu.saturating_sub(86_400))),
            ])
        }
    }
}

fn status_json(st: &St) -> String {
    let mut s = STATUS_BASE.to_string();
    let w = &st.w;
    let rep = |s: &mut String, a: &str, b: &str| {
        if a != b {
            *s = s.replacen(a, b, 1);
        }
    };
    rep(&mut s, "\"mode\":\"full\"", &format!("\"mode\":\"{}\"", w.mode));
    rep(&mut s, "\"wallet_exists\":true", &format!("\"wallet_exists\":{},\"restore_pending\":{}", w.exists, st.restore_pending));
    rep(&mut s, "\"has_voter_pairing\":true", &format!("\"has_voter_pairing\":{}", w.pairing));
    rep(&mut s, "\"unlocked\":true", &format!("\"unlocked\":{}", w.unlocked));
    rep(&mut s, "\"rpc_running\":true", &format!("\"rpc_running\":{}", w.rpc));
    if !w.daemon {
        s = s.replacen("\"daemon_running\":true", "\"daemon_running\":false", 1);
        s = s.replacen("\"daemon_running\":true", "\"daemon_running\":false", 1);
    }
    rep(&mut s, "\"staking_locked\":false", &format!("\"staking_locked\":{}", w.staking_locked));
    rep(&mut s, "\"fresh_secs_left\":92", &format!("\"fresh_secs_left\":{}", w.fresh));
    rep(&mut s, "\"watch_only\":false", &format!("\"watch_only\":{}", w.watch));
    if st.wizard {
        rep(&mut s, "\"onboarding\":{\"done\":true", "\"onboarding\":{\"done\":false");
    }
    // WP3 F004/F005/F035/F036/F088: the miner status block — the running fixture plus the WP3
    // fixture flags, built first and injected in one replace of the base MINER_OFF object.
    let mut mj: String = if st.miner_on { miner_on_json() } else { MINER_OFF.to_string() };
    if st.miner_lastrun {
        // Stopped miner that has a previous run's counters; hashrate is null (F036: status only
        // reports a hashrate while the miner runs and its log line is fresh).
        mj = mj
            .replace("\"configured\":false", "\"configured\":true")
            .replace("\"shares_sent\":null", "\"shares_sent\":128")
            .replace("\"shares_ok\":null", "\"shares_ok\":124")
            .replace("\"shares_bad\":null", "\"shares_bad\":4")
            .replace("\"z0_blocks\":null", "\"z0_blocks\":0");
    }
    if st.miner_low && st.miner_on {
        mj = mj.replace("\"hashrate_mh\":0.42", "\"hashrate_mh\":0.004");
    }
    if let Some(saved) = &st.miner_saved {
        if st.miner_on && st.miner_paused.is_none() {
            // Saved config posted while the miner runs: the saved values become miner.config and
            // pending_restart is true when an argv field differs from the active spawn args.
            let s_addr = jstr_field(saved, "address").unwrap_or_default().trim().to_string();
            let s_site = { let v = jstr_field(saved, "pool_site").unwrap_or_default().trim().to_string(); if v.is_empty() { "https://pool.z0.network".to_string() } else { v } };
            let s_rig = { let v = jstr_field(saved, "rig").unwrap_or_default().trim().to_string(); if v.is_empty() { "rig1".to_string() } else { v } };
            let s_work = jnum_field(saved, "cpu_workers").map(|v| (v as i64).clamp(1, 64)).unwrap_or(1);
            let s_temp = (jnum_field(saved, "temp_limit_c").unwrap_or(40.0) as i64).clamp(30, 45);
            let s_charge = jbool_field(saved, "charging_only").unwrap_or(true);
            let pending = s_addr != ADDRESS_VALID.trim() || s_site != "https://pool.z0.network" || s_rig != "tab-a11" || s_work != 1;
            let cfg = format!(
                "{{\"address\":{},\"pool_site\":{},\"rig\":{},\"cpu_workers\":{},\"temp_limit_c\":{},\"charging_only\":{}}}",
                jstr(&s_addr), jstr(&s_site), jstr(&s_rig), s_work, s_temp, s_charge
            );
            let a = ADDRESS_VALID.trim();
            let old_cfg = format!("{{\"address\":\"{a}\",\"pool_site\":\"https://pool.z0.network\",\"rig\":\"tab-a11\",\"cpu_workers\":1,\"temp_limit_c\":40,\"charging_only\":true}}");
            mj = mj.replacen(&old_cfg, &cfg, 1);
            if pending {
                mj = mj.replace("\"pending_restart\":false", "\"pending_restart\":true");
            }
        }
    }
    if st.miner_pending && st.miner_on {
        // WP3 F005/F088: saved config edited while running (new address, rig, 8 threads) and a
        // Performance profile cap: the running process keeps the active args (1 thread).
        let a = ADDRESS_VALID.trim();
        let b = ADDRESS_VALID2.trim();
        let old_cfg = format!("{{\"address\":\"{a}\",\"pool_site\":\"https://pool.z0.network\",\"rig\":\"tab-a11\",\"cpu_workers\":1,\"temp_limit_c\":40,\"charging_only\":true}}");
        let new_cfg = format!("{{\"address\":\"{b}\",\"pool_site\":\"https://pool.z0.network\",\"rig\":\"tab-b22\",\"cpu_workers\":8,\"temp_limit_c\":40,\"charging_only\":true}}");
        mj = mj.replacen(&old_cfg, &new_cfg, 1);
        mj = mj.replace("\"pending_restart\":false", "\"pending_restart\":true");
        mj = mj.replace("\"effective_workers\":1,\"perf_cap\":null,\"perf_profile\":null,\"temp_limit_effective\":40", "\"effective_workers\":1,\"perf_cap\":1,\"perf_profile\":\"low\",\"temp_limit_effective\":40");
    }
    if st.miner_waiting {
        // WP3 F004: enabled (want=true), NOT running, not paused yet — the guard waits for the
        // first battery/thermal sample before starting an enabled miner.
        if st.miner_on {
            mj = mj
                .replace("\"running\":true", "\"running\":false")
                .replace("\"pid\":22222", "\"pid\":null")
                .replace("\"uptime_secs\":5400", "\"uptime_secs\":null")
                .replace("\"hashrate_mh\":0.42", "\"hashrate_mh\":null")
                .replace("\"hashrate_fresh\":true", "\"hashrate_fresh\":false");
            mj = null_object_field(&mj, "active");
        }
        mj = mj
            .replace("\"want\":false", "\"want\":true")
            .replace("\"paused_reason\":null", "\"paused_reason\":\"no_telemetry\"")
            .replace("\"paused_detail\":null", "\"paused_detail\":\"waiting for the first battery/thermal sample\"");
    }
    if let Some(mp) = st.miner_paused {
        let (reason, detail, rl) = match mp {
            "thermal" => ("thermal", "thermal status 3", false),
            "rate_limited" => ("rate_limited", "miner exited 5 times in 10 min - next automatic start in 420 s; press Start to retry now", true),
            _ => ("not_charging", "not charging (charging-only mining)", false),
        };
        if st.miner_on {
            mj = mj
                .replace("\"running\":true", "\"running\":false")
                .replace("\"pid\":22222", "\"pid\":null")
                .replace("\"uptime_secs\":5400", "\"uptime_secs\":null")
                .replace("\"hashrate_mh\":0.42", "\"hashrate_mh\":null")
                .replace("\"hashrate_mh\":0.004", "\"hashrate_mh\":null")
                .replace("\"hashrate_fresh\":true", "\"hashrate_fresh\":false");
            mj = null_object_field(&mj, "active");
        } else {
            mj = mj.replace("\"want\":false", "\"want\":true");
        }
        mj = mj
            .replace("\"paused\":false", "\"paused\":true")
            .replace("\"paused_reason\":null", &format!("\"paused_reason\":{}", jstr(reason)))
            .replace("\"paused_detail\":null", &format!("\"paused_detail\":{}", jstr(detail)))
            .replace("\"paused_since\":null", &format!("\"paused_since\":{}", now().saturating_sub(60)));
        if rl {
            mj = mj.replace("\"rate_limited\":false", "\"rate_limited\":true");
        }
    }
    rep(&mut s, MINER_OFF, &mj);
    if st.notel {
        // WP3 F035: no battery-thermal telemetry yet (the guard waits); the UI must show "—".
        rep(&mut s, "\"battery_temp_c\":28.899999618530273", "\"battery_temp_c\":null");
        rep(&mut s, "\"thermal_status\":0", "\"thermal_status\":null");
    }
    // WP2 C2 (D3/F083/F034): keeper tri-state + heartbeat age, CPU source and miner paused fields.
    match st.keeper {
        1 => {
            rep(&mut s, "\"keeper_alive\":true", "\"keeper_alive\":null");
            rep(&mut s, "\"keeper_heartbeat_age_secs\":3", "\"keeper_heartbeat_age_secs\":null");
        }
        2 => {
            rep(&mut s, "\"keeper_alive\":true", "\"keeper_alive\":false");
            rep(&mut s, "\"keeper_heartbeat_age_secs\":3", "\"keeper_heartbeat_age_secs\":37");
        }
        _ => {}
    }
    if st.cpu_source == "device" {
        rep(&mut s, "\"cpu_source\":\"z0d\"", "\"cpu_source\":\"device\"");
    } else if st.cpu_source == "null" {
        // WP2 C2 review (G9): live CPU source not reported (null); history may still hold > 100 %.
        rep(&mut s, "\"cpu_source\":\"z0d\"", "\"cpu_source\":null");
    }
    // WP2 C2 (F032): pending/blocked migration status fields (amber / red banner).
    if let Some(m) = st.migration {
        match m {
            "pending" => {
                rep(&mut s, "\"migration_pending\":false", "\"migration_pending\":true");
                rep(&mut s, "\"migration_note\":null", "\"migration_note\":\"waiting for the running services / wallet operation to finish before the v3.0.0 update\"");
            }
            "blocked" => {
                rep(&mut s, "\"migration_pending\":false", "\"migration_pending\":true");
                rep(&mut s, "\"migration_blocked\":false", "\"migration_blocked\":true");
                rep(&mut s, "\"migration_reason\":null", "\"migration_reason\":\"unknown modification of required network file(s) data/genesis.json - left untouched, update stopped\"");
            }
            "note" => {
                // WP2 C3 (F146): a persisted run/migration-v3.json marker that is not complete and
                // carries a recovery note (no live manager.state pending/blocked flag). The note is
                // the exact text NodeService.blockMigration writes (native button label + web
                // dashboard path).
                rep(&mut s, "\"migration_note\":null,", "\"migration_note\":null,\"migration\":{\"version\":\"3.0.0\",\"complete\":false,\"fresh\":false,\"note\":\"leftover wallet/prover process still running after the update (z0-wallet pid 4321) — it did not stop within 15 s of SIGTERM. The storage migration is waiting and the node was not started. Recovery: tap Stop all services in the Gabara Z0 Node app (web dashboard: System -> Services -> Stop all services), or restart the device, then open the app again; nothing was changed.\"},");
            }
            _ => {}
        }
    }
    // WP2 C3 (F076): fractional measured physical values (&phys=tiny) and a flat forecast (&phys=flat).
    if st.phys == "tiny" {
        rep(&mut s, "\"growth_measured_physical_mb_per_day\":7680.0,\"growth_measured_physical_state\":\"estimate\",\"lifespan_days\":5.2", "\"growth_measured_physical_mb_per_day\":0.05,\"growth_measured_physical_state\":\"estimate\",\"lifespan_days\":0.4");
        rep(&mut s, "\"forecast_state\":\"estimate\",\"physical_samples\":7,\"physical_window_min\":60,\"physical_mb_per_day\":7680,\"days_to_stop_physical\":5.2,\"physical_stop_at\":1798910026", "\"forecast_state\":\"estimate\",\"physical_samples\":7,\"physical_window_min\":60,\"physical_mb_per_day\":0.05,\"days_to_stop_physical\":0.4,\"physical_stop_at\":1798913482");
    } else if st.phys == "flat" {
        rep(&mut s, "\"growth_measured_physical_mb_per_day\":7680.0,\"growth_measured_physical_state\":\"estimate\",\"lifespan_days\":5.2", "\"growth_measured_physical_mb_per_day\":null,\"growth_measured_physical_state\":\"flat or shrinking\",\"lifespan_days\":null");
        rep(&mut s, "\"forecast_state\":\"estimate\",\"physical_samples\":7,\"physical_window_min\":60,\"physical_mb_per_day\":7680,\"days_to_stop_physical\":5.2,\"physical_stop_at\":1798910026", "\"forecast_state\":\"flat or shrinking\",\"physical_samples\":7,\"physical_window_min\":60,\"physical_mb_per_day\":null,\"days_to_stop_physical\":null,\"physical_stop_at\":null");
    } else if st.phys == "small" {
        // WP2 C3 review (F076): 2 MiB/day measured growth sits in the 1-5 MB/day band that used to
        // round to "0.00 GB/day (measured physical)" in the Storage Sizing row.
        rep(&mut s, "\"growth_measured_physical_mb_per_day\":7680.0,\"growth_measured_physical_state\":\"estimate\",\"lifespan_days\":5.2", "\"growth_measured_physical_mb_per_day\":2.0,\"growth_measured_physical_state\":\"estimate\",\"lifespan_days\":5.2");
        rep(&mut s, "\"forecast_state\":\"estimate\",\"physical_samples\":7,\"physical_window_min\":60,\"physical_mb_per_day\":7680,\"days_to_stop_physical\":5.2,\"physical_stop_at\":1798910026", "\"forecast_state\":\"estimate\",\"physical_samples\":7,\"physical_window_min\":60,\"physical_mb_per_day\":2,\"days_to_stop_physical\":5.2,\"physical_stop_at\":1798910026");
    }
    // WP2 C3 (F077): tri-state hole-punch probe (&punch=unknown -> null, &punch=false -> false).
    match st.punch {
        1 => rep(&mut s, "\"fs_type\":\"f2fs\",\"punch_supported\":true,", "\"fs_type\":\"f2fs\",\"punch_supported\":null,"),
        2 => rep(&mut s, "\"fs_type\":\"f2fs\",\"punch_supported\":true,", "\"fs_type\":\"f2fs\",\"punch_supported\":false,"),
        _ => {}
    }
    rep(&mut s, &format!("\"lock_minutes\":15"), &format!("\"lock_minutes\":{}", st.lock_minutes as u64));
    rep(&mut s, PERF_DEFAULT, &st.perf);
    // RC10 wallet sync metadata (injected into the wallet block; the base fixture predates it).
    let nowu = now();
    let opt_str = |o: Option<&str>| o.map(jstr).unwrap_or_else(|| "null".into());
    let opt_num = |o: Option<u64>| o.map(|v| v.to_string()).unwrap_or_else(|| "null".into());
    let (synced, last_ok, sync_err, stale_reason, error_at, bal_h, bal_at, lag) = if st.sync_error && st.sync_extra == "histlocked" {
        // WP1: error recorded while unlocked (2 h ago), wallet now locked: historical, not stale.
        (
            0u64,
            nowu.saturating_sub(86400),
            Some("bad data: this wallet's address has the d2 owner binding, which the payment prover computes: give --pa2-prover, set Z0_PA2_PROVER or put pa2-prover beside z0-wallet"),
            None,
            Some(nowu.saturating_sub(7200)),
            47600u64,
            nowu.saturating_sub(7200),
            0u64,
        )
    } else if st.sync_error {
        (
            0u64,
            nowu.saturating_sub(3600),
            Some("bad data: this wallet's address has the d2 owner binding, which the payment prover computes: give --pa2-prover, set Z0_PA2_PROVER or put pa2-prover beside z0-wallet"),
            Some("wallet sync failed"),
            Some(nowu),
            47600u64,
            nowu.saturating_sub(3600),
            11u64,
        )
    } else if st.sync_extra == "checking" {
        // WP1: unlocked and serving, first scan pending (synced_unix 0, old last_ok).
        (0u64, nowu.saturating_sub(86400), None, None, None, 47611u64, nowu.saturating_sub(5), 0u64)
    } else {
        (nowu.saturating_sub(5), nowu.saturating_sub(5), None, None, None, 47611u64, nowu.saturating_sub(5), 0u64)
    };
    let error_active = st.sync_error && w.unlocked && w.rpc && st.sync_extra != "histlocked";
    let error_age = error_at.map(|t| nowu.saturating_sub(t));
    let sync = format!(
        "{{\"height\":47611,\"finalized_height\":0,\"synced_unix\":{synced},\"last_ok_unix\":{last_ok},\"sync_error\":{},\"error_unix\":{},\"error_active\":{error_active},\"error_age_secs\":{},\"checked_at\":{nowu},\"balance_height\":{bal_h},\"balance_at\":{bal_at},\"node_height\":47611,\"node_catching_up\":false,\"node_sync_state\":\"synced\",\"lag_blocks\":{lag},\"balance_stale\":{},\"stale_reason\":{},\"balance_cached\":{}}}",
        opt_str(sync_err),
        opt_num(error_at),
        opt_num(error_age),
        if st.sync_error && st.sync_extra != "histlocked" { "true" } else { "false" },
        opt_str(stale_reason),
        if w.unlocked { "false" } else { "true" },
    );
    let op_stats = r#"{"send_secs":300,"send_samples":2,"stake_secs_per_bond":200,"stake_secs_total":400,"stake_samples":2}"#;
    s = s.replacen(
        "\"last_error\":null,\"prover_pa2\":true",
        &format!(
            "\"last_error\":null,\"sync\":{sync},\"op_stats\":{op_stats},\"daemon_paused\":{},\"prover_pa2\":true",
            if st.fake_daemon_paused { "true" } else { "false" }
        ),
        1,
    );
    if st.daemon_starting {
        rep(&mut s, "\"daemon_starting\":false", "\"daemon_starting\":true");
    }
    if let Some(bid) = st.fake_busy {
        let busy = format!(
            "\"busy_job\":{bid},\"busy_name\":{},\"busy_stage\":{},\"busy_since\":{},\"busy_progress\":{},\"busy_bonds_total\":4,\"busy_bond_current\":1,\"busy_bonds_submitted\":0,",
            jstr(&st.fake_busy_name),
            jstr(&st.fake_busy_stage),
            nowu.saturating_sub(120),
            jstr("bond 1 of 4: preparing a note of exactly 100.00000000 Z0 (a payment to this wallet)\nbond 1 of 4: preparing a note of exactly 100.00000000 Z0 (a payment to this wallet)")
        );
        s = s.replacen("\"busy_job\":null,", &busy, 1);
    }
    // v3.2.0 vote-journal recovery fixtures: the typed vote_journal status objects (wallet and
    // voter), wallet.daemon_progress / update_pending / recovery_at / balance_fresh_after_recovery,
    // finality.params, signing_eligibility and backup — injected only while a vj fixture is set,
    // so the base status for all existing steps is unchanged.
    let vj_on = !st.vj_wallet.is_empty()
        || !st.vj_voter.is_empty()
        || st.vj_last_error
        || st.vj_leak
        || !st.vj_backup.is_empty()
        || !st.vj_prepare.is_empty()
        || !st.vj_recover.is_empty()
        || !st.vj_daemon.is_empty();
    if vj_on {
        let wmode = if st.vj_wallet.is_empty() { "ok" } else { st.vj_wallet.as_str() };
        let vmode = if st.vj_voter.is_empty() { "ok" } else { st.vj_voter.as_str() };
        let wprobe = vj_probe_json("wallet", wmode, st.vj_at, nowu, st.vj_leak);
        let vprobe = vj_probe_json("voter", vmode, st.vj_at, nowu, st.vj_leak);
        let w_done = wmode == "done";
        let v_done = vmode == "done";
        let rec_at = if w_done || v_done {
            format!("{}", if st.vj_at > 0 { st.vj_at } else { nowu })
        } else {
            "null".into()
        };
        let fresh_after = if !w_done || st.vj_balance_fresh { "true" } else { "false" };
        let dp = match st.vj_daemon.as_str() {
            "pending" => "{\"last_attested_epoch\":null,\"last_attested_at\":null,\"registration_pending\":true,\"last_message\":null}".to_string(),
            "attested" => format!("{{\"last_attested_epoch\":16,\"last_attested_at\":{nowu},\"registration_pending\":false,\"last_message\":null}}"),
            "running" => format!("{{\"last_attested_epoch\":15,\"last_attested_at\":{},\"registration_pending\":false,\"last_message\":null}}", nowu.saturating_sub(3600)),
            _ => "{\"last_attested_epoch\":null,\"last_attested_at\":null,\"registration_pending\":false,\"last_message\":null}".to_string(),
        };
        let w_extra = format!("\"vote_journal\":{wprobe},\"daemon_progress\":{dp},\"update_pending\":false,\"recovery_at\":{rec_at},\"balance_fresh_after_recovery\":{fresh_after}");
        object_insert(&mut s, "wallet", &w_extra);
        let v_extra = format!("\"vote_journal\":{vprobe}");
        object_insert(&mut s, "voter", &v_extra);
        object_insert(&mut s, "finality", "\"params\":{\"key_period_blocks\":2880,\"weekly_from\":60480}");
        if vmode == "recoverable" || vmode == "done" {
            s = s.replacen(
                "\"voter\":{\"running\":true,\"pid\":18695,\"uptime_secs\":1465,",
                "\"voter\":{\"running\":false,\"pid\":null,\"uptime_secs\":null,",
                1,
            );
        }
        if st.vj_last_error || st.vj_leak {
            s = s.replacen("\"last_error\":null,", &format!("\"last_error\":{},", jstr(VJ_SYNTH_LAST_ERROR)), 1);
        }
        let elig = vj_eligibility_json(st);
        let bak = vj_backup_json(st, nowu);
        if let Some(pos) = s.rfind('}') {
            s.insert_str(pos, &format!(",\"signing_eligibility\":{elig},\"backup\":{bak}"));
        }
    }
    // rc11: Storage Saver state override (same state machine shapes as z0-dashboard).
    // v3.2.0: a &phase= forecast fixture implies a confirmed Storage Saver profile unless the
    // scenario is an archive / stock checkpoint-only / paused fixture, so the setup chip and the
    // forecast phase chip stay consistent.
    let ss_state: String = match &st.saver {
        Some(s) => s.clone(),
        None => match st.phase {
            "paused" => "paused-low".into(),
            "pruneerror" => "pruneerror".into(),
            "unsupported" => "unsupported".into(),
            "pending" => "pending".into(),
            "syncing" => "waiting".into(),
            "filling" | "eligible" | "reclaiming" | "steady" | "postfillcollect" | "norate" | "reservefirst" | "reservefirstunknown"
            | "cachesat" | "projection" | "saver_enabled" | "insufficient" | "stale" | "truncated" | "replaying" | "nodeoffline" => "active".into(),
            _ => "disabled".into(),
        },
    };
    // Replace the `storage_saver` object first: the field replacements below then hit the real
    // `storage` object (whose `prune_depth`/`prune_without_finality` are the first remaining
    // occurrences) instead of the old saver object's `profile`.
    if let Some(start) = s.find("\"storage_saver\":{") {
        let obj_start = start + "\"storage_saver\":".len();
        let bytes = s.as_bytes();
        let mut depth = 0i32;
        let mut end = None;
        for (i, &c) in bytes.iter().enumerate().skip(obj_start) {
            match c {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(i + 1);
                        break;
                    }
                }
                _ => {}
            }
        }
        if let Some(e) = end {
            s.replace_range(obj_start..e, &saver_fixture_json(&ss_state));
        }
    }
    if ss_state == "active" || ss_state == "error" || ss_state == "pruneerror" || ss_state == "unsupported" {
        for (a, b) in [
            ("\"past_checkpoint\":false", "\"past_checkpoint\":true"),
            ("\"prune_checkpoint_only\":true", "\"prune_checkpoint_only\":false"),
            ("\"prune_without_finality\":false", "\"prune_without_finality\":true"),
            ("\"prune_experimental\":false", "\"prune_experimental\":true"),
            ("\"prune_mode\":\"checkpoint-only\"", "\"prune_mode\":\"depth\""),
            ("\"statements_cache_enabled\":false", "\"statements_cache_enabled\":true"),
            ("\"statements_cache_limit_mb\":null", "\"statements_cache_limit_mb\":256"),
            ("\"prune_running_explicit\":false", "\"prune_running_explicit\":true"),
            ("\"prune_running_depth\":40320", "\"prune_running_depth\":20160"),
            ("\"prune_running_checkpoint_only\":true", "\"prune_running_checkpoint_only\":false"),
            ("\"prune_running_without_finality\":false", "\"prune_running_without_finality\":true"),
            ("\"statements_cache_running_mb\":null", "\"statements_cache_running_mb\":256"),
            ("\"prune_configured_explicit\":false", "\"prune_configured_explicit\":true"),
            ("\"prune_configured_depth\":40320", "\"prune_configured_depth\":20160"),
            ("\"prune_configured_checkpoint_only\":true", "\"prune_configured_checkpoint_only\":false"),
            ("\"prune_configured_without_finality\":false", "\"prune_configured_without_finality\":true"),
            ("\"statements_cache_configured_mb\":null", "\"statements_cache_configured_mb\":256"),
            ("\"prune_depth\":40320", "\"prune_depth\":20160"),
            ("\"reclaimed_bytes\":0", "\"reclaimed_bytes\":487628800"),
            ("\"reclaimed_logged_bytes\":0", "\"reclaimed_logged_bytes\":600000000"),
            ("\"statements_bytes\":1273570330", "\"statements_bytes\":201378221"),
        ] {
            s = s.replacen(a, b, 1);
        }
    } else if ss_state == "pending" {
        // Saved seven-day profile differs from the running legacy stock node.
        for (a, b) in [
            ("\"prune_configured_explicit\":false", "\"prune_configured_explicit\":true"),
            ("\"prune_configured_depth\":40320", "\"prune_configured_depth\":20160"),
            ("\"prune_configured_checkpoint_only\":true", "\"prune_configured_checkpoint_only\":false"),
            ("\"prune_configured_without_finality\":false", "\"prune_configured_without_finality\":true"),
            ("\"statements_cache_configured_mb\":null", "\"statements_cache_configured_mb\":256"),
        ] {
            s = s.replacen(a, b, 1);
        }
    } else if ss_state == "pending-unconfirmed" {
        // WP2 C3 review (F025): saved seven-day profile, node running but the running policy is
        // unconfirmed (prune_running_known false; the dashboard emits the configured values in
        // the running_* fields, which ui.js must not present as the running policy).
        for (a, b) in [
            ("\"prune_running_known\":true", "\"prune_running_known\":false"),
            ("\"prune_running_source\":\"z0d-startup-log\"", "\"prune_running_source\":\"replaying\""),
            ("\"prune_configured_depth\":40320", "\"prune_configured_depth\":20160"),
            ("\"prune_configured_checkpoint_only\":true", "\"prune_configured_checkpoint_only\":false"),
            ("\"prune_configured_without_finality\":false", "\"prune_configured_without_finality\":true"),
            ("\"statements_cache_configured_mb\":null", "\"statements_cache_configured_mb\":256"),
        ] {
            s = s.replacen(a, b, 1);
        }
    } else if ss_state == "cachefail" {
        // WP2 C3 review (F135): Active one-day profile (2,880 blocks) with the confirmed startup
        // cache-compaction failure: the node runs the unbounded statements index
        // (statements_cache_running_mb stays null, prune_running_cache_failed true) while the
        // configured policy (2,880 + 256 MiB) matches it.
        for (a, b) in [
            ("\"past_checkpoint\":false", "\"past_checkpoint\":true"),
            ("\"prune_checkpoint_only\":true", "\"prune_checkpoint_only\":false"),
            ("\"prune_without_finality\":false", "\"prune_without_finality\":true"),
            ("\"prune_experimental\":false", "\"prune_experimental\":true"),
            ("\"prune_mode\":\"checkpoint-only\"", "\"prune_mode\":\"depth\""),
            ("\"statements_cache_enabled\":false", "\"statements_cache_enabled\":true"),
            ("\"statements_cache_limit_mb\":null", "\"statements_cache_limit_mb\":256"),
            ("\"prune_running_explicit\":false", "\"prune_running_explicit\":true"),
            ("\"prune_running_depth\":40320", "\"prune_running_depth\":2880"),
            ("\"prune_running_checkpoint_only\":true", "\"prune_running_checkpoint_only\":false"),
            ("\"prune_running_without_finality\":false", "\"prune_running_without_finality\":true"),
            ("\"statements_cache_running_mb\":null", "\"statements_cache_running_mb\":null,\"prune_running_cache_failed\":true"),
            ("\"prune_configured_explicit\":false", "\"prune_configured_explicit\":true"),
            ("\"prune_configured_depth\":40320", "\"prune_configured_depth\":2880"),
            ("\"prune_configured_checkpoint_only\":true", "\"prune_configured_checkpoint_only\":false"),
            ("\"prune_configured_without_finality\":false", "\"prune_configured_without_finality\":true"),
            ("\"statements_cache_configured_mb\":null", "\"statements_cache_configured_mb\":256"),
            ("\"prune_depth\":40320", "\"prune_depth\":2880"),
        ] {
            s = s.replacen(a, b, 1);
        }
    } else if ss_state == "custom" || ss_state == "custom-diff" {
        // Owner-managed custom policy: 10,080 blocks, pruned before finality, no cache bound.
        // "custom": the node already runs the custom policy. "custom-diff": the node still runs
        // the legacy stock policy (running != configured, so the pending row is exercised).
        let mut pairs: Vec<(&str, &str)> = vec![
            ("\"prune_checkpoint_only\":true", "\"prune_checkpoint_only\":false"),
            ("\"prune_without_finality\":false", "\"prune_without_finality\":true"),
            ("\"prune_configured_depth\":40320", "\"prune_configured_depth\":10080"),
            ("\"prune_configured_checkpoint_only\":true", "\"prune_configured_checkpoint_only\":false"),
            ("\"prune_configured_without_finality\":false", "\"prune_configured_without_finality\":true"),
            ("\"prune_depth\":40320", "\"prune_depth\":10080"),
        ];
        if ss_state == "custom" {
            pairs.extend([
                ("\"prune_running_depth\":40320", "\"prune_running_depth\":10080"),
                ("\"prune_running_checkpoint_only\":true", "\"prune_running_checkpoint_only\":false"),
                ("\"prune_running_without_finality\":false", "\"prune_running_without_finality\":true"),
            ]);
        }
        for (a, b) in pairs {
            s = s.replacen(a, b, 1);
        }
    }
    // v3.2.0 &phase= fixtures: align the legacy storage fields (statements cache, prune counters,
    // tip/cutoff/whole-record summary, punch) with the forecast fixture inputs so the card,
    // details and Database card agree with the model output.
    if st.saver.is_none() {
        match st.phase {
            "filling" | "eligible" | "reclaiming" | "steady" | "postfillcollect" | "norate" | "reservefirst" | "reservefirstunknown"
            | "cachesat" | "projection" | "saver_enabled" | "insufficient" | "stale" | "truncated" => {
                let stmts: u64 = match st.phase {
                    "cachesat" => 250_000_000,
                    _ => 235_700_000,
                };
                let (recl, logged, ev, events): (u64, u64, &str, u64) = match st.phase {
                    "reclaiming" | "steady" | "postfillcollect" => (0, 2_097_152, "\"z0d: dropped the proofs of 1 stored blocks (2 MiB reclaimed)\"", 1),
                    _ => (0, 0, "null", 0),
                };
                s = s.replacen("\"statements_bytes\":201378221", &format!("\"statements_bytes\":{stmts}"), 1);
                s = s.replacen("\"reclaimed_bytes\":487628800", &format!("\"reclaimed_bytes\":{recl}"), 1);
                s = s.replacen("\"reclaimed_logged_bytes\":600000000", &format!("\"reclaimed_logged_bytes\":{logged}"), 1);
                s = s.replacen("\"last_prune_event\":null", &format!("\"last_prune_event\":{ev}"), 1);
                s = s.replacen("\"prune_events_in_log\":0", &format!("\"prune_events_in_log\":{events}"), 1);
                let (tip, fw, cutoff): (u64, u64, u64) = match st.phase {
                    "filling" | "norate" | "reservefirst" | "reservefirstunknown" | "cachesat" | "projection" => (57_793, 53_001, 37_633),
                    "eligible" => (73_161, 53_001, 53_001),
                    "reclaiming" | "postfillcollect" => (73_200, 53_002, 53_040),
                    "steady" => (80_000, 59_841, 59_840),
                    "insufficient" | "truncated" => (57_793, 0, 37_633),
                    _ => (47_611, 1, 27_451),
                };
                s = s.replacen("\"tip_height\":47611", &format!("\"tip_height\":{tip}"), 1);
                s = s.replacen("\"eligible_height\":7291", &format!("\"eligible_height\":{cutoff}"), 1);
                if fw > 0 {
                    s = s.replacen("\"min_whole_height\":1,", &format!("\"min_whole_height\":{fw},"), 1);
                    s = s.replacen("\"whole_blocks\":43451,\"digest_blocks\":4188,\"max_digest_height\":28698", &format!("\"whole_blocks\":{},\"digest_blocks\":{},\"max_digest_height\":{}", tip.saturating_sub(fw) + 1, fw.saturating_sub(1), fw.saturating_sub(1)), 1);
                } else {
                    s = s.replacen("\"min_whole_height\":1,", "\"min_whole_height\":null,", 1);
                    s = s.replacen("\"whole_blocks\":43451,\"digest_blocks\":4188,\"max_digest_height\":28698", &format!("\"whole_blocks\":0,\"digest_blocks\":{tip},\"max_digest_height\":{tip}"), 1);
                }
            }
            "unsupported" => {
                s = s.replacen("\"punch_supported\":true", "\"punch_supported\":false", 1);
            }
            _ => {}
        }
    }
    if let Some(p) = st.replay {
        s = s.replacen("\"core_replay_active\":false", "\"core_replay_active\":true", 1);
        s = s.replacen("\"core_replay_percent\":null", &format!("\"core_replay_percent\":{p}"), 1);
    }
    // WP2 C1 (F107): the replay kind marker reported by NodeService (run/replay-pending.json).
    if let Some(k) = st.replay_kind.as_deref() {
        let v = match k {
            "first" => "first_after_update",
            "restart" => "restart",
            _ => "",
        };
        if !v.is_empty() {
            s = s.replacen("\"core_replay_kind\":null", &format!("\"core_replay_kind\":\"{v}\""), 1);
        }
    }
    if ss_state == "waiting" {
        s = s.replacen("\"sync_phase\":\"synced\"", "\"sync_phase\":\"syncing\"", 1);
    }
    // WP2 C1 (D1): sync-state variants. Every replacement uses a composite unique anchor from
    // the base fixture; the reported node.sync_state / caught_up / progress / storage phase and
    // the wallet sync state change together, as the real server computes them from one rule.
    const A_TIP: &str = "\"tip_age_secs\":0,\"tip_lane_age_secs\":0,\"stalled\":false,\"stall_reasons\":[\"nothing wrong found\"]";
    const A_LANES: &str = "\"tip_lanes_late\":[]";
    const A_STATE: &str = "\"sync_state\":\"synced\",\"caught_up\":true";
    const A_PROG: &str = "\"progress_stalled\":false,\"height_unchanged_secs\":12";
    const A_PHASE: &str = "\"sync_phase\":\"synced\"";
    const A_WALLET: &str = "\"node_catching_up\":false,\"node_sync_state\":\"synced\"";
    let wallet_for = |state: &str| format!("\"node_catching_up\":{},\"node_sync_state\":\"{}\"", state != "synced", state);
    if let Some(sv) = st.sync.as_deref() {
        let rep = |s: &mut String, a: &str, b: &str| {
            *s = s.replacen(a, b, 1);
        };
        match sv {
            "catchup" => {
                rep(&mut s, A_TIP, "\"tip_age_secs\":3600,\"tip_lane_age_secs\":3600,\"stalled\":true,\"stall_reasons\":[\"sha256d: last block 3600 s ago, expected about every 90 s\",\"quantus: last block 3500 s ago, expected about every 90 s\"]");
                rep(&mut s, A_LANES, "\"tip_lanes_late\":[\"sha256d\",\"quantus\"]");
                rep(&mut s, A_STATE, "\"sync_state\":\"catching_up\",\"caught_up\":false");
                rep(&mut s, A_PROG, "\"progress_stalled\":false,\"height_unchanged_secs\":4");
                rep(&mut s, A_PHASE, "\"sync_phase\":\"syncing\"");
                rep(&mut s, A_WALLET, &wallet_for("catching_up"));
            }
            "tipconflict" => {
                rep(&mut s, A_TIP, "\"tip_age_secs\":45,\"tip_lane_age_secs\":45,\"stalled\":true,\"stall_reasons\":[\"finality conflict: the lanes disagree about the tip block\"]");
                rep(&mut s, A_STATE, "\"sync_state\":\"stalled\",\"caught_up\":false");
                rep(&mut s, A_PROG, "\"progress_stalled\":false,\"height_unchanged_secs\":20");
                rep(&mut s, A_PHASE, "\"sync_phase\":\"syncing\"");
                rep(&mut s, A_WALLET, &wallet_for("stalled"));
            }
            "progress" => {
                rep(&mut s, A_TIP, "\"tip_age_secs\":30,\"tip_lane_age_secs\":0,\"stalled\":false,\"stall_reasons\":[\"nothing wrong found\"]");
                rep(&mut s, A_STATE, "\"sync_state\":\"stalled\",\"caught_up\":false");
                rep(&mut s, A_PROG, "\"progress_stalled\":true,\"height_unchanged_secs\":1200");
                rep(&mut s, A_PHASE, "\"sync_phase\":\"syncing\"");
                rep(&mut s, A_WALLET, &wallet_for("stalled"));
            }
            "nopeers" => {
                rep(&mut s, "\"peers\":{\"count\":2,\"inbound\":0,\"outbound\":2}", "\"peers\":{\"count\":1,\"inbound\":1,\"outbound\":0}");
                rep(&mut s, A_TIP, "\"tip_age_secs\":20,\"tip_lane_age_secs\":20,\"stalled\":false,\"stall_reasons\":[\"nothing wrong found\"]");
                rep(&mut s, A_STATE, "\"sync_state\":\"no_peers\",\"caught_up\":false");
                rep(&mut s, A_PHASE, "\"sync_phase\":\"syncing\"");
                rep(&mut s, A_WALLET, &wallet_for("no_peers"));
            }
            "unknown" => {
                rep(&mut s, A_TIP, "\"tip_age_secs\":null,\"tip_lane_age_secs\":null,\"stalled\":null,\"stall_reasons\":null");
                rep(&mut s, A_LANES, "\"tip_lanes_late\":null");
                rep(&mut s, A_STATE, "\"sync_state\":\"unknown\",\"caught_up\":false");
                rep(&mut s, A_PROG, "\"progress_stalled\":false,\"height_unchanged_secs\":30");
                rep(&mut s, A_PHASE, "\"sync_phase\":\"syncing\"");
                rep(&mut s, A_WALLET, &wallet_for("unknown"));
            }
            "paused" => {
                // WP2 C1 review (G9): a low-storage hold stops z0d, so system.storage_est must
                // report low_storage_stop true; syncEvaluate(syncInputsOf(status)) then yields
                // "paused" (rule 1, before offline).
                rep(&mut s, "\"low_storage_stop\":false,\"warn_tier\":\"\"", "\"low_storage_stop\":true,\"warn_tier\":\"\"");
                rep(&mut s, A_STATE, "\"sync_state\":\"paused\",\"caught_up\":false");
                rep(&mut s, A_PHASE, "\"sync_phase\":\"syncing\"");
                rep(&mut s, A_WALLET, &wallet_for("paused"));
            }
            "replaying" => {
                // WP2 C1 review (G9): standalone &sync=replaying is internally consistent — the
                // replay flag is on (a &replay=N run has already set it), so the payload
                // evaluates to "replaying" through syncInputsOf/syncEvaluate.
                rep(&mut s, "\"core_replay_active\":false", "\"core_replay_active\":true");
                rep(&mut s, "\"rpc_ok\":true", "\"rpc_ok\":false");
                rep(&mut s, A_TIP, "\"tip_age_secs\":null,\"tip_lane_age_secs\":null,\"stalled\":null,\"stall_reasons\":null");
                rep(&mut s, A_LANES, "\"tip_lanes_late\":null");
                rep(&mut s, A_STATE, "\"sync_state\":\"replaying\",\"caught_up\":false");
                rep(&mut s, A_PROG, "\"progress_stalled\":false,\"height_unchanged_secs\":null");
                rep(&mut s, A_PHASE, "\"sync_phase\":\"syncing\"");
                rep(&mut s, A_WALLET, &wallet_for("replaying"));
            }
            "offline" => {
                // WP2 C1 review (G9): no z0d process — running false, rpc_ok false, peers null,
                // no height / pid / uptime and no stall or progress samples, so the payload
                // evaluates to "offline" through syncInputsOf/syncEvaluate.
                rep(&mut s, "\"node\":{\"running\":true,\"pid\":18461,\"uptime_secs\":1485,\"rpc_ok\":true,", "\"node\":{\"running\":false,\"pid\":null,\"uptime_secs\":null,\"rpc_ok\":false,");
                rep(&mut s, "\"network\":\"z0-main\",\"height\":47611,\"mempool\":16,\"peers\":{\"count\":2,\"inbound\":0,\"outbound\":2}", "\"network\":\"z0-main\",\"height\":null,\"mempool\":16,\"peers\":null");
                rep(&mut s, A_TIP, "\"tip_age_secs\":null,\"tip_lane_age_secs\":null,\"stalled\":null,\"stall_reasons\":null");
                rep(&mut s, A_LANES, "\"tip_lanes_late\":null");
                rep(&mut s, A_PROG, "\"progress_stalled\":false,\"height_unchanged_secs\":null");
                rep(&mut s, A_STATE, "\"sync_state\":\"offline\",\"caught_up\":false");
                rep(&mut s, A_PHASE, "\"sync_phase\":\"offline\"");
                rep(&mut s, A_WALLET, &wallet_for("offline"));
            }
            _ => {}
        }
    }
    // live clock
    if let Some(i) = s.find("\"now\":") {
        let start = i + 6;
        let end = s[start..].find(|c: char| !c.is_ascii_digit()).map(|x| start + x).unwrap_or(s.len());
        s.replace_range(start..end, &nowu.to_string());
    }
    // v3.2.0: inject the real forecast model's output (storage.forecast + storage_saver phase and
    // summary) into every status payload, after all other fixture mutations.
    let fc = forecast_fixture(st, nowu);
    object_insert(&mut s, "storage", &format!("\"forecast\":{}", fc.to_json()));
    object_insert(
        &mut s,
        "storage_saver",
        &format!(
            "\"phase\":{},\"phase_label\":{},\"summary\":{},\"forecast_headline\":{},\"reserve_first\":{}",
            jstr(fc.phase),
            jstr(&fc.phase_label),
            jstr(&fc.summary),
            jstr(&fc.headline),
            fc.reserve_first
        ),
    );
    if st.contract {
        // v3.2.0 Storage Saver contract view (&contract=1): the same
        // storage_saver.forecast.contract object the production status embeds and
        // GET /api/storage/forecast returns.
        let cv = contract_fixture(st, nowu);
        object_insert(&mut s, "storage_saver", &format!("\"forecast\":{{\"contract\":{}}}", cv.to_json()));
    }
    s
}

fn history_json(st: &St, hours: u64) -> String {
    let nowu = now();
    let raw = HISTORY_JSON.trim();
    let inner = raw.strip_prefix('[').unwrap_or(raw).strip_suffix(']').unwrap_or(raw);
    let mut objs: Vec<(u64, String)> = Vec::new();
    if !st.history_empty {
        let mut depth = 0i32;
        let mut in_str = false;
        let mut esc = false;
        let mut start = 0usize;
        for (i, c) in inner.char_indices() {
            if in_str {
                if esc {
                    esc = false;
                } else if c == '\\' {
                    esc = true;
                } else if c == '"' {
                    in_str = false;
                }
                continue;
            }
            match c {
                '"' => in_str = true,
                '{' => {
                    if depth == 0 {
                        start = i;
                    }
                    depth += 1;
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        let obj = &inner[start..=i];
                        if let Some(t) = obj.find("\"t\":").map(|p| p + 4).and_then(|p| {
                            let e = obj[p..].find(|ch: char| !ch.is_ascii_digit()).map(|x| p + x).unwrap_or(obj.len());
                            obj[p..e].parse::<u64>().ok()
                        }) {
                            objs.push((t, obj.to_string()));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let max_t = objs.iter().map(|(t, _)| *t).max().unwrap_or(nowu);
    let delta = nowu as i64 - max_t as i64;
    let mut pts: Vec<(u64, String)> = Vec::new();
    for (t, obj) in objs {
        let t2 = (t as i64 + delta).max(0) as u64;
        if t2 + hours * 3600 < nowu {
            continue;
        }
        let mut o = obj;
        let pat = format!("\"t\":{t}");
        o = o.replacen(&pat, &format!("\"t\":{t2}"), 1);
        if st.miner_on {
            // WP3 F036: &minerlow=1 scales every running sample to 0.004 MH/s (4 KH/s CPU rate).
            let hr = if st.miner_low { "0.004" } else { "0.42" };
            o = o.replace("\"miner\":false", &format!("\"miner\":true,\"hashrate\":{hr}"));
        }
        pts.push((t2, o));
    }
    pts.sort_by_key(|(t, _)| *t);
    pts.dedup_by_key(|(t, _)| *t);
    let total = pts.len();
    let mut out: Vec<(u64, String)> = pts.clone();
    if pts.len() > 480 {
        let stride = (pts.len() + 479) / 480;
        out.clear();
        let mut i = 0;
        while i < pts.len() {
            out.push(pts[i].clone());
            i += stride;
        }
        if let Some(last) = pts.last() {
            if out.last().map(|(t, _)| *t) != Some(last.0) {
                out.push(last.clone());
            }
        }
    }
    // WP2 C1 review (G10): Reliability "No-progress stall samples" fixture. The second-to-last
    // point has a merely late tip (stalled true, progress_stalled false) and the last point is a
    // real height-progress stall (progress_stalled true): only the last one may be counted.
    if st.hist_progress && out.len() >= 2 {
        let n = out.len();
        out[n - 2].1 = set_json_field(&out[n - 2].1, "stalled", "true");
        out[n - 2].1 = set_json_field(&out[n - 2].1, "progress_stalled", "false");
        out[n - 1].1 = set_json_field(&out[n - 1].1, "stalled", "false");
        out[n - 1].1 = set_json_field(&out[n - 1].1, "progress_stalled", "true");
    }
    // WP3 F036: &minerhist=mixed makes the last 8 samples stopped-period samples that still
    // carry a stale hashrate (legacy history lines written after Stop): the Hashrate History
    // chart must plot only miner=true samples and end before the stop.
    if st.miner_hist_mixed && out.len() > 12 {
        let n = out.len();
        for (_, o) in out.iter_mut().skip(n - 8) {
            *o = o.replace("\"miner\":true,\"hashrate\":", "\"miner\":false,\"hashrate\":");
        }
    }
    // WP2 C2 (D3): keeper history samples for the Reliability keeper-down counter. "unknown"
    // puts null (not reported: never counted) into every point; "down" puts an explicit false.
    if st.keeper_hist == "unknown" || st.keeper_hist == "down" {
        let to = if st.keeper_hist == "unknown" { "\"keeper_alive\":null" } else { "\"keeper_alive\":false" };
        for (_, o) in out.iter_mut() {
            *o = o.replace("\"keeper_alive\":true", to);
        }
    }
    // WP2 C2 (F083): scale every history CPU sample (e.g. &histcpu=180, z0d CPU > 100 %).
    if let Some(c) = st.hist_cpu {
        for (_, o) in out.iter_mut() {
            if let Some(p) = o.find("\"cpu\":") {
                let vs = p + 6;
                let ve = o[vs..].find(|ch: char| ch == ',' || ch == '}').map(|x| vs + x).unwrap_or(o.len());
                if o[vs..ve].parse::<f64>().is_ok() {
                    o.replace_range(vs..ve, &c.to_string());
                }
            }
        }
    }
    let interval = if out.len() >= 2 {
        let mut ds: Vec<u64> = out.windows(2).map(|w| w[1].0.saturating_sub(w[0].0)).filter(|d| *d > 0).collect();
        ds.sort_unstable();
        ds.get(ds.len() / 2).copied().unwrap_or(60)
    } else {
        60
    };
    let first = out.first().map(|(t, _)| t.to_string()).unwrap_or("null".into());
    let last = out.last().map(|(t, _)| t.to_string()).unwrap_or("null".into());
    let body: Vec<&str> = out.iter().map(|(_, o)| o.as_str()).collect();
    format!(
        "{{\"now\":{nowu},\"hours\":{hours},\"interval_secs\":{interval},\"max_points\":480,\"total_points\":{total},\"first_t\":{first},\"last_t\":{last},\"points\":[{}]}}",
        body.join(",")
    )
}

/// WP3 fixture: replace a top-level object field `"key":{...}` of a flat JSON object string by
/// `"key":null` (brace-matched, so nested objects are removed completely).
fn null_object_field(obj: &str, key: &str) -> String {
    let pat = format!("\"{}\":{{", key);
    let Some(p) = obj.find(&pat) else { return obj.to_string() };
    let start = p + pat.len() - 1;
    let b = obj.as_bytes();
    let mut depth = 0i32;
    let mut end = None;
    let mut in_str = false;
    let mut esc = false;
    for i in start..b.len() {
        let c = b[i];
        if in_str {
            if esc { esc = false; } else if c == b'\\' { esc = true; } else if c == b'"' { in_str = false; }
            continue;
        }
        match c {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => { depth -= 1; if depth == 0 { end = Some(i); break; } }
            _ => {}
        }
    }
    let Some(e) = end else { return obj.to_string() };
    format!("{}\"{}\":null{}", &obj[..p], key, &obj[e + 1..]) // obj[..p] ends before the key's opening quote, so this emits "key":null
}

/// Set a top-level field of a flat JSON object string (replacing any existing value, else
/// inserting before the closing brace). Used by the history fixture override only.
fn set_json_field(obj: &str, key: &str, val: &str) -> String {
    let pat = format!("\"{}\":", key);
    if let Some(p) = obj.find(&pat) {
        let vs = p + pat.len();
        let ve = obj[vs..].find(|c: char| c == ',' || c == '}').map(|x| vs + x).unwrap_or(obj.len());
        let mut s = String::with_capacity(obj.len() + 16);
        s.push_str(&obj[..vs]);
        s.push_str(val);
        s.push_str(&obj[ve..]);
        s
    } else if let Some(e) = obj.rfind('}') {
        format!("{},\"{}\":{}{}", &obj[..e], key, val, &obj[e..])
    } else {
        obj.to_string()
    }
}

fn level_of(line: &str) -> u8 {
    let l = line.to_ascii_lowercase();
    const ERR: &[&str] = &["error", "fatal", "panic", "refused", "failed", "corrupt", "stalled", "rejected", "eacces", "unreachable", "no such file"];
    const WARN: &[&str] = &["warn", "retry", "timeout", "timed out", "low storage", "slow", "dropped"];
    if ERR.iter().any(|w| l.contains(w)) {
        2
    } else if WARN.iter().any(|w| l.contains(w)) {
        1
    } else {
        0
    }
}

fn logs_json(params: &HashMap<String, String>) -> String {
    let files: &[(&str, &str)] = &[
        ("z0d", "Node & voter (z0d.log + voter output)"),
        ("wallet-daemon", "Staking daemon (wallet-daemon.log)"),
        ("wallet-rpc", "Wallet RPC server (wallet-rpc.log)"),
        ("service", "Android service (service.log)"),
        ("dashboard", "Dashboard (dashboard.log)"),
        ("updater", "Updater (updater.log)"),
        ("miner", "Miner (miner.log)"),
    ];
    let id = params.get("file").map(|s| s.as_str()).unwrap_or("z0d");
    let (text, missing): (&str, bool) = match id {
        "z0d" => (LOG_Z0D, false),
        "wallet-daemon" => (LOG_WALLETD, false),
        "service" => (LOG_SERVICE, false),
        _ => ("", true),
    };
    let q = params.get("q").map(|s| s.trim().to_ascii_lowercase()).unwrap_or_default();
    let level = params.get("level").map(|s| s.as_str()).unwrap_or("all");
    let limit = params.get("limit").and_then(|s| s.parse::<usize>().ok()).unwrap_or(200).min(500);
    let lines: Vec<&str> = text.lines().collect();
    let total = lines.len();
    let want: Option<u8> = match level {
        "error" | "errors" => Some(2),
        "warn" | "warnings" => Some(1),
        "info" => Some(0),
        _ => None,
    };
    let mut hits: Vec<(usize, &str)> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if !q.is_empty() && !l.to_ascii_lowercase().contains(&q) {
            continue;
        }
        let lv = level_of(l);
        let ok = match want {
            None => true,
            Some(2) => lv == 2,
            Some(1) => lv == 1,
            Some(0) => lv == 0,
            _ => true,
        };
        if ok {
            hits.push((i + 1, l));
        }
    }
    let matched = hits.len();
    if hits.len() > limit {
        hits.drain(0..hits.len() - limit);
    }
    let arr: Vec<String> = hits.iter().map(|(n, l)| format!("{{\"n\":{n},\"text\":{}}}", jstr(l))).collect();
    let fl: Vec<String> = files
        .iter()
        .map(|(fid, name)| {
            let exists = matches!(*fid, "z0d" | "wallet-daemon" | "service");
            format!(
                "{{\"id\":{},\"name\":{},\"size\":{},\"mtime\":{},\"exists\":{}}}",
                jstr(fid),
                jstr(name),
                if *fid == id { text.len() } else { 4096 },
                now() - 300,
                exists
            )
        })
        .collect();
    format!(
        "{{\"now\":{},\"files\":[{}],\"file\":{},\"name\":{},\"size\":{},\"mtime\":{},\"truncated\":false,\"total_lines\":{},\"matched\":{},\"returned\":{},\"q\":{},\"level\":{},\"missing\":{},\"lines\":[{}]}}",
        now(),
        fl.join(","),
        jstr(id),
        jstr(files.iter().find(|(f, _)| *f == id).map(|(_, n)| *n).unwrap_or("Log")),
        text.len(),
        now() - 300,
        total,
        matched,
        arr.len(),
        jstr(&q),
        jstr(level),
        missing,
        arr.join(",")
    )
}

fn qr_svg(text: &str) -> String {
    // deterministic pseudo-QR for fixture screenshots/tests (the real dashboard uses qrcodegen)
    let n = 25usize;
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    let mut grid = vec![vec![false; n]; n];
    let mut x = h;
    for r in 0..n {
        for c in 0..n {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            grid[r][c] = (x & 3) == 0;
        }
    }
    let finder = |grid: &mut Vec<Vec<bool>>, r0: usize, c0: usize| {
        for r in 0..7 {
            for c in 0..7 {
                let border = r == 0 || r == 6 || c == 0 || c == 6;
                let core = (2..=4).contains(&r) && (2..=4).contains(&c);
                grid[r0 + r][c0 + c] = border || core;
            }
        }
        for r in 0..8 {
            for c in 0..8 {
                let rr = r0 as i32 + r as i32 - 1;
                let cc = c0 as i32 + c as i32 - 1;
                if rr >= 0 && cc >= 0 && (rr as usize) < n && (cc as usize) < n && (r == 7 || c == 7) && !((r < 7) && (c < 7)) {
                    grid[rr as usize][cc as usize] = false;
                }
            }
        }
    };
    finder(&mut grid, 0, 0);
    finder(&mut grid, 0, n - 7);
    finder(&mut grid, n - 7, 0);
    let mut path = String::new();
    for (r, row) in grid.iter().enumerate() {
        for (c, on) in row.iter().enumerate() {
            if *on {
                path.push_str(&format!("M{},{}h1v1h-1z", c + 2, r + 2));
            }
        }
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {}\" shape-rendering=\"crispEdges\" width=\"260\" height=\"260\"><rect width=\"{}\" height=\"{}\" fill=\"#ffffff\"/><path fill=\"#000000\" d=\"{}\"/></svg>",
        n + 4,
        n + 4,
        n + 4,
        n + 4,
        path
    )
}

fn demo_cmd_output(cmd: &str, args: &str, ambig: bool) -> (String, bool) {
    let dry = jbool_field(args, "dry_run").unwrap_or(false);
    match cmd {
        "send" => {
            if dry {
                ("note: preview (dry run, fixture)\npayment to recipient: amount 1.00000000 Z0 + fee normal (0.0001 Z0)\ninputs 2, outputs 2 (payment + change)\nanchor height 47611; valid until height 47740\nnothing was proven or broadcast".into(), false)
            } else {
                ("submitted payment 9f2c1a7b4e5d6c70 (fixture)".into(), false)
            }
        }
        "stake" => {
            let resume = args.contains("\"resume\":true");
            let reconcile = args.contains("\"reconcile_existing\":true");
            let resume_existing = args.contains("\"resume_existing\":true");
            if resume && ambig && reconcile {
                // The queued entry is treated as the bond already in the wallet: nothing left.
                if dry {
                    ("dry run: would remove 1 queued stake item(s) that match bond(s) already in this wallet: #0 100.00000000 Z0\nnothing left in the stake queue: 1 queued item(s) would be removed\ndry run: nothing created".into(), false)
                } else {
                    ("reconciled 1 queued stake item(s) with bond(s) already in this wallet: #0 100.00000000 Z0\nnothing left in the stake queue: 1 queued bond(s) were already created as bond #0 (100.00000000 Z0)".into(), false)
                }
            } else if resume && ambig && resume_existing {
                if dry {
                    ("note: the wallet already holds bond(s) #0 100.00000000 Z0; creating the queued bond(s) anyway (--resume-existing)\nresuming the stake queue: 1 bond(s) left\n100.00000000 Z0 in 1 bond(s): 1 x 100.00000000 Z0\ndry run: nothing created".into(), false)
                } else {
                    ("note: the wallet already holds bond(s) #0 100.00000000 Z0; creating the queued bond(s) anyway (--resume-existing)\n100.00000000 Z0 in 1 bond(s): 1 x 100.00000000 Z0\n1 bond(s) submitted (fixture)".into(), false)
                }
            } else if dry {
                if resume {
                    ("resuming the stake queue: 1 bond(s) left\n100.00000000 Z0 in 1 bond(s): 1 x 100.00000000 Z0\ndry run: nothing created".into(), false)
                } else if args.contains("400") {
                    ("note: preview (dry run, fixture)\n400.00000000 Z0 in 4 bond(s): 4 x 100.00000000 Z0\nbond #8..#11 created in epoch 16, attest from epoch 17 (height 48960)\nnothing was proven or submitted".into(), false)
                } else {
                    ("note: preview (dry run, fixture)\nstake plan: 1 bond of 100.00000000 Z0 (max 16 bonds), fee 0.0004 Z0\nbond #8 created in epoch 16, attests from epoch 17 (height 48960)\nnothing was proven or submitted".into(), false)
                }
            } else if resume {
                ("100.00000000 Z0 in 1 bond(s): 1 x 100.00000000 Z0\n1 bond(s) submitted (fixture)".into(), false)
            } else if args.contains("400") {
                ("400.00000000 Z0 in 4 bond(s): 4 x 100.00000000 Z0\n4 bond(s) submitted (fixture)".into(), false)
            } else {
                ("100.00000000 Z0 in 1 bond(s): 1 x 100.00000000 Z0\n1 bond(s) submitted (fixture)".into(), false)
            }
        }
        "unstake" => {
            if dry {
                ("note: preview (dry run, fixture)\nunbond request for bond #0: exits epoch 24 (E+8); cannot be cancelled\nnothing was submitted".into(), false)
            } else {
                ("bond #0: unbond request submitted (fixture)".into(), false)
            }
        }
        "withdraw" => ("no bonds are ready to withdraw yet (fixture)".into(), false),
        "recover-bonds" => ("0 bond(s) recovered; 8 in this wallet (fixture)".into(), false),
        "backup" => ("---BACKUP-FILE---\n{\"format\":\"z0-backup\",\"version\":2,\"fixture\":true}\n---RECOVERY-KEY---\n0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\n".into(), true),
        "show-phrase" => ("abandon ability able about above absent absorb abstract absurd abuse access accident (fixture — 24 words)\n".into(), true),
        "export-view-key" => ("z0view1fixturefixturefixturefixturefixturefixturefixturefixture\n".into(), true),
        "voter-pair-local" | "voter-pair" | "voter-unpair" | "voter-import" => ("ok (fixture)".into(), false),
        "voter-request" => ("voter key request written (fixture)".into(), false),
        "rewards" => ("reward account: registered, maturity 20160 blocks, total 0.00000000 Z0, claimable 0.00000000 Z0 (fixture)".into(), false),
        _ => ("done (fixture)".into(), false),
    }
}

/// `z0-wallet bonds` output; with an unfinished stake queue the CLI prints the pending line.
fn bonds_txt(queue: bool) -> String {
    let mut s = BONDS_TXT.to_string();
    if queue {
        if !s.ends_with('\n') {
            s.push('\n');
        }
        s.push_str("pending stake queue: 1 bond(s) not created yet: 1 x 100.00000000 Z0\n");
    }
    s
}

/// WP3 F074: a wallet with zero bonds — the `bonds` CLI prints the header and "no bonds".
fn bonds_txt_ex(queue: bool, empty: bool) -> String {
    if empty {
        let mut out = String::new();
        for l in BONDS_TXT.lines() {
            out.push_str(l);
            out.push('\n');
            if l.starts_with("height ") {
                break;
            }
        }
        out.push_str("no bonds\n");
        return out;
    }
    bonds_txt(queue)
}

fn job_json(payload: &str, id: u64, queue: bool, ambig: bool, bonds_empty: bool) -> String {
    let cmd = jstr_field(payload, "cmd").unwrap_or_default();
    let args = payload.split("\"args\":").nth(1).unwrap_or("{}").trim_end_matches('}').to_string();
    let dry = jbool_field(payload, "dry_run").unwrap_or(false);
    let (out, sensitive) = if cmd == "bonds" {
        (bonds_txt_ex(queue, bonds_empty), false)
    } else {
        demo_cmd_output(&cmd, &args, ambig)
    };
    let err = if !dry && cmd == "send" {
        "note: main and test proofs are zero-knowledge, PQ128 (fork-pq128-zk-m5pre-k2-list4) under the list-decoding bound of BCHKS25\nproving with pa2-prover for payment suite 4 (keys match the node's pinned manifest)\n  proving... 1m30s (~42%)\nproof: 128 bytes in 90 s"
    } else if !dry && cmd == "stake" {
        "note: main and test proofs are zero-knowledge, PQ128 (fork-pq128-zk-m5pre-k2-list4) under the list-decoding bound of BCHKS25\nbond 1 of 1: preparing a note of exactly 100.00000000 Z0 (a payment to this wallet)\nbond 1 of 1: 100.00000000 Z0"
    } else {
        ""
    };
    let (bt, bc, bs, bb) = if cmd == "stake" && !dry {
        if args.contains("400") {
            ("4", "4", "4", "8")
        } else {
            ("1", "1", "1", "8")
        }
    } else {
        ("null", "null", "null", "null")
    };
    let t = now();
    format!(
        "{{\"id\":{},\"name\":{},\"running\":false,\"exit\":0,\"started\":{t},\"ended\":{t},\"sensitive\":{sensitive},\"dry\":{dry},\"out\":{},\"err\":{},\"progress\":\"\",\"stage\":\"complete\",\"percent\":null,\"bonds_total\":{bt},\"bond_current\":{bc},\"bonds_submitted\":{bs},\"bonds_before\":{bb}}}",
        id,
        jstr(&cmd),
        jstr(&out),
        jstr(err)
    )
}

fn read_req(s: &mut TcpStream) -> Option<(String, String, String, String)> {
    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        let n = s.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = p + 4;
            break;
        }
        if buf.len() > 262_144 {
            return None;
        }
    }
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.lines();
    let mut rl = lines.next()?.split_whitespace();
    let method = rl.next()?.to_string();
    let target = rl.next()?.to_string();
    let mut clen = 0usize;
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                clen = v.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = buf[header_end..].to_vec();
    while body.len() < clen {
        let n = s.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(clen);
    let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
    Some((method, path.to_string(), query.to_string(), String::from_utf8_lossy(&body).to_string()))
}

fn respond(s: &mut TcpStream, status: &str, ctype: &str, body: &str) {
    respond_bytes(s, status, ctype, body.as_bytes());
}

fn respond_bytes(s: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
    let _ = s.flush();
}

// ---------------------------------------------------------------------------------------------
// v3.2.0 release-checks acceptance harness (TEST-ONLY; active only when ACC_MODE=1).
// Routes below are guarded by acc_on() so non-acceptance runs (selftest, screenshots) behave
// exactly as before. The synthetic adapter never touches live keys, wallets, devices or network.
// ---------------------------------------------------------------------------------------------

fn acc_on() -> bool {
    matches!(std::env::var("ACC_MODE"), Ok(v) if v == "1")
}
fn acc_env(key: &str) -> Option<String> {
    match std::env::var(key) {
        Ok(v) => {
            let t = v.trim().to_string();
            if t.is_empty() {
                None
            } else {
                Some(t)
            }
        }
        Err(_) => None,
    }
}
fn acc_evidence_dir() -> String {
    acc_env("ACC_EVIDENCE_DIR").unwrap_or_else(|| "tests/acceptance/out".to_string())
}
fn acc_safe_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && !s.contains("..")
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}
fn acc_write_atomic(path: &std::path::Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {}", e))?;
    }
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("out");
    let tmp = path.with_file_name(format!(".{}.tmp-{}", file_name, std::process::id()));
    std::fs::write(&tmp, content.as_bytes()).map_err(|e| format!("write tmp: {}", e))?;
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("rename: {}", e)
    })
}
fn acc_num_text(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 9_007_199_254_740_992.0 {
        format!("{}", v as i64)
    } else {
        format!("{}", v)
    }
}
fn acc_autostake_params(body: &str) -> Vec<(String, String)> {
    let mut p: Vec<(String, String)> = Vec::new();
    if let Some(t) = jstr_field(body, "term") {
        p.push(("term".to_string(), t));
    }
    if let Some(v) = jnum_field(body, "max_fee_atoms") {
        p.push(("max_fee_atoms".to_string(), acc_num_text(v)));
    } else if let Some(v) = jstr_field(body, "max_fee_atoms") {
        p.push(("max_fee_atoms".to_string(), v));
    }
    if let Some(v) = jstr_field(body, "max_fee_z0") {
        p.push(("max_fee_z0".to_string(), v));
    } else if let Some(v) = jnum_field(body, "max_fee_z0") {
        p.push(("max_fee_z0".to_string(), acc_num_text(v)));
    }
    p
}
fn acc_fallback_params(body: &str) -> Vec<(String, String)> {
    let mut p: Vec<(String, String)> = Vec::new();
    for k in ["fallback_seconds", "fallback"] {
        if let Some(v) = jnum_field(body, k) {
            p.push((k.to_string(), acc_num_text(v)));
            break;
        }
        if let Some(v) = jstr_field(body, k) {
            p.push((k.to_string(), v));
            break;
        }
    }
    p
}
fn acc_alerts_params(body: &str) -> Vec<(String, String)> {
    let mut p: Vec<(String, String)> = Vec::new();
    if let Some(b) = jbool_field(body, "notifications") {
        p.push(("notifications".to_string(), if b { "true".to_string() } else { "false".to_string() }));
    } else if let Some(v) = jstr_field(body, "notifications") {
        p.push(("notifications".to_string(), v));
    }
    p
}
fn acc_meta_json() -> String {
    format!(
        "{{\"package\":\"com.gabara.z0node\",\"version\":\"3.2.0\",\"versionCode\":36,\"apk_sha256\":{},\"commit\":{},\"mode\":\"approval\",\"synth_passphrase\":{},\"versions\":\"62\"}}",
        jstr(&acc_env("ACC_APK_SHA256").unwrap_or_default().to_ascii_lowercase()),
        jstr(&acc_env("ACC_COMMIT").unwrap_or_default().to_ascii_lowercase()),
        jstr(acc::SYNTH_PASSPHRASE),
    )
}
/// Acceptance-mode `/api/status`: the fixture status with the wallet's `unlocked` flag reflecting
/// the adapter's spending lock (only when a scenario is seeded and reports locked spending). The
/// non-acceptance status payload is byte-identical to before.
fn acc_status_json(st: &Arc<Mutex<St>>) -> String {
    let mut base = status_json(&st.lock().unwrap());
    let patch = acc::status_patch_json();
    if patch.contains("\"spending_locked\":true") && !patch.contains("\"error\"") {
        if let Some(w) = base.find("\"wallet\":{") {
            if let Some(rel) = base[w..].find("\"unlocked\":true") {
                let pos = w + rel;
                base.replace_range(pos..pos + "\"unlocked\":true".len(), "\"unlocked\":false");
            }
        }
    }
    base
}
fn acc_form_pairs(form: &HashMap<String, String>, skip: &[&str]) -> Vec<(String, String)> {
    let mut keys: Vec<&String> = form.keys().filter(|k| !skip.iter().any(|s| *s == k.as_str())).collect();
    keys.sort();
    keys.into_iter().map(|k| (k.clone(), form[k].clone())).collect()
}

fn handle(st: &Arc<Mutex<St>>, ui: &str, mut s: TcpStream) {
    let Some((method, path, query, body)) = read_req(&mut s) else { return };
    let q = parse_query(&query);
    match (method.as_str(), path.as_str()) {
        // ---- v3.2.0 release-checks acceptance harness routes (TEST-ONLY; ACC_MODE=1 only) ----
        ("GET", "/acceptance.js") if acc_on() => respond(&mut s, "200 OK", "application/javascript; charset=utf-8", ACCEPTANCE_JS),
        ("GET", "/__acc/inputs") if acc_on() => match acc_env("ACC_INPUTS").and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(raw) => respond(&mut s, "200 OK", "application/json; charset=utf-8", &raw),
            None => respond(&mut s, "404 Not Found", "application/json", "{\"error\":\"inputs file not configured or missing\"}"),
        },
        ("GET", "/__acc/meta") if acc_on() => respond(&mut s, "200 OK", "application/json", &acc_meta_json()),
        ("POST", "/__acc/seed") if acc_on() => {
            let form = parse_query(&body);
            let case = form.get("case").cloned().unwrap_or_default();
            let params = acc_form_pairs(&form, &["case"]);
            let out = acc::seed(&case, &params);
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/__acc/event") if acc_on() => {
            let form = parse_query(&body);
            let ev = form.get("event").cloned().unwrap_or_default();
            let out = acc::event(&ev);
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/__acc/restart") if acc_on() => {
            let form = parse_query(&body);
            let mode = form
                .get("mode")
                .map(|m| m.trim().to_string())
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "state".to_string());
            let out = acc::restart(&mode);
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("GET", "/__acc/runtime") if acc_on() => {
            let out = acc::runtime_json();
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/__acc/evidence") if acc_on() => {
            let form = parse_query(&body);
            let case = form.get("case").cloned().unwrap_or_default();
            let name = form.get("name").cloned().unwrap_or_default();
            let content = form.get("content").cloned().unwrap_or_default();
            if !acc_safe_name(&case) || !acc_safe_name(&name) {
                respond(&mut s, "400 Bad Request", "application/json", "{\"error\":\"invalid case or evidence name\"}");
            } else {
                let path = std::path::Path::new(&acc_evidence_dir()).join(&case).join(&name);
                match acc_write_atomic(&path, &content) {
                    Ok(_) => {
                        let rel = format!("{}/{}", case, name);
                        respond(&mut s, "200 OK", "application/json", &format!("{{\"ok\":true,\"path\":{}}}", jstr(&rel)));
                    }
                    Err(e) => respond(&mut s, "500 Internal Server Error", "application/json", &format!("{{\"error\":{}}}", jstr(&e))),
                }
            }
        }
        ("POST", "/__acc/observations") if acc_on() => {
            let form = parse_query(&body);
            let content = form.get("content").cloned().unwrap_or_default();
            let path = std::path::Path::new(&acc_evidence_dir()).join("observations.json");
            match acc_write_atomic(&path, &content) {
                Ok(_) => respond(&mut s, "200 OK", "application/json", "{\"ok\":true}"),
                Err(e) => respond(&mut s, "500 Internal Server Error", "application/json", &format!("{{\"error\":{}}}", jstr(&e))),
            }
        }
        ("POST", "/__acc/report") if acc_on() => {
            let form = parse_query(&body);
            let content = form.get("content").cloned().unwrap_or_default();
            let path = std::path::Path::new(&acc_evidence_dir()).join("acceptance-report.json");
            match acc_write_atomic(&path, &content) {
                Ok(_) => respond(&mut s, "200 OK", "application/json", "{\"ok\":true}"),
                Err(e) => respond(&mut s, "500 Internal Server Error", "application/json", &format!("{{\"error\":{}}}", jstr(&e))),
            }
        }
        ("POST", "/api/auth/fresh") if acc_on() => {
            let pass = jstr_field(&body, "passphrase").unwrap_or_default();
            let out = acc::auth_fresh(&pass);
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/api/auth/cancel") if acc_on() => {
            let out = acc::auth_cancel();
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("GET", "/api/autostake/status") if acc_on() => {
            let out = acc::autostake_status();
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/api/autostake/enable") if acc_on() => {
            let pairs = acc_autostake_params(&body);
            let out = acc::autostake_enable(&pairs);
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/api/autostake/fee") if acc_on() => {
            let pairs = acc_autostake_params(&body);
            let out = acc::autostake_fee(&pairs);
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/api/autostake/disable") if acc_on() => {
            let out = acc::autostake_disable();
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/api/autostake/approve/prepare") if acc_on() => {
            let out = acc::autostake_prepare();
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/api/autostake/approve/commit") if acc_on() => {
            let confirmed = jbool_field(&body, "owner_confirmed_fee").unwrap_or(false);
            let out = acc::autostake_commit(confirmed);
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/api/autostake/cancel") if acc_on() => {
            let out = acc::autostake_cancel();
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/api/autostake/reconcile") if acc_on() => {
            let out = acc::autostake_reconcile();
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("GET", "/api/watch/status") if acc_on() => {
            let out = acc::watch_status();
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/api/watch/enable") if acc_on() => {
            let pairs = acc_fallback_params(&body);
            let out = acc::watch_enable(&pairs);
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/api/watch/fallback") if acc_on() => {
            let pairs = acc_fallback_params(&body);
            let out = acc::watch_fallback(&pairs);
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/api/watch/disable") if acc_on() => {
            let out = acc::watch_disable();
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("GET", "/api/alerts/status") if acc_on() => {
            let out = acc::alerts_status();
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/api/alerts/settings") if acc_on() => {
            let pairs = acc_alerts_params(&body);
            let out = acc::alerts_settings(&pairs);
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("GET", "/api/storage/forecast") if acc_on() => {
            let out = acc::storage_forecast();
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("GET", "/api/status") if acc_on() => {
            let j = acc_status_json(st);
            respond(&mut s, "200 OK", "application/json", &j);
        }
        // ---- end acceptance harness routes ----
        ("GET", "/") => {
            let mut page = ui.to_string();
            if q.contains_key("selftest") {
                page = page.replace("</body>", "<script src=\"/selftest.js\"></script></body>");
            }
            if acc_on() && q.contains_key("acceptance") {
                page = page.replace("</body>", "<script src=\"/acceptance.js\"></script></body>");
            }
            respond(&mut s, "200 OK", "text/html; charset=utf-8", &page);
        }
        ("GET", "/selftest.js") => respond(&mut s, "200 OK", "application/javascript; charset=utf-8", SELFTEST_JS),
        ("GET", "/brand/logo.jpg") => respond_bytes(&mut s, "200 OK", "image/jpeg", LOGO_JPG),
        ("GET", "/api/auth/token") => {
            let mut g = st.lock().unwrap();
            g.actions.push("auth:token".into());
            let t = g.token.clone();
            respond(&mut s, "200 OK", "application/json", &format!("{{\"token\":{},\"bits\":256,\"chars\":{}}}", jstr(&t), t.len()));
        }
        ("POST", "/api/auth/regenerate") => {
            let mut g = st.lock().unwrap();
            let next = if g.token == fixture_token(1) { fixture_token(2) } else { fixture_token(1) };
            g.token = next;
            g.actions.push("auth:regenerate".into());
            respond(&mut s, "200 OK", "application/json", "{\"ok\":true,\"token_bits\":256,\"sessions_invalidated\":true}");
        }
        ("GET", "/api/app-lock") => {
            let g = st.lock().unwrap();
            respond(&mut s, "200 OK", "application/json", &format!("{{\"lock_on_screen_off\":{}}}", g.app_lock));
        }
        ("POST", "/api/app-lock") => {
            let v = jbool_field(&body, "lock_on_screen_off");
            let Some(v) = v else {
                respond(&mut s, "200 OK", "application/json", "{\"error\":\"lock_on_screen_off must be true or false\"}");
                return;
            };
            let mut g = st.lock().unwrap();
            g.app_lock = v;
            g.actions.push(if v { "applock:on".into() } else { "applock:off".into() });
            respond(&mut s, "200 OK", "application/json", &format!("{{\"lock_on_screen_off\":{}}}", v));
        }
        ("GET", "/api/app-update") => {
            let g = st.lock().unwrap();
            respond(&mut s, "200 OK", "application/json", &app_update_state_json(&g));
        }
        ("POST", "/api/app-update/source") => {
            let src = jstr_field(&body, "source").unwrap_or_default();
            let src = src.trim().to_string();
            let normalized = if src.is_empty() {
                String::new()
            } else {
                let s0 = src.trim_end_matches('/');
                let s1 = s0.strip_prefix("https://github.com/").or_else(|| s0.strip_prefix("http://github.com/")).unwrap_or(s0);
                let s2 = s1.strip_suffix(".git").unwrap_or(s1);
                let parts: Vec<&str> = s2.split('/').collect();
                let ok = parts.len() == 2 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.'));
                if ok { format!("{}/{}", parts[0], parts[1]) } else { String::new() }
            };
            if !src.is_empty() && normalized.is_empty() {
                respond(&mut s, "200 OK", "application/json", "{\"error\":\"use a GitHub repository URL like https://github.com/OWNER/REPO\"}");
                return;
            }
            let mut g = st.lock().unwrap();
            g.update_source = normalized.clone();
            g.update_report.clear();
            g.actions.push(format!("appupdate:source:{}", normalized));
            respond(&mut s, "200 OK", "application/json", &app_update_state_json(&g));
        }
        ("POST", "/api/app-update/auto") => {
            let Some(v) = jbool_field(&body, "auto") else {
                respond(&mut s, "200 OK", "application/json", "{\"error\":\"auto must be true or false\"}");
                return;
            };
            let mut g = st.lock().unwrap();
            g.update_auto = v;
            g.actions.push(if v { "appupdate:auto:on".into() } else { "appupdate:auto:off".into() });
            respond(&mut s, "200 OK", "application/json", &app_update_state_json(&g));
        }
        ("POST", "/api/app-update/check") => {
            let mut g = st.lock().unwrap();
            if g.update_source.is_empty() {
                g.actions.push("appupdate:check:unconfigured".into());
                respond(&mut s, "200 OK", "application/json", &app_update_state_json(&g));
                return;
            }
            let rep = fixture_update_report(&g.update_source.clone(), &g.update_mode.clone());
            g.update_report = rep;
            // WP4 F144: a new check clears the previous install outcome banner.
            g.update_install.clear();
            g.actions.push("appupdate:check".into());
            respond(&mut s, "200 OK", "application/json", &app_update_state_json(&g));
        }
        ("GET", "/api/perf") => {
            let g = st.lock().unwrap();
            respond(&mut s, "200 OK", "application/json", &g.perf.clone());
        }
        ("POST", "/api/perf") => {
            let prof = jstr_field(&body, "profile").unwrap_or_default();
            if !["auto", "low", "balanced", "high", "server", "custom"].contains(&prof.as_str()) {
                respond(&mut s, "200 OK", "application/json", "{\"error\":\"profile must be auto, low, balanced, high, server or custom\"}");
                return;
            }
            let mut poll_v: Option<f64> = None;
            if let Some(p) = jnum_field(&body, "poll_secs") {
                if !(3.0..=60.0).contains(&p) {
                    respond(&mut s, "200 OK", "application/json", "{\"error\":\"poll_secs must be between 3 and 60\"}");
                    return;
                }
                poll_v = Some(p.floor());
            }
            let reduce = jbool_field(&body, "reduce_anim").unwrap_or(false);
            let mut mw: Option<f64> = None;
            if let Some(m) = jnum_field(&body, "miner_max_workers") {
                if !(1.0..=64.0).contains(&m) {
                    respond(&mut s, "200 OK", "application/json", "{\"error\":\"miner_max_workers must be between 1 and 64\"}");
                    return;
                }
                mw = Some(m.floor());
            }
            let poll_s = poll_v.map(|p| format!("{}", p as u64)).unwrap_or_else(|| "null".into());
            let mw_s = mw.map(|m| format!("{}", m as u64)).unwrap_or_else(|| "null".into());
            let out = format!("{{\"profile\":{},\"poll_secs\":{},\"reduce_anim\":{},\"miner_max_workers\":{}}}", jstr(&prof), poll_s, reduce, mw_s);
            {
                let mut g = st.lock().unwrap();
                g.perf = out.clone();
                g.actions.push(format!("perf:{}", prof));
            }
            respond(&mut s, "200 OK", "application/json", &out);
        }
        // ---- v3.2.0 additional-scope synthetic fixtures (normal mode, NOT ACC_MODE=1: the ACC
        // route arms guarded by acc_on() above take precedence). Each route answers only while
        // its &auto= / &watch= / &alerts= / &contract=1 state is selected; otherwise 404 (the
        // unchanged legacy fixture behaviour the self-test and older captures rely on).
        ("GET", "/api/autostake/status") => {
            let g = st.lock().unwrap();
            if g.auto.is_empty() {
                respond(&mut s, "404 Not Found", "application/json", "{\"error\":\"not found\"}");
            } else {
                let body = autostake_status_fixture(&g.auto, now());
                respond(&mut s, "200 OK", "application/json", &body);
            }
        }
        ("POST", "/api/autostake/approve/prepare") => {
            let mut g = st.lock().unwrap();
            if g.auto.is_empty() {
                drop(g);
                respond(&mut s, "404 Not Found", "application/json", "{\"error\":\"not found\"}");
            } else {
                let state = g.auto.clone();
                g.actions.push("autostake:approve:prepare".into());
                let body = autostake_prepare_fixture_json(&state, now());
                drop(g);
                respond(&mut s, "200 OK", "application/json", &body);
            }
        }
        ("GET", "/api/watch/status") => {
            let g = st.lock().unwrap();
            if g.watch.is_empty() {
                respond(&mut s, "404 Not Found", "application/json", "{\"error\":\"not found\"}");
            } else {
                let body = watch_fixture_json(&g, now());
                respond(&mut s, "200 OK", "application/json", &body);
            }
        }
        ("GET", "/api/alerts/status") => {
            let g = st.lock().unwrap();
            if g.alerts.is_empty() {
                respond(&mut s, "404 Not Found", "application/json", "{\"error\":\"not found\"}");
            } else {
                let body = alerts_fixture_json(&g.alerts, now());
                respond(&mut s, "200 OK", "application/json", &body);
            }
        }
        ("GET", "/api/storage/forecast") => {
            let g = st.lock().unwrap();
            if !g.contract {
                respond(&mut s, "404 Not Found", "application/json", "{\"error\":\"not found\"}");
            } else {
                let body = contract_fixture(&g, now()).to_json();
                respond(&mut s, "200 OK", "application/json", &body);
            }
        }
        ("GET", "/api/status") => {
            let j = status_json(&st.lock().unwrap());
            respond(&mut s, "200 OK", "application/json", &j);
        }
        ("GET", "/api/history") => {
            let hours = q.get("hours").and_then(|x| x.parse::<u64>().ok()).unwrap_or(24).clamp(1, 168);
            let j = history_json(&st.lock().unwrap(), hours);
            respond(&mut s, "200 OK", "application/json", &j);
        }
        ("GET", "/api/logs") => {
            let j = logs_json(&q);
            respond(&mut s, "200 OK", "application/json", &j);
        }
        ("GET", "/api/wallet/bonds") => {
            let out = { let g = st.lock().unwrap(); bonds_txt_ex(g.stake_queue, g.bonds_empty) };
            let j = format!("{{\"at\":{},\"out\":{}}}", now() - 120, jstr(&out));
            respond(&mut s, "200 OK", "application/json", &j);
        }
        ("GET", "/api/wallet/logs") => {
            let daemon: String = {
                let n = LOG_WALLETD.len();
                LOG_WALLETD[n.saturating_sub(5000)..].to_string()
            };
            let j = format!("{{\"daemon\":{},\"rpc\":{}}}", jstr(&daemon), jstr("z0-wallet-rpc: serving (fixture log)"));
            respond(&mut s, "200 OK", "application/json", &j);
        }
        ("GET", "/api/addressbook") => {
            let j = format!("{{\"contacts\":{}}}", st.lock().unwrap().addr_contacts);
            respond(&mut s, "200 OK", "application/json", &j);
        }
        ("POST", "/api/addressbook") => {
            if let Some(i) = body.find("\"contacts\":") {
                let rest = &body[i + 11..];
                if let (Some(a), Some(b)) = (rest.find('['), rest.rfind(']')) {
                    if a <= b {
                        let arr = rest[a..=b].to_string();
                        st.lock().unwrap().addr_contacts = arr.clone();
                        respond(&mut s, "200 OK", "application/json", &format!("{{\"contacts\":{arr}}}"));
                        return;
                    }
                }
            }
            respond(&mut s, "200 OK", "application/json", "{\"error\":\"contacts must be a list\"}");
        }
        ("GET", "/api/miner/config") => {
            let j = st.lock().unwrap().miner_cfg.clone();
            respond(&mut s, "200 OK", "application/json", &j);
        }
        ("POST", "/api/miner/config") => {
            // WP3 F033/F087: the fixture mirrors the dashboard's validation — the documented
            // z0 mainnet address format (z01…, 2873 characters, valid checksum: the synthetic
            // fixtures/address-valid*.txt) and an https:// pool site (http:// is refused).
            // WP3 review fix (F033): like the dashboard, all-lower and all-upper input are
            // accepted and the address is STORED in canonical lower case (z0-miner's "z01"
            // prefix check is case-sensitive); mixed case is refused.
            let addr_raw = jstr_field(&body, "address").unwrap_or_default();
            let addr = addr_raw.trim().to_string();
            let addr_lc = addr.to_ascii_lowercase();
            let (lower, upper) = (addr.bytes().any(|b| b.is_ascii_lowercase()), addr.bytes().any(|b| b.is_ascii_uppercase()));
            let site = jstr_field(&body, "pool_site").unwrap_or_default();
            let site = site.trim().to_string();
            let err = if addr.is_empty() {
                Some("mining needs a reward address (copy it from your wallet's Receive page)".to_string())
            } else if lower && upper {
                Some("the reward address mixes upper and lower case".to_string())
            } else if addr_lc != ADDRESS_VALID.trim() && addr_lc != ADDRESS_VALID2.trim() {
                Some("the reward address is not a complete z0 mainnet address (mainnet addresses start with z01 and have 2873 characters with a valid checksum — copy it again from your wallet's Receive page)".to_string())
            } else if !site.is_empty() && (!site.starts_with("https://") || site.len() <= "https://".len()) {
                Some("pool site must start with https:// — http:// is not accepted because the pool configuration and your reward address would be sent in clear text".to_string())
            } else {
                None
            };
            match err {
                Some(e) => {
                    st.lock().unwrap().actions.push("miner_config:rejected".into());
                    respond(&mut s, "200 OK", "application/json", &format!("{{\"error\":{}}}", jstr(&e)));
                }
                None => {
                    // The stored config carries the canonical lower-case address.
                    let stored = if addr != addr_lc { body.replace(&addr, &addr_lc) } else { body.clone() };
                    {
                        let mut g = st.lock().unwrap();
                        g.miner_cfg = stored.clone();
                        if g.miner_on && g.miner_paused.is_none() {
                            g.miner_saved = Some(stored.clone());
                        }
                        g.actions.push("miner_config".into());
                    }
                    respond(&mut s, "200 OK", "application/json", &format!("{{\"ok\":true,\"config\":{}}}", if stored.trim().is_empty() { "{}" } else { &stored }));
                }
            }
        }
        ("GET", "/api/onboarding") => {
            let g = st.lock().unwrap();
            let j = if g.wizard { "{\"done\":false}" } else { "{\"done\":true,\"profile\":\"node-voter\",\"at\":1798456074}" };
            respond(&mut s, "200 OK", "application/json", j);
        }
        ("POST", "/api/onboarding") => {
            let profile = jstr_field(&body, "profile").unwrap_or_else(|| "node-voter".into());
            let mut g = st.lock().unwrap();
            g.wizard = false;
            g.actions.push(format!("onboarding:{profile}"));
            respond(&mut s, "200 OK", "application/json", &format!("{{\"done\":true,\"profile\":{},\"at\":{}}}", jstr(&profile), now()));
        }
        ("POST", "/api/onboarding/reset") => {
            st.lock().unwrap().actions.push("onboarding:reset".into());
            respond(&mut s, "200 OK", "application/json", "{\"ok\":true}");
        }
        ("POST", "/api/storage/saver") => {
            // rc11: permanent ON/OFF switch. Mirrors the real dashboard: ON → Activation pending
            // (the saved profile is applied by a graceful restart), OFF → Disabled (user decision).
            match jbool_field(&body, "enabled") {
                None => respond(&mut s, "400 Bad Request", "application/json", "{\"error\":\"enabled must be true or false\"}"),
                Some(en) => {
                    let mut g = st.lock().unwrap();
                    g.saver = Some(if en { "pending".into() } else { "disabled-user".into() });
                    g.actions.push(format!("storage_saver:{}", if en { "on" } else { "off" }));
                    let out = format!(
                        "{{\"ok\":true,\"enabled\":{},\"storage_saver\":{}}}",
                        en,
                        saver_fixture_json(g.saver.as_deref().unwrap_or("disabled"))
                    );
                    drop(g);
                    respond(&mut s, "200 OK", "application/json", &out);
                }
            }
        }
        ("POST", "/api/storage/profile") => {
            // v3.0.0 optional retention profile: one-day (2,880), seven-day Storage Saver
            // (20,160) or stock (40,320, checkpoint only). Records the action and mirrors the
            // resulting Saver state (pending for a profile, disabled-user for stock).
            let prof = jstr_field(&body, "profile").unwrap_or_default();
            match prof.as_str() {
                "one-day" | "seven-day" | "stock" => {
                    let mut g = st.lock().unwrap();
                    g.saver = Some(match prof.as_str() {
                        "stock" => "disabled-user".into(),
                        _ => "pending".into(),
                    });
                    g.actions.push(format!("storage_profile:{prof}"));
                    let out = format!(
                        "{{\"ok\":true,\"profile\":{},\"storage_saver\":{}}}",
                        jstr(&prof),
                        saver_fixture_json(g.saver.as_deref().unwrap_or("disabled"))
                    );
                    drop(g);
                    respond(&mut s, "200 OK", "application/json", &out);
                }
                _ => respond(&mut s, "400 Bad Request", "application/json", "{\"error\":\"profile must be one-day, seven-day or stock\"}"),
            }
        }
        ("POST", "/api/control") => {
            let action = jstr_field(&body, "action").unwrap_or_default();
            st.lock().unwrap().actions.push(format!("control:{action}"));
            respond(&mut s, "200 OK", "application/json", &format!("{{\"ok\":true,\"action\":{}}}", jstr(&action)));
        }
        ("POST", "/api/auth/fresh") => {
            let pass = jstr_field(&body, "passphrase").unwrap_or_default();
            let mut g = st.lock().unwrap();
            if !g.w.unlocked {
                respond(&mut s, "200 OK", "application/json", "{\"error\":\"wallet is locked: unlock it first\"}");
            } else if pass == "wrongpass" || pass.len() < 8 {
                g.actions.push("auth:wrong".into());
                respond(&mut s, "200 OK", "application/json", "{\"error\":\"passphrase is incorrect\"}");
            } else {
                g.actions.push("auth:fresh".into());
                g.w.fresh = 120;
                respond(&mut s, "200 OK", "application/json", "{\"ok\":true,\"seconds\":120}");
            }
        }
        ("POST", "/api/wallet/unlock") => {
            let mut g = st.lock().unwrap();
            if g.w.mode == "voting-only" {
                respond(&mut s, "200 OK", "application/json", "{\"error\":\"wallet mode is voting-only\"}");
                return;
            }
            let pass = jstr_field(&body, "passphrase").unwrap_or_default();
            if pass == "wrongpass" {
                g.actions.push("unlock:wrong".into());
                respond(&mut s, "200 OK", "application/json", "{\"error\":\"passphrase is incorrect\"}");
                return;
            }
            g.w.unlocked = true;
            g.w.rpc = true;
            g.w.staking_locked = false;
            g.w.fresh = 120;
            g.actions.push("unlock".into());
            respond(&mut s, "200 OK", "application/json", "{\"ok\":true,\"unlocked\":true}");
        }
        ("POST", "/api/wallet/lock") => {
            let mut g = st.lock().unwrap();
            g.w.unlocked = false;
            g.w.rpc = false;
            g.w.fresh = 0;
            g.daemon_starting = false;
            g.w.staking_locked = g.w.daemon;
            let d = g.w.daemon;
            g.actions.push("lock".into());
            respond(&mut s, "200 OK", "application/json", &format!("{{\"ok\":true,\"unlocked\":false,\"daemon_running\":{d}}}"));
        }
        ("POST", "/api/wallet/daemon") => {
            let action = jstr_field(&body, "action").unwrap_or_default();
            let consent = jbool_field(&body, "consent").unwrap_or(false);
            let mut g = st.lock().unwrap();
            if action == "stop" {
                g.w.daemon = false;
                g.w.staking_locked = false;
                g.actions.push("daemon:stop".into());
                respond(&mut s, "200 OK", "application/json", "{\"ok\":true,\"daemon_running\":false}");
            } else if action == "start" {
                if g.restore_pending {
                    respond(&mut s, "200 OK", "application/json", "{\"error\":\"this installation was restored from a backup: signing is locked until you confirm the previous device is retired (Settings → Backup & recovery)\"}");
                } else if !consent {
                    respond(&mut s, "200 OK", "application/json", "{\"error\":\"starting automatic attestations needs explicit consent (consent:true): the daemon signs attestations for your bonds while it runs\"}");
                } else if !g.w.unlocked {
                    respond(&mut s, "200 OK", "application/json", "{\"error\":\"wallet is locked: unlock it first\"}");
                } else if g.w.fresh == 0 {
                    g.actions.push("reauth_required".into());
                    respond(&mut s, "200 OK", "application/json", "{\"error\":\"reauth required: confirm your wallet passphrase to continue\"}");
                } else if g.w.mode != "full" {
                    respond(&mut s, "200 OK", "application/json", "{\"error\":\"automatic attestations need wallet mode full\"}");
                } else {
                    g.w.daemon = true;
                    g.w.unlocked = false;
                    g.w.rpc = false;
                    g.w.staking_locked = true;
                    g.w.fresh = 0;
                    g.actions.push("daemon:start".into());
                    respond(&mut s, "200 OK", "application/json", "{\"ok\":true,\"daemon_running\":true,\"spending_locked\":true}");
                }
            } else {
                respond(&mut s, "200 OK", "application/json", "{\"error\":\"unknown daemon action\"}");
            }
        }
        ("POST", "/api/wallet/vote-journal/status") => {
            let mut g = st.lock().unwrap();
            g.actions.push("vj:status".into());
            let nowu = now();
            let w = if !g.vj_wallet.is_empty() {
                let m = g.vj_wallet.clone();
                vj_probe_json("wallet", &m, g.vj_at, nowu, g.vj_leak)
            } else {
                "null".into()
            };
            let v = if !g.vj_voter.is_empty() {
                let m = g.vj_voter.clone();
                vj_probe_json("voter", &m, g.vj_at, nowu, g.vj_leak)
            } else {
                "null".into()
            };
            let b = vj_backup_json(&g, nowu);
            drop(g);
            respond(&mut s, "200 OK", "application/json", &format!("{{\"ok\":true,\"wallet\":{w},\"voter\":{v},\"backup\":{b}}}"));
        }
        ("POST", "/api/wallet/vote-journal/prepare") => {
            let kind = jstr_field(&body, "kind").unwrap_or_default();
            let kind = if kind == "voter" { "voter" } else { "wallet" };
            let mut g = st.lock().unwrap();
            g.actions.push(format!("vj:prepare:{kind}"));
            let out = vj_prepare_response(&g, kind);
            drop(g);
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/api/wallet/vote-journal/recover") => {
            let kind = jstr_field(&body, "kind").unwrap_or_default();
            let kind = if kind == "voter" { "voter" } else { "wallet" };
            let confirm = jbool_field(&body, "confirm").unwrap_or(false);
            let expect = jstr_field(&body, "expect_digest").unwrap_or_default();
            let mut g = st.lock().unwrap();
            g.actions.push(format!("vj:recover:{kind}"));
            g.actions.push(format!("vj:digest:{kind}:{expect}"));
            let out = if !confirm {
                format!(
                    "{{\"ok\":false,\"result\":{{\"v\":1,\"ok\":false,\"kind\":{},\"status\":\"blocked\",\"error\":{{\"code\":\"confirmation_required\",\"message\":\"synthetic\"}},\"details\":{{\"records\":null,\"floor\":null,\"phase\":null}}}},\"kind\":{}}}",
                    jstr(kind), jstr(kind)
                )
            } else {
                vj_recover_response(&mut g, kind)
            };
            drop(g);
            respond(&mut s, "200 OK", "application/json", &out);
        }
        ("POST", "/api/wallet/mode") => {
            let m = jstr_field(&body, "mode").unwrap_or_default();
            let mut g = st.lock().unwrap();
            g.w.mode = m.clone();
            g.w.unlocked = false;
            g.w.rpc = false;
            g.w.daemon = false;
            g.w.staking_locked = false;
            g.w.fresh = 0;
            g.daemon_starting = false;
            match m.as_str() {
                "voting-only" => {
                    g.w.exists = false;
                    g.w.pairing = false;
                    g.w.watch = false;
                }
                "external" => {
                    g.w.exists = false;
                    g.w.pairing = false;
                    g.w.watch = true;
                }
                _ => {
                    g.w.watch = false;
                }
            }
            g.actions.push(format!("mode:{m}"));
            respond(&mut s, "200 OK", "application/json", &format!("{{\"ok\":true,\"mode\":{}}}", jstr(&m)));
        }
        ("POST", "/api/wallet/rpc") => {
            let mut g = st.lock().unwrap();
            let method = jstr_field(&body, "method").unwrap_or_default();
            g.actions.push(format!("rpc:{method}"));
            if g.rpc_fail {
                // WP1: simulate an unanswered / failing wallet RPC (the action is still recorded).
                drop(g);
                respond(&mut s, "200 OK", "application/json", "{\"error\":\"wallet RPC did not answer\"}");
                return;
            }
            if g.rpc_locked {
                // WP1: the wallet auto-locked after the last status: RPC says locked, status still unlocked.
                drop(g);
                respond(&mut s, "200 OK", "application/json", "{\"error\":\"wallet is locked\"}");
                return;
            }
            if !g.w.unlocked {
                respond(&mut s, "200 OK", "application/json", "{\"error\":\"wallet is locked\"}");
                return;
            }
            if matches!(method.as_str(), "transfer" | "transfer_many" | "consolidate" | "claim_rewards" | "register_address" | "register_addresses") && g.w.fresh == 0 {
                drop(g);
                respond(&mut s, "200 OK", "application/json", "{\"error\":\"reauth required: confirm your wallet passphrase to continue\"}");
                return;
            }
            let resp: String = match method.as_str() {
                "get_height" => format!("{{\"result\":{{\"height\":47611,\"finalized_height\":0,\"synced_unix\":{},\"sync_error\":null}}}}", now().saturating_sub(5)),
                "get_balance" => W_BALANCE.to_string(),
                "get_address" => W_ADDRESS.to_string(),
                "list_addresses" => W_ADDRESSES.to_string(),
                "get_transfers" => W_TRANSFERS.to_string(),
                "get_reward_account" => W_REWARD.to_string(),
                "new_address" => "{\"result\":{\"index\":1,\"address\":\"z01fixturenewsubaddress0000000000000000000000000000000000000000000\",\"label\":\"sub\"}}".into(),
                "claim_rewards" => "{\"result\":{\"requested\":false,\"claimable\":0,\"status\":\"no claimable credits (fixture)\"}}".into(),
                _ => "{\"result\":null}".into(),
            };
            drop(g);
            respond(&mut s, "200 OK", "application/json", &resp);
        }
        ("POST", "/api/node/rpc") => {
            let method = jstr_field(&body, "method").unwrap_or_default();
            let resp: String = match method.as_str() {
                "getstakinginfo" => N_STAKING.to_string(),
                "getfinality" => N_FINALITY.to_string(),
                "getvotekeys" => N_VOTEKEYS.to_string(),
                "getinfo" => "{\"result\":{\"height\":47611,\"network\":\"z0-main\",\"version\":\"2.0.0\",\"block_target_seconds\":30,\"genesis_time\":1797035400,\"peers\":{\"count\":2}}}".into(),
                _ => "{\"result\":{}}".into(),
            };
            respond(&mut s, "200 OK", "application/json", &resp);
        }
        ("POST", "/api/qr") => {
            let text = jstr_field(&body, "text").unwrap_or_default();
            let svg = qr_svg(&text);
            respond(&mut s, "200 OK", "application/json", &format!("{{\"svg\":{}}}", jstr(&svg)));
        }
        ("POST", "/api/settings/lock_minutes") => {
            let v = jnum_field(&body, "minutes").unwrap_or(15.0).min(240.0);
            {
                let mut g = st.lock().unwrap();
                g.lock_minutes = v;
                g.actions.push(format!("lock_minutes:{}", v as u64));
            }
            respond(&mut s, "200 OK", "application/json", &format!("{{\"ok\":true,\"minutes\":{}}}", v as u64));
        }
        ("POST", "/api/wallet/cmd") => {
            let cmd = jstr_field(&body, "cmd").unwrap_or_default();
            // Mirrors the dashboard bridge: `dry` only exists for the CLI commands with a real
            // `--dry-run` mode; a preview requested for ANY other command (including voter-code,
            // create, create-watch, restore and staking-daemon) is refused before anything runs.
            let requested = jbool_field(&body, "dry_run").unwrap_or(false);
            let cli_dry = matches!(cmd.as_str(), "send" | "stake" | "unstake" | "consolidate");
            if requested && !cli_dry {
                let e = format!("{cmd} has no dry-run preview; remove dry_run to run it for real");
                respond(&mut s, "200 OK", "application/json", &format!("{{\"error\":{}}}", jstr(&e)));
                return;
            }
            if cmd == "voter-code" {
                // F066: the pairing code honours the locked and fresh-auth states like the real
                // dashboard bridge (unlocked wallet, no running job, fresh passphrase window).
                let mut g = st.lock().unwrap();
                if !g.w.unlocked {
                    drop(g);
                    respond(&mut s, "200 OK", "application/json", "{\"error\":\"wallet is locked: unlock it first\"}");
                    return;
                }
                if g.w.fresh == 0 {
                    g.actions.push("reauth_required:voter-code".into());
                    drop(g);
                    respond(&mut s, "200 OK", "application/json", "{\"error\":\"reauth required: confirm your wallet passphrase to continue\"}");
                    return;
                }
                g.actions.push("cmd:voter-code".into());
                drop(g);
                respond(&mut s, "200 OK", "application/json", "{\"code\":\"z0voter-fixture-pairing-code-0123456789abcdef\"}");
                return;
            }
            let mut g = st.lock().unwrap();
            let dry = requested;
            // WP1 F14: a restored, not-yet-activated installation refuses the staking daemon
            // command itself (no daemon_starting window is opened, no job is created).
            if cmd == "staking-daemon" && g.restore_pending {
                drop(g);
                let e = "this installation was restored from a backup: signing is locked until you confirm the previous device is retired (Settings → Backup & recovery)";
                respond(&mut s, "200 OK", "application/json", &format!("{{\"error\":{}}}", jstr(e)));
                return;
            }
            let resume = jbool_field(&body, "resume").unwrap_or(false);
            let reconcile_existing = jbool_field(&body, "reconcile_existing").unwrap_or(false);
            let resume_existing = jbool_field(&body, "resume_existing").unwrap_or(false);
            // Value-moving commands (including consolidate) need a fresh passphrase confirmation
            // unless the job really runs with --dry-run.
            let sensitive = match cmd.as_str() {
                "send" | "stake" | "unstake" | "consolidate" => !dry,
                "withdraw" | "claim-rewards" | "backup" | "show-phrase" | "export-view-key" | "voter-pair-local" | "voter-pair" | "voter-unpair" | "voter-setup" | "voter-request" | "voter-import" => true,
                _ => false,
            };
            if sensitive && g.w.fresh == 0 {
                g.actions.push(format!("reauth_required:{cmd}"));
                respond(&mut s, "200 OK", "application/json", "{\"error\":\"reauth required: confirm your wallet passphrase to continue\"}");
                return;
            }
            // Stake rules mirror the dashboard bridge + the patched CLI: the queue-resolution
            // flags need resume and exclude each other; resume cannot be combined with a single
            // denomination; a new stake (amount OR denomination) is refused while the unfinished
            // stake queue is not empty; a resume without a queue is refused; and a queued entry
            // that matches a live bond already in the wallet (stakeambig) is refused until the
            // caller picks reconcile_existing or resume_existing.
            if cmd == "stake" {
                let denom = jstr_field(&body, "denomination").map(|d| !d.trim().is_empty()).unwrap_or(false);
                let amount = jstr_field(&body, "amount").map(|d| !d.trim().is_empty()).unwrap_or(false);
                let bad = if reconcile_existing && resume_existing {
                    Some("reconcile_existing and resume_existing cannot be used together".to_string())
                } else if (reconcile_existing || resume_existing) && !resume {
                    Some("reconcile_existing and resume_existing require resume".to_string())
                } else if resume && denom {
                    Some("resume applies to an amount stake, not a single denomination".to_string())
                } else if g.stake_queue && !resume {
                    Some(if denom {
                        "the stake queue still holds 1 bond(s) from an unfinished stake (1 x 100.00000000 Z0); resume them first with --resume (stake --resume). A single-denomination stake cannot be combined with resume; finish the queue first".to_string()
                    } else {
                        "the stake queue still holds 1 bond(s) from an unfinished stake (1 x 100.00000000 Z0); resume them first with --resume (stake --resume), or resume and add this stake together (stake --resume --amount X); queued bonds whose submitted bond is recovered from the registry are removed when you resume".to_string()
                    })
                } else if resume && !amount && !denom && !g.stake_queue {
                    Some("pass --amount or --denomination (no stake queue to resume)".to_string())
                } else if g.stake_queue && resume && g.stake_ambig && !reconcile_existing && !resume_existing {
                    Some("the wallet already holds bond(s) of a queued denomination: #0 100.00000000 Z0 (registered). If the interrupted stake created it, drop the stale queued entry with `stake --resume --reconcile-existing` (or `recover-bonds --reconcile-existing`); to create the queued bond(s) anyway, pass `stake --resume --resume-existing`.".to_string())
                } else {
                    None
                };
                if let Some(e) = bad {
                    respond(&mut s, "200 OK", "application/json", &format!("{{\"error\":{}}}", jstr(&e)));
                    return;
                }
            }
            let id = g.next_job;
            g.next_job += 1;
            if cmd == "stake" && resume {
                let how = if reconcile_existing { ":reconcile" } else if resume_existing { ":existing" } else { "" };
                g.actions.push(format!("cmd:stake:resume{how}{}", if dry { ":dry" } else { "" }));
                if !dry {
                    // The real resume creates (or drops) the queued entry; the ambiguous-bond
                    // fixture flag stays so the job's own output matches the resolution picked.
                    g.stake_queue = false;
                }
            } else {
                g.actions.push(format!("cmd:{cmd}{}", if dry { ":dry" } else { "" }));
            }
            g.jobs.insert(id, body.clone());
            respond(&mut s, "200 OK", "application/json", &format!("{{\"id\":{id}}}"));
        }
        ("GET", "/api/wallet/jobs") => {
            let g = st.lock().unwrap();
            let nowu = now();
            let mut items: Vec<String> = Vec::new();
            let mut ids: Vec<u64> = g.jobs.keys().copied().collect();
            ids.sort_unstable();
            let max_id = ids.last().copied().unwrap_or(0);
            for id in ids {
                let payload = g.jobs.get(&id).cloned().unwrap_or_default();
                let cmd = jstr_field(&payload, "cmd").unwrap_or_default();
                let running = g.slow_job && id == max_id;
                let (exit, ended) = if running { ("null".to_string(), 0) } else { ("0".to_string(), nowu) };
                items.push(format!(
                    "{{\"id\":{id},\"name\":{},\"running\":{running},\"exit\":{exit},\"started\":{},\"ended\":{ended},\"sensitive\":false,\"dry\":false}}",
                    jstr(&cmd),
                    nowu.saturating_sub(30)
                ));
            }
            drop(g);
            respond(&mut s, "200 OK", "application/json", &format!("{{\"jobs\":[{}]}}", items.join(",")));
        }
        ("POST", "/api/wallet/job") => {
            let id = jnum_field(&body, "id").unwrap_or(0.0) as u64;
            let mut g = st.lock().unwrap();
            let payload = g.jobs.get(&id).cloned().unwrap_or_else(|| "{\"cmd\":\"unknown\"}".into());
            let slow_state = if g.slow_job { "slow" } else { "fast" };
            g.actions.push(format!("job:{id}:{slow_state}"));
            if g.slow_job && g.jobs.contains_key(&id) {
                let n = *g.job_polls.entry(id).or_insert(0);
                if n < 100000 {
                    g.job_polls.insert(id, n + 1);
                    let cmd = jstr_field(&payload, "cmd").unwrap_or_default();
                    let dry = jbool_field(&payload, "dry_run").unwrap_or(false);
                    let nowu = now();
                    let (progress, stage, percent, bt, bc, bs, bb, started) = if n == 0 {
                        (
                            if cmd == "stake" {
                                "bond 1 of 4: preparing a note of exactly 100.00000000 Z0 (a payment to this wallet)\nbond 1 of 4: preparing a note of exactly 100.00000000 Z0 (a payment to this wallet)"
                            } else {
                                "synced to height 49960: 0 blocks scanned, 0 new notes, 0 blocks rewound"
                            },
                            if cmd == "stake" { "waiting_confirmations" } else { "preparing" },
                            "null",
                            if cmd == "stake" { "4" } else { "null" },
                            if cmd == "stake" { "1" } else { "null" },
                            if cmd == "stake" { "0" } else { "null" },
                            if cmd == "stake" { "8" } else { "null" },
                            if g.slow_started > 0 { g.slow_started } else { nowu.saturating_sub(40) },
                        )
                    } else {
                        (
                            if cmd == "stake" {
                                "bond 1 of 4: 100.00000000 Z0\n  proving... 1m30s (~42%)"
                            } else {
                                "proving with pa2-prover for payment suite 4 (keys match the node's pinned manifest)\n  proving... 1m30s (~42%)"
                            },
                            "proving",
                            "42",
                            if cmd == "stake" { "4" } else { "null" },
                            if cmd == "stake" { "1" } else { "null" },
                            if cmd == "stake" { "0" } else { "null" },
                            if cmd == "stake" { "8" } else { "null" },
                            if g.slow_started > 0 { g.slow_started } else { nowu.saturating_sub(40) },
                        )
                    };
                    let j = format!(
                        "{{\"id\":{id},\"name\":{},\"running\":true,\"exit\":null,\"started\":{started},\"ended\":0,\"sensitive\":false,\"dry\":{dry},\"out\":\"\",\"err\":\"\",\"progress\":{},\"stage\":{},\"percent\":{percent},\"bonds_total\":{bt},\"bond_current\":{bc},\"bonds_submitted\":{bs},\"bonds_before\":{bb}}}",
                        jstr(&cmd),
                        jstr(progress),
                        jstr(stage)
                    );
                    drop(g);
                    respond(&mut s, "200 OK", "application/json", &j);
                    return;
                }
            }
            let j = job_json(&payload, id, g.stake_queue, g.stake_ambig, g.bonds_empty);
            drop(g);
            respond(&mut s, "200 OK", "application/json", &j);
        }
        ("POST", "/__reset") => {
            let mut g = st.lock().unwrap();
            g.actions.clear();
            g.jobs.clear();
            g.slow_job = false;
            g.slow_started = 0;
            g.job_polls.clear();
            g.fake_busy = None;
            g.update_install.clear();
            g.fake_daemon_paused = false;
            g.rpc_fail = false;
            g.rpc_locked = false;
            g.daemon_starting = false;
            g.stake_queue = false;
            g.stake_ambig = false;
            g.restore_pending = false;
            g.vj_wallet.clear();
            g.vj_voter.clear();
            g.vj_backup.clear();
            g.vj_prepare.clear();
            g.vj_recover.clear();
            g.vj_last_error = false;
            g.vj_leak = false;
            g.vj_daemon.clear();
            g.vj_balance_fresh = false;
            g.vj_at = 0;
            respond(&mut s, "200 OK", "application/json", "{\"ok\":true}");
        }
        ("GET", "/__log") => {
            let g = st.lock().unwrap();
            let a: Vec<String> = g.actions.iter().map(|x| jstr(x)).collect();
            respond(&mut s, "200 OK", "application/json", &format!("{{\"actions\":[{}]}}", a.join(",")));
        }
        ("GET", "/__state") => {
            let mut g = st.lock().unwrap();
            if let Some(name) = q.get("set") {
                g.apply_state(name);
            }
            if let Some(h) = q.get("history") {
                g.history_empty = h == "empty";
            }
            if let Some(f) = q.get("fresh") {
                g.w.fresh = f.parse::<u64>().unwrap_or(0);
            }
            if let Some(l) = q.get("lock_minutes") {
                g.lock_minutes = l.parse::<f64>().unwrap_or(15.0);
            }
            if let Some(b) = q.get("busy") {
                g.fake_busy = b.parse::<u64>().ok().filter(|v| *v > 0);
                g.fake_busy_name = q.get("busyname").cloned().unwrap_or_else(|| "stake".into());
                g.fake_busy_stage = q.get("busystage").cloned().unwrap_or_else(|| "proving".into());
            }
            if let Some(p) = q.get("paused") {
                g.fake_daemon_paused = p == "1";
            }
            if let Some(wr) = q.get("wrpc") {
                g.rpc_fail = wr == "fail";
                g.rpc_locked = wr == "locked";
            }
            if let Some(stt) = q.get("starting") {
                g.daemon_starting = stt == "1";
            }
            if let Some(sv) = q.get("saver") {
                g.saver = if sv.is_empty() || sv == "base" { None } else { Some(sv.clone()) };
            }
            if let Some(r) = q.get("replay") {
                g.replay = r.parse::<u64>().ok().filter(|v| *v > 0 && *v < 100);
            }
            if let Some(sv) = q.get("sync") {
                g.sync = if sv.is_empty() || sv == "base" { None } else { Some(sv.clone()) };
            }
            if let Some(rk) = q.get("replaykind") {
                g.replay_kind = if rk.is_empty() || rk == "base" { None } else { Some(rk.clone()) };
            }
            if let Some(hp) = q.get("histprogress") {
                g.hist_progress = hp == "1";
            }
            if let Some(k) = q.get("keeper") {
                g.keeper = match k.as_str() { "unknown" => 1, "false" => 2, _ => 0 };
            }
            if let Some(c) = q.get("cpu") {
                g.cpu_source = match c.as_str() { "device" => "device", "none" => "null", _ => "z0d" };
            }
            if let Some(mp) = q.get("minerpaused") {
                g.miner_paused = match mp.as_str() {
                    "charging" => Some("charging"),
                    "thermal" => Some("thermal"),
                    "rate_limited" => Some("rate_limited"),
                    _ => None,
                };
            }
            // WP3 fixture flags (F004/F005/F035/F036/F088): see the St fields.
            if let Some(v) = q.get("minerwaiting") {
                g.miner_waiting = v == "1";
            }
            if let Some(v) = q.get("minerpending") {
                g.miner_pending = v == "1";
            }
            if let Some(v) = q.get("minerlastrun") {
                g.miner_lastrun = v == "1";
            }
            if let Some(v) = q.get("minerlow") {
                g.miner_low = v == "1";
            }
            if let Some(v) = q.get("minerhist") {
                g.miner_hist_mixed = v == "mixed";
            }
            if let Some(v) = q.get("bonds") {
                g.bonds_empty = v == "empty";
            }
            if let Some(v) = q.get("notel") {
                g.notel = v == "1";
            }
            if let Some(kh) = q.get("keeperhist") {
                g.keeper_hist = match kh.as_str() { "unknown" => "unknown", "down" => "down", _ => "" };
            }
            if let Some(hc) = q.get("histcpu") {
                g.hist_cpu = hc.parse::<u32>().ok();
            }
            if let Some(mg) = q.get("migration") {
                g.migration = match mg.as_str() {
                    "pending" => Some("pending"),
                    "blocked" => Some("blocked"),
                    "note" => Some("note"),
                    _ => None,
                };
            }
            if let Some(p) = q.get("phys") {
                g.phys = match p.as_str() { "tiny" => "tiny", "flat" => "flat", "small" => "small", _ => "" };
            }
            if let Some(p) = q.get("punch") {
                g.punch = match p.as_str() { "unknown" => 1, "false" => 2, _ => 0 };
            }
            if let Some(p) = q.get("phase") {
                g.phase = match p.as_str() {
                    "filling" => "filling",
                    "eligible" => "eligible",
                    "reclaiming" => "reclaiming",
                    "steady" => "steady",
                    "postfillcollect" => "postfillcollect",
                    "paused" => "paused",
                    "pruneerror" => "pruneerror",
                    "unsupported" => "unsupported",
                    "pending" => "pending",
                    "replaying" => "replaying",
                    "syncing" => "syncing",
                    "nodeoffline" => "nodeoffline",
                    "saver_enabled" | "warming" => "saver_enabled",
                    "insufficient" => "insufficient",
                    "truncated" => "truncated",
                    "stale" => "stale",
                    "norate" => "norate",
                    "reservefirst" => "reservefirst",
                    "reservefirstunknown" => "reservefirstunknown",
                    "cachesat" => "cachesat",
                    "projection" => "projection",
                    "archive" => "archive",
                    "checkpointbound" => "checkpointbound",
                    _ => "",
                };
            }
            if let Some(v) = q.get("stakequeue") {
                g.stake_queue = v == "1";
            }
            if let Some(v) = q.get("stakeambig") {
                g.stake_ambig = v == "1";
            }
            if let Some(v) = q.get("restorepending") {
                g.restore_pending = v == "1";
            }
            if let Some(u) = q.get("update") {
                g.update_mode = u.clone();
            }
            // WP4 F144/F142 fixtures: &install=failed|cancelled|pending|ok (app-update install
            // outcome banner) and &daemon=0|1 (staking daemon running for the install warning).
            if let Some(ins) = q.get("install") {
                g.update_install = match ins.as_str() {
                    "failed" | "cancelled" | "pending" | "ok" => ins.clone(),
                    _ => String::new(),
                };
            }
            if let Some(d) = q.get("daemon") {
                g.w.daemon = d == "1";
            }
            // v3.2.0 vote-journal recovery fixtures.
            if let Some(v) = q.get("vj") {
                g.vj_wallet.clear();
                g.vj_voter.clear();
                g.vj_at = 0;
                match v.as_str() {
                    "wallet" => g.vj_wallet = "recoverable".into(),
                    "voter" => g.vj_voter = "recoverable".into(),
                    "both" => {
                        g.vj_wallet = "recoverable".into();
                        g.vj_voter = "recoverable".into();
                    }
                    "damaged" => g.vj_wallet = "damaged".into(),
                    "voterdamaged" => g.vj_voter = "damaged".into(),
                    "ok" => {
                        g.vj_wallet = "ok".into();
                        g.vj_voter = "ok".into();
                    }
                    "resume" => g.vj_wallet = "resume".into(),
                    "unconfirmed" => g.vj_wallet = "unconfirmed".into(),
                    "inprogress" => g.vj_wallet = "in_progress".into(),
                    "done" => {
                        g.vj_wallet = "done".into();
                        g.vj_at = now();
                    }
                    "donefresh" => {
                        g.vj_wallet = "done".into();
                        g.vj_at = now();
                        g.vj_balance_fresh = true;
                    }
                    "voterdone" => {
                        g.vj_voter = "done".into();
                        g.vj_at = now();
                    }
                    _ => {}
                }
            }
            if let Some(v) = q.get("vjbackup") {
                g.vj_backup = match v.as_str() {
                    "missing" | "mismatch" | "votermismatch" | "votermissing" => v.clone(),
                    _ => String::new(),
                };
            }
            if let Some(v) = q.get("vjprep") {
                g.vj_prepare = match v.as_str() {
                    "blocked_identity" | "blocked_stale" | "blocked_archive" | "blocked_node" | "already" | "error" => v.clone(),
                    _ => String::new(),
                };
            }
            if let Some(v) = q.get("vjrec") {
                g.vj_recover = match v.as_str() {
                    "already" | "blocked_identity" | "blocked_stale" | "blocked_archive" | "blocked_untagged" | "blocked_backup" | "blocked_node" | "reauth" | "error" => v.clone(),
                    _ => String::new(),
                };
            }
            if let Some(v) = q.get("vjlast") {
                g.vj_last_error = v == "1";
            }
            if let Some(v) = q.get("vjleak") {
                g.vj_leak = v == "1";
            }
            if let Some(v) = q.get("vjdaemon") {
                g.vj_daemon = match v.as_str() {
                    "pending" | "attested" | "running" => v.clone(),
                    _ => String::new(),
                };
            }
            if let Some(v) = q.get("vjbal") {
                g.vj_balance_fresh = v == "fresh" || v == "1";
            }
            if let Some(sl) = q.get("slow") {
                g.slow_job = sl == "1";
                g.job_polls.clear();
                g.actions.push(format!("slow:{}", sl));
                if g.slow_job {
                    g.slow_started = now();
                }
            }
            // v3.2.0 additional-scope synthetic fixtures (&auto=..., &watch=..., &alerts=...,
            // &contract=1): see the St fields and the normal-mode /api routes below.
            if let Some(v) = q.get("auto") {
                g.auto = match v.as_str() {
                    "off" | "waiting" | "approval" | "pending" | "prep_paid" | "unknown" | "confirmed" | "failed" => v.clone(),
                    _ => String::new(),
                };
            }
            if let Some(v) = q.get("watch") {
                g.watch = match v.as_str() {
                    "off" | "live" | "locked" => v.clone(),
                    _ => String::new(),
                };
            }
            if let Some(v) = q.get("alerts") {
                g.alerts = match v.as_str() {
                    "off" | "on" | "blocked" => v.clone(),
                    _ => String::new(),
                };
            }
            if let Some(v) = q.get("contract") {
                g.contract = v == "1" || v == "true" || v == "on";
            }
            let out = format!("{{\"ok\":true,\"state\":{},\"history_empty\":{}}}", jstr(&g.w.mode), g.history_empty);
            drop(g);
            respond(&mut s, "200 OK", "application/json", &out);
        }
        _ => respond(&mut s, "404 Not Found", "text/plain", "not found (fixture)"),
    }
}

fn compose_ui() -> String {
    UI_HTML
        .replace("/*__Z0_CSS__*/", UI_CSS)
        .replace("<!--__Z0_ICONS__-->", UI_ICONS)
        .replace("/*__Z0_WALLET_EYE_JS__*/", UI_EYE)
        .replace("/*__Z0_JS__*/", UI_JS)
        .replace("__Z0_CSRF__", CSRF)
}

fn main() {
    let port: u16 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(18120);
    if acc_on() {
        let rd = acc_env("ACC_RUN_DIR").unwrap_or_else(|| "tests/acceptance/run".to_string());
        let abs = if std::path::Path::new(&rd).is_absolute() {
            rd
        } else {
            match std::env::current_dir() {
                Ok(c) => c.join(&rd).to_string_lossy().to_string(),
                Err(_) => rd,
            }
        };
        acc::set_run_dir(&abs);
        eprintln!("acceptance mode: run dir {}", acc::run_dir_path());
    }
    let ui = Arc::new(compose_ui());
    let st = Arc::new(Mutex::new(St::new()));
    let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind fixture server");
    eprintln!("fixture server: http://127.0.0.1:{port}/ (state: full)");
    for conn in listener.incoming().flatten() {
        let st = Arc::clone(&st);
        let ui = Arc::clone(&ui);
        std::thread::spawn(move || handle(&st, &ui, conn));
    }
}
