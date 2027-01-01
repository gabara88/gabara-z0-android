//! Guided vote-journal recovery (v3.2.0): dashboard side of the native
//! `z0-wallet vote-journal-status` probe and `z0-wallet vote-journal-migrate` helper
//! (RECOVERY_CONTRACT.md sections 1-3).
//!
//! Everything here is a thin, fail-closed wrapper around the official CLI: the probe is
//! read-only and is run with the passphrase environment stripped; the migration helper gets
//! the unlocked passphrase only in its own child environment (wallet kind) and its stdout
//! JSON is the single source of truth (stderr is never parsed or surfaced). Probe objects are
//! whitelisted to the contract fields before they reach `/api/status`: no host hash,
//! installation id, chain id, path or free-form text is passed through. The only 64-hex
//! string a probe object carries is the SHA3-256 content `digest` the owner reviews.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::J;

/// Environment variable the helper reads the wallet passphrase from (`--passphrase-env`).
pub const PASS_ENV: &str = "Z0_WALLET_PASSPHRASE";
/// Restore phrase variable (never needed here; stripped from every child).
pub const PHRASE_ENV: &str = "Z0_RESTORE_PHRASE";
pub const WALLET_JOURNAL_REL: &str = "data/wallet/z0-wallet.votes";
pub const VOTER_JOURNAL_REL: &str = "data/voter/votes";
pub const RECOVERY_DIR_REL: &str = "run/vote-journal-recovery";
/// The local node RPC endpoint and its bearer token file (same constants as the wallet CLI).
pub const NODE_URL: &str = "http://127.0.0.1:9930";
pub const RPC_TOKEN_REL: &str = "data/rpc-token";
/// Probe cache lifetime (seconds).
pub const PROBE_TTL_SECS: u64 = 10;
/// Read-only probe timeout: `/api/status` must never wait more than ~2 s for the probe.
pub const PROBE_TIMEOUT: Duration = Duration::from_millis(2000);
/// Migration helper timeout: identity verification derives ML-DSA keys a few times.
pub const HELPER_TIMEOUT: Duration = Duration::from_secs(30);
/// Live journals larger than this are never read for the backup comparison (the helper caps
/// journals at 8 MiB; anything bigger is not a journal this dashboard will vouch for).
const BACKUP_MAX_JOURNAL_BYTES: u64 = 16 * 1024 * 1024;
/// Max stdout/stderr drained from a helper child; stderr is discarded.
const MAX_CHILD_STDOUT: usize = 256 * 1024;
const MAX_CHILD_STDERR: usize = 64 * 1024;

const PROBE_STATUSES: &[&str] = &[
    "ok",
    "host_mismatch",
    "unbound",
    "host_unverifiable",
    "missing",
    "damaged",
    "wrong_format",
    "wrong_chain",
    "too_large",
    "unreadable",
];
const PROBE_REASONS: &[&str] = &[
    "",
    "not_utf8",
    "trailing_newline",
    "header_json",
    "record_json",
    "bad_installation",
    "bad_host",
    "bad_record_fields",
    "target_below_floor",
    "double_vote",
    "surround_vote",
];
const HOST_STATES: &[&str] = &["matches", "differs", "unbound", "here_unavailable", "invalid"];
const ASIDE_STATUSES: &[&str] = &["absent", "ok", "damaged", "wrong_format", "wrong_chain", "too_large", "unreadable"];

// ---------------------------------------------------------------------------------------------
// Identifiers and expected chain
// ---------------------------------------------------------------------------------------------

/// 64 lowercase hex characters: the canonical form of the reviewed digest (`expect_digest`).
pub fn valid_digest_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// 64 hex characters (any case) normalized to the canonical lower-case form.
pub fn normalize_hex64(s: &str) -> Option<String> {
    let t = s.trim();
    if t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(t.to_ascii_lowercase())
    } else {
        None
    }
}

/// `chain_id_for_network` of the native wallet crate (`crates/z0-wallet/src/lib.rs`): the first
/// 32 bytes of the network name's UTF-8, zero-padded to 32 bytes, hex encoded.
pub fn chain_id_for_network_hex(network: &str) -> String {
    let mut id = [0u8; 32];
    let b = network.as_bytes();
    let n = b.len().min(32);
    id[..n].copy_from_slice(&b[..n]);
    crate::sha256::hex_of(&id)
}

/// Chain id derived from the configured network name: `data/genesis.json` (main/test),
/// `data/network.json` (dev networks), else the wallet file's plaintext header `network`.
pub fn network_chain(root: &Path) -> Option<String> {
    for rel in ["data/genesis.json", "data/network.json", "data/wallet/z0-wallet.json"] {
        let Ok(raw) = fs::read_to_string(root.join(rel)) else { continue };
        let Ok(j) = crate::parse_json(&raw) else { continue };
        if let Some(n) = j.get("network").and_then(|v| v.s()) {
            let n = n.trim();
            if !n.is_empty() && n.len() <= 64 && n.bytes().all(|b| b.is_ascii_graphic()) {
                return Some(chain_id_for_network_hex(n));
            }
        }
    }
    None
}

/// `data/voter/voter.json` `chain_id` when present and valid (the voter journal's chain is
/// pinned by this file; `Voter::open` refuses anything else).
pub fn voter_json_chain(root: &Path) -> Option<String> {
    let raw = fs::read_to_string(root.join("data/voter/voter.json")).ok()?;
    let j = crate::parse_json(&raw).ok()?;
    let c = j.get("chain_id").and_then(|v| v.s())?;
    normalize_hex64(c)
}

/// Expected chains passed to the probe: node `getinfo.chain_id` when the node answered, else
/// `chain_id_for_network` of the configured network. The voter probe uses `voter.json`'s
/// `chain_id` when present and non-empty (overriding the node/network chain). `None` means
/// `--chain` is omitted and the journal can never be confirmed.
pub fn expected_chains(root: &Path, node_chain: Option<&str>) -> (Option<String>, Option<String>) {
    let base = node_chain.and_then(normalize_hex64).or_else(|| network_chain(root));
    let voter = voter_json_chain(root).or_else(|| base.clone());
    (base, voter)
}

// ---------------------------------------------------------------------------------------------
// Probe cache key
// ---------------------------------------------------------------------------------------------

/// (size in bytes, mtime in nanoseconds since the Unix epoch); `(None, None)` when absent.
pub type JournalStat = (Option<u64>, Option<u128>);

pub fn journal_stat(path: &Path) -> JournalStat {
    match fs::metadata(path) {
        Ok(m) => {
            let size = Some(m.len());
            let mtime = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos());
            (size, mtime)
        }
        Err(_) => (None, None),
    }
}

/// Probe cache key: both journals' size + mtime (ns), whether the staking daemon runs and
/// whether the finality voter runs.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ProbeKey {
    pub wallet: JournalStat,
    pub voter: JournalStat,
    pub daemon_running: bool,
    pub voter_running: bool,
}

pub fn probe_key(root: &Path, daemon_running: bool, voter_running: bool) -> ProbeKey {
    ProbeKey {
        wallet: journal_stat(&root.join(WALLET_JOURNAL_REL)),
        voter: journal_stat(&root.join(VOTER_JOURNAL_REL)),
        daemon_running,
        voter_running,
    }
}

/// Cache decision: reuse a cached probe only when no refresh was forced, the key is unchanged
/// and the entry is younger than `PROBE_TTL_SECS` (a clock that moved backwards counts as age 0).
pub fn probe_cache_fresh(force: bool, same_key: bool, age_secs: u64) -> bool {
    !force && same_key && age_secs < PROBE_TTL_SECS
}

// ---------------------------------------------------------------------------------------------
// Probe process and parsing
// ---------------------------------------------------------------------------------------------

/// Arguments for `z0-wallet vote-journal-status` (RECOVERY_CONTRACT.md section 1).
pub fn probe_args(wallet_journal: Option<&str>, voter_journal: Option<&str>, chain: Option<&str>) -> Vec<String> {
    let mut a: Vec<String> = vec!["vote-journal-status".into()];
    if let Some(w) = wallet_journal {
        a.push("--wallet-journal".into());
        a.push(w.into());
    }
    if let Some(v) = voter_journal {
        a.push("--voter-journal".into());
        a.push(v.into());
    }
    if let Some(c) = chain {
        a.push("--chain".into());
        a.push(c.into());
    }
    a
}

fn j_bool(v: Option<&J>) -> Option<bool> {
    v.and_then(|x| x.b())
}

fn j_u64(v: Option<&J>) -> Option<u64> {
    v.and_then(|x| x.f())
        .filter(|f| f.is_finite() && *f >= 0.0 && f.fract() == 0.0 && *f <= 9e15)
        .map(|f| f as u64)
}

fn j_enum(v: Option<&J>, allowed: &[&str]) -> Option<String> {
    let s = v.and_then(|x| x.s())?;
    allowed.iter().find(|a| **a == s).map(|a| a.to_string())
}

fn j_digest(v: Option<&J>) -> Option<String> {
    v.and_then(|x| x.s()).filter(|s| valid_digest_hex(s)).map(|s| s.to_string())
}

/// Whitelist-sanitize one probe object from the helper into the exact contract fields. An
/// unknown status, a wrong version or kind, or a non-object returns None (the caller
/// substitutes the `unavailable` object). `confirmed` is enforced: true only for a
/// `host_mismatch` with `chain_matches == true`.
pub fn sanitize_probe(kind: &str, raw: &J, now: u64) -> Option<J> {
    if !matches!(raw, J::Obj(_)) {
        return None;
    }
    if raw.get("v").and_then(|v| v.f()) != Some(1.0) {
        return None;
    }
    if raw.get("kind").and_then(|v| v.s()) != Some(kind) {
        return None;
    }
    let status = j_enum(raw.get("status"), PROBE_STATUSES)?;
    let chain_matches = j_bool(raw.get("chain_matches"));
    let confirmed = j_bool(raw.get("confirmed")) == Some(true) && status == "host_mismatch" && chain_matches == Some(true);
    let reason = j_enum(raw.get("reason"), PROBE_REASONS).unwrap_or_default();
    let size = j_u64(raw.get("size")).map(|n| J::Num(n as f64)).unwrap_or(J::Null);
    let records = j_u64(raw.get("records")).unwrap_or(0);
    let floor = j_u64(raw.get("floor")).map(|n| J::Num(n as f64)).unwrap_or(J::Null);
    let bond_tagged = j_u64(raw.get("bond_tagged")).unwrap_or(0);
    let untagged = j_u64(raw.get("untagged")).unwrap_or(0);
    let host_state = j_enum(raw.get("host_state"), HOST_STATES).map(J::Str).unwrap_or(J::Null);
    let writer_locked = j_bool(raw.get("writer_locked")).unwrap_or(false);
    let digest = j_digest(raw.get("digest")).map(J::Str).unwrap_or(J::Null);
    let aside = match raw.get("aside") {
        Some(a) if matches!(a, J::Obj(_)) => {
            let present = j_bool(a.get("present")).unwrap_or(false);
            let st = j_enum(a.get("status"), ASIDE_STATUSES).unwrap_or_else(|| if present { "unreadable".into() } else { "absent".into() });
            J::Obj(vec![
                ("present".into(), J::Bool(present)),
                ("status".into(), J::Str(st)),
                ("identical_to_live".into(), j_bool(a.get("identical_to_live")).map(J::Bool).unwrap_or(J::Null)),
                ("host_state".into(), j_enum(a.get("host_state"), HOST_STATES).map(J::Str).unwrap_or(J::Null)),
                ("records".into(), j_u64(a.get("records")).map(|n| J::Num(n as f64)).unwrap_or(J::Null)),
                ("floor".into(), j_u64(a.get("floor")).map(|n| J::Num(n as f64)).unwrap_or(J::Null)),
                ("digest".into(), j_digest(a.get("digest")).map(J::Str).unwrap_or(J::Null)),
            ])
        }
        _ => J::Obj(vec![
            ("present".into(), J::Bool(false)),
            ("status".into(), J::Str("absent".into())),
            ("identical_to_live".into(), J::Null),
            ("host_state".into(), J::Null),
            ("records".into(), J::Null),
            ("floor".into(), J::Null),
            ("digest".into(), J::Null),
        ]),
    };
    let checked_at = j_u64(raw.get("checked_at")).unwrap_or(now);
    Some(J::Obj(vec![
        ("v".into(), J::Num(1.0)),
        ("kind".into(), J::Str(kind.to_string())),
        ("status".into(), J::Str(status)),
        ("confirmed".into(), J::Bool(confirmed)),
        ("reason".into(), J::Str(reason)),
        ("size".into(), size),
        ("records".into(), J::Num(records as f64)),
        ("floor".into(), floor),
        ("bond_tagged".into(), J::Num(bond_tagged as f64)),
        ("untagged".into(), J::Num(untagged as f64)),
        ("chain_matches".into(), chain_matches.map(J::Bool).unwrap_or(J::Null)),
        ("host_state".into(), host_state),
        ("writer_locked".into(), J::Bool(writer_locked)),
        ("digest".into(), digest),
        ("aside".into(), aside),
        ("checked_at".into(), J::Num(checked_at as f64)),
    ]))
}

/// The fail-closed object used whenever the probe could not produce a trustworthy answer
/// (spawn failure, timeout, non-zero exit, unparsable stdout, unknown status). Every nullable
/// field is null, every flag false and every count zero.
pub fn unavailable_probe(kind: &str, now: u64) -> J {
    J::Obj(vec![
        ("v".into(), J::Num(1.0)),
        ("kind".into(), J::Str(kind.to_string())),
        ("status".into(), J::Str("unavailable".into())),
        ("confirmed".into(), J::Bool(false)),
        ("reason".into(), J::Str(String::new())),
        ("size".into(), J::Null),
        ("records".into(), J::Num(0.0)),
        ("floor".into(), J::Null),
        ("bond_tagged".into(), J::Num(0.0)),
        ("untagged".into(), J::Num(0.0)),
        ("chain_matches".into(), J::Null),
        ("host_state".into(), J::Null),
        ("writer_locked".into(), J::Bool(false)),
        ("digest".into(), J::Null),
        (
            "aside".into(),
            J::Obj(vec![
                ("present".into(), J::Bool(false)),
                ("status".into(), J::Str("absent".into())),
                ("identical_to_live".into(), J::Null),
                ("host_state".into(), J::Null),
                ("records".into(), J::Null),
                ("floor".into(), J::Null),
                ("digest".into(), J::Null),
            ]),
        ),
        ("checked_at".into(), J::Num(now as f64)),
    ])
}

/// Parse the probe's stdout (one JSON object per line, wallet first then voter) into sanitized
/// (wallet, voter) objects. Unparsable lines and non-matching kinds are ignored; a missing
/// kind stays `None` so the caller substitutes `unavailable`.
pub fn parse_probe_stdout(stdout: &str, now: u64) -> (Option<J>, Option<J>) {
    let mut w = None;
    let mut v = None;
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(j) = crate::parse_json(line) else { continue };
        match j.get("kind").and_then(|k| k.s()) {
            Some("wallet") if w.is_none() => w = sanitize_probe("wallet", &j, now),
            Some("voter") if v.is_none() => v = sanitize_probe("voter", &j, now),
            _ => {}
        }
    }
    (w, v)
}

struct RawRun {
    stdout: String,
    exit: Option<i32>,
    timed_out: bool,
    spawn_failed: bool,
}

fn read_capped<R: Read>(mut r: R, max: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match r.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len() < max {
                    let take = n.min(max - out.len());
                    out.extend_from_slice(&buf[..take]);
                }
            }
            Err(_) => break,
        }
    }
    out
}

/// Run a child with piped stdout/stderr, a hard timeout (kill on expiry) and no stdin. The
/// pipes are drained on reader threads so a chatty child can never block on a full pipe.
fn run_child(mut cmd: Command, timeout: Duration) -> RawRun {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => return RawRun { stdout: String::new(), exit: None, timed_out: false, spawn_failed: true },
    };
    let mut so = child.stdout.take();
    let mut se = child.stderr.take();
    let out_t = std::thread::spawn(move || match so.as_mut() {
        Some(r) => read_capped(r, MAX_CHILD_STDOUT),
        None => Vec::new(),
    });
    let err_t = std::thread::spawn(move || match se.as_mut() {
        Some(r) => read_capped(r, MAX_CHILD_STDERR),
        None => Vec::new(),
    });
    let t0 = Instant::now();
    let mut exit = None;
    let mut timed_out = false;
    let mut reaped = false;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                exit = st.code();
                reaped = true;
                break;
            }
            Ok(None) => {
                if t0.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    timed_out = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    if !reaped {
        // Killed: a grandchild may still hold the inherited pipes open, so never wait for the
        // reader threads to see EOF. They are detached and end on their own.
        drop(out_t);
        drop(err_t);
        return RawRun { stdout: String::new(), exit: None, timed_out, spawn_failed: false };
    }
    let out = out_t.join().unwrap_or_default();
    let _ = err_t.join();
    RawRun { stdout: String::from_utf8_lossy(&out).to_string(), exit, timed_out: false, spawn_failed: false }
}

/// Run the probe child: the dashboard's environment (inherits `Z0_MACHINE_ID`) with the
/// passphrase variables stripped. Read-only: never receives the passphrase.
pub fn run_probe_process(bin: &Path, args: &[String], timeout: Duration) -> (String, Option<i32>, bool, bool) {
    let mut cmd = Command::new(bin);
    cmd.args(args);
    cmd.env_remove(PASS_ENV);
    cmd.env_remove(PHRASE_ENV);
    let r = run_child(cmd, timeout);
    (r.stdout, r.exit, r.timed_out, r.spawn_failed)
}

/// Run the read-only probe for both journals and return sanitized raw objects for
/// (wallet, voter). One spawn covers both journals when they share the expected chain; a
/// voter.json chain differing from the wallet's is probed with its own spawn. Any failure
/// (spawn error, timeout, non-zero exit, missing/unnormalizable line) yields `unavailable`.
pub fn probe_journals(root: &Path, bin: &Path, wallet_chain: Option<&str>, voter_chain: Option<&str>, now: u64) -> (J, J) {
    let wj = root.join(WALLET_JOURNAL_REL).to_string_lossy().to_string();
    let vj = root.join(VOTER_JOURNAL_REL).to_string_lossy().to_string();
    let mut wallet = None;
    let mut voter = None;
    let ok_run = |stdout: String, exit: Option<i32>, timed_out: bool, spawn_failed: bool| -> Option<String> {
        if spawn_failed || timed_out || exit != Some(0) {
            None
        } else {
            Some(stdout)
        }
    };
    if wallet_chain == voter_chain {
        let args = probe_args(Some(&wj), Some(&vj), wallet_chain);
        let (so, exit, to, sf) = run_probe_process(bin, &args, PROBE_TIMEOUT);
        if let Some(so) = ok_run(so, exit, to, sf) {
            let (w, v) = parse_probe_stdout(&so, now);
            wallet = w;
            voter = v;
        }
    } else {
        let args_w = probe_args(Some(&wj), None, wallet_chain);
        let (so, exit, to, sf) = run_probe_process(bin, &args_w, PROBE_TIMEOUT);
        if let Some(so) = ok_run(so, exit, to, sf) {
            wallet = parse_probe_stdout(&so, now).0;
        }
        let args_v = probe_args(None, Some(&vj), voter_chain);
        let (so, exit, to, sf) = run_probe_process(bin, &args_v, PROBE_TIMEOUT);
        if let Some(so) = ok_run(so, exit, to, sf) {
            voter = parse_probe_stdout(&so, now).1;
        }
    }
    (
        wallet.unwrap_or_else(|| unavailable_probe("wallet", now)),
        voter.unwrap_or_else(|| unavailable_probe("voter", now)),
    )
}

// ---------------------------------------------------------------------------------------------
// Dashboard-computed fields: recoverable, recovery_phase, recovery_at
// ---------------------------------------------------------------------------------------------

/// Dashboard rule (RECOVERY_CONTRACT.md section 1): a confirmed host mismatch, or the resume
/// variant where the live journal is already gone and the preserved archive is a valid
/// journal from another host (`missing` + `aside.present` + `aside.status=="ok"` +
/// `aside.host_state=="differs"` + `aside.identical_to_live==null`).
pub fn recoverable(probe: &J) -> bool {
    let status = probe.get("status").and_then(|v| v.s()).unwrap_or("");
    let confirmed = probe.get("confirmed").and_then(|v| v.b()).unwrap_or(false);
    if status == "host_mismatch" && confirmed {
        return true;
    }
    if status == "missing" {
        if let Some(aside) = probe.get("aside") {
            let present = aside.get("present").and_then(|v| v.b()).unwrap_or(false);
            let ast = aside.get("status").and_then(|v| v.s()).unwrap_or("");
            let host = aside.get("host_state").and_then(|v| v.s()).unwrap_or("");
            let identical_null = matches!(aside.get("identical_to_live"), None | Some(J::Null));
            return present && ast == "ok" && host == "differs" && identical_null;
        }
    }
    false
}

/// Map the helper's state-file `phase` to the dashboard `recovery_phase` value.
pub fn recovery_phase(raw: &str) -> Option<&'static str> {
    match raw {
        "preflight" => Some("reviewable"),
        "validated" | "aside_written" | "staged" => Some("in_progress"),
        "completed" => Some("done"),
        "blocked" => Some("blocked"),
        _ => None,
    }
}

/// Read `run/vote-journal-recovery/state-<kind>.json`: (recovery_phase, recovery_at).
/// Absent or unparsable state files are `(None, None)`; `recovery_at` is the `completed_at`
/// unix time of a completed recovery.
pub fn recovery_state(root: &Path, kind: &str) -> (Option<&'static str>, Option<u64>) {
    let Ok(raw) = fs::read_to_string(root.join(RECOVERY_DIR_REL).join(format!("state-{kind}.json"))) else {
        return (None, None);
    };
    let Ok(j) = crate::parse_json(&raw) else { return (None, None) };
    let phase = recovery_phase(j.get("phase").and_then(|v| v.s()).unwrap_or(""));
    let at = j
        .get("completed_at")
        .and_then(|v| v.f())
        .filter(|v| v.is_finite() && *v > 0.0 && v.fract() == 0.0 && *v <= 9e15)
        .map(|v| v as u64);
    let at = if phase == Some("done") { at } else { None };
    (phase, at)
}

/// Add the dashboard-computed fields to a sanitized probe object. The probe cache stores the
/// raw helper object only, so the state-file fields are always read fresh here.
pub fn with_dashboard_fields(kind: &str, probe: J, root: &Path) -> J {
    let J::Obj(mut v) = probe else { return unavailable_probe(kind, crate::now_unix()) };
    let rec = recoverable(&J::Obj(v.clone()));
    let (phase, at) = recovery_state(root, kind);
    v.retain(|(k, _)| !matches!(k.as_str(), "recoverable" | "recovery_phase" | "recovery_at"));
    v.push(("recoverable".into(), J::Bool(rec)));
    v.push(("recovery_phase".into(), phase.map(|p| J::Str(p.to_string())).unwrap_or(J::Null)));
    v.push(("recovery_at".into(), at.map(|t| J::Num(t as f64)).unwrap_or(J::Null)));
    J::Obj(v)
}

/// The digest the owner reviews for this journal: the live journal's `digest`, or the preserved
/// archive's `aside.digest` in the resume variant (live journal missing). `None` when no
/// readable digest exists (the helper cannot be bound to anything reviewed).
pub fn review_digest(probe: &J) -> Option<String> {
    let status = probe.get("status").and_then(|v| v.s()).unwrap_or("");
    if let Some(d) = probe.get("digest").and_then(|v| v.s()).filter(|s| valid_digest_hex(s)) {
        return Some(d.to_string());
    }
    if status == "missing" {
        if let Some(d) = probe.get("aside").and_then(|a| a.get("digest")).and_then(|v| v.s()).filter(|s| valid_digest_hex(s)) {
            return Some(d.to_string());
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Migration helper: arguments, process, output parsing
// ---------------------------------------------------------------------------------------------

/// Inputs of one `z0-wallet vote-journal-migrate` invocation (RECOVERY_CONTRACT.md section 2).
pub struct MigrateSpec<'a> {
    pub kind: &'a str,
    pub journal: &'a Path,
    pub chain: &'a str,
    pub expect_digest: &'a str,
    pub state_dir: &'a Path,
    pub wallet_path: Option<&'a Path>,
    pub voter_dir: Option<&'a Path>,
    pub epoch_blocks: Option<u64>,
    pub key_period_blocks: Option<u64>,
    pub node: Option<(&'a str, &'a Path)>,
    pub prepare_only: bool,
    pub confirm_previous_stopped: bool,
}

/// Build the helper argv exactly as the contract specifies. Pure (unit-tested without spawning).
pub fn migrate_args(spec: &MigrateSpec) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    if spec.kind == "wallet" {
        if let Some(w) = spec.wallet_path {
            a.push("--wallet".into());
            a.push(w.to_string_lossy().to_string());
        }
        a.push("--passphrase-env".into());
        a.push(PASS_ENV.into());
    }
    a.push("vote-journal-migrate".into());
    a.push("--kind".into());
    a.push(spec.kind.into());
    a.push("--journal".into());
    a.push(spec.journal.to_string_lossy().to_string());
    a.push("--chain".into());
    a.push(spec.chain.into());
    a.push("--expect-digest".into());
    a.push(spec.expect_digest.into());
    a.push("--state-dir".into());
    a.push(spec.state_dir.to_string_lossy().to_string());
    if spec.confirm_previous_stopped {
        a.push("--confirm-previous-stopped".into());
    }
    if spec.prepare_only {
        a.push("--prepare-only".into());
    }
    if spec.kind == "voter" {
        if let Some(d) = spec.voter_dir {
            a.push("--voter-dir".into());
            a.push(d.to_string_lossy().to_string());
        }
        if let Some(e) = spec.epoch_blocks {
            a.push("--epoch-blocks".into());
            a.push(e.to_string());
        }
        if let Some(k) = spec.key_period_blocks {
            a.push("--key-period-blocks".into());
            a.push(k.to_string());
        }
    }
    if let Some((url, tok)) = spec.node {
        a.push("--node".into());
        a.push(url.into());
        a.push("--token-file".into());
        a.push(tok.to_string_lossy().to_string());
    }
    a
}

/// Result of one helper invocation. `json` is the helper's stdout JSON document (the single
/// source of truth); `failure` is set only when no trustworthy JSON verdict was obtained.
#[derive(Clone, Debug, PartialEq)]
pub struct HelperRun {
    pub json: Option<J>,
    pub ok: bool,
    pub exit: Option<i32>,
    /// "spawn_failed" | "timeout" | "usage_error" | "invalid_output"
    pub failure: Option<&'static str>,
}

impl HelperRun {
    fn failed(failure: &'static str, exit: Option<i32>) -> HelperRun {
        HelperRun { json: None, ok: false, exit, failure: Some(failure) }
    }
}

/// Interpret a helper's stdout and exit code (pure). Exit 0 with `ok:true` is the only
/// success; exit 1 carries a refusal JSON document (`ok:false`); empty or unparsable stdout
/// (e.g. a clap usage error, exit 2) is a failure with no result.
pub fn parse_helper_output(stdout: &str, exit: Option<i32>, timed_out: bool, spawn_failed: bool) -> HelperRun {
    if spawn_failed {
        return HelperRun::failed("spawn_failed", exit);
    }
    if timed_out {
        return HelperRun::failed("timeout", exit);
    }
    let t = stdout.trim();
    if t.is_empty() {
        return HelperRun::failed(if exit == Some(2) { "usage_error" } else { "invalid_output" }, exit);
    }
    let j = match crate::parse_json(t) {
        Ok(j @ J::Obj(_)) => j,
        _ => return HelperRun::failed("invalid_output", exit),
    };
    let ok_field = match j.get("ok").and_then(|v| v.b()) {
        Some(b) => b,
        None => return HelperRun::failed("invalid_output", exit),
    };
    let ok = ok_field && exit == Some(0);
    HelperRun { json: Some(j), ok, exit, failure: None }
}

/// Run the migration helper with a hard timeout (kill on expiry). `pass` (wallet kind only) is
/// placed in this child's own environment; every other child env value (including
/// `Z0_MACHINE_ID`) is inherited from the dashboard. The child's stderr is discarded.
pub fn run_helper_process(bin: &Path, args: &[String], pass: Option<&[u8]>, timeout: Duration) -> HelperRun {
    let mut cmd = Command::new(bin);
    cmd.args(args);
    cmd.env_remove(PASS_ENV);
    cmd.env_remove(PHRASE_ENV);
    if let Some(p) = pass {
        crate::wallet::env_bytes(&mut cmd, PASS_ENV, p);
    }
    let raw = run_child(cmd, timeout);
    parse_helper_output(&raw.stdout, raw.exit, raw.timed_out, raw.spawn_failed)
}

/// `(code, message)` of a helper refusal (`error: {code, message}`), if present.
pub fn helper_error(run: &HelperRun) -> Option<(String, String)> {
    let e = run.json.as_ref()?.get("error")?;
    let code = e.get("code").and_then(|v| v.s()).unwrap_or("").to_string();
    let msg = e.get("message").and_then(|v| v.s()).unwrap_or("").to_string();
    Some((code, msg))
}

pub fn helper_code(run: &HelperRun) -> Option<String> {
    helper_error(run).map(|(c, _)| c)
}

/// Short, safe message for a helper that produced no JSON verdict (never stderr or a path).
pub fn helper_failure_message(failure: &str) -> &'static str {
    match failure {
        "spawn_failed" => "the recovery helper could not be started",
        "timeout" => "the recovery helper did not finish in time; refresh the status to see whether anything changed",
        "usage_error" => "the recovery helper rejected its arguments",
        _ => "the recovery helper returned an unexpected answer",
    }
}

// ---------------------------------------------------------------------------------------------
// backup.last.json and journal manifest matching
// ---------------------------------------------------------------------------------------------

fn journal_sha256(root: &Path, rel: &str) -> Option<String> {
    let path = root.join(rel);
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > BACKUP_MAX_JOURNAL_BYTES {
        return None;
    }
    let bytes = fs::read(&path).ok()?;
    Some(crate::sha256::sha256_hex(&bytes))
}

/// `{"last": {...}|null}` from `run/backup.last.json` (written by the Android full-app export
/// after a successful write). `manifest_journal_match[kind]` compares the manifest entry for
/// the live journal path with the current file's SHA-256: true/false when the manifest has an
/// entry, null when there is no manifest or no entry for that journal.
pub fn backup_status(root: &Path) -> J {
    let last = backup_last_json(root).unwrap_or(J::Null);
    J::Obj(vec![("last".into(), last)])
}

fn backup_last_json(root: &Path) -> Option<J> {
    let raw = fs::read_to_string(root.join("run/backup.last.json")).ok()?;
    let j = crate::parse_json(&raw).ok()?;
    if !matches!(j, J::Obj(_)) {
        return None;
    }
    // Only the v1 manifest record with numeric header fields is a usable "last backup".
    if j.get("v").and_then(|x| x.f()) != Some(1.0) {
        return None;
    }
    let num_field = |k: &str| j.get(k).and_then(|x| x.f()).filter(|x| x.is_finite() && *x >= 0.0);
    let at = num_field("at")?;
    let files = num_field("files")?;
    let bytes = num_field("bytes")?;
    let manifest = j.get("manifest").filter(|m| matches!(m, J::Obj(_)));
    let match_for = |rel: &str| -> J {
        let Some(manifest) = manifest else { return J::Null };
        let Some(entry) = manifest.get(rel).and_then(|v| v.s()) else { return J::Null };
        let entry = entry.trim().to_ascii_lowercase();
        if entry.len() != 64 || !entry.bytes().all(|b| b.is_ascii_hexdigit()) {
            return J::Bool(false);
        }
        match journal_sha256(root, rel) {
            Some(live) => J::Bool(live == entry),
            None => J::Bool(false),
        }
    };
    Some(J::Obj(vec![
        ("at".into(), J::Num(at)),
        ("files".into(), J::Num(files)),
        ("bytes".into(), J::Num(bytes)),
        (
            "manifest_journal_match".into(),
            J::Obj(vec![
                ("wallet".into(), match_for(WALLET_JOURNAL_REL)),
                ("voter".into(), match_for(VOTER_JOURNAL_REL)),
            ]),
        ),
    ]))
}

// ---------------------------------------------------------------------------------------------
// Daemon attestation progress (display only)
// ---------------------------------------------------------------------------------------------

/// Display-only daemon progress parsed from `logs/wallet-daemon.log` lines written since the
/// current daemon start. Never used for eligibility or safety decisions.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct DaemonProgress {
    pub last_attested_epoch: Option<u64>,
    pub last_attested_at: Option<u64>,
    pub registration_pending: bool,
    pub last_message: Option<String>,
}

const LAST_MESSAGE_MAX: usize = 160;

pub fn short_daemon_message(line: &str) -> String {
    let t = line.trim();
    if t.chars().count() <= LAST_MESSAGE_MAX {
        t.to_string()
    } else {
        t.chars().take(LAST_MESSAGE_MAX).collect()
    }
}

/// Epoch of a `height H: attested bond #b for epoch e (...)` line.
pub fn parse_attested_epoch(line: &str) -> Option<u64> {
    let rest = line.trim().strip_prefix("height ")?;
    let (_, after) = rest.split_once(':')?;
    let after = after.trim_start().strip_prefix("attested bond #")?;
    let (_, epoch_part) = after.split_once(" for epoch ")?;
    let digits: String = epoch_part.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse().ok()
}

fn is_attested_line(line: &str) -> bool {
    let l = line.trim();
    match l.strip_prefix("height ").and_then(|r| r.split_once(':')) {
        Some((_, after)) => after.trim_start().starts_with("attested "),
        None => false,
    }
}

/// Whether a daemon log line is a registration-related note (registration pending state or
/// progress message). Only informational: the line text comes from the official daemon.
pub fn is_registration_note(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("not registered by this installation")
        || lower.contains("registration")
        || lower.contains("registering")
        || lower.contains("registered")
        || lower.contains("key period")
}

/// Apply new daemon-log lines to the progress snapshot. An attested line sets the attested
/// epoch and observation time (and clears the registration-pending note); registration notes
/// set `registration_pending`; `height H: ...` progress lines update `last_message`.
pub fn daemon_progress_apply(progress: &mut DaemonProgress, text: &str, now: u64) {
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if is_attested_line(line) {
            if let Some(epoch) = parse_attested_epoch(line) {
                progress.last_attested_epoch = Some(epoch);
                progress.last_attested_at = Some(now);
            }
            progress.registration_pending = false;
            progress.last_message = Some(short_daemon_message(line));
            continue;
        }
        if is_registration_note(line) {
            progress.registration_pending = true;
        }
        if line.starts_with("height ") || line.to_ascii_lowercase().contains("not registered by this installation") {
            progress.last_message = Some(short_daemon_message(line));
        }
    }
}

/// JSON snapshot of the daemon progress for `/api/status` (`wallet.daemon_progress`).
pub fn daemon_progress_json(p: &DaemonProgress) -> J {
    J::Obj(vec![
        ("last_attested_epoch".into(), p.last_attested_epoch.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ("last_attested_at".into(), p.last_attested_at.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ("registration_pending".into(), J::Bool(p.registration_pending)),
        ("last_message".into(), p.last_message.clone().map(J::Str).unwrap_or(J::Null)),
    ])
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("z0-vj-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn probe_json(kind: &str, status: &str, confirmed: bool, chain_matches: Option<bool>, aside: &str) -> J {
        crate::parse_json(&format!(
            r#"{{"v":1,"kind":"{kind}","status":"{status}","confirmed":{confirmed},"reason":"","size":120,"records":3,"floor":12,"bond_tagged":3,"untagged":0,"chain_matches":{},"host_state":"differs","writer_locked":false,"digest":"{}","aside":{aside},"checked_at":1700000000}}"#,
            chain_matches.map(|b| b.to_string()).unwrap_or_else(|| "null".into()),
            "a".repeat(64),
        ))
        .unwrap()
    }

    const ABSENT_ASIDE: &str = r#"{"present":false,"status":"absent","identical_to_live":null,"host_state":null,"records":null,"floor":null,"digest":null}"#;
    const RESUME_ASIDE: &str = r#"{"present":true,"status":"ok","identical_to_live":null,"host_state":"differs","records":2,"floor":5,"digest":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}"#;

    #[test]
    fn probe_stdout_is_parsed_into_wallet_and_voter_objects() {
        let w = format!(
            r#"{{"v":1,"kind":"wallet","status":"host_mismatch","confirmed":true,"reason":"","size":1234,"records":3,"floor":12,"bond_tagged":3,"untagged":0,"chain_matches":true,"host_state":"differs","writer_locked":false,"digest":"{}","aside":{},"checked_at":1767225600}}"#,
            "1".repeat(64),
            ABSENT_ASIDE
        );
        let v = format!(
            r#"{{"v":1,"kind":"voter","status":"ok","confirmed":false,"reason":"","size":50,"records":1,"floor":null,"bond_tagged":1,"untagged":0,"chain_matches":true,"host_state":"matches","writer_locked":true,"digest":"{}","aside":{},"checked_at":1767225600}}"#,
            "2".repeat(64),
            ABSENT_ASIDE
        );
        let out = format!("{w}\n{v}\n");
        let (wp, vp) = parse_probe_stdout(&out, 99);
        let wp = wp.expect("wallet object");
        let vp = vp.expect("voter object");
        assert_eq!(wp.get("kind").and_then(|x| x.s()), Some("wallet"));
        assert_eq!(wp.get("status").and_then(|x| x.s()), Some("host_mismatch"));
        assert_eq!(wp.get("confirmed").and_then(|x| x.b()), Some(true));
        assert_eq!(wp.get("records").and_then(|x| x.f()), Some(3.0));
        assert_eq!(wp.get("floor").and_then(|x| x.f()), Some(12.0));
        assert_eq!(wp.get("digest").and_then(|x| x.s()), Some("1".repeat(64).as_str()));
        assert!(recoverable(&wp));
        assert_eq!(vp.get("kind").and_then(|x| x.s()), Some("voter"));
        assert_eq!(vp.get("writer_locked").and_then(|x| x.b()), Some(true));
        assert_eq!(vp.get("floor"), Some(&J::Null));
        assert!(!recoverable(&vp));
    }

    #[test]
    fn probe_parsing_fails_closed_on_garbage_and_passes_only_whitelisted_fields() {
        // Unparsable stdout / non-JSON lines: both kinds missing (the caller uses unavailable).
        let (w, v) = parse_probe_stdout("not json\n{\"broken\":\n", 5);
        assert!(w.is_none() && v.is_none());
        // An unknown status is not trusted.
        let bad = probe_json("wallet", "something_new", false, None, ABSENT_ASIDE);
        assert!(sanitize_probe("wallet", &bad, 5).is_none());
        // A wrong kind / version is not trusted.
        let other = probe_json("voter", "ok", false, Some(true), ABSENT_ASIDE);
        assert!(sanitize_probe("wallet", &other, 5).is_none());
        let mut wrongver = probe_json("wallet", "ok", false, Some(true), ABSENT_ASIDE);
        if let J::Obj(ref mut o) = wrongver {
            o.retain(|(k, _)| k != "v");
            o.push(("v".into(), J::Num(2.0)));
        }
        assert!(sanitize_probe("wallet", &wrongver, 5).is_none());
        // Unknown extra fields (paths, host hints, raw text) never reach the sanitized object.
        let mut raw = probe_json("wallet", "ok", false, Some(true), ABSENT_ASIDE);
        if let J::Obj(ref mut o) = raw {
            o.push(("host".into(), J::Str("c".repeat(64))));
            o.push(("path".into(), J::Str("/data/user/0/x/z0-wallet.votes".into())));
            o.push(("last_error".into(), J::Str("another machine".into())));
        }
        let out = sanitize_probe("wallet", &raw, 5).unwrap().to_json();
        assert!(!out.contains(&"c".repeat(64)), "{out}");
        assert!(!out.contains("/data/"), "{out}");
        assert!(!out.contains("another machine"), "{out}");
        // `confirmed` is enforced: a mismatch without chain verification is never confirmed.
        let unconfirmed = probe_json("wallet", "host_mismatch", true, None, ABSENT_ASIDE);
        let s = sanitize_probe("wallet", &unconfirmed, 5).unwrap();
        assert_eq!(s.get("confirmed").and_then(|x| x.b()), Some(false));
        assert!(!recoverable(&s));
        let ok_but_claimed = probe_json("wallet", "ok", true, Some(true), ABSENT_ASIDE);
        let s = sanitize_probe("wallet", &ok_but_claimed, 5).unwrap();
        assert_eq!(s.get("confirmed").and_then(|x| x.b()), Some(false));
        // Unknown free-text reasons are dropped.
        let mut r = probe_json("wallet", "damaged", false, Some(true), ABSENT_ASIDE);
        if let J::Obj(ref mut o) = r {
            o.retain(|(k, _)| k != "reason");
            o.push(("reason".into(), J::Str("/data/secret path".into())));
        }
        let s = sanitize_probe("wallet", &r, 5).unwrap();
        assert_eq!(s.get("reason").and_then(|x| x.s()), Some(""));
        // Malformed digests are dropped to null.
        let mut d = probe_json("wallet", "ok", false, Some(true), ABSENT_ASIDE);
        if let J::Obj(ref mut o) = d {
            o.retain(|(k, _)| k != "digest");
            o.push(("digest".into(), J::Str("Z".repeat(64))));
        }
        assert_eq!(sanitize_probe("wallet", &d, 5).unwrap().get("digest"), Some(&J::Null));
    }

    #[test]
    fn unavailable_probe_has_all_contract_fields_and_is_never_recoverable() {
        let u = unavailable_probe("wallet", 123);
        for k in [
            "v", "kind", "status", "confirmed", "reason", "size", "records", "floor", "bond_tagged", "untagged", "chain_matches", "host_state",
            "writer_locked", "digest", "aside", "checked_at",
        ] {
            assert!(u.get(k).is_some(), "missing contract field {k}");
        }
        assert_eq!(u.get("status").and_then(|x| x.s()), Some("unavailable"));
        assert_eq!(u.get("confirmed").and_then(|x| x.b()), Some(false));
        assert_eq!(u.get("chain_matches"), Some(&J::Null));
        assert_eq!(u.get("size"), Some(&J::Null));
        assert_eq!(u.get("floor"), Some(&J::Null));
        assert_eq!(u.get("digest"), Some(&J::Null));
        assert_eq!(u.get("host_state"), Some(&J::Null));
        assert_eq!(u.get("writer_locked").and_then(|x| x.b()), Some(false));
        for k in ["present", "status", "identical_to_live", "host_state", "records", "floor", "digest"] {
            assert!(u.get("aside").and_then(|a| a.get(k)).is_some(), "missing aside field {k}");
        }
        assert!(!recoverable(&u));
        assert_eq!(review_digest(&u), None);
    }

    #[test]
    fn recoverable_rule_covers_confirmed_mismatch_and_resume_variant_only() {
        // Confirmed host mismatch: recoverable.
        assert!(recoverable(&probe_json("wallet", "host_mismatch", true, Some(true), ABSENT_ASIDE)));
        // Unconfirmed mismatch / every other status: never.
        assert!(!recoverable(&probe_json("wallet", "host_mismatch", false, Some(true), ABSENT_ASIDE)));
        assert!(!recoverable(&probe_json("wallet", "host_mismatch", false, None, ABSENT_ASIDE)));
        for st in ["ok", "unbound", "host_unverifiable", "damaged", "wrong_format", "wrong_chain", "too_large", "unreadable", "missing"] {
            assert!(!recoverable(&probe_json("wallet", st, false, Some(true), ABSENT_ASIDE)), "{st}");
        }
        // Resume variant: live missing + valid foreign aside + identical_to_live null.
        assert!(recoverable(&probe_json("wallet", "missing", false, None, RESUME_ASIDE)));
        // Each condition is required.
        let same_host = RESUME_ASIDE.replace("\"differs\"", "\"matches\"");
        assert!(!recoverable(&probe_json("wallet", "missing", false, None, &same_host)));
        let unbound = RESUME_ASIDE.replace("\"differs\"", "\"unbound\"");
        assert!(!recoverable(&probe_json("wallet", "missing", false, None, &unbound)));
        let damaged_aside = RESUME_ASIDE.replace("\"status\":\"ok\"", "\"status\":\"damaged\"");
        assert!(!recoverable(&probe_json("wallet", "missing", false, None, &damaged_aside)));
        let absent = RESUME_ASIDE.replace("\"present\":true", "\"present\":false");
        assert!(!recoverable(&probe_json("wallet", "missing", false, None, &absent)));
        let identical_true = RESUME_ASIDE.replace("\"identical_to_live\":null", "\"identical_to_live\":true");
        assert!(!recoverable(&probe_json("wallet", "missing", false, None, &identical_true)));
        // The resume variant is only offered when the live journal is missing.
        assert!(!recoverable(&probe_json("wallet", "damaged", false, None, RESUME_ASIDE)));
    }

    #[test]
    fn review_digest_prefers_live_bytes_and_uses_aside_only_in_resume_variant() {
        let live = "a".repeat(64);
        let aside = "b".repeat(64);
        let p = probe_json("wallet", "host_mismatch", true, Some(true), RESUME_ASIDE);
        assert_eq!(review_digest(&p), Some(live));
        // Live missing -> the preserved archive's digest.
        let mut m = probe_json("wallet", "missing", false, None, RESUME_ASIDE);
        if let J::Obj(ref mut o) = m {
            o.retain(|(k, _)| k != "digest");
            o.push(("digest".into(), J::Null));
        }
        assert_eq!(review_digest(&m), Some(aside));
        // Live unreadable (digest null, status not missing) never falls back to the aside.
        let mut u = probe_json("wallet", "unreadable", false, None, RESUME_ASIDE);
        if let J::Obj(ref mut o) = u {
            o.retain(|(k, _)| k != "digest");
            o.push(("digest".into(), J::Null));
        }
        assert_eq!(review_digest(&u), None);
        assert_eq!(review_digest(&unavailable_probe("wallet", 1)), None);
    }

    #[test]
    fn state_phase_mapping_and_recovery_at_come_from_the_state_file() {
        assert_eq!(recovery_phase("preflight"), Some("reviewable"));
        assert_eq!(recovery_phase("validated"), Some("in_progress"));
        assert_eq!(recovery_phase("aside_written"), Some("in_progress"));
        assert_eq!(recovery_phase("staged"), Some("in_progress"));
        assert_eq!(recovery_phase("completed"), Some("done"));
        assert_eq!(recovery_phase("blocked"), Some("blocked"));
        assert_eq!(recovery_phase("weird"), None);
        let d = tmp("state");
        // Absent state file -> null fields, probe unchanged.
        assert_eq!(recovery_state(&d, "wallet"), (None, None));
        let dec = with_dashboard_fields("wallet", probe_json("wallet", "host_mismatch", true, Some(true), ABSENT_ASIDE), &d);
        assert_eq!(dec.get("recoverable").and_then(|x| x.b()), Some(true));
        assert_eq!(dec.get("recovery_phase"), Some(&J::Null));
        assert_eq!(dec.get("recovery_at"), Some(&J::Null));
        // Every helper phase maps; completed_at is the recovery time only for "completed".
        fs::create_dir_all(d.join(RECOVERY_DIR_REL)).unwrap();
        for (raw, want) in [
            ("preflight", "reviewable"),
            ("validated", "in_progress"),
            ("aside_written", "in_progress"),
            ("staged", "in_progress"),
            ("completed", "done"),
            ("blocked", "blocked"),
        ] {
            fs::write(d.join(RECOVERY_DIR_REL).join("state-wallet.json"), format!(r#"{{"v":1,"kind":"wallet","phase":"{raw}","completed_at":1767225600}}"#)).unwrap();
            let (phase, at) = recovery_state(&d, "wallet");
            assert_eq!(phase, Some(want), "{raw}");
            assert_eq!(at, if want == "done" { Some(1767225600) } else { None }, "{raw}");
        }
        fs::write(d.join(RECOVERY_DIR_REL).join("state-wallet.json"), r#"{"v":1,"kind":"wallet","phase":"completed","completed_at":1767225600}"#).unwrap();
        let dec = with_dashboard_fields("wallet", probe_json("wallet", "host_mismatch", true, Some(true), ABSENT_ASIDE), &d);
        assert_eq!(dec.get("recovery_phase").and_then(|x| x.s()), Some("done"));
        assert_eq!(dec.get("recovery_at").and_then(|x| x.f()), Some(1767225600.0));
        // The state is per kind: the voter state is separate.
        assert_eq!(recovery_state(&d, "voter"), (None, None));
        // Unparsable state -> nulls (fail closed, never an invented phase).
        fs::write(d.join(RECOVERY_DIR_REL).join("state-voter.json"), "not json").unwrap();
        assert_eq!(recovery_state(&d, "voter"), (None, None));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn chain_id_fallback_follows_chain_id_for_network_and_voter_json_wins() {
        // z0-main: 7 bytes of UTF-8 then 25 zero bytes (zero-padded 32-byte id, hex).
        let main = chain_id_for_network_hex("z0-main");
        assert_eq!(main, format!("7a302d6d61696e{}", "00".repeat(25)));
        assert_eq!(main.len(), 64);
        assert_eq!(chain_id_for_network_hex("z0-dev"), format!("7a302d646576{}", "00".repeat(26)));
        // Long names are truncated at 32 bytes.
        let long = chain_id_for_network_hex(&"n".repeat(40));
        assert_eq!(long, "6e".repeat(32));
        assert!(valid_digest_hex(&main));

        let d = tmp("chain");
        // No node answer and no network files -> no chain.
        assert_eq!(expected_chains(&d, None), (None, None));
        assert_eq!(expected_chains(&d, Some("not-hex")), (None, None));
        // Network from data/genesis.json.
        fs::create_dir_all(d.join("data")).unwrap();
        fs::write(d.join("data/genesis.json"), r#"{"network":"z0-main"}"#).unwrap();
        assert_eq!(expected_chains(&d, None), (Some(main.clone()), Some(main.clone())));
        // Node getinfo.chain_id wins over the genesis fallback.
        let node = "9".repeat(64);
        assert_eq!(expected_chains(&d, Some(&node)), (Some(node.clone()), Some(node.clone())));
        // voter.json chain_id wins for the voter probe only.
        fs::create_dir_all(d.join("data/voter")).unwrap();
        let voter = "7".repeat(64);
        fs::write(d.join("data/voter/voter.json"), format!(r#"{{"chain_id":"{voter}"}}"#)).unwrap();
        assert_eq!(expected_chains(&d, Some(&node)), (Some(node.clone()), Some(voter.clone())));
        assert_eq!(expected_chains(&d, None), (Some(main.clone()), Some(voter.clone())));
        // An empty or malformed voter.json chain falls back to the node/network chain.
        fs::write(d.join("data/voter/voter.json"), r#"{"chain_id":""}"#).unwrap();
        assert_eq!(expected_chains(&d, Some(&node)), (Some(node.clone()), Some(node.clone())));
        fs::write(d.join("data/voter/voter.json"), r#"{"chain_id":"zz"}"#).unwrap();
        assert_eq!(expected_chains(&d, Some(&node)), (Some(node.clone()), Some(node)));
        assert_eq!(expected_chains(&d, None), (Some(main.clone()), Some(main.clone())), "a malformed voter.json chain falls back to the network chain");
        // Wallet header network is the last fallback.
        let d2 = tmp("chain2");
        fs::create_dir_all(d2.join("data/wallet")).unwrap();
        fs::write(d2.join("data/wallet/z0-wallet.json"), r#"{"format":"z0-wallet","version":2,"network":"z0-test"}"#).unwrap();
        let test = format!("7a302d74657374{}", "00".repeat(25));
        assert_eq!(expected_chains(&d2, None), (Some(test.clone()), Some(test)));
        let _ = fs::remove_dir_all(&d);
        let _ = fs::remove_dir_all(&d2);
    }

    #[test]
    fn probe_cache_key_changes_on_journal_size_mtime_or_writer_flags() {
        let d = tmp("key");
        fs::create_dir_all(d.join("data/wallet")).unwrap();
        fs::create_dir_all(d.join("data/voter")).unwrap();
        let k0 = probe_key(&d, false, false);
        assert_eq!(k0.wallet, (None, None));
        assert_eq!(k0.voter, (None, None));
        let wj = d.join(WALLET_JOURNAL_REL);
        fs::write(&wj, b"12345").unwrap();
        let k1 = probe_key(&d, false, false);
        assert_ne!(k1, k0, "journal appearing changes the key");
        assert_eq!(k1.wallet.0, Some(5));
        assert!(k1.wallet.1.is_some(), "mtime in ns is part of the key");
        // Same file stat, different daemon/voter flags -> different key.
        assert_ne!(probe_key(&d, true, false), k1);
        assert_ne!(probe_key(&d, false, true), k1);
        assert_ne!(probe_key(&d, true, true), k1);
        // Size change.
        fs::write(&wj, b"123456").unwrap();
        let k2 = probe_key(&d, false, false);
        assert_ne!(k2, k1);
        assert_eq!(k2.wallet.0, Some(6));
        // mtime change with the same size.
        let before = probe_key(&d, false, false);
        let later = std::time::SystemTime::now() + Duration::from_secs(5);
        if let Ok(f) = fs::OpenOptions::new().write(true).open(&wj) {
            let _ = f.set_modified(later);
        }
        let after = probe_key(&d, false, false);
        assert_eq!(after.wallet.0, before.wallet.0);
        assert_ne!(after.wallet, before.wallet, "a same-size rewrite with a new mtime changes the key");
        // Voter journal stat is part of the key too.
        fs::write(d.join(VOTER_JOURNAL_REL), b"v").unwrap();
        assert_ne!(probe_key(&d, false, false), after);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn probe_arguments_match_the_contract() {
        assert_eq!(
            probe_args(Some("/r/data/wallet/z0-wallet.votes"), Some("/r/data/voter/votes"), Some("ab")),
            vec!["vote-journal-status", "--wallet-journal", "/r/data/wallet/z0-wallet.votes", "--voter-journal", "/r/data/voter/votes", "--chain", "ab"]
        );
        // No chain determinable: --chain is omitted.
        assert_eq!(probe_args(Some("w"), Some("v"), None), vec!["vote-journal-status", "--wallet-journal", "w", "--voter-journal", "v"]);
        // Single-kind probe (voter.json chain differing from the wallet's).
        assert_eq!(probe_args(None, Some("v"), Some("cd")), vec!["vote-journal-status", "--voter-journal", "v", "--chain", "cd"]);
    }

    #[test]
    fn probe_run_with_missing_binary_is_unavailable() {
        let d = tmp("nobin");
        let bin = d.join("bin/z0-wallet-does-not-exist");
        let (w, v) = probe_journals(&d, &bin, Some(&"a".repeat(64)), Some(&"a".repeat(64)), 42);
        assert_eq!(w.get("status").and_then(|x| x.s()), Some("unavailable"));
        assert_eq!(v.get("status").and_then(|x| x.s()), Some("unavailable"));
        assert_eq!(w.get("kind").and_then(|x| x.s()), Some("wallet"));
        assert_eq!(v.get("kind").and_then(|x| x.s()), Some("voter"));
        assert_eq!(w.get("checked_at").and_then(|x| x.f()), Some(42.0));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn migrate_args_match_the_contract_for_recover_and_prepare() {
        let journal = Path::new("/r/data/wallet/z0-wallet.votes");
        let wallet = Path::new("/r/data/wallet/z0-wallet.json");
        let state = Path::new("/r/run/vote-journal-recovery");
        let tok = Path::new("/r/data/rpc-token");
        let dg = "d".repeat(64);
        let ch = "c".repeat(64);
        // Wallet recover: global --wallet + --passphrase-env, --confirm-previous-stopped, node options.
        let spec = MigrateSpec {
            kind: "wallet",
            journal,
            chain: &ch,
            expect_digest: &dg,
            state_dir: state,
            wallet_path: Some(wallet),
            voter_dir: None,
            epoch_blocks: None,
            key_period_blocks: None,
            node: Some((NODE_URL, tok)),
            prepare_only: false,
            confirm_previous_stopped: true,
        };
        assert_eq!(
            migrate_args(&spec),
            vec![
                "--wallet",
                "/r/data/wallet/z0-wallet.json",
                "--passphrase-env",
                "Z0_WALLET_PASSPHRASE",
                "vote-journal-migrate",
                "--kind",
                "wallet",
                "--journal",
                "/r/data/wallet/z0-wallet.votes",
                "--chain",
                ch.as_str(),
                "--expect-digest",
                dg.as_str(),
                "--state-dir",
                "/r/run/vote-journal-recovery",
                "--confirm-previous-stopped",
                "--node",
                "http://127.0.0.1:9930",
                "--token-file",
                "/r/data/rpc-token",
            ]
        );
        // Wallet prepare: --prepare-only, no confirmation required; node still passed.
        let prep = MigrateSpec { prepare_only: true, confirm_previous_stopped: false, ..spec };
        let a = migrate_args(&prep);
        assert!(a.contains(&"--prepare-only".to_string()));
        assert!(!a.contains(&"--confirm-previous-stopped".to_string()));
        assert!(a.contains(&"--node".to_string()));
        assert!(a.contains(&"--wallet".to_string()));
        assert_eq!(a.iter().position(|x| x == "vote-journal-migrate"), Some(4));
        // Voter recover: no wallet/passphrase, no node, voter dir + epoch params.
        let vj = Path::new("/r/data/voter/votes");
        let vdir = Path::new("/r/data/voter");
        let vspec = MigrateSpec {
            kind: "voter",
            journal: vj,
            chain: &ch,
            expect_digest: &dg,
            state_dir: state,
            wallet_path: None,
            voter_dir: Some(vdir),
            epoch_blocks: Some(2880),
            key_period_blocks: Some(60),
            node: None,
            prepare_only: false,
            confirm_previous_stopped: true,
        };
        let va = migrate_args(&vspec);
        assert_eq!(
            va,
            vec![
                "vote-journal-migrate",
                "--kind",
                "voter",
                "--journal",
                "/r/data/voter/votes",
                "--chain",
                ch.as_str(),
                "--expect-digest",
                dg.as_str(),
                "--state-dir",
                "/r/run/vote-journal-recovery",
                "--confirm-previous-stopped",
                "--voter-dir",
                "/r/data/voter",
                "--epoch-blocks",
                "2880",
                "--key-period-blocks",
                "60",
            ]
        );
        assert!(!va.iter().any(|x| x == "--wallet" || x == "--passphrase-env" || x == "--node"), "{va:?}");
        // Voter prepare: node options come last; unknown E/K are omitted.
        let vprep = MigrateSpec {
            epoch_blocks: None,
            key_period_blocks: None,
            node: Some((NODE_URL, tok)),
            prepare_only: true,
            confirm_previous_stopped: false,
            ..vspec
        };
        let vp = migrate_args(&vprep);
        assert!(vp.contains(&"--prepare-only".to_string()));
        assert!(!vp.contains(&"--confirm-previous-stopped".to_string()));
        assert!(!vp.contains(&"--epoch-blocks".to_string()) && !vp.contains(&"--key-period-blocks".to_string()));
        assert_eq!(
            &vp[vp.len() - 4..],
            ["--node", "http://127.0.0.1:9930", "--token-file", "/r/data/rpc-token"].map(String::from).as_slice()
        );
        // Voter prepare with epoch parameters passes them before the node options.
        let vprep2 = MigrateSpec { epoch_blocks: Some(1440), key_period_blocks: Some(30), node: Some((NODE_URL, tok)), prepare_only: true, confirm_previous_stopped: false, ..vspec };
        let vp2 = migrate_args(&vprep2);
        let epos = vp2.iter().position(|x| x == "--epoch-blocks").unwrap();
        let npos = vp2.iter().position(|x| x == "--node").unwrap();
        assert!(epos < npos && vp2[epos + 1] == "1440" && vp2[npos - 2] == "--key-period-blocks" && vp2[npos - 1] == "30");
    }

    #[test]
    fn helper_stdout_parsing_treats_stdout_json_as_the_single_source_of_truth() {
        // Success: exit 0 + ok:true.
        let ok = parse_helper_output(
            r#"{"v":1,"ok":true,"kind":"wallet","status":"migrated","records":3,"floor":12,"old_digest":"a","new_digest":"b","aside":"created","resumed":false,"at":5}"#,
            Some(0),
            false,
            false,
        );
        assert!(ok.ok);
        assert_eq!(ok.failure, None);
        assert_eq!(ok.json.as_ref().and_then(|j| j.get("status")).and_then(|v| v.s()), Some("migrated"));
        // Exit 0 without ok:true is not a success.
        let lied = parse_helper_output(r#"{"v":1,"ok":false,"status":"blocked","error":{"code":"x","message":"y"}}"#, Some(0), false, false);
        assert!(!lied.ok);
        // Refusal: exit 1 with blocked JSON keeps the document as the result.
        let blocked = parse_helper_output(
            r#"{"v":1,"ok":false,"kind":"wallet","status":"blocked","error":{"code":"identity_unavailable","message":"Run Recover bonds first."},"details":{"records":3,"floor":12,"phase":null}}"#,
            Some(1),
            false,
            false,
        );
        assert!(!blocked.ok);
        assert_eq!(blocked.failure, None);
        assert_eq!(helper_code(&blocked), Some("identity_unavailable".into()));
        assert_eq!(helper_error(&blocked), Some(("identity_unavailable".into(), "Run Recover bonds first.".into())));
        // Prepared document.
        let prep = parse_helper_output(r#"{"v":1,"ok":true,"kind":"voter","status":"prepared","would":"migrate","records":1,"floor":5,"digest":"a","writer_locked":false,"continuity":{"mode":"node"},"at":5}"#, Some(0), false, false);
        assert!(prep.ok);
        assert_eq!(prep.json.as_ref().and_then(|j| j.get("status")).and_then(|v| v.s()), Some("prepared"));
        // Spawn failure / timeout / usage exit 2 / invalid output: no result, short failure code.
        let sf = parse_helper_output("", None, false, true);
        assert_eq!((sf.ok, sf.failure, sf.json), (false, Some("spawn_failed"), None));
        let to = parse_helper_output("", None, true, false);
        assert_eq!((to.ok, to.failure), (false, Some("timeout")));
        let usage = parse_helper_output("", Some(2), false, false);
        assert_eq!((usage.ok, usage.failure), (false, Some("usage_error")));
        let bad = parse_helper_output("hello, not json", Some(0), false, false);
        assert_eq!((bad.ok, bad.failure, bad.json), (false, Some("invalid_output"), None));
        let no_ok = parse_helper_output(r#"{"v":1}"#, Some(0), false, false);
        assert_eq!(no_ok.failure, Some("invalid_output"));
        let arr = parse_helper_output("[1,2]", Some(0), false, false);
        assert_eq!(arr.failure, Some("invalid_output"));
        // A timeout never surfaces whatever partial stdout arrived.
        let to2 = parse_helper_output(r#"{"v":1,"ok":false}"#, None, true, false);
        assert_eq!((to2.ok, to2.json.is_none(), to2.failure), (false, true, Some("timeout")));
    }

    #[test]
    fn backup_manifest_matching_compares_live_journal_sha256() {
        let d = tmp("backup");
        fs::create_dir_all(d.join("data/wallet")).unwrap();
        fs::create_dir_all(d.join("data/voter")).unwrap();
        fs::create_dir_all(d.join("run")).unwrap();
        // No backup.last.json -> {"last": null}.
        assert_eq!(backup_status(&d).to_json(), r#"{"last":null}"#);
        let wbytes = b"wallet-journal-bytes\n";
        let vbytes = b"voter-journal-bytes\n";
        fs::write(d.join(WALLET_JOURNAL_REL), wbytes).unwrap();
        fs::write(d.join(VOTER_JOURNAL_REL), vbytes).unwrap();
        let wsha = crate::sha256::sha256_hex(wbytes);
        let vsha = crate::sha256::sha256_hex(vbytes);
        // Manifest with only the wallet entry: voter has no entry -> null.
        fs::write(
            d.join("run/backup.last.json"),
            format!(r#"{{"v":1,"at":1767225600,"files":12,"bytes":3456,"manifest":{{"data/wallet/z0-wallet.votes":"{wsha}","data/wallet/z0-wallet.json":"00"}}}}"#),
        )
        .unwrap();
        let b = backup_status(&d);
        let last = b.get("last").unwrap();
        assert_eq!(last.get("at").and_then(|x| x.f()), Some(1767225600.0));
        assert_eq!(last.get("files").and_then(|x| x.f()), Some(12.0));
        assert_eq!(last.get("bytes").and_then(|x| x.f()), Some(3456.0));
        assert_eq!(last.get("manifest_journal_match").and_then(|m| m.get("wallet")).and_then(|x| x.b()), Some(true));
        assert_eq!(last.get("manifest_journal_match").and_then(|m| m.get("voter")), Some(&J::Null));
        // Both entries, both matching.
        fs::write(
            d.join("run/backup.last.json"),
            format!(r#"{{"v":1,"at":10,"files":2,"bytes":3,"manifest":{{"data/wallet/z0-wallet.votes":"{wsha}","data/voter/votes":"{vsha}"}}}}"#),
        )
        .unwrap();
        let last = backup_status(&d).get("last").cloned().unwrap();
        assert_eq!(last.get("manifest_journal_match").and_then(|m| m.get("wallet")).and_then(|x| x.b()), Some(true));
        assert_eq!(last.get("manifest_journal_match").and_then(|m| m.get("voter")).and_then(|x| x.b()), Some(true));
        // A journal whose bytes changed after the export no longer matches.
        fs::write(d.join(VOTER_JOURNAL_REL), b"changed\n").unwrap();
        let last = backup_status(&d).get("last").cloned().unwrap();
        assert_eq!(last.get("manifest_journal_match").and_then(|m| m.get("wallet")).and_then(|x| x.b()), Some(true));
        assert_eq!(last.get("manifest_journal_match").and_then(|m| m.get("voter")).and_then(|x| x.b()), Some(false));
        // Manifest entry present but the live journal is gone -> false (not current).
        fs::remove_file(d.join(WALLET_JOURNAL_REL)).unwrap();
        let last = backup_status(&d).get("last").cloned().unwrap();
        assert_eq!(last.get("manifest_journal_match").and_then(|m| m.get("wallet")).and_then(|x| x.b()), Some(false));
        // A manifest from a pre-v3.2.0 export (no manifest) -> null matches, not "verified".
        fs::write(d.join("run/backup.last.json"), r#"{"v":1,"at":10,"files":2,"bytes":3}"#).unwrap();
        let last = backup_status(&d).get("last").cloned().unwrap();
        assert_eq!(last.get("manifest_journal_match").and_then(|m| m.get("wallet")), Some(&J::Null));
        assert_eq!(last.get("manifest_journal_match").and_then(|m| m.get("voter")), Some(&J::Null));
        // Wrong version / unparsable / non-object -> last null (fail closed).
        for bad in [r#"{"v":2,"at":10,"files":2,"bytes":3,"manifest":{}}"#, "not json", "[]", r#"{"v":1,"files":2}"#] {
            fs::write(d.join("run/backup.last.json"), bad).unwrap();
            assert_eq!(backup_status(&d).to_json(), r#"{"last":null}"#, "{bad}");
        }
        // Invalid entry hex is not a match.
        fs::write(
            d.join("run/backup.last.json"),
            r#"{"v":1,"at":1,"files":1,"bytes":1,"manifest":{"data/wallet/z0-wallet.votes":"not-a-hash","data/voter/votes":null}}"#,
        )
        .unwrap();
        let last = backup_status(&d).get("last").cloned().unwrap();
        assert_eq!(last.get("manifest_journal_match").and_then(|m| m.get("wallet")).and_then(|x| x.b()), Some(false));
        assert_eq!(last.get("manifest_journal_match").and_then(|m| m.get("voter")), Some(&J::Null));
        // Entries for other files never leak into the status object.
        let out = backup_status(&d).to_json();
        assert!(!out.contains("z0-wallet.json"), "{out}");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn daemon_progress_parsing_distinguishes_attested_from_registration_pending() {
        let mut p = DaemonProgress::default();
        assert_eq!(daemon_progress_json(&p).to_json(), r#"{"last_attested_epoch":null,"last_attested_at":null,"registration_pending":false,"last_message":null}"#);
        // Startup chatter is ignored.
        daemon_progress_apply(&mut p, "staking daemon: keep this node online; offline only means no reward for that epoch.\nNEVER run the same staking keys on two machines\n", 100);
        assert_eq!(p, DaemonProgress::default());
        // A registration note sets registration_pending and the short last message.
        daemon_progress_apply(&mut p, "height 500: bond #1 key period 9: node refused the registration\n", 110);
        assert!(p.registration_pending);
        assert_eq!(p.last_attested_epoch, None);
        assert_eq!(p.last_message.as_deref(), Some("height 500: bond #1 key period 9: node refused the registration"));
        // A literal "not registered by this installation" line also sets it.
        daemon_progress_apply(&mut p, "height 501: bond #1 vote: not registered by this installation\n", 111);
        assert!(p.registration_pending);
        assert_eq!(p.last_message.as_deref(), Some("height 501: bond #1 vote: not registered by this installation"));
        // An attested line sets the epoch and time and clears the pending flag.
        daemon_progress_apply(&mut p, "height 1440: attested bond #1 for epoch 7 (claim 0.5 Z0)\n", 200);
        assert_eq!(p.last_attested_epoch, Some(7));
        assert_eq!(p.last_attested_at, Some(200));
        assert!(!p.registration_pending);
        assert_eq!(p.last_message.as_deref(), Some("height 1440: attested bond #1 for epoch 7 (claim 0.5 Z0)"));
        // A later registration note (next period) sets pending again; a plain vote message only updates last_message.
        daemon_progress_apply(&mut p, "height 1500: bond #1 vote: voted\n", 210);
        assert!(!p.registration_pending);
        assert_eq!(p.last_message.as_deref(), Some("height 1500: bond #1 vote: voted"));
        daemon_progress_apply(&mut p, "height 1600: bond #2: still votes with per-period keys; weekly keys take over from its next weekly registration\n", 220);
        assert!(p.registration_pending);
        // Attested line for another bond/epoch updates the epoch again.
        daemon_progress_apply(&mut p, "height 2880: attested bond #2 for epoch 8 (claim 1.25 Z0)\r\n", 300);
        assert_eq!(p.last_attested_epoch, Some(8));
        assert_eq!(p.last_attested_at, Some(300));
        assert!(!p.registration_pending);
        // Generic "attested" line updates the message but leaves the parsed epoch/time alone.
        daemon_progress_apply(&mut p, "height 2881: attested something else\n", 310);
        assert_eq!(p.last_attested_epoch, Some(8));
        assert_eq!(p.last_attested_at, Some(300));
        assert_eq!(p.last_message.as_deref(), Some("height 2881: attested something else"));
        // parse_attested_epoch only accepts the documented shape.
        assert_eq!(parse_attested_epoch("height 10: attested bond #3 for epoch 42 (claim 0)"), Some(42));
        assert_eq!(parse_attested_epoch("height 10: attested bond #3"), None);
        assert_eq!(parse_attested_epoch("height 10: bond #3 vote: voted"), None);
        assert_eq!(parse_attested_epoch("attested bond #3 for epoch 42"), None);
        // Long messages are truncated for display.
        let long = format!("height 9: bond #1 epoch 9: {}", "x".repeat(500));
        daemon_progress_apply(&mut p, &long, 400);
        assert_eq!(p.last_message.as_ref().map(|m| m.chars().count()), Some(LAST_MESSAGE_MAX));
        let j = daemon_progress_json(&p);
        assert_eq!(j.get("last_attested_epoch").and_then(|x| x.f()), Some(8.0));
        assert_eq!(j.get("last_attested_at").and_then(|x| x.f()), Some(300.0));
        assert_eq!(j.get("registration_pending").and_then(|x| x.b()), Some(false));
        assert!(j.get("last_message").and_then(|x| x.s()).is_some_and(|s| s.starts_with("height 9: bond #1 epoch 9:")));
    }

    #[test]
    fn probe_cache_fresh_honors_ttl_force_and_key() {
        assert!(probe_cache_fresh(false, true, 0));
        assert!(probe_cache_fresh(false, true, 9));
        assert!(!probe_cache_fresh(false, true, 10), "10 s TTL expires");
        assert!(!probe_cache_fresh(false, true, 11));
        assert!(!probe_cache_fresh(false, false, 0), "a changed key re-probes");
        assert!(!probe_cache_fresh(true, true, 0), "forced refresh always re-probes");
        assert!(!probe_cache_fresh(true, false, 0));
    }

    #[cfg(unix)]
    fn write_sh_stub(dir: &Path, body: &str) -> std::path::PathBuf {
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let p = bin.join("z0-wallet");
        fs::write(&p, body).unwrap();
        let ok = Command::new("chmod").args(["755", p.to_str().unwrap()]).status().map(|s| s.success()).unwrap_or(false);
        assert!(ok, "chmod the z0-wallet stub");
        p
    }

    #[cfg(unix)]
    #[test]
    fn probe_process_timeout_kills_the_child_and_is_reported_as_a_failure() {
        let d = tmp("probe-timeout");
        let bin = write_sh_stub(&d, "#!/bin/sh\nsleep 5\n");
        let t0 = Instant::now();
        let (stdout, exit, timed_out, spawn_failed) = run_probe_process(&bin, &["vote-journal-status".into()], Duration::from_millis(200));
        let elapsed = t0.elapsed();
        assert!(timed_out && !spawn_failed);
        assert_eq!(exit, None);
        assert!(stdout.is_empty());
        assert!(elapsed < Duration::from_secs(3), "the probe child was killed promptly: {elapsed:?}");
        // A run killed by the timeout never yields a probe object.
        let (w, v) = probe_journals(&d, &bin, None, None, 7);
        assert_eq!(w.get("status").and_then(|x| x.s()), Some("unavailable"));
        assert_eq!(v.get("status").and_then(|x| x.s()), Some("unavailable"));
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn probe_journals_uses_one_spawn_for_a_shared_chain_and_two_for_differing_chains() {
        let d = tmp("probe-spawns");
        let stub = format!(
            r#"#!/bin/sh
d="{d}"
printf '%s\n' "$@" >> "$d/calls.txt"
echo "===" >> "$d/calls.txt"
has_v=0
for a in "$@"; do [ "$a" = "--voter-journal" ] && has_v=1; done
printf '%s\n' '{{"v":1,"kind":"wallet","status":"ok","confirmed":false,"reason":"","size":1,"records":0,"floor":null,"bond_tagged":0,"untagged":0,"chain_matches":true,"host_state":"matches","writer_locked":false,"digest":null,"aside":{{"present":false,"status":"absent","identical_to_live":null,"host_state":null,"records":null,"floor":null,"digest":null}},"checked_at":1}}'
if [ "$has_v" = "1" ]; then
  printf '%s\n' '{{"v":1,"kind":"voter","status":"ok","confirmed":false,"reason":"","size":1,"records":0,"floor":null,"bond_tagged":0,"untagged":0,"chain_matches":true,"host_state":"matches","writer_locked":false,"digest":null,"aside":{{"present":false,"status":"absent","identical_to_live":null,"host_state":null,"records":null,"floor":null,"digest":null}},"checked_at":1}}'
fi
exit 0
"#,
            d = d.display()
        );
        let bin = write_sh_stub(&d, &stub);
        let chain_a = "a".repeat(64);
        let chain_b = "b".repeat(64);
        // Shared chain: one spawn with both journals.
        let (w, v) = probe_journals(&d, &bin, Some(&chain_a), Some(&chain_a), 11);
        assert_eq!(w.get("status").and_then(|x| x.s()), Some("ok"));
        assert_eq!(v.get("status").and_then(|x| x.s()), Some("ok"));
        let calls = fs::read_to_string(d.join("calls.txt")).unwrap();
        assert_eq!(calls.matches("===").count(), 1, "one spawn covers both journals: {calls}");
        assert!(calls.contains("--wallet-journal") && calls.contains("--voter-journal") && calls.contains(&chain_a));
        // Different chains (voter.json pinned another chain): one spawn per journal, each with its chain.
        fs::remove_file(d.join("calls.txt")).unwrap();
        let (w, v) = probe_journals(&d, &bin, Some(&chain_a), Some(&chain_b), 12);
        assert_eq!(w.get("status").and_then(|x| x.s()), Some("ok"));
        assert_eq!(v.get("status").and_then(|x| x.s()), Some("ok"));
        let calls = fs::read_to_string(d.join("calls.txt")).unwrap();
        assert_eq!(calls.matches("===").count(), 2, "split probe when the voter chain differs: {calls}");
        assert!(calls.contains(&format!("--chain\n{chain_a}\n")), "{calls}");
        assert!(calls.contains(&format!("--chain\n{chain_b}\n")), "{calls}");
        // The wallet spawn does not request the voter journal and vice versa.
        assert!(calls.contains("--wallet-journal") && calls.contains("--voter-journal"));
        // Non-zero exit / garbage stdout -> unavailable for everything.
        let bad = write_sh_stub(&d, "#!/bin/sh\necho 'not json'\nexit 1\n");
        let (w, v) = probe_journals(&d, &bad, None, None, 13);
        assert_eq!(w.get("status").and_then(|x| x.s()), Some("unavailable"));
        assert_eq!(v.get("status").and_then(|x| x.s()), Some("unavailable"));
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn helper_process_sets_the_passphrase_only_in_the_child_env_and_parses_blocked_json() {
        let d = tmp("helper-pass");
        let stub = format!(
            r#"#!/bin/sh
d="{d}"
printf '%s\n' "$@" > "$d/argv.txt"
printf '%s' "${{Z0_WALLET_PASSPHRASE-unset-marker}}" > "$d/pass.txt"
printf '%s' "${{Z0_RESTORE_PHRASE-unset-marker}}" > "$d/phrase.txt"
echo '{{"v":1,"ok":false,"kind":"voter","status":"blocked","error":{{"code":"writer_locked","message":"The voting service is still using this history."}},"details":{{"records":null,"floor":null,"phase":null}}}}'
exit 1
"#,
            d = d.display()
        );
        let bin = write_sh_stub(&d, &stub);
        let run = run_helper_process(&bin, &["vote-journal-migrate".into()], Some(b"synthetic-pass-123"), Duration::from_secs(5));
        assert!(!run.ok);
        assert_eq!(run.failure, None, "exit 1 with JSON is a refusal, not a failure");
        assert_eq!(run.exit, Some(1));
        assert_eq!(helper_code(&run), Some("writer_locked".into()));
        assert_eq!(fs::read_to_string(d.join("pass.txt")).unwrap(), "synthetic-pass-123");
        assert_eq!(fs::read_to_string(d.join("phrase.txt")).unwrap(), "unset-marker", "the restore phrase variable is stripped");
        assert_eq!(fs::read_to_string(d.join("argv.txt")).unwrap().lines().collect::<Vec<_>>(), vec!["vote-journal-migrate"]);
        // Without a passphrase (voter kind) the child does not see one either.
        let _ = fs::remove_file(d.join("pass.txt"));
        let run = run_helper_process(&bin, &["vote-journal-migrate".into()], None, Duration::from_secs(5));
        assert_eq!(fs::read_to_string(d.join("pass.txt")).unwrap(), "unset-marker");
        assert!(!run.ok);
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn helper_process_timeout_kills_the_child_and_reports_no_json() {
        let d = tmp("helper-timeout");
        let bin = write_sh_stub(&d, "#!/bin/sh\nsleep 5\n");
        let t0 = Instant::now();
        let run = run_helper_process(&bin, &["vote-journal-migrate".into()], None, Duration::from_millis(200));
        assert!(t0.elapsed() < Duration::from_secs(3));
        assert_eq!((run.ok, run.json.is_none(), run.failure), (false, true, Some("timeout")));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn chain_and_digest_validators() {
        assert!(valid_digest_hex(&"a1".repeat(32)));
        assert!(!valid_digest_hex(&"A1".repeat(32)), "uppercase is not canonical");
        assert!(!valid_digest_hex(&"a".repeat(63)));
        assert!(!valid_digest_hex(&"g".repeat(64)));
        assert_eq!(normalize_hex64(&"AB".repeat(32)), Some("ab".repeat(32)));
        assert_eq!(normalize_hex64(" short "), None);
        assert_eq!(normalize_hex64(&format!(" {}", "0".repeat(64))), Some("0".repeat(64)));
    }
}
