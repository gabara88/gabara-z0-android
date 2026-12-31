//! Telemetry history and searchable logs for dashboard v7 (Phase 18, v2.2.0-rc1).
//!
//! * `logs/history.jsonl`: one compact JSON line per minute with the real metrics the dashboard
//!   already collects (node height, RPC/voter health, CPU, memory, battery, thermal, storage
//!   growth, service uptimes, miner state). Rotated to `history.jsonl.1` at 2 MB (about 2–3
//!   weeks at ~1 line/min). On the first start after upgrading, the file is seeded from the
//!   existing `logs/soak.jsonl` lines (same real samples, compacted) so the charts have history
//!   immediately. Nothing is synthesised: a chart with too few points shows "collecting data".
//! * `/api/history`: reads those files and returns downsampled series for the charts.
//! * `/api/logs`: searchable viewer over the known log files (tail of each file, severity filter,
//!   substring search, last N matches).

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::{jstr, now_unix, parse_json, J};

pub const HISTORY_FILE: &str = "logs/history.jsonl";
pub const HISTORY_ROTATED: &str = "logs/history.jsonl.1";
const HISTORY_ROTATE_BYTES: u64 = 2_000_000;
const HISTORY_SEED_LINES: usize = 5000;
const MAX_POINTS: usize = 480;
const LOG_TAIL_BYTES: u64 = 1_500_000;
const DEFAULT_LOG_LINES: usize = 200;
const MAX_LOG_LINES: usize = 500;

fn num(v: Option<&J>) -> J {
    match v {
        Some(J::Num(n)) if n.is_finite() => J::Num(*n),
        _ => J::Null,
    }
}

fn flag(v: Option<&J>) -> J {
    match v {
        Some(J::Bool(b)) => J::Bool(*b),
        _ => J::Null,
    }
}

fn text(v: Option<&J>) -> J {
    match v {
        Some(J::Str(s)) => J::Str(s.clone()),
        _ => J::Null,
    }
}

/// Extract the compact telemetry point from one full `/api/status` JSON string. `None` when the
/// text is not a status object or has no timestamp.
pub fn history_point(status_json: &str) -> Option<String> {
    let j = parse_json(status_json).ok()?;
    let t = j.get("now")?.f()?;
    let n = j.get("node");
    let s = j.get("system");
    let st = j.get("storage");
    let v = j.get("voter");
    let m = j.get("miner");
    let w = j.get("wallet");
    fn sel<'a>(root: Option<&'a J>, k: &str) -> Option<&'a J> {
        root.and_then(|r| r.get(k))
    }
    fn selp<'a>(root: Option<&'a J>, a: &str, b: &str) -> Option<&'a J> {
        root.and_then(|r| r.get(a)).and_then(|x| x.get(b))
    }
    let est = sel(s, "storage_est");
    let powered = matches!(sel(s, "usb_powered"), Some(J::Bool(true))) || matches!(sel(s, "ac_powered"), Some(J::Bool(true)));
    let pts = [
        ("t", J::Num(t)),
        ("height", num(sel(n, "height"))),
        ("rpc_ok", flag(sel(n, "rpc_ok"))),
        ("node_running", flag(sel(n, "running"))),
        ("stalled", flag(sel(n, "stalled"))),
        ("tip_age", num(sel(n, "tip_lane_age_secs"))),
        ("peers", num(selp(n, "peers", "count"))),
        // WP2 C1 (D1): the synchronisation state, the progress stall flag, outbound peers and
        // the top-level stall tip age, so history/Reliability do not conflate a late tip (lane
        // age) with a stall. Old lines without these keys stay readable (J::Null).
        ("sync_state", text(sel(n, "sync_state"))),
        ("progress_stalled", flag(sel(n, "progress_stalled"))),
        ("outbound", num(selp(n, "peers", "outbound"))),
        ("tip_edge", num(sel(n, "tip_age_secs"))),
        ("voter_running", flag(sel(v, "running"))),
        ("keeper_alive", flag(j.get("keeper_alive"))),
        ("cpu", num(sel(s, "cpu_percent"))),
        // WP2 C2 (F083): where the CPU sample came from ("device" all cores / "z0d" one core =
        // 100 % / null when not reported) so Reliability and charts do not mix the two scales.
        ("cpu_source", text(sel(s, "cpu_source"))),
        ("mem_avail_kb", num(sel(s, "mem_available_kb"))),
        ("mem_total_kb", num(sel(s, "mem_total_kb"))),
        ("bat_temp", num(sel(s, "battery_temp_c"))),
        ("bat_level", num(sel(s, "battery_level"))),
        ("thermal", num(sel(s, "thermal_status"))),
        ("powered", J::Bool(powered)),
        ("bat_status", text(sel(s, "battery_status"))),
        ("stor_total_kb", num(sel(s, "storage_total_kb"))),
        ("stor_used_kb", num(sel(s, "storage_used_kb"))),
        ("stor_avail_kb", num(sel(s, "storage_avail_kb"))),
        ("chain_logical", num(sel(st, "chain_logical_bytes"))),
        ("chain_alloc", num(sel(st, "chain_allocated_bytes"))),
        ("reclaimed", num(sel(st, "reclaimed_bytes"))),
        ("growth_mb_day", num(sel(st, "growth_mb_per_day"))),
        ("days_left", num(sel(st, "days_left"))),
        ("days_to_stop", num(sel(est, "days_to_stop"))),
        ("z0d_up", num(sel(n, "uptime_secs"))),
        ("voter_up", num(sel(v, "uptime_secs"))),
        ("dash_up", num(sel(s, "dashboard_uptime_secs"))),
        ("uptime", num(sel(s, "uptime_secs"))),
        ("miner", flag(sel(m, "running"))),
        // WP3 F036: a sample taken while the miner is NOT running never records a hashrate
        // (the chart plots running periods only; a stale value used to be copied for minutes
        // after Stop / a guard pause).
        ("hashrate", if matches!(sel(m, "running"), Some(J::Bool(true))) { num(sel(m, "hashrate_mh")) } else { J::Null }),
        ("net_up", flag(sel(s, "network_up"))),
        ("restarts", num(sel(s, "restarts_z0d"))),
        ("wallet_unlocked", flag(sel(w, "unlocked"))),
        ("daemon", flag(sel(w, "daemon_running"))),
    ];
    let obj = J::Obj(pts.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
    Some(obj.to_json())
}

/// Append one compact point to `logs/history.jsonl` (rotating at 2 MB). Called once per minute
/// from the same thread that writes `logs/soak.jsonl`.
pub fn write_history(root: &Path, status_json: &str) {
    let Some(line) = history_point(status_json) else { return };
    let dir = root.join("logs");
    let _ = fs::create_dir_all(&dir);
    let p = root.join(HISTORY_FILE);
    if let Ok(md) = fs::metadata(&p) {
        if md.len() > HISTORY_ROTATE_BYTES {
            let _ = fs::rename(&p, root.join(HISTORY_ROTATED));
        }
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&p) {
        use std::io::Write;
        let _ = f.write_all(line.as_bytes());
        let _ = f.write_all(b"\n");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o600));
    }
}

/// First start after the upgrade: build `logs/history.jsonl` from the existing `logs/soak.jsonl`
/// samples (real data already collected). Returns the number of points imported.
pub fn seed_history(root: &Path) -> usize {
    let p = root.join(HISTORY_FILE);
    if p.exists() {
        return 0;
    }
    let raw = match fs::read_to_string(root.join("logs/soak.jsonl")) {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let mut pts: Vec<String> = Vec::new();
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(h) = history_point(line) {
            pts.push(h);
        }
    }
    if pts.is_empty() {
        return 0;
    }
    let skip = pts.len().saturating_sub(HISTORY_SEED_LINES);
    let mut out = String::new();
    for h in &pts[skip..] {
        out.push_str(h);
        out.push('\n');
    }
    let tmp = root.join("logs/history.jsonl.seed");
    if fs::write(&tmp, out).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        if fs::rename(&tmp, &p).is_ok() {
            return pts.len() - skip;
        }
    }
    0
}

/// Read history points within `hours` (newest files last), deduplicated by timestamp and sorted,
/// then downsampled to at most `MAX_POINTS` (keeps the last point).
pub fn load_history(root: &Path, hours: u64, now: u64) -> Vec<(u64, J)> {
    let mut pts: Vec<(u64, J)> = Vec::new();
    for rel in [HISTORY_ROTATED, HISTORY_FILE] {
        let Ok(raw) = fs::read_to_string(root.join(rel)) else { continue };
        for line in raw.lines() {
            let Ok(j) = parse_json(line) else { continue };
            let Some(t) = j.get("t").and_then(|v| v.f()) else { continue };
            let t = t as u64;
            if t + hours * 3600 < now {
                continue;
            }
            pts.push((t, j));
        }
    }
    pts.sort_by_key(|(t, _)| *t);
    pts.dedup_by_key(|(t, _)| *t);
    if pts.len() > MAX_POINTS {
        let n = pts.len();
        let stride = (n + MAX_POINTS - 1) / MAX_POINTS;
        let mut out: Vec<(u64, J)> = Vec::with_capacity(MAX_POINTS + 1);
        let mut i = 0;
        while i < n {
            out.push(pts[i].clone());
            i += stride;
        }
        if let Some(last) = pts.last() {
            if out.last().map(|(t, _)| *t) != Some(last.0) {
                out.push(last.clone());
            }
        }
        return out;
    }
    pts
}

fn param<'a>(params: &'a HashMap<String, String>, k: &str) -> Option<&'a str> {
    params.get(k).map(|s| s.as_str())
}

/// `/api/history?hours=24`
pub fn history_json(root: &Path, params: &HashMap<String, String>) -> String {
    let now = now_unix();
    let hours = param(params, "hours").and_then(|s| s.parse::<u64>().ok()).unwrap_or(24).clamp(1, 168);
    let pts = load_history(root, hours, now);
    let total = pts.len();
    let interval = if pts.len() >= 2 {
        let mut ds: Vec<u64> = pts.windows(2).map(|w| w[1].0.saturating_sub(w[0].0)).filter(|d| *d > 0).collect();
        ds.sort_unstable();
        ds.get(ds.len() / 2).copied().unwrap_or(60)
    } else {
        60
    };
    let first_t = pts.first().map(|(t, _)| J::Num(*t as f64)).unwrap_or(J::Null);
    let last_t = pts.last().map(|(t, _)| J::Num(*t as f64)).unwrap_or(J::Null);
    let arr: Vec<J> = pts.into_iter().map(|(_, j)| j).collect();
    J::Obj(vec![
        ("now".into(), J::Num(now as f64)),
        ("hours".into(), J::Num(hours as f64)),
        ("interval_secs".into(), J::Num(interval as f64)),
        ("max_points".into(), J::Num(MAX_POINTS as f64)),
        ("total_points".into(), J::Num(total as f64)),
        ("first_t".into(), first_t),
        ("last_t".into(), last_t),
        ("points".into(), J::Arr(arr)),
    ])
    .to_json()
}

// ------------------------------------------------------------------------------------------------
// Logs
// ------------------------------------------------------------------------------------------------

/// Known log files the diagnostics viewer may read (id, display name, relative path).
pub const LOG_FILES: &[(&str, &str, &str)] = &[
    ("z0d", "Node & voter (z0d.log + voter output)", "logs/z0d.log"),
    ("wallet-daemon", "Staking daemon (wallet-daemon.log)", "logs/wallet-daemon.log"),
    ("wallet-rpc", "Wallet RPC server (wallet-rpc.log)", "logs/wallet-rpc.log"),
    ("service", "Android service (service.log)", "logs/service.log"),
    ("dashboard", "Dashboard (dashboard.log)", "logs/dashboard.log"),
    ("updater", "Updater (updater.log)", "logs/updater.log"),
    ("miner", "Miner (miner.log)", "logs/miner.log"),
];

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

/// Filter lines (1-based numbering from the start of `text`): case-insensitive substring `q`,
/// severity `level` (all|error|warn|info), return the last `limit` matches. Also returns
/// (total_lines, matched_before_limit).
pub fn filter_lines(text: &str, q: &str, level: &str, limit: usize) -> (Vec<(usize, String)>, usize, usize) {
    let ql = q.trim().to_ascii_lowercase();
    let want: Option<u8> = match level {
        "error" | "errors" => Some(2),
        "warn" | "warning" | "warnings" => Some(1),
        "info" => Some(0),
        _ => None,
    };
    let total = text.lines().count();
    let mut hits: Vec<(usize, String)> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if !ql.is_empty() && !line.to_ascii_lowercase().contains(&ql) {
            continue;
        }
        let lv = level_of(line);
        let ok = match want {
            None => true,
            Some(2) => lv == 2,
            Some(1) => lv == 1,
            Some(0) => lv == 0,
            _ => true,
        };
        if ok {
            hits.push((i + 1, line.to_string()));
        }
    }
    let matched = hits.len();
    if hits.len() > limit {
        hits.drain(0..hits.len() - limit);
    }
    (hits, total, matched)
}

fn read_tail(path: &Path, max_bytes: u64) -> Option<(String, u64, bool)> {
    let mut f = fs::File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    let truncated = size > max_bytes;
    if truncated {
        let _ = f.seek(SeekFrom::End(-(max_bytes as i64)));
    }
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    let mut s = String::from_utf8_lossy(&buf).to_string();
    if truncated {
        if let Some(i) = s.find('\n') {
            s = s[i + 1..].to_string();
        }
    }
    Some((s, size, truncated))
}

/// Bytes that may appear in a token value: `[A-Za-z0-9._~+/=-]`.
fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'+' | b'/' | b'=' | b'-')
}

/// Bytes that may appear in an upstream voter pairing code after `z0v1:`
/// (`z0v1:<address>:<fingerprint>:<secret>`). The address is emitted verbatim upstream and may
/// be a bracketed IPv6 literal with an optional zone id (`[fd00::1%wlan0]:39771`), so `[`, `]`
/// and `%` belong to the run (F6/F10/F17: stopping at `[` leaked the address, fingerprint and
/// 80-hex pairing secret).
fn is_pairing_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-' | b'[' | b']' | b'%')
}

/// F091: redact credential material from log text returned by the API/UI (hand-written, no
/// regex crate). The API/status boundary masks:
///  - exact current secret values (`secrets`, each at least 16 token characters — the dashboard
///    token, CSRF token and the node-RPC / wallet-RPC bearer tokens);
///  - `z0dash=<cookie>` session cookies, `Bearer <token>` headers (ASCII case-insensitive
///    scheme), `token=<hex 32..=128>`, `"token":"<hex 32..=128>"` and voter pairing codes
///    `z0v1:<address>:<fingerprint>:<secret>` (the address may be a bracketed IPv6 literal
///    with a zone id; the whole code up to the next delimiter is replaced by `z0v1:[redacted]`).
/// Line breaks and every other byte (including UTF-8 text) are preserved so line counts and
/// line numbers do not change; raw files on disk are never rewritten. Never fails.
pub fn redact_log(text: &str, secrets: &[String]) -> String {
    let mut out = text.to_string();
    // 1) exact values (never shorter than 16 characters: short words are not secrets).
    for s in secrets {
        if s.len() >= 16 {
            out = out.replace(s.as_str(), "[redacted]");
        }
    }
    // 2) credential markers, scanned over bytes (all markers are ASCII, so cuts are always at
    // UTF-8 character boundaries).
    let b = out.as_bytes();
    let mut v: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0usize;
    while i < b.len() {
        // z0dash=<token run, at least 8 bytes>
        if b[i..].starts_with(b"z0dash=") {
            let mut j = i + 7;
            while j < b.len() && is_token_byte(b[j]) {
                j += 1;
            }
            if j - (i + 7) >= 8 {
                v.extend_from_slice(b"z0dash=[redacted]");
                i = j;
                continue;
            }
        }
        // "token":"<32..=128 hex chars>"
        if b[i..].starts_with(b"\"token\":\"") {
            let start = i + 9;
            let mut j = start;
            while j < b.len() && b[j].is_ascii_hexdigit() && j - start < 129 {
                j += 1;
            }
            let n = j - start;
            if (32..=128).contains(&n) && b.get(j) == Some(&b'"') {
                v.extend_from_slice(b"\"token\":\"[redacted]\"");
                i = j + 1;
                continue;
            }
        }
        // token=<32..=128 hex chars>
        if b[i..].starts_with(b"token=") {
            let start = i + 6;
            let mut j = start;
            while j < b.len() && b[j].is_ascii_hexdigit() && j - start < 129 {
                j += 1;
            }
            let n = j - start;
            if (32..=128).contains(&n) {
                v.extend_from_slice(b"token=[redacted]");
                i = j;
                continue;
            }
        }
        // ASCII case-insensitive "bearer", at least one space/tab, then a token run (>= 8).
        if i + 7 <= b.len() && b[i..i + 6].eq_ignore_ascii_case(b"bearer") && (b[i + 6] == b' ' || b[i + 6] == b'\t') {
            let mut j = i + 6;
            while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
                j += 1;
            }
            let start = j;
            while j < b.len() && is_token_byte(b[j]) {
                j += 1;
            }
            if j - start >= 8 {
                v.extend_from_slice(b"Bearer [redacted]");
                i = j;
                continue;
            }
        }
        // z0v1:<address>:<fingerprint>:<secret> (upstream pairing-code format).
        if b[i..].starts_with(b"z0v1:") {
            let mut j = i + 5;
            while j < b.len() && is_pairing_byte(b[j]) {
                j += 1;
            }
            v.extend_from_slice(b"z0v1:[redacted]");
            i = j;
            continue;
        }
        v.push(b[i]);
        i += 1;
    }
    String::from_utf8(v).unwrap_or_else(|_| out)
}

/// `/api/logs?file=z0d&q=&level=all&limit=200`. `secrets` (current token values, see
/// `redact_log`) are masked BEFORE the search filter runs, so a search query can never be used
/// as an oracle for a token value.
pub fn logs_json(root: &Path, params: &HashMap<String, String>, secrets: &[String]) -> String {
    let now = now_unix();
    let files: Vec<J> = LOG_FILES
        .iter()
        .map(|(id, name, rel)| {
            let md = fs::metadata(root.join(rel));
            let size = md.as_ref().map(|m| m.len()).unwrap_or(0) as f64;
            let mtime = md
                .as_ref()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as f64)
                .unwrap_or(0.0);
            J::Obj(vec![
                ("id".into(), J::Str(id.to_string())),
                ("name".into(), J::Str(name.to_string())),
                ("size".into(), J::Num(size)),
                ("mtime".into(), J::Num(mtime)),
                ("exists".into(), J::Bool(md.is_ok())),
            ])
        })
        .collect();
    let want_id = param(params, "file").unwrap_or("z0d");
    let entry = LOG_FILES.iter().find(|(id, _, _)| *id == want_id).unwrap_or(&LOG_FILES[0]);
    let limit = param(params, "limit").and_then(|s| s.parse::<usize>().ok()).unwrap_or(DEFAULT_LOG_LINES).clamp(1, MAX_LOG_LINES);
    let q = param(params, "q").unwrap_or("");
    let level = param(params, "level").unwrap_or("all");
    let path = root.join(entry.2);
    let mut size = 0u64;
    let mut mtime = 0u64;
    if let Ok(md) = fs::metadata(&path) {
        size = md.len();
        mtime = md
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
    }
    match read_tail(&path, LOG_TAIL_BYTES) {
        Some((text, fsize, truncated)) => {
            let text = redact_log(&text, secrets);
            let (lines, total, matched) = filter_lines(&text, q, level, limit);
            let arr: Vec<J> = lines
                .into_iter()
                .map(|(n, t)| J::Obj(vec![("n".into(), J::Num(n as f64)), ("text".into(), J::Str(t))]))
                .collect();
            J::Obj(vec![
                ("now".into(), J::Num(now as f64)),
                ("files".into(), J::Arr(files)),
                ("file".into(), J::Str(entry.0.to_string())),
                ("name".into(), J::Str(entry.1.to_string())),
                ("size".into(), J::Num(fsize as f64)),
                ("mtime".into(), J::Num(mtime as f64)),
                ("truncated".into(), J::Bool(truncated)),
                ("total_lines".into(), J::Num(total as f64)),
                ("matched".into(), J::Num(matched as f64)),
                ("returned".into(), J::Num(arr.len() as f64)),
                ("q".into(), J::Str(q.to_string())),
                ("level".into(), J::Str(level.to_string())),
                ("lines".into(), J::Arr(arr)),
            ])
            .to_json()
        }
        None => J::Obj(vec![
            ("now".into(), J::Num(now as f64)),
            ("files".into(), J::Arr(files)),
            ("file".into(), J::Str(entry.0.to_string())),
            ("name".into(), J::Str(entry.1.to_string())),
            ("size".into(), J::Num(size as f64)),
            ("mtime".into(), J::Num(mtime as f64)),
            ("truncated".into(), J::Bool(false)),
            ("total_lines".into(), J::Num(0.0)),
            ("matched".into(), J::Num(0.0)),
            ("returned".into(), J::Num(0.0)),
            ("q".into(), J::Str(q.to_string())),
            ("level".into(), J::Str(level.to_string())),
            ("missing".into(), J::Bool(true)),
            ("lines".into(), J::Arr(vec![])),
        ])
        .to_json(),
    }
}

/// Address book file (`run/addressbook.json`): validate and normalise `{"contacts":[{label,
/// address}]}`. Public data only (labels + addresses); never holds keys or passphrases.
pub fn validate_addressbook(body: &str) -> Result<String, String> {
    let j = parse_json(body).map_err(|_| "invalid JSON".to_string())?;
    let arr = match j.get("contacts") {
        Some(J::Arr(a)) => a,
        _ => return Err("contacts must be a list".into()),
    };
    if arr.len() > 200 {
        return Err("address book is limited to 200 contacts".into());
    }
    let mut rebuilt: Vec<J> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for c in arr {
        let label = c.get("label").and_then(|v| v.s()).unwrap_or("").trim().to_string();
        let address = c.get("address").and_then(|v| v.s()).unwrap_or("").trim().to_string();
        if label.is_empty() || label.chars().count() > 48 || label.chars().any(|ch| ch.is_control()) {
            return Err("each contact needs a label of 1–48 printable characters".into());
        }
        if address.is_empty() || address.len() > 4300 || !address.chars().all(|ch| ch.is_ascii_alphanumeric()) {
            return Err(format!("contact \"{label}\": the address must be a single z0 address (letters and digits only)"));
        }
        if !(address.starts_with("z0") || address.starts_with("Z0")) {
            return Err(format!("contact \"{label}\": that does not look like a z0 address"));
        }
        let key = label.to_ascii_lowercase();
        if seen.contains(&key) {
            return Err(format!("two contacts share the label \"{label}\""));
        }
        seen.push(key);
        rebuilt.push(J::Obj(vec![("label".into(), J::Str(label)), ("address".into(), J::Str(address))]));
    }
    Ok(J::Obj(vec![("contacts".into(), J::Arr(rebuilt))]).to_json())
}

/// Small helper so `main.rs` can report the request path/query in logs without leaking tokens.
#[allow(dead_code)]
pub fn brief(s: &str) -> String {
    let t: String = s.chars().take(24).collect();
    jstr(&t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("z0-insights-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("logs")).unwrap();
        d
    }

    const SAMPLE: &str = r#"{"now":1798460738,"keeper_alive":true,"storage":{"chain_logical_bytes":41939364187,"chain_allocated_bytes":41980608512,"reclaimed_bytes":0,"growth_mb_per_day":7713.9,"days_left":6.27},"node":{"running":true,"rpc_ok":true,"height":47611,"uptime_secs":1485,"tip_lane_age_secs":0,"stalled":false,"peers":{"count":2}},"voter":{"running":true,"uptime_secs":1465},"miner":{"running":false,"hashrate_mh":null},"wallet":{"unlocked":true,"daemon_running":true},"system":{"cpu_percent":38.43,"cpu_source":"z0d","mem_available_kb":2378416,"mem_total_kb":5760828,"battery_temp_c":28.9,"battery_level":98,"battery_status":"full","thermal_status":0,"usb_powered":true,"ac_powered":false,"storage_total_kb":108306432,"storage_used_kb":58607896,"storage_avail_kb":49567464,"uptime_secs":12301,"dashboard_uptime_secs":1485,"restarts_z0d":0,"network_up":true,"storage_est":{"days_to_stop":5.5,"days_left":6}}}"#;

    #[test]
    fn history_point_extracts_real_metrics() {
        let p = history_point(SAMPLE).unwrap();
        let j = parse_json(&p).unwrap();
        assert_eq!(j.get("t").unwrap().f(), Some(1798460738.0));
        assert_eq!(j.get("height").unwrap().f(), Some(47611.0));
        assert_eq!(j.get("rpc_ok"), Some(&J::Bool(true)));
        assert_eq!(j.get("voter_running"), Some(&J::Bool(true)));
        assert_eq!(j.get("cpu").unwrap().f(), Some(38.43));
        // WP2 C2 (F083): the CPU source is recorded next to the CPU value; restarts_z0d is the
        // since-service-start watchdog counter (fixture aligned: 0, never a reset counter).
        assert_eq!(j.get("cpu_source").and_then(|v| v.s()), Some("z0d"));
        assert_eq!(j.get("restarts").unwrap().f(), Some(0.0));
        assert_eq!(j.get("bat_status").unwrap().s(), Some("full"));
        assert_eq!(j.get("days_to_stop").unwrap().f(), Some(5.5));
        assert_eq!(j.get("net_up"), Some(&J::Bool(true)));
        assert_eq!(j.get("hashrate"), Some(&J::Null));
        // Old samples predate the WP2 D1 fields: they read back as null, never as a value.
        assert_eq!(j.get("sync_state"), Some(&J::Null));
        assert_eq!(j.get("progress_stalled"), Some(&J::Null));
        assert_eq!(j.get("outbound"), Some(&J::Null));
        assert_eq!(j.get("tip_edge"), Some(&J::Null));
        assert!(history_point("not json").is_none());
        assert!(history_point("{}").is_none());
    }

    /// WP2 C2 (D3): a history sample whose keeper_alive is null/unknown stays JSON null (never
    /// Bool(false)); only an explicit false is recorded as false (Reliability counts only false).
    #[test]
    fn history_point_keeps_unknown_keeper_null() {
        let unk = SAMPLE.replace("\"keeper_alive\":true", "\"keeper_alive\":null");
        let j = parse_json(&history_point(&unk).unwrap()).unwrap();
        assert_eq!(j.get("keeper_alive"), Some(&J::Null), "unknown keeper stays null (not counted as down)");
        let down = SAMPLE.replace("\"keeper_alive\":true", "\"keeper_alive\":false");
        let j2 = parse_json(&history_point(&down).unwrap()).unwrap();
        assert_eq!(j2.get("keeper_alive"), Some(&J::Bool(false)), "an explicit false is kept as false");
        let up = parse_json(&history_point(SAMPLE).unwrap()).unwrap();
        assert_eq!(up.get("keeper_alive"), Some(&J::Bool(true)));
        // A status without keeper_alive at all reads back as null too.
        let absent = r#"{"now":1798460738,"system":{"cpu_percent":10.0}}"#;
        let j3 = parse_json(&history_point(absent).unwrap()).unwrap();
        assert_eq!(j3.get("keeper_alive"), Some(&J::Null));
    }

    /// WP3 F036: a history sample recorded while the miner is not running never carries a
    /// hashrate (no flat line continuing after Stop / a guard pause); a running miner's fresh
    /// hashrate is kept.
    #[test]
    fn history_point_never_records_hashrate_while_the_miner_is_stopped() {
        let stopped = r#"{"now":1798460738,"miner":{"running":false,"hashrate_mh":0.42,"shares_sent":12,"shares_ok":12}}"#;
        let j = parse_json(&history_point(stopped).unwrap()).unwrap();
        assert_eq!(j.get("miner"), Some(&J::Bool(false)));
        assert_eq!(j.get("hashrate"), Some(&J::Null), "stopped: hashrate must be null even if the status carried a stale value");
        let running = r#"{"now":1798460738,"miner":{"running":true,"hashrate_mh":0.42,"shares_sent":12,"shares_ok":12}}"#;
        let j2 = parse_json(&history_point(running).unwrap()).unwrap();
        assert_eq!(j2.get("miner"), Some(&J::Bool(true)));
        assert_eq!(j2.get("hashrate").and_then(|v| v.f()), Some(0.42));
        // A running miner with a stale log reports hashrate_mh null in status -> null in history.
        let stale = r#"{"now":1798460738,"miner":{"running":true,"hashrate_mh":null}}"#;
        let j3 = parse_json(&history_point(stale).unwrap()).unwrap();
        assert_eq!(j3.get("miner"), Some(&J::Bool(true)));
        assert_eq!(j3.get("hashrate"), Some(&J::Null));
        // A missing miner block records null, never a number.
        let j4 = parse_json(&history_point(r#"{"now":1798460738}"#).unwrap()).unwrap();
        assert_eq!(j4.get("miner"), Some(&J::Null));
        assert_eq!(j4.get("hashrate"), Some(&J::Null));
    }

    #[test]
    fn history_point_carries_sync_state_progress_and_outbound() {
        let status = r#"{"now":1798460738,"node":{"running":true,"rpc_ok":true,"height":59000,"tip_age_secs":3600,"tip_lane_age_secs":3600,"stalled":true,"sync_state":"catching_up","progress_stalled":false,"peers":{"count":2,"inbound":2,"outbound":0}}}"#;
        let p = history_point(status).unwrap();
        let j = parse_json(&p).unwrap();
        assert_eq!(j.get("sync_state").and_then(|v| v.s()), Some("catching_up"));
        assert_eq!(j.get("progress_stalled"), Some(&J::Bool(false)));
        assert_eq!(j.get("outbound").and_then(|v| v.f()), Some(0.0));
        assert_eq!(j.get("tip_edge").and_then(|v| v.f()), Some(3600.0));
        // Existing fields keep their names and meaning (stalled = tip flag, tip_age = lane age).
        assert_eq!(j.get("stalled"), Some(&J::Bool(true)));
        assert_eq!(j.get("tip_age").and_then(|v| v.f()), Some(3600.0));
        assert_eq!(j.get("peers").and_then(|v| v.f()), Some(2.0));
        // A progress stall sample carries progress_stalled true and the state.
        let stalled = r#"{"now":1798460798,"node":{"running":true,"rpc_ok":true,"height":59000,"tip_age_secs":30,"stalled":false,"sync_state":"stalled","progress_stalled":true,"peers":{"count":3,"outbound":2}}}"#;
        let j2 = parse_json(&history_point(stalled).unwrap()).unwrap();
        assert_eq!(j2.get("sync_state").and_then(|v| v.s()), Some("stalled"));
        assert_eq!(j2.get("progress_stalled"), Some(&J::Bool(true)));
        assert_eq!(j2.get("outbound").and_then(|v| v.f()), Some(2.0));
        assert_eq!(j2.get("stalled"), Some(&J::Bool(false)));
    }

    #[test]
    fn history_roundtrip_seed_and_window() {
        let d = tmpdir("hist");
        // history_json() windows against the real wall clock, so the fixture timestamps must be
        // relative to "now" (a hard-coded epoch silently falls out of the 24 h window a day later).
        let base = now_unix().saturating_sub(240);
        let mut soak = String::new();
        for i in 0..5u64 {
            let line = SAMPLE.replace("1798460738", &(base + i * 60).to_string());
            soak.push_str(&line);
            soak.push('\n');
        }
        fs::write(d.join("logs/soak.jsonl"), soak).unwrap();
        assert_eq!(seed_history(&d), 5);
        assert_eq!(seed_history(&d), 0, "seed runs once");
        assert!(d.join("logs/history.jsonl").exists());
        let now = base + 240;
        let pts = load_history(&d, 1, now);
        assert_eq!(pts.len(), 5);
        // window excludes older points: at now2 the 1 h window starts at base + 120 s
        let pts2 = load_history(&d, 1, base + 3600 + 120);
        assert_eq!(pts2.len(), 3);
        assert_eq!(pts2.first().unwrap().0, base + 120);
        // history_json reports an interval and points
        let mut params = HashMap::new();
        params.insert("hours".into(), "24".into());
        let out = history_json(&d, &params);
        let j = parse_json(&out).unwrap();
        assert_eq!(j.get("total_points").unwrap().f(), Some(5.0));
        assert_eq!(j.get("interval_secs").unwrap().f(), Some(60.0));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn history_downsample_keeps_bounds() {
        let d = tmpdir("down");
        let mut s = String::new();
        for i in 0..(MAX_POINTS as u64 * 3) {
            let status = SAMPLE.replace("1798460738", &(1798460738u64 + i * 60).to_string());
            let line = history_point(&status).unwrap();
            s.push_str(&line);
            s.push('\n');
        }
        fs::write(d.join("logs/history.jsonl"), s).unwrap();
        let now = 1798460738 + MAX_POINTS as u64 * 3 * 60;
        let pts = load_history(&d, 168, now);
        assert!(pts.len() <= MAX_POINTS + 1, "{}", pts.len());
        assert_eq!(pts.first().unwrap().0, 1798460738);
        assert_eq!(pts.last().unwrap().0, 1798460738 + (MAX_POINTS as u64 * 3 - 1) * 60);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn log_filter_levels_search_and_limit() {
        let text = "z0d: listening\nz0d: peer connected\nz0d: RPC error: timeout\nz0d: WARN low storage soon\nz0d: error again\n";
        let (all, total, matched) = filter_lines(text, "", "all", 100);
        assert_eq!((all.len(), total, matched), (5, 5, 5));
        let (errs, _, m) = filter_lines(text, "", "error", 100);
        assert_eq!(errs.len(), 2);
        assert_eq!(m, 2);
        assert!(errs.iter().all(|(_, l)| l.to_ascii_lowercase().contains("error")));
        let (warns, _, _) = filter_lines(text, "", "warn", 100);
        assert_eq!(warns.len(), 1);
        assert!(warns[0].1.contains("WARN"));
        let (q, _, _) = filter_lines(text, "PEER", "all", 100);
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].0, 2);
        let (last2, _, matched2) = filter_lines(text, "", "all", 2);
        assert_eq!((last2.len(), matched2), (2, 5));
        assert_eq!(last2[0].0, 4);
    }

    #[test]
    fn logs_json_lists_files_and_reads_tail() {
        let d = tmpdir("logs");
        fs::write(d.join("logs/z0d.log"), "line one\nline two error\nline three\n").unwrap();
        let mut p = HashMap::new();
        p.insert("file".into(), "z0d".into());
        p.insert("q".into(), "error".into());
        let j = parse_json(&logs_json(&d, &p, &[])).unwrap();
        assert_eq!(j.get("file").unwrap().s(), Some("z0d"));
        assert_eq!(j.get("matched").unwrap().f(), Some(1.0));
        assert_eq!(j.get("lines").unwrap().idx(0).unwrap().get("n").unwrap().f(), Some(2.0));
        let files = j.get("files").unwrap();
        match files {
            J::Arr(a) => assert!(a.len() >= 6),
            _ => panic!("files"),
        }
        let _ = fs::remove_dir_all(&d);
    }

    /// F091: redact_log masks exact current tokens and credential patterns, and leaves ordinary
    /// log lines (including UTF-8, short token= values and normal z0d lines) byte-identical.
    #[test]
    fn logs_json_redacts_known_secrets_patterns_and_keeps_normal_lines() {
        let dash = "d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5";
        let rpc = "a1b2c3d4e5f60718293a4b5c6d7e8f90";
        let wrpc = "99887766554433221100ffeeddccbbaa";
        let secrets = vec![dash.to_string(), rpc.to_string(), wrpc.to_string(), "shortsecret".to_string()];
        let cookie = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let bearer = "AbCdEf0123456789AbCdEf0123456789AbCdEf0123456789AbCdEf0123456789";
        let hex32 = "fedcba9876543210fedcba9876543210";
        let pair_secret = "Q".repeat(80);
        let text = format!(
            "z0d: listening on 127.0.0.1:9930\n\
             z0d: open {dash} rpc {rpc} wallet {wrpc}\n\
             z0d: cookie z0dash={cookie}; Path=/\n\
             z0d: header Authorization: Bearer {bearer}\n\
             z0d: lower bearer    {bearer} ok\n\
             z0d: form token={hex32}\n\
             z0d: json \"token\":\"{hex32}\"\n\
             z0d: pairing code z0v1:z0addr1test:{hex32}:{pair_secret} end\n\
             z0d: short token=abc stays and shortsecret stays\n\
             z0d: café ✓ 日本語 — normal UTF-8 line\n"
        );
        let out = redact_log(&text, &secrets);
        for s in [dash, rpc, wrpc, cookie, bearer, hex32, pair_secret.as_str()] {
            assert!(!out.contains(s), "secret leaked: {s}");
        }
        assert_eq!(out.matches("[redacted]").count(), 9, "{out}");
        assert!(out.contains("z0d: open [redacted] rpc [redacted] wallet [redacted]\n"), "{out}");
        assert!(out.contains("z0d: cookie z0dash=[redacted]; Path=/\n"), "{out}");
        assert!(out.contains("z0d: header Authorization: Bearer [redacted]\n"), "{out}");
        assert!(out.contains("z0d: lower Bearer [redacted] ok\n"), "{out}");
        assert!(out.contains("z0d: form token=[redacted]\n"), "{out}");
        assert!(out.contains("z0d: json \"token\":\"[redacted]\"\n"), "{out}");
        assert!(out.contains("z0d: pairing code z0v1:[redacted] end\n"), "{out}");
        // Short values, ordinary lines, UTF-8, line count and the trailing newline are preserved.
        assert!(out.contains("z0d: short token=abc stays and shortsecret stays\n"), "{out}");
        assert!(out.contains("z0d: café ✓ 日本語 — normal UTF-8 line\n"), "{out}");
        assert_eq!(out.lines().count(), text.lines().count());
        assert!(out.ends_with('\n'));
        // Ordinary log text with no markers is byte-identical.
        for normal in ["z0d: loading block 1\npeer connected\n", "z0d: RPC error: timeout\n", "normal line", ""] {
            assert_eq!(redact_log(normal, &[]), normal);
        }
        // Secrets shorter than 16 characters are never exact-replaced.
        assert_eq!(redact_log("x shortsecret y 1234567890123456", &["shortsecret".into(), "1234567890123456".into()]), "x shortsecret y [redacted]");
    }

    /// F6/F10/F17: a voter pairing code whose address is a bracketed IPv6 literal (with or
    /// without a zone id) is fully masked to `z0v1:[redacted]` — no address, fingerprint or
    /// 80-hex pairing secret survives (previously the run stopped at '[').
    #[test]
    fn redact_log_masks_bracketed_ipv6_pairing_codes() {
        let fp = "00112233445566778899aabbccddeeff";
        let secret = "ab".repeat(40);
        let text = format!(
            "z0d: pairing code z0v1:[::1]:39771:{fp}:{secret} end\n\
             z0d: pairing code z0v1:[fd00::1%wlan0]:39771:{fp}:{secret} end\n\
             z0d: pairing code z0v1:[2001:db8::1]:39771:{fp}:{secret}\n\
             z0d: pairing code z0v1:[fd00::1%wlan0]:39771:{fp}:{secret}), done\n\
             z0d: pairing code z0v1:z0addr1test:{fp}:{secret} end\n"
        );
        let out = redact_log(&text, &[]);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], "z0d: pairing code z0v1:[redacted] end", "{out}");
        assert_eq!(lines[1], "z0d: pairing code z0v1:[redacted] end", "{out}");
        assert_eq!(lines[2], "z0d: pairing code z0v1:[redacted]", "{out}");
        assert_eq!(lines[3], "z0d: pairing code z0v1:[redacted]), done", "{out}");
        assert_eq!(lines[4], "z0d: pairing code z0v1:[redacted] end", "{out}");
        assert_eq!(out.matches("z0v1:[redacted]").count(), 5, "{out}");
        // Nothing of the paired values leaks after `z0v1:`.
        for s in [fp, secret.as_str()] {
            assert!(!out.contains(s), "secret leaked: {s}: {out}");
        }
        for s in ["z0v1:[::", "z0v1:[fd00", "z0v1:[2001", "%wlan0]:39771", "]:39771:"] {
            assert!(!out.contains(s), "pairing residue leaked: {s}: {out}");
        }
        assert_eq!(out.lines().count(), text.lines().count());
        // A bracket run that is not after `z0v1:` is ordinary text (byte-identical).
        let normal = "z0d: voter in [fd00::1%wlan0]:39771 answering\n";
        assert_eq!(redact_log(normal, &[]), normal);
    }

    /// F091: logs_json redacts before filtering, so searching for a raw secret returns nothing
    /// and the line numbers of other matches are unchanged.
    #[test]
    fn logs_json_redacts_before_filtering_and_keeps_line_numbers() {
        let d = tmpdir("logsredact");
        let token = "tok0123456789abcdef0123456789abcdef0123456789abcdef0123456789ab";
        let log = format!(
            "line one error\n\
             z0d: opened with credential {token}\n\
             line three error\n\
             z0d: something else\n"
        );
        fs::write(d.join("logs/z0d.log"), &log).unwrap();
        let secrets = vec![token.to_string()];
        let mut p = HashMap::new();
        p.insert("file".into(), "z0d".into());
        let raw = logs_json(&d, &p, &secrets);
        assert!(!raw.contains(token), "the raw token must not be returned");
        let j = parse_json(&raw).unwrap();
        assert_eq!(j.get("total_lines").unwrap().f(), Some(4.0));
        assert_eq!(j.get("matched").unwrap().f(), Some(4.0));
        assert_eq!(j.get("returned").unwrap().f(), Some(4.0));
        let lines = j.get("lines").unwrap();
        assert_eq!(lines.idx(1).unwrap().get("n").unwrap().f(), Some(2.0));
        assert_eq!(lines.idx(1).unwrap().get("text").unwrap().s(), Some("z0d: opened with credential [redacted]"));
        assert_eq!(lines.idx(3).unwrap().get("n").unwrap().f(), Some(4.0));
        // Searching for the raw secret finds nothing (redaction precedes filter_lines).
        p.insert("q".into(), token.to_string());
        let jq = parse_json(&logs_json(&d, &p, &secrets)).unwrap();
        assert_eq!(jq.get("matched").unwrap().f(), Some(0.0), "searching for the raw secret matches nothing");
        assert_eq!(jq.get("returned").unwrap().f(), Some(0.0));
        assert!(matches!(jq.get("lines"), Some(J::Arr(a)) if a.is_empty()));
        // Filtering on other text keeps the original 1-based line numbers.
        p.insert("q".into(), "error".into());
        let je = parse_json(&logs_json(&d, &p, &secrets)).unwrap();
        assert_eq!(je.get("matched").unwrap().f(), Some(2.0));
        let el = je.get("lines").unwrap();
        assert_eq!(el.idx(0).unwrap().get("n").unwrap().f(), Some(1.0));
        assert_eq!(el.idx(1).unwrap().get("n").unwrap().f(), Some(3.0));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn addressbook_validation() {
        let ok = validate_addressbook(r#"{"contacts":[{"label":"Alice","address":"z0123abc"}]}"#).unwrap();
        assert!(ok.contains("Alice"));
        assert!(validate_addressbook(r#"{"contacts":[{"label":"","address":"z0123"}]}"#).is_err());
        assert!(validate_addressbook(r#"{"contacts":[{"label":"A","address":"bad addr!"}]}"#).is_err());
        assert!(validate_addressbook(r#"{"contacts":[{"label":"A","address":"z01"},{"label":"a","address":"z02"}]}"#).is_err());
        assert!(validate_addressbook("[]").is_err());
    }
}
