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
        ("voter_running", flag(sel(v, "running"))),
        ("keeper_alive", flag(j.get("keeper_alive"))),
        ("cpu", num(sel(s, "cpu_percent"))),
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
        ("hashrate", num(sel(m, "hashrate_mh"))),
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

/// `/api/logs?file=z0d&q=&level=all&limit=200`
pub fn logs_json(root: &Path, params: &HashMap<String, String>) -> String {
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

    const SAMPLE: &str = r#"{"now":1798460738,"keeper_alive":true,"storage":{"chain_logical_bytes":41939364187,"chain_allocated_bytes":41980608512,"reclaimed_bytes":0,"growth_mb_per_day":7713.9,"days_left":6.27},"node":{"running":true,"rpc_ok":true,"height":47611,"uptime_secs":1485,"tip_lane_age_secs":0,"stalled":false,"peers":{"count":2}},"voter":{"running":true,"uptime_secs":1465},"miner":{"running":false,"hashrate_mh":null},"wallet":{"unlocked":true,"daemon_running":true},"system":{"cpu_percent":38.43,"mem_available_kb":2378416,"mem_total_kb":5760828,"battery_temp_c":28.9,"battery_level":98,"battery_status":"full","thermal_status":0,"usb_powered":true,"ac_powered":false,"storage_total_kb":108306432,"storage_used_kb":58607896,"storage_avail_kb":49567464,"uptime_secs":12301,"dashboard_uptime_secs":1485,"restarts_z0d":1,"network_up":true,"storage_est":{"days_to_stop":5.5,"days_left":6}}}"#;

    #[test]
    fn history_point_extracts_real_metrics() {
        let p = history_point(SAMPLE).unwrap();
        let j = parse_json(&p).unwrap();
        assert_eq!(j.get("t").unwrap().f(), Some(1798460738.0));
        assert_eq!(j.get("height").unwrap().f(), Some(47611.0));
        assert_eq!(j.get("rpc_ok"), Some(&J::Bool(true)));
        assert_eq!(j.get("voter_running"), Some(&J::Bool(true)));
        assert_eq!(j.get("cpu").unwrap().f(), Some(38.43));
        assert_eq!(j.get("bat_status").unwrap().s(), Some("full"));
        assert_eq!(j.get("days_to_stop").unwrap().f(), Some(5.5));
        assert_eq!(j.get("net_up"), Some(&J::Bool(true)));
        assert_eq!(j.get("hashrate"), Some(&J::Null));
        assert!(history_point("not json").is_none());
        assert!(history_point("{}").is_none());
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
        let j = parse_json(&logs_json(&d, &p)).unwrap();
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
