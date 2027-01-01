//! z0-dashboard: lightweight management dashboard for the Gabara Z0 Node app (z0 node + voter).
//! Pure std (no external crates). Appends one full status JSON line per minute to
//! `<base>/logs/soak.jsonl` (the stability-test record) and writes control actions to
//! `<base>/run/ctl`, which the Android app's NodeService executes. Started by the app with
//! `--base <files/z0> --listen 127.0.0.1:8080` (loopback only).
//!
//! Auth: the token is in `<base>/run/dashboard-token` (generated on first start, 0600).
//! Every route requires the `z0dash` cookie except GET / (login page) and POST /login.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{Read, Seek, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[allow(dead_code)]
mod alerts;
#[allow(dead_code)]
mod autobond;
mod forecast;
mod insights;
mod sha256;
#[allow(dead_code)]
mod viewwatch;
mod vote_journal;
mod wallet;

// ---------------------------------------------------------------------------------------------
// Minimal JSON
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
    /// Pre-serialised JSON text emitted verbatim by `to_json`. Used only by the v3.2.0
    /// additional-scope routes to carry exact-integer / prebuilt JSON objects inside
    /// `/api/status` (f64 cannot represent atom amounts above 2^53 exactly).
    Raw(String),
}

impl J {
    fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::Obj(v) => v.iter().find(|(a, _)| a == k).map(|(_, b)| b),
            _ => None,
        }
    }
    fn idx(&self, i: usize) -> Option<&J> {
        match self {
            J::Arr(v) => v.get(i),
            _ => None,
        }
    }
    fn f(&self) -> Option<f64> {
        match self {
            J::Num(n) => Some(*n),
            _ => None,
        }
    }
    fn s(&self) -> Option<&str> {
        match self {
            J::Str(s) => Some(s),
            _ => None,
        }
    }
    fn b(&self) -> Option<bool> {
        match self {
            J::Bool(b) => Some(*b),
            _ => None,
        }
    }
    /// Path lookup: "a.b.0.c"
    #[allow(dead_code)]
    fn path(&self, p: &str) -> Option<&J> {
        let mut cur = self;
        for part in p.split('.') {
            cur = match part.parse::<usize>() {
                Ok(i) => cur.idx(i)?,
                Err(_) => cur.get(part)?,
            };
        }
        Some(cur)
    }
    fn to_json(&self) -> String {
        match self {
            J::Null => "null".into(),
            J::Bool(b) => b.to_string(),
            J::Num(n) => {
                if n.fract() == 0.0 && n.abs() < 9e15 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n}")
                }
            }
            J::Str(s) => jstr(s),
            J::Arr(v) => format!("[{}]", v.iter().map(|x| x.to_json()).collect::<Vec<_>>().join(",")),
            J::Obj(v) => format!("{{{}}}", v.iter().map(|(k, x)| format!("{}:{}", jstr(k), x.to_json())).collect::<Vec<_>>().join(",")),
            J::Raw(s) => s.clone(),
        }
    }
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

/// F094: maximum number of nested containers ({ / [) the JSON parser accepts. Pre-auth bodies
/// such as '{[[[…' are parsed by the handler thread before any authentication, so the depth is
/// bounded (64 nested containers still parse; the 65th returns "json nesting too deep").
const MAX_JSON_DEPTH: usize = 64;

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }
    fn val(&mut self) -> Result<J, String> {
        self.val_at(0)
    }
    /// Parse one value; `depth` is the number of containers already open around it.
    fn val_at(&mut self, depth: usize) -> Result<J, String> {
        self.ws();
        let c = *self.b.get(self.i).ok_or("eof")?;
        match c {
            b'{' => {
                if depth >= MAX_JSON_DEPTH {
                    return Err("json nesting too deep".into());
                }
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(J::Obj(v));
                }
                loop {
                    self.ws();
                    let k = match self.val_at(depth + 1)? {
                        J::Str(s) => s,
                        _ => return Err("key".into()),
                    };
                    self.ws();
                    if self.b.get(self.i) != Some(&b':') {
                        return Err(":".into());
                    }
                    self.i += 1;
                    let x = self.val_at(depth + 1)?;
                    v.push((k, x));
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(J::Obj(v));
                        }
                        _ => return Err("obj".into()),
                    }
                }
            }
            b'[' => {
                if depth >= MAX_JSON_DEPTH {
                    return Err("json nesting too deep".into());
                }
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(J::Arr(v));
                }
                loop {
                    v.push(self.val_at(depth + 1)?);
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(J::Arr(v));
                        }
                        _ => return Err("arr".into()),
                    }
                }
            }
            b'"' => {
                self.i += 1;
                let mut s = String::new();
                loop {
                    let c = *self.b.get(self.i).ok_or("eof str")?;
                    self.i += 1;
                    match c {
                        b'"' => return Ok(J::Str(s)),
                        b'\\' => {
                            let e = *self.b.get(self.i).ok_or("eof esc")?;
                            self.i += 1;
                            match e {
                                b'"' => s.push('"'),
                                b'\\' => s.push('\\'),
                                b'/' => s.push('/'),
                                b'n' => s.push('\n'),
                                b'r' => s.push('\r'),
                                b't' => s.push('\t'),
                                b'b' => s.push('\u{8}'),
                                b'f' => s.push('\u{c}'),
                                b'u' => {
                                    let h = std::str::from_utf8(self.b.get(self.i..self.i + 4).ok_or("eof u")?).map_err(|_| "u")?;
                                    let n = u32::from_str_radix(h, 16).map_err(|_| "hex")?;
                                    self.i += 4;
                                    s.push(char::from_u32(n).unwrap_or('\u{fffd}'));
                                }
                                _ => return Err("esc".into()),
                            }
                        }
                        _ => {
                            // copy a run of plain bytes (UTF-8 safe: push bytes then validate)
                            let start = self.i - 1;
                            let mut end = self.i;
                            while end < self.b.len() && !matches!(self.b[end], b'"' | b'\\') {
                                end += 1;
                            }
                            let chunk = std::str::from_utf8(&self.b[start..end]).map_err(|_| "utf8")?;
                            s.push_str(chunk);
                            self.i = end;
                        }
                    }
                }
            }
            b't' => {
                if self.b[self.i..].starts_with(b"true") {
                    self.i += 4;
                    Ok(J::Bool(true))
                } else {
                    Err("t".into())
                }
            }
            b'f' => {
                if self.b[self.i..].starts_with(b"false") {
                    self.i += 5;
                    Ok(J::Bool(false))
                } else {
                    Err("f".into())
                }
            }
            b'n' => {
                if self.b[self.i..].starts_with(b"null") {
                    self.i += 4;
                    Ok(J::Null)
                } else {
                    Err("n".into())
                }
            }
            _ => {
                let start = self.i;
                while self.i < self.b.len() && matches!(self.b[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    self.i += 1;
                }
                let t = std::str::from_utf8(&self.b[start..self.i]).map_err(|_| "num")?;
                t.parse::<f64>().map(J::Num).map_err(|_| "num".into())
            }
        }
    }
}

fn parse_json(s: &str) -> Result<J, String> {
    let mut p = P { b: s.as_bytes(), i: 0 };
    let v = p.val()?;
    Ok(v)
}

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Build version embedded at compile time (`Z0_BUILD_VERSION=2.0.0-rc1 cargo build`); the live
/// value comes from `<base>/run/app-version`, written by the Android app on every service start.
const BUILD_VERSION: &str = match option_env!("Z0_BUILD_VERSION") {
    Some(v) => v,
    None => "dev",
};

/// Start time of a process in clock ticks since boot, from `/proc/<pid>/stat` field 22. The
/// command name (field 2) can contain spaces and parentheses, so parse from the last ')'.
fn parse_stat_starttime(stat: &str) -> Option<u64> {
    let after = &stat[stat.rfind(')')? + 1..];
    after.split_whitespace().nth(19)?.parse::<u64>().ok()
}

/// Seconds since boot: `/proc/uptime` when readable; Android forbids it to apps, so fall back
/// to the kernel boot time in `/proc/stat` (`btime <unix seconds>`) against the wall clock.
fn uptime_secs(now: u64) -> Option<f64> {
    if let Ok(s) = fs::read_to_string("/proc/uptime") {
        if let Some(v) = s.split_whitespace().next().and_then(|x| x.parse::<f64>().ok()) {
            return Some(v);
        }
    }
    let stat = fs::read_to_string("/proc/stat").ok()?;
    let btime: f64 = stat.lines().find_map(|l| l.strip_prefix("btime ")).and_then(|v| v.trim().parse().ok())?;
    let up = now as f64 - btime;
    (up >= -2.0).then(|| up.max(0.0))
}

/// Seconds a process has been running (boot uptime minus `/proc/<pid>/stat` starttime, USER_HZ 100
/// on Linux and Android aarch64/x86_64). None when the process is gone or unreadable.
fn proc_uptime_secs(pid: u32) -> Option<f64> {
    let up = uptime_secs(now_unix())?;
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let start_ticks = parse_stat_starttime(&stat)?;
    let secs = up - start_ticks as f64 / 100.0;
    (secs >= -2.0).then(|| secs.max(0.0))
}

/// WP2 D3: keeper heartbeat freshness window (seconds). Must equal KeeperHeartbeat.MAX_AGE_SECS.
const KEEPER_HEARTBEAT_MAX_AGE_SECS: u64 = 10;
/// WP2 F108: a manager.state uptime sample is trusted only when its pid matches the live
/// process and the sample is at most this old (seconds).
const MSTATE_UPTIME_MAX_AGE_SECS: u64 = 45;

/// WP2 D3: (keeper_alive, keeper_heartbeat_age_secs). The heartbeat file written by NodeService
/// every tick (`run/keeper.heartbeat`, "<epoch_secs> <pid>\n") wins: fresh (<= 10 s) =>
/// Some(true), stale or unparseable => Some(false), age None when unparseable. Without a
/// heartbeat file the desktop/legacy `run/keeper.pid` + /proc probe is a fallback ONLY — never
/// on Android, where /proc/<app pid> is not a valid liveness probe (F030/F082).
fn keeper_state(root: &Path, now: u64) -> (Option<bool>, Option<u64>) {
    if let Ok(text) = fs::read_to_string(root.join("run/keeper.heartbeat")) {
        let epoch = text.split_whitespace().next().and_then(|x| x.parse::<u64>().ok());
        return match epoch {
            Some(e) => {
                let age = now.saturating_sub(e); // a future epoch clamps to age 0 (alive)
                (Some(age <= KEEPER_HEARTBEAT_MAX_AGE_SECS), Some(age))
            }
            None => (Some(false), None),
        };
    }
    if cfg!(target_os = "android") {
        return (None, None);
    }
    match fs::read_to_string(root.join("run/keeper.pid")).ok().and_then(|s| s.trim().parse::<u32>().ok()) {
        Some(p) => (Some(Path::new(&format!("/proc/{p}")).exists()), None),
        None => (None, None),
    }
}

/// WP2 F108: an uptime sample from run/manager.state is used only when it belongs to the live
/// pid (`*_pid` equals the pid found right now) and is fresh (`*_uptime_at` within 45 s of now).
/// After a respawn the old process's sample is ignored (an honest gap, never the old uptime).
fn mstate_uptime(m: &J, pid_key: &str, up_key: &str, at_key: &str, live_pid: Option<u32>, now: u64) -> Option<f64> {
    let live = live_pid?;
    let mpid = m.get(pid_key)?.f()?;
    if mpid <= 0.0 || mpid as u32 != live {
        return None;
    }
    let at = m.get(at_key)?.f()?;
    if at <= 0.0 || now.saturating_sub(at as u64) > MSTATE_UPTIME_MAX_AGE_SECS {
        return None;
    }
    m.get(up_key)?.f()
}

/// WP2 F083: label where the CPU percentage comes from. The device-wide /proc/stat reading on
/// a desktop is "device" (all cores); Android denies /proc/stat to apps, so the app's z0d-only
/// percentage (one core = 100 %, may exceed 100 %) is "z0d"; neither => null.
fn cpu_with_source(device: J, z0d: Option<f64>) -> (J, Option<&'static str>) {
    if device.f().is_some() {
        (device, Some("device"))
    } else if let Some(c) = z0d {
        (J::Num(c), Some("z0d"))
    } else {
        (J::Null, None)
    }
}

/// WP2 F108: the voter process is alive while z0d is absent — a stopping/orphaned voter.
fn voter_stopping(voter_pids: &[u32], z0d_pids: &[u32]) -> bool {
    !voter_pids.is_empty() && z0d_pids.is_empty()
}

/// WP2 C2 review (G6): the migration fields reported by status() from run/manager.state.
/// Trusted only while the state is fresh (D-spec freshness, MANAGER_STATE_FRESH_SECS) and no
/// z0d is running: a stale payload or a state left over after the service moved on (z0d is back
/// up) never reports a pending or blocked update. A blocked migration carries its reason only;
/// a deferred one its note only.
fn migration_view(fresh: bool, pending: bool, blocked: bool, reason: &str, note: &str, z0d_running: bool) -> (bool, bool, String, String) {
    if !(fresh && pending && !z0d_running) {
        return (false, false, String::new(), String::new());
    }
    (true, blocked, if blocked { reason.to_string() } else { String::new() }, note.to_string())
}

/// WP2 F034: the miner guard view from manager.state "miner_state" (want, paused, paused_reason,
/// paused_detail, paused_since, rate_limited). Absent or malformed state reports paused false
/// and null fields.
fn miner_guard_view(mstate: &J) -> Vec<(String, J)> {
    let ms = mstate.get("miner_state");
    let b = |k: &str| ms.and_then(|m| m.get(k)).and_then(|v| v.b()).unwrap_or(false);
    let s = |k: &str| ms.and_then(|m| m.get(k)).and_then(|v| v.s().map(|x| x.to_string())).filter(|x| !x.is_empty());
    vec![
        ("want".into(), J::Bool(b("want"))),
        ("paused".into(), J::Bool(b("paused"))),
        ("paused_reason".into(), s("reason").map(J::Str).unwrap_or(J::Null)),
        ("paused_detail".into(), s("detail").map(J::Str).unwrap_or(J::Null)),
        ("paused_since".into(), ms.and_then(|m| m.get("paused_since")).and_then(|v| v.f()).filter(|v| v.is_finite()).map(J::Num).unwrap_or(J::Null)),
        ("rate_limited".into(), J::Bool(b("rate_limited"))),
    ]
}

/// WP3 F004 (D2, one-shot mining): the miner guard view with the "want" flag taken from
/// run/miner.want — the authoritative file the service deletes on Stop miner / stop-all /
/// service destroy — instead of the 30 s manager.state sample. Without want the miner is
/// stopped, never "paused": the guard's stale pause fields are cleared.
fn miner_state_fields(mstate: &J, want: bool) -> Vec<(String, J)> {
    let mut v = miner_guard_view(mstate);
    let set = |v: &mut Vec<(String, J)>, k: &str, val: J| {
        if let Some(e) = v.iter_mut().find(|(n, _)| n == k) {
            e.1 = val;
        }
    };
    set(&mut v, "want", J::Bool(want));
    if !want {
        set(&mut v, "paused", J::Bool(false));
        set(&mut v, "paused_reason", J::Null);
        set(&mut v, "paused_detail", J::Null);
        set(&mut v, "paused_since", J::Null);
        set(&mut v, "rate_limited", J::Bool(false));
    }
    v
}

/// WP3 F005: the argv fields of a saved run/miner.json (or the active-args file), normalized
/// the same way the service spawns z0-miner: trimmed address, default pool site / rig, workers
/// clamped to 1..64. None when the object has no reward address.
fn miner_argv_fields(j: &J) -> Option<(String, String, String, u32)> {
    let addr = j.get("address").and_then(|v| v.s()).map(|s| s.trim().to_string()).unwrap_or_default();
    if addr.is_empty() {
        return None;
    }
    let site = j.get("pool_site").and_then(|v| v.s()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "https://pool.z0.network".into());
    let rig = j.get("rig").and_then(|v| v.s()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "rig1".into());
    let workers = (j.get("cpu_workers").and_then(|v| v.f()).unwrap_or(1.0) as u64).clamp(1, 64) as u32;
    Some((addr, site, rig, workers))
}

/// WP3 F005: true when any argv field (reward address, pool site, rig, configured CPU workers)
/// of the saved config differs from the arguments the running miner was spawned with. Live
/// fields (temp_limit_c, charging_only) never require a restart.
fn miner_restart_pending(saved: &J, active: &J) -> bool {
    match (miner_argv_fields(saved), miner_argv_fields(active)) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    }
}

/// WP3 F088: the Performance profile's miner worker cap (the same rule as
/// NodeService.perfMinerCap: low = 1, balanced = 2, custom = miner_max_workers; other profiles
/// do not cap).
fn perf_miner_cap(perf: &J) -> Option<(u32, String)> {
    let prof = perf.get("profile").and_then(|v| v.s()).unwrap_or("auto");
    match prof {
        "low" => Some((1, "low".into())),
        "balanced" => Some((2, "balanced".into())),
        "custom" => perf.get("miner_max_workers").and_then(|v| v.f()).map(|m| (m as u64).clamp(1, 64) as u32).map(|c| (c, "custom".into())),
        _ => None,
    }
}

/// WP3 review fix (F088): effective workers of the running miner and the profile cap ONLY when
/// it actually reduced the configured workers — (effective_workers, perf_cap, perf_profile).
/// run/miner.active.json is written by NodeService with perf_cap/perf_profile already cleared
/// when the configured workers fit the cap (MinerActive.appliedCap); this second check also
/// drops a cap recorded by an older active file whose effective_workers equals cpu_workers, so
/// the dashboard never says "capped" when nothing was capped (same rule as the stopped state).
fn active_miner_workers(a: &J) -> (u32, Option<u32>, Option<String>) {
    let configured = (a.get("cpu_workers").and_then(|v| v.f()).unwrap_or(1.0) as u64).clamp(1, 64) as u32;
    let eff = a.get("effective_workers").and_then(|v| v.f()).map(|x| (x as u64).clamp(1, 64) as u32).unwrap_or(configured);
    let cap = a.get("perf_cap").and_then(|v| v.f()).map(|x| x as u32).filter(|x| *x > 0);
    let prof = a.get("perf_profile").and_then(|v| v.s()).filter(|s| !s.is_empty()).map(|s| s.to_string());
    match cap {
        Some(c) if eff < configured => (eff, Some(c), prof),
        _ => (eff, None, None),
    }
}

/// WP3 review fix (F035): a numeric reading from run/manager.state; a negative value (-1 is
/// what NodeService wrote before the first sample: thermal, battery_temp, free_mb) is "unknown"
/// (None), never a temperature.
fn mstate_reading(mstate: &J, k: &str) -> Option<f64> {
    mstate.get(k).and_then(|v| v.f()).filter(|v| v.is_finite() && *v >= 0.0)
}

/// WP3 F035: the effective battery-temperature limit of the miner guard: the configured value
/// clamped to 30..45 °C (the service's hard 45 °C ceiling).
fn miner_temp_limit_effective(cfg: Option<&J>) -> f64 {
    cfg.and_then(|c| c.get("temp_limit_c")).and_then(|v| v.f()).map(|t| t.clamp(30.0, 45.0)).unwrap_or(40.0)
}

const MINER_LOG_FRESH_SECS: i64 = 60;

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// WP3 F036: the UTC timestamp at the start of a z0-miner log line ("[2026-01-01T00:00:10Z INFO
/// ...]") as unix seconds; None when the line carries no such timestamp.
fn parse_log_utc(line: &str) -> Option<i64> {
    let s = line.trim_start().strip_prefix('[')?;
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' || b[19] != b'Z' {
        return None;
    }
    let num = |a: usize, n: usize| -> Option<i64> { std::str::from_utf8(&b[a..a + n]).ok()?.parse::<i64>().ok() };
    let (y, mo, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (h, mi, se) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || !(0..=23).contains(&h) || !(0..=59).contains(&mi) || !(0..=60).contains(&se) {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + se)
}

/// WP3 F036: miner.log tail -> (hashrate MH/s, shares sent, accepted, rejected, z0 blocks,
/// fresh). `fresh` is true only when a hashrate line exists and its own UTC timestamp (else the
/// log file's mtime, `mtime`) is within MINER_LOG_FRESH_SECS of `now` — a stopped or hung miner
/// never reports an old hashrate as live.
fn parse_miner_log_status(mlog: &str, now: i64, mtime: Option<i64>) -> (Option<f64>, Option<u64>, Option<u64>, Option<u64>, Option<u64>, bool) {
    let mut hashrate_mh = None;
    let mut line_ts: Option<i64> = None;
    for line in mlog.lines() {
        if let Some(h) = parse_hashrate_mh(line) {
            hashrate_mh = Some(h);
            line_ts = parse_log_utc(line);
        }
    }
    let (_, sent, ok, bad, zblk) = parse_miner_log(mlog);
    let ts = line_ts.or(mtime);
    let fresh = hashrate_mh.is_some() && ts.map_or(false, |t| {
        let age = now - t;
        age <= MINER_LOG_FRESH_SECS && age >= -5
    });
    (hashrate_mh, sent, ok, bad, zblk, fresh)
}

/// Bech32 / Bech32m polymod over 5-bit values (BIP-173 / BIP-350).
fn bech32_polymod(values: &[u8]) -> u32 {
    const GEN: [u32; 5] = [0x3b6a_57b2, 0x2650_8e6d, 0x1ea1_19fa, 0x3d42_33dd, 0x2a14_62b3];
    let mut chk: u32 = 1;
    for &v in values {
        let b = chk >> 25;
        chk = ((chk & 0x1ff_ffff) << 5) ^ (v as u32);
        for (i, g) in GEN.iter().enumerate() {
            if (b >> i) & 1 != 0 {
                chk ^= g;
            }
        }
    }
    chk
}

fn bech32_charset_val(c: char) -> Option<u8> {
    "qpzry9x8gf2tvdw0s3jn54khce6mua7l".find(c).map(|i| i as u8)
}

/// WP3 F033: validate a reward address against the documented z0 mainnet address format
/// (native/z0 crates/z0-address: Bech32m, hrp "z0", separator '1', 6 checksum characters; the
/// single address version 0x01 carries the 1789-byte receive identity, so a mainnet address is
/// exactly 2873 characters: "z01" + 2864 data characters + 6 checksum characters, the first
/// data character 'q'). z0-miner itself only checks the case-sensitive "z01" prefix
/// (native/z0-Miner endpoint.rs check_address: `address.starts_with("z01")`, Network::Main)
/// and relies on the pool to refuse anything else, so a bad or truncated address used to save
/// silently and fail in the miner's log; this holds the documented format instead (it does not
/// re-run the F4Jumble / ML-KEM capability decode, which only the official wallet and node can
/// do). Case follows z0-address's decoder: addresses are encoded in lower case, all-lower or
/// all-upper is accepted (the wallet's Receive QR is upper case for QR alphanumeric mode —
/// z0-address qr_text), mixed case is refused; write_miner_config then STORES the canonical
/// lower-case form, because z0-miner's prefix test is case-sensitive and an upper-case address
/// saved verbatim would be rejected by the miner (WP3 review fix, F033).
fn validate_z0_mainnet_address(address: &str) -> Result<(), String> {
    let a = address.trim();
    if a.is_empty() {
        return Err("mining needs a reward address (copy it from your wallet's Receive page)".into());
    }
    if a.len() > 4296 {
        return Err("the reward address is too long".into());
    }
    if !a.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("the reward address contains unexpected characters".into());
    }
    let lower = a.to_ascii_lowercase();
    let upper = a.to_ascii_uppercase();
    if a != lower && a != upper {
        return Err("the reward address mixes upper and lower case".into());
    }
    if !lower.starts_with("z01") {
        return Err(if lower.starts_with("z0t1") || lower.starts_with("z0dev1") {
            "this is a test-network address (z0t1… / z0dev1…) — the pool miner needs a mainnet reward address starting with z01".into()
        } else {
            "the reward address is not a z0 mainnet address (mainnet addresses start with z01)".into()
        });
    }
    if lower.len() != 2873 {
        return Err(format!("the reward address is not a complete z0 mainnet address ({} characters; a mainnet address has 2873 characters — copy it again from your wallet's Receive page)", a.len()));
    }
    let data_part = &lower[3..];
    let mut vals: Vec<u8> = Vec::with_capacity(data_part.len());
    for (i, c) in data_part.chars().enumerate() {
        match bech32_charset_val(c) {
            Some(v) => vals.push(v),
            None => return Err(format!("the reward address has an invalid character '{}' at position {}", c, i + 4)),
        }
    }
    let hrp = b"z0";
    let mut input: Vec<u8> = Vec::with_capacity(2 * hrp.len() + 1 + vals.len());
    input.extend(hrp.iter().map(|c| c >> 5));
    input.push(0);
    input.extend(hrp.iter().map(|c| c & 31));
    input.extend_from_slice(&vals);
    if bech32_polymod(&input) != 0x2bc8_30a3 {
        return Err("the reward address checksum is wrong (a typo, or the address is incomplete) — copy it again from your wallet's Receive page".into());
    }
    if vals[0] != 0 {
        return Err("the reward address is not a z0 mainnet address of the documented format (address version 1)".into());
    }
    Ok(())
}

fn cmd_out(prog: &str, args: &[&str]) -> String {
    std::process::Command::new(prog)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

fn pids_named(substr: &str) -> Vec<u32> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir("/proc") {
        for e in rd.flatten() {
            let name = e.file_name();
            let Some(s) = name.to_str() else { continue };
            let Ok(pid) = s.parse::<u32>() else { continue };
            if let Ok(cmd) = fs::read(format!("/proc/{pid}/cmdline")) {
                let first = cmd.split(|b| *b == 0).next().unwrap_or(&[]);
                let first = String::from_utf8_lossy(first);
                let base = first.rsplit('/').next().unwrap_or("");
                if base == substr {
                    out.push(pid);
                }
            }
        }
    }
    out.sort();
    out
}

fn tail_file(path: &Path, max_bytes: u64) -> String {
    let Ok(mut f) = fs::File::open(path) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if len > max_bytes {
        use std::io::{Seek, SeekFrom};
        let _ = f.seek(SeekFrom::End(-(max_bytes as i64)));
    }
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    let s = String::from_utf8_lossy(&buf).to_string();
    // if we seeked mid-file, drop the partial first line
    if len > max_bytes {
        match s.find('\n') {
            Some(i) => s[i + 1..].to_string(),
            None => s,
        }
    } else {
        s
    }
}

// ---------------------------------------------------------------------------------------------
// z0d RPC over loopback
// ---------------------------------------------------------------------------------------------

fn rpc(token: &str, method: &str) -> Option<J> {
    let addr = "127.0.0.1:9930".parse().ok()?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(1500)).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
    let body = format!("{{\"method\":\"{method}\",\"params\":{{}}}}");
    let req = format!(
        "POST / HTTP/1.1\r\nHost: 127.0.0.1:9930\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).ok()?;
    let mut resp = Vec::new();
    s.read_to_end(&mut resp).ok()?;
    let txt = String::from_utf8_lossy(&resp);
    let (head, rest) = txt.split_once("\r\n\r\n")?;
    let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") { dechunk(rest)? } else { rest.to_string() };
    let j = parse_json(body.trim()).ok()?;
    if let Some(e) = j.get("error") {
        if !matches!(e, J::Null) {
            return None;
        }
    }
    j.get("result").cloned()
}

fn dechunk(mut s: &str) -> Option<String> {
    let mut out = String::new();
    loop {
        let (sz, rest) = s.split_once("\r\n")?;
        let n = usize::from_str_radix(sz.trim().split(';').next()?, 16).ok()?;
        if n == 0 {
            break;
        }
        out.push_str(rest.get(..n)?);
        s = rest.get(n + 2..)?;
    }
    Some(out)
}

/// v3.2.0: the node's `getinfo` answer for the vote-journal routes (the chain id feeds the
/// probe's expected chain; `None` when the node does not answer).
fn node_getinfo_for_route(root: &Path) -> Option<J> {
    let tok = read_token(root);
    if tok.is_empty() {
        None
    } else {
        rpc(&tok, "getinfo")
    }
}

/// v3.2.0: node `getinfo.chain_id` for the vote-journal routes, if the node answered.
fn node_chain_for_route(root: &Path) -> Option<String> {
    node_getinfo_for_route(root).and_then(|i| i.get("chain_id").and_then(|v| v.s()).map(|s| s.to_string()))
}

// ---------------------------------------------------------------------------------------------
// v3.2.0 additional scope: automatic staking (APPROVAL MODE ONLY), live balances while locked,
// wallet alert settings and the Storage Saver contract view.
//
// Automatic staking never signs while spending is locked: there is no bonded-only capability
// and z0-wallet-rpc has no scoped bond method, so the dashboard queues ONE durable proposal
// while locked, refreshes the preview (a read-only stake dry-run) only after owner fresh
// authentication, and executes the fixed 100 Z0 bond solely through the normal wallet stake
// job while the wallet is unlocked with a fresh authentication window; the wallet relocks after
// the job. A queued or approved intent is never counted as a bond: confirmation requires the
// cached bonds list to show a new 100 Z0 bond fetched after the approval (reconcile).
//
// Locking: `ACC_LOCK` serialises read-modify-write of run/autostake.json / run/watch.json /
// run/alerts.json and is never held across a sleep or a waited wallet job (lock order
// ACC_LOCK -> wallet mutexes only; the wallet never calls back into these helpers).
// ---------------------------------------------------------------------------------------------

static ACC_LOCK: Mutex<()> = Mutex::new(());

const ACC_AUTOSTAKE_FILE: &str = "run/autostake.json";
const ACC_AUTOSTAKE_PREP_FILE: &str = "run/autostake.prepared.json";
const ACC_AUTOSTAKE_BONDS_BEFORE_FILE: &str = "run/autostake.bonds_before.json";
const ACC_AUTOSTAKE_JOB_FILE: &str = "run/autostake.job.json";
const ACC_WATCH_FILE: &str = "run/watch.json";
const ACC_WATCH_SNAPSHOT_FILE: &str = "run/watch.snapshot.json";
const ACC_WATCH_SEALED_FILE: &str = "run/watch.sealed";
const ACC_WATCH_MATERIAL_FILE: &str = "data/watch/z0-wallet.json";
const ACC_ALERTS_FILE: &str = "run/alerts.json";
/// Upper bound of the fee limit the owner may approve for automatic staking (10 Z0).
const ACC_MAX_FEE_ATOMS: u128 = 10 * autobond::UNIT_ATOMS;
/// Bound for the approve/prepare stake dry-run preview before the route gives up.
const ACC_DRY_RUN_TIMEOUT_SECS: u64 = 90;
/// Bound for the background wait on the real stake job. On expiry the durable intent is left
/// untouched (Submitting) for reconcile; a timeout never causes a failure mark or a resend.
const ACC_STAKE_JOB_TIMEOUT_SECS: u64 = 12 * 3600;

/// Exact-integer JSON builder for the v3.2.0 routes. `J` stores numbers as f64, which cannot
/// carry atom amounts above 2^53 exactly, so these routes build fresh output through `AJ`
/// (integers are decimal literals). When embedded in `/api/status` an object is carried as
/// `J::Raw` so it is emitted verbatim.
#[derive(Clone, Debug, PartialEq)]
enum AJ {
    Null,
    Bool(bool),
    U(u128),
    Str(String),
    Arr(Vec<AJ>),
    Obj(Vec<(String, AJ)>),
}

impl AJ {
    fn obj(pairs: Vec<(&str, AJ)>) -> AJ {
        AJ::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }
    fn opt_u128(v: Option<u128>) -> AJ {
        v.map(AJ::U).unwrap_or(AJ::Null)
    }
    fn opt_u64(v: Option<u64>) -> AJ {
        v.map(|x| AJ::U(x as u128)).unwrap_or(AJ::Null)
    }
    fn opt_u32(v: Option<u32>) -> AJ {
        v.map(|x| AJ::U(x as u128)).unwrap_or(AJ::Null)
    }
    fn opt_str(v: &Option<String>) -> AJ {
        v.as_ref().map(|s| AJ::Str(s.clone())).unwrap_or(AJ::Null)
    }
    fn to_json(&self) -> String {
        let mut o = String::new();
        self.write(&mut o);
        o
    }
    fn write(&self, o: &mut String) {
        match self {
            AJ::Null => o.push_str("null"),
            AJ::Bool(v) => o.push_str(if *v { "true" } else { "false" }),
            AJ::U(n) => o.push_str(&n.to_string()),
            AJ::Str(s) => o.push_str(&jstr(s)),
            AJ::Arr(a) => {
                o.push('[');
                for (i, x) in a.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    x.write(o);
                }
                o.push(']');
            }
            AJ::Obj(v) => {
                o.push('{');
                for (i, (k, x)) in v.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    o.push_str(&jstr(k));
                    o.push(':');
                    x.write(o);
                }
                o.push('}');
            }
        }
    }
}

/// Exact non-negative integer from a parsed JSON number. `J::Num` is f64, so values at or above
/// 2^53 are refused instead of silently rounded (used for atom amounts: < 1e15 atoms ≈ 10M Z0).
fn acc_j_atoms(v: Option<&J>) -> Option<u128> {
    let n = v?.f()?;
    if !n.is_finite() || n < 0.0 || n.fract() != 0.0 || n >= 9_007_199_254_740_992.0 {
        return None;
    }
    Some(n as u128)
}

fn acc_j_u64(v: Option<&J>) -> Option<u64> {
    acc_j_atoms(v).map(|x| x as u64)
}

/// Insert already-serialised fields into a JSON object string (enriches the engine's
/// exact-integer status JSON without a parse/re-serialise round trip that would lose atoms).
fn acc_json_insert_fields(base: &str, fields: &[(&str, AJ)]) -> String {
    let trimmed = base.trim_end();
    let Some(pos) = trimmed.rfind('}') else {
        return base.to_string();
    };
    let mut out = String::with_capacity(trimmed.len() + 128);
    out.push_str(&trimmed[..pos]);
    for (k, v) in fields {
        if !out.ends_with('{') {
            out.push(',');
        }
        out.push_str(&jstr(k));
        out.push(':');
        out.push_str(&v.to_json());
    }
    out.push_str(&trimmed[pos..]);
    out
}

/// Atomic write with owner-only permissions on unix (`run/<name>.tmp` + rename).
fn acc_write_atomic(root: &Path, rel: &str, content: &str) -> Result<(), String> {
    let path = root.join(rel);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = root.join(format!("{rel}.tmp"));
    fs::write(&tmp, content).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

fn acc_tail_chars(s: &str, max_chars: usize) -> String {
    let n = s.chars().count();
    if n <= max_chars {
        s.to_string()
    } else {
        s.chars().skip(n - max_chars).collect()
    }
}

// ---- automatic staking: durable engine ------------------------------------------------------

/// Load run/autostake.json. Missing or corrupt state fails closed to a fresh Engine; a corrupt
/// file is kept aside as run/autostake.json.corrupt so evidence of a previous intent is never
/// silently overwritten by the next write.
fn acc_load_engine(root: &Path) -> autobond::Engine {
    let p = root.join(ACC_AUTOSTAKE_FILE);
    match fs::read_to_string(&p) {
        Ok(raw) => match autobond::Engine::load(&raw) {
            Ok(e) => e,
            Err(_) => {
                let keep = root.join("run/autostake.json.corrupt");
                if !keep.exists() {
                    let _ = fs::rename(&p, &keep);
                }
                autobond::Engine::new()
            }
        },
        Err(_) => autobond::Engine::new(),
    }
}

fn acc_persist_engine(root: &Path, engine: &autobond::Engine) -> Result<(), String> {
    acc_write_atomic(root, ACC_AUTOSTAKE_FILE, &engine.to_json())
}

/// Apply the wallet-identity binding to a loaded engine. Returns `(bound, changed)`.
/// * unbound + enabled + identity present -> bind now;
/// * bound + matching identity -> bound;
/// * anything else (different identity, missing/corrupt identity) -> fail closed: the engine is
///   disabled (authorisation cleared, Proposed proposal cancelled; an in-flight Broadcast /
///   Pending / Unknown intent stays for reconciliation only, never resubmitted).
fn acc_engine_bind(engine: &mut autobond::Engine, identity: &str, now: u64) -> (bool, bool) {
    let bound = engine.settings.identity.trim().to_string();
    let id = identity.trim();
    if bound.is_empty() {
        if id.is_empty() || !engine.settings.enabled {
            return (false, false);
        }
        let ok = engine.bind_identity(id);
        return (ok, ok);
    }
    if id.is_empty() {
        let before = engine.to_json();
        let _ = engine.disable(now);
        return (false, engine.to_json() != before);
    }
    if bound == id {
        return (true, false);
    }
    let before = engine.to_json();
    let ok = engine.bind_identity(id);
    (ok, engine.to_json() != before)
}

/// Enabled flag for display (watch settings `auto`): loaded read-only and failed closed on an
/// identity mismatch (nothing is persisted here).
fn acc_autostake_enabled(root: &Path, identity: &str, now: u64) -> bool {
    let mut engine = acc_load_engine(root);
    let _ = acc_engine_bind(&mut engine, identity, now);
    let _ = now;
    engine.settings.enabled && engine.settings.authorised && !engine.settings.identity.trim().is_empty()
}

fn acc_short_identity(id: &str) -> String {
    let t = id.trim();
    if t.is_empty() {
        return String::new();
    }
    let n = t.chars().count();
    if n <= 22 {
        return t.to_string();
    }
    let head: String = t.chars().take(12).collect();
    let tail: String = t.chars().skip(n - 8).collect();
    format!("{head}…{tail}")
}

// ---- node / wallet facts for the automatic-staking inputs -----------------------------------

struct AccNodeInfo {
    online: bool,
    height: u64,
    tip_hash: String,
}

/// Node RPC state for the autostake inputs: `online` = getinfo answered; `tip_hash` is the
/// node's reported tip id (getinfo.tip), or the height string when the node reports no hash.
fn acc_node_info(root: &Path) -> AccNodeInfo {
    match node_getinfo_for_route(root) {
        Some(i) => {
            let height = i.get("height").and_then(|v| v.f()).filter(|v| v.is_finite() && *v >= 0.0).map(|v| v as u64).unwrap_or(0);
            let tip = i
                .get("tip")
                .and_then(|v| v.s())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("height:{height}"));
            AccNodeInfo { online: true, height, tip_hash: tip }
        }
        None => AccNodeInfo { online: false, height: 0, tip_hash: "height:0".to_string() },
    }
}

/// Conservative node sync verdict: getinfo answered with a height, no fresh manager.state
/// replay flag and no store replay in the z0d log tail.
fn acc_node_synced(root: &Path, node: &AccNodeInfo) -> bool {
    if !node.online || node.height == 0 {
        return false;
    }
    let ms = fs::read_to_string(root.join("run/manager.state")).ok().and_then(|s| parse_json(&s).ok());
    let ms_fresh = ms.as_ref().and_then(|m| m.get("updated")).and_then(|v| v.f()).map_or(false, |u| {
        let n = now_unix() as f64;
        u > 0.0 && n >= u && n - u <= MANAGER_STATE_FRESH_SECS as f64
    });
    if ms_fresh && ms.as_ref().and_then(|m| m.get("replay_active")).and_then(|v| v.b()) == Some(true) {
        return false;
    }
    if !pids_named("z0d").is_empty() && log_shows_replay(&tail_file(&root.join("logs/z0d.log"), 256_000)) {
        return false;
    }
    true
}

#[derive(Clone, Debug)]
struct AccWalletFacts {
    unlocked: bool,
    rpc_running: bool,
    busy: bool,
    recovering: bool,
    restore_pending: bool,
    balance_unlocked_atoms: Option<u128>,
    balance_immature_atoms: Option<u128>,
    balance_pending_out_atoms: Option<u128>,
    balance_height: Option<u64>,
    sync_error_active: bool,
    sync_error_present: bool,
    lag_blocks: Option<u64>,
    sync_height: Option<u64>,
    balance_stale: bool,
}

/// Read-only wallet state from the same summary `/api/status` embeds (cached balance atoms are
/// exact integers; `None` when no balance is cached or the value is unrepresentable).
fn acc_wallet_facts(b: &Arc<Base>, node: &AccNodeInfo, node_synced: bool) -> AccWalletFacts {
    let node_sync_state = if !node.online {
        "offline"
    } else if node_synced {
        "synced"
    } else {
        "catching_up"
    };
    let node_height = if node.online && node.height > 0 { Some(node.height) } else { None };
    let summary = parse_json(&b.wallet.summary_json(node_height, None, None, node_sync_state)).unwrap_or(J::Null);
    let sync = summary.get("sync");
    let bal = summary.get("balance");
    AccWalletFacts {
        unlocked: summary.get("unlocked").and_then(|v| v.b()).unwrap_or(false),
        rpc_running: summary.get("rpc_running").and_then(|v| v.b()).unwrap_or(false),
        busy: summary.get("busy_job").map_or(false, |v| !matches!(v, J::Null)),
        recovering: summary.get("recovering").and_then(|v| v.b()).unwrap_or(false),
        restore_pending: summary.get("restore_pending").and_then(|v| v.b()).unwrap_or(false),
        balance_unlocked_atoms: acc_j_atoms(bal.and_then(|x| x.get("unlocked"))),
        balance_immature_atoms: acc_j_atoms(bal.and_then(|x| x.get("immature"))),
        balance_pending_out_atoms: acc_j_atoms(bal.and_then(|x| x.get("pending_out"))),
        balance_height: acc_j_u64(bal.and_then(|x| x.get("height"))),
        sync_error_active: sync.and_then(|s| s.get("error_active")).and_then(|v| v.b()).unwrap_or(false),
        sync_error_present: sync.and_then(|s| s.get("sync_error")).and_then(|v| v.s()).map_or(false, |s| !s.trim().is_empty()),
        lag_blocks: acc_j_u64(sync.and_then(|s| s.get("lag_blocks"))),
        sync_height: acc_j_u64(sync.and_then(|s| s.get("height"))),
        balance_stale: sync.and_then(|s| s.get("balance_stale")).and_then(|v| v.b()).unwrap_or(true),
    }
}

// ---- cached bonds list (run/wallet.bonds.json) ----------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
struct AccBondList {
    height: Option<u64>,
    count: u64,
    count_100z0: u64,
    /// Indices of the exact 100 Z0 bonds, used to attribute a new bond by identity (index)
    /// instead of a bare count (a manually created bond cannot be adopted when more than one
    /// new index appears).
    idx_100: Vec<u64>,
    sum_atoms: u128,
}

/// Parse the official `z0-wallet bonds` text: header `height <H> epoch <E>; ...` and bond rows
/// `#<i> <amount> Z0 open|term ...` (the pending stake queue is not a bond and is ignored).
fn acc_parse_bond_rows(out: &str) -> AccBondList {
    let mut res = AccBondList::default();
    for line in out.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with('#') {
            let rest = t[1..].trim_start();
            let idx_end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
            if idx_end == 0 {
                continue;
            }
            let idx_val = rest[..idx_end].parse::<u64>().ok();
            let after = rest[idx_end..].trim_start();
            let mut toks = after.split_whitespace();
            let amt_tok = toks.next().unwrap_or("");
            let unit = toks.next().unwrap_or("");
            let kind = toks.next().unwrap_or("");
            if unit != "Z0" || (kind != "open" && kind != "term") {
                continue;
            }
            let amt_clean = amt_tok.replace(',', "");
            if let Ok(atoms) = autobond::parse_z0_atoms(&amt_clean) {
                res.count += 1;
                res.sum_atoms = res.sum_atoms.saturating_add(atoms);
                if atoms == autobond::BOND_ATOMS {
                    res.count_100z0 += 1;
                    if let Some(ix) = idx_val {
                        res.idx_100.push(ix);
                    }
                }
            }
            continue;
        }
        if res.height.is_none() && t.starts_with("height ") && t.contains("epoch ") {
            let rest = &t["height ".len()..];
            let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
            if end > 0 {
                if let Ok(h) = rest[..end].parse::<u64>() {
                    res.height = Some(h);
                }
            }
        }
    }
    res
}

/// `run/wallet.bonds.json` = {"at": unix seconds, "out": "<bonds text>"}; None when absent,
/// unreadable or empty.
fn acc_bonds_cache_parse(root: &Path) -> Option<(u64, String)> {
    let raw = fs::read_to_string(root.join("run/wallet.bonds.json")).ok()?;
    let j = parse_json(&raw).ok()?;
    let at = acc_j_u64(j.get("at")).unwrap_or(0);
    let out = j.get("out").and_then(|v| v.s()).unwrap_or("").to_string();
    if out.trim().is_empty() {
        return None;
    }
    Some((at, out))
}

fn acc_bonded_from_cache(root: &Path) -> u128 {
    acc_bonds_cache_parse(root).map(|(_, out)| acc_parse_bond_rows(&out).sum_atoms).unwrap_or(0)
}

/// Baseline of exact 100 Z0 bonds in the cached bonds list when the approved stake job was
/// started: {"intent_id":N,"bond_atoms":10000000000,"known":bool,"count_100z0":K,
/// "idx_100":[..],"at":T}. `known=false` (no cache at commit time) means reconcile will never
/// guess a confirmation. Attribution requires EXACTLY ONE new 100 Z0 bond index that was not
/// present in the baseline; two or more new bonds are ambiguous and stay Pending.
fn acc_save_bonds_before(root: &Path, intent_id: u64, baseline: Option<(bool, Vec<u64>)>, at: u64) -> Result<(), String> {
    let (known, idx) = baseline.unwrap_or((false, Vec::new()));
    let body = AJ::obj(vec![
        ("intent_id", AJ::U(intent_id as u128)),
        ("bond_atoms", AJ::U(autobond::BOND_ATOMS)),
        ("known", AJ::Bool(known)),
        ("count_100z0", AJ::U(idx.len() as u128)),
        ("idx_100", AJ::Arr(idx.iter().map(|&i| AJ::U(i as u128)).collect())),
        ("at", AJ::U(at as u128)),
    ])
    .to_json();
    acc_write_atomic(root, ACC_AUTOSTAKE_BONDS_BEFORE_FILE, &body)
}

fn acc_load_bonds_before(root: &Path, intent_id: u64) -> Option<(bool, Vec<u64>)> {
    let raw = fs::read_to_string(root.join(ACC_AUTOSTAKE_BONDS_BEFORE_FILE)).ok()?;
    let j = parse_json(&raw).ok()?;
    if acc_j_u64(j.get("intent_id"))? != intent_id {
        return None;
    }
    let known = j.get("known").and_then(|v| v.b()).unwrap_or(false);
    let idx = match j.get("idx_100") {
        Some(J::Arr(a)) => a.iter().map(|v| acc_j_u64(Some(v))).collect::<Option<Vec<u64>>>()?,
        _ => Vec::new(),
    };
    Some((known, idx))
}

/// Marker of the stake job the background outcome watcher is following:
/// {"intent_id":N,"job_id":J|0,"starting":bool,"at":T}. The marker is written BEFORE the
/// wallet stake job is started (job_id 0, starting:true) and updated with the job id, so
/// `status`/`reconcile` never resolve a fresh Submitting intent to Unknown in the gap between
/// persisting the durable intent, starting the job and the watcher recording the outcome.
/// After a dashboard restart the job is unknown to this process; a marker older than the
/// starting grace window or an unknown job id is no longer owned and the intent moves to
/// Unknown for reconciliation (never a replacement).
fn acc_save_job_marker(root: &Path, intent_id: u64, job_id: u64, starting: bool, at: u64) -> Result<(), String> {
    let body = AJ::obj(vec![
        ("intent_id", AJ::U(intent_id as u128)),
        ("job_id", AJ::U(job_id as u128)),
        ("starting", AJ::Bool(starting)),
        ("at", AJ::U(at as u128)),
    ])
    .to_json();
    acc_write_atomic(root, ACC_AUTOSTAKE_JOB_FILE, &body)
}

fn acc_submitting_job_owned(wallet: &Arc<wallet::WalletMon>, root: &Path) -> bool {
    let Some(raw) = fs::read_to_string(root.join(ACC_AUTOSTAKE_JOB_FILE)).ok() else {
        return false;
    };
    let Some(j) = parse_json(&raw).ok() else {
        return false;
    };
    let job_id = acc_j_u64(j.get("job_id")).unwrap_or(0);
    let starting = j.get("starting").and_then(|v| v.b()).unwrap_or(false);
    let at = acc_j_u64(j.get("at")).unwrap_or(0);
    let age = now_unix().saturating_sub(at);
    if starting || job_id == 0 {
        // The commit route is between persisting Submitting and obtaining the job id. Short
        // grace only: a crash in that window resolves to Unknown through reconcile.
        return age <= 120;
    }
    if age > 2 * 3600 {
        return false;
    }
    wallet.job(job_id).is_ok()
}

/// Sidecar of the exact inputs recorded by approve/prepare for the queued intent, so commit can
/// rebuild the same digest: {"intent_id":N,"prepared_note":bool,"preparation_permitted":bool,
/// "fee_atoms":0,"max_fee_atoms":M,"notes_atoms":[],"at":T}. Contains no secrets.
struct AccPrepared {
    prepared_note: bool,
    preparation_permitted: bool,
    fee_atoms: u128,
    notes_atoms: Vec<u128>,
}

fn acc_load_prepared(root: &Path, intent_id: u64) -> Option<AccPrepared> {
    let raw = fs::read_to_string(root.join(ACC_AUTOSTAKE_PREP_FILE)).ok()?;
    let j = parse_json(&raw).ok()?;
    if acc_j_u64(j.get("intent_id"))? != intent_id {
        return None;
    }
    let notes = match j.get("notes_atoms") {
        Some(J::Arr(a)) => a.iter().map(|v| acc_j_atoms(Some(v))).collect::<Option<Vec<u128>>>()?,
        _ => Vec::new(),
    };
    Some(AccPrepared {
        prepared_note: j.get("prepared_note").and_then(|v| v.b()).unwrap_or(false),
        preparation_permitted: j.get("preparation_permitted").and_then(|v| v.b()).unwrap_or(false),
        fee_atoms: acc_j_atoms(j.get("fee_atoms")).unwrap_or(0),
        notes_atoms: notes,
    })
}

/// Reconcile an unresolved automatic-bond intent against the cached bonds list. Never
/// broadcasts, never creates a replacement and never marks a bond confirmed from a job exit
/// alone: confirmation needs the cache to be fetched at/after the approval time AND to show
/// MORE exact 100 Z0 bonds than the baseline recorded when the stake job started.
/// Returns true when the engine state changed. `allow_submitting_resolution`: a leftover
/// Submitting intent with no running wallet job (e.g. after a dashboard restart) is moved to
/// Unknown so it blocks new proposals until reconciled; while the job is running it is left.
fn acc_reconcile_engine(root: &Path, engine: &mut autobond::Engine, now: u64, allow_submitting_resolution: bool) -> bool {
    let Some(p) = engine.pending.as_ref() else {
        return false;
    };
    let id = p.id;
    let state = p.state;
    let approved_at = p.approved_at.unwrap_or(0);
    // A freshly approved Submitting intent (within 120 s of approval) is never resolved to
    // Unknown by a status/reconcile poll: it covers the crash window between persisting the
    // durable intent and writing the starting job marker. After the grace window a Submitting
    // intent with no owned marker/job becomes Unknown (never re-signed).
    let submitting_fresh_grace = state == autobond::IntentState::Submitting && approved_at > 0 && now.saturating_sub(approved_at) <= 120;
    let actionable = matches!(
        state,
        autobond::IntentState::Broadcast | autobond::IntentState::Pending | autobond::IntentState::Unknown
    ) || (state == autobond::IntentState::Submitting && allow_submitting_resolution && !submitting_fresh_grace);
    if !actionable {
        return false;
    }
    if approved_at > 0 {
        if let Some((at, out)) = acc_bonds_cache_parse(root) {
            if at >= approved_at {
                if let Some((true, before)) = acc_load_bonds_before(root, id) {
                    let list = acc_parse_bond_rows(&out);
                    // Exactly one new 100 Z0 bond index vs the baseline (never a bare count:
                    // two new bonds are ambiguous and never attributed).
                    let new_idx: Vec<u64> = list.idx_100.iter().copied().filter(|ix| !before.contains(ix)).collect();
                    if new_idx.len() == 1 {
                        if engine.mark_confirmed(id, list.height.unwrap_or(0), now).is_ok() {
                            return true;
                        }
                    }
                }
            }
        }
    }
    match state {
        autobond::IntentState::Broadcast => engine.reconcile(id, None, None, now).is_ok(),
        autobond::IntentState::Submitting if allow_submitting_resolution && !submitting_fresh_grace => engine.mark_unknown(id, now).is_ok(),
        _ => false,
    }
}

// ---- live balances: watch snapshot interface, settings and status ---------------------------

/// `run/watch.json` persisted settings (`viewwatch::WatchSettingsFile` JSON, written only here,
/// 0600). A missing or corrupt file loads as the disabled default (fail closed). The bound
/// wallet identity is checked on every read; a mismatch or a missing identity fails closed
/// (monitoring disabled, secret access removed) and is never re-bound silently.
fn acc_load_watch_settings(root: &Path) -> viewwatch::WatchSettingsFile {
    fs::read_to_string(root.join(ACC_WATCH_FILE))
        .ok()
        .and_then(|s| viewwatch::WatchSettingsFile::from_json(&s).ok())
        .unwrap_or_default()
}

fn acc_watch_scanner_ready(root: &Path) -> bool {
    root.join(ACC_WATCH_SEALED_FILE).is_file() || root.join(ACC_WATCH_MATERIAL_FILE).is_file()
}

/// `run/watch.snapshot.json` — the read-only snapshot interface written by the Android full-view
/// scanner (never by the signing wallet; the dashboard only reads it and never receives the view
/// key through the HTTP API). Format:
/// ```json
/// {
///   "version": 1,
///   "view_level": "full" | "incoming" | "unreadable",
///   "connected": true, "canonical": true,
///   "node_height": 123, "scan_height": 123,
///   "node_tip_hash": "<hex>", "scan_tip_hash": "<hex>",
///   "last_good_height": 123, "last_good_hash": "<hex>",
///   "snapshot_at": 1700000000,          // unix seconds of the last successful canonical scan
///   "now": 1700000010,                  // optional; ignored (the dashboard uses its own clock)
///   "snapshot_expired": false,          // optional
///   "lag_reason": "",
///   "ledger": {
///     "spendable_atoms": 0, "immature_atoms": 0, "bonded_atoms": 0, "bond_count": 0,
///     "pending_change_atoms": 0, "pending_out_atoms": 0, "deposits_atoms": 0,
///     "mining_rewards_atoms": 0, "staking_rewards_atoms": 0,
///     "mining_rewards_immature_atoms": 0, "staking_rewards_immature_atoms": 0, "note_count": 0
///   }
/// }
/// ```
/// All atom/count values are exact non-negative JSON integers below 2^53; any missing required
/// field or invalid value invalidates the snapshot (it is treated as absent -> Unavailable).
/// A top-level `watch` flag in the snapshot is ignored: the persisted identity-bound settings
/// file is always authoritative.
fn acc_parse_watch_snapshot(j: &J) -> Option<viewwatch::WatchInputs> {
    if !matches!(j, J::Obj(_)) {
        return None;
    }
    let bval = |k: &str| j.get(k).and_then(|v| v.b());
    let sval = |k: &str| j.get(k).and_then(|v| v.s()).map(|s| s.to_string());
    let mut ins = viewwatch::WatchInputs::default();
    let vl_raw = sval("view_level").unwrap_or_default();
    ins.view_level = match vl_raw.as_str() {
        "full" | "incoming" | "unreadable" => vl_raw,
        _ => "unreadable".to_string(),
    };
    ins.connected = bval("connected")?;
    ins.canonical = bval("canonical")?;
    ins.node_height = acc_j_u64(j.get("node_height"))?;
    ins.scan_height = acc_j_u64(j.get("scan_height"))?;
    // Fail closed: a partial snapshot must never evaluate as Live/Green with zeroed fields.
    if ins.node_height == 0 || ins.scan_height == 0 {
        return None;
    }
    ins.node_tip_hash = sval("node_tip_hash")?;
    ins.scan_tip_hash = sval("scan_tip_hash")?;
    if ins.node_tip_hash.trim().is_empty() || ins.scan_tip_hash.trim().is_empty() {
        return None;
    }
    ins.last_good_height = acc_j_u64(j.get("last_good_height")).unwrap_or(0);
    ins.last_good_hash = sval("last_good_hash").unwrap_or_default();
    ins.snapshot_at = acc_j_u64(j.get("snapshot_at"))?;
    if ins.snapshot_at == 0 {
        return None;
    }
    ins.snapshot_expired = bval("snapshot_expired").unwrap_or(false);
    ins.lag_reason = sval("lag_reason").unwrap_or_default();
    let lj = match j.get("ledger") {
        Some(l @ J::Obj(_)) => l,
        _ => return None,
    };
    // Every ledger field is required (explicit integer, no missing/null defaults): a truncated
    // scanner snapshot is rejected instead of being shown as a zero balance.
    let la = |k: &str| -> Option<u128> {
        match lj.get(k) {
            Some(J::Null) | None => None,
            Some(v) => acc_j_atoms(Some(v)),
        }
    };
    let lc = |k: &str| -> Option<u32> { la(k).and_then(|x| u32::try_from(x).ok()) };
    // The two optional reward-split sub-buckets may be absent in a v1 snapshot (default 0);
    // every balance/counter field above is mandatory.
    let lopt = |k: &str| -> u128 {
        match lj.get(k) {
            None | Some(J::Null) => 0,
            Some(v) => acc_j_atoms(Some(v)).unwrap_or(0),
        }
    };
    ins.ledger = viewwatch::Ledger {
        spendable_atoms: la("spendable_atoms")?,
        immature_atoms: la("immature_atoms")?,
        bonded_atoms: la("bonded_atoms")?,
        bond_count: lc("bond_count")?,
        pending_change_atoms: la("pending_change_atoms")?,
        pending_out_atoms: la("pending_out_atoms")?,
        deposits_atoms: la("deposits_atoms")?,
        mining_rewards_atoms: la("mining_rewards_atoms")?,
        staking_rewards_atoms: la("staking_rewards_atoms")?,
        mining_rewards_immature_atoms: lopt("mining_rewards_immature_atoms"),
        staking_rewards_immature_atoms: lopt("staking_rewards_immature_atoms"),
        note_count: lc("note_count")?,
    };
    Some(ins)
}

/// Result of evaluating the live-balance watch state once (also used for the automatic-staking
/// inputs so both features read the same snapshot).
struct AccWatchView {
    json: String,
    watch_enabled: bool,
    live: bool,
    spendable_atoms: Option<u128>,
    immature_atoms: Option<u128>,
    bonded_atoms: Option<u128>,
    pending_out_atoms: Option<u128>,
}

/// Evaluate `/api/watch/status` and the `/api/status` embedded `watch` object from persisted
/// state only (no node RPC): settings (identity-bound, fail closed), optional scanner snapshot,
/// the wallet lock state and the app-lock setting (host default: screen locked). The eye opens
/// only when Live AND spending unlocked AND screen unlocked (viewwatch::evaluate).
fn acc_watch_view(b: &Arc<Base>, now: u64, unlocked_override: Option<bool>) -> AccWatchView {
    let root = &b.root;
    let cur = acc_load_watch_settings(root);
    let identity = b.wallet.identity_basis();
    let effective = viewwatch::bind_identity(&cur, &identity);
    let watch_on = effective.settings.watch;
    let spending_locked = match unlocked_override {
        Some(u) => !u,
        None => !b.wallet.is_unlocked(),
    };
    let screen_locked = app_lock_load(root).get("lock_on_screen_off").and_then(|v| v.b()).unwrap_or(true);
    let parsed = fs::read_to_string(root.join(ACC_WATCH_SNAPSHOT_FILE))
        .ok()
        .and_then(|s| parse_json(&s).ok())
        .and_then(|j| acc_parse_watch_snapshot(&j))
        // A future-dated snapshot is invalid (clock/forgery) and never evaluated as fresh.
        .filter(|ins| ins.snapshot_at <= now);
    let (mut ins, scanner_note) = match parsed {
        Some(ins) => (ins, false),
        None => {
            let mut ins = viewwatch::WatchInputs::default();
            ins.watch = false;
            ins.view_level = if watch_on { "unreadable".to_string() } else { "unavailable".to_string() };
            ins.connected = false;
            ins.canonical = false;
            (ins, watch_on)
        }
    };
    ins.watch = watch_on;
    ins.spending_locked = spending_locked;
    ins.screen_locked = screen_locked;
    ins.backgrounded = false;
    ins.now = now;
    ins.max_age_secs = viewwatch::DEFAULT_MAX_SNAPSHOT_AGE_SECS;
    let mut st = viewwatch::evaluate(&ins);
    if scanner_note {
        // Enabled but no scanner snapshot yet: Unavailable / Red, never a zero balance.
        st.balance_state = viewwatch::BalanceState::Unavailable;
        st.indicator = viewwatch::Indicator::Red;
        st.status_text = "Unavailable — read-only scanner is not running (no full-view snapshot yet)".to_string();
        st.eye_open = false;
        st.balance_eligible = false;
        st.stale = false;
    }
    let auto_display = acc_autostake_enabled(root, &identity, now);
    let permission = acc_alerts_permission(root);
    let fields = AJ::Arr(
        st.fields
            .iter()
            .map(|(f, s)| AJ::obj(vec![("field", AJ::Str((*f).to_string())), ("source", AJ::Str((*s).to_string()))]))
            .collect(),
    );
    let json = AJ::obj(vec![
        ("ok", AJ::Bool(true)),
        ("watch", AJ::Bool(watch_on)),
        ("auto", AJ::Bool(auto_display)),
        ("fallback_seconds", AJ::U(effective.settings.fallback_seconds as u128)),
        ("alerts", AJ::Bool(effective.settings.alerts)),
        ("spending_locked", AJ::Bool(spending_locked)),
        ("screen_locked", AJ::Bool(screen_locked)),
        ("balance_state", AJ::Str(st.balance_state.as_str().to_string())),
        ("indicator", AJ::Str(st.indicator.as_str().to_string())),
        ("status_text", AJ::Str(st.status_text.clone())),
        ("eye_open", AJ::Bool(st.eye_open)),
        ("balance_eligible", AJ::Bool(st.balance_eligible)),
        ("stale", AJ::Bool(st.stale)),
        ("spendable_atoms", AJ::opt_u128(st.spendable_atoms)),
        ("immature_atoms", AJ::opt_u128(st.immature_atoms)),
        ("bonded_atoms", AJ::opt_u128(st.bonded_atoms)),
        ("total_atoms", AJ::opt_u128(st.total_atoms)),
        ("bond_count", AJ::opt_u32(st.bond_count)),
        ("pending_change_atoms", AJ::opt_u128(st.pending_change_atoms)),
        ("pending_out_atoms", AJ::opt_u128(st.pending_out_atoms)),
        ("deposits_atoms", AJ::opt_u128(st.deposits_atoms)),
        ("mining_rewards_atoms", AJ::opt_u128(st.mining_rewards_atoms)),
        ("staking_rewards_atoms", AJ::opt_u128(st.staking_rewards_atoms)),
        ("scan_height", AJ::opt_u64(st.scan_height)),
        ("node_height", AJ::opt_u64(st.node_height)),
        ("last_success_at", AJ::opt_u64(st.last_success_at)),
        ("stale_reason", AJ::opt_str(&st.stale_reason)),
        ("view_level", AJ::Str(ins.view_level.clone())),
        ("fields", fields),
        ("permission", AJ::Str(permission)),
    ])
    .to_json();
    let live = watch_on && st.balance_state == viewwatch::BalanceState::Live;
    AccWatchView {
        json,
        watch_enabled: watch_on,
        live,
        spendable_atoms: if live { st.spendable_atoms } else { None },
        immature_atoms: if live { st.immature_atoms } else { None },
        bonded_atoms: if live { st.bonded_atoms } else { None },
        pending_out_atoms: if live { st.pending_out_atoms } else { None },
    }
}

// ---- wallet alerts: settings + redacted in-app history --------------------------------------

/// `run/alerts.json` — persisted wallet-alert settings and in-app history:
/// ```json
/// {
///   "version": 1,
///   "notifications": false,                 // owner opt-in (default off)
///   "permission": "granted"|"denied"|"unknown",  // Android POST_NOTIFICATIONS state
///   "system_blocked": false,
///   "history": [ {"id":"...","kind":"deposit|mining_mature|staking_mature|bond_confirmed|bond_failed|monitor_failed","at":1700000000,"amount_z0":"..."} ],
///   "seen": ["<event id>"],                 // dedupe ids (alerts.rs policy)
///   "duplicates": 0,
///   "system_alerts": 0,
///   "updated_at": 1700000000
/// }
/// ```
/// The API never returns the stored history fields verbatim: entries are mapped to the generic
/// public title/body of their kind (redacted per the alerts policy: no amount, address, txid or
/// identifier), and event ids only as dedupe keys.
fn acc_alerts_doc(root: &Path) -> Option<J> {
    let raw = fs::read_to_string(root.join(ACC_ALERTS_FILE)).ok()?;
    let j = parse_json(&raw).ok()?;
    if matches!(j, J::Obj(_)) {
        Some(j)
    } else {
        None
    }
}

fn acc_alerts_permission(root: &Path) -> String {
    let p = acc_alerts_doc(root)
        .and_then(|j| j.get("permission").and_then(|v| v.s()).map(|s| s.trim().to_ascii_lowercase()))
        .unwrap_or_default();
    match p.as_str() {
        "granted" | "denied" | "unknown" => p,
        // Never fabricate "granted": without a real Android POST_NOTIFICATIONS report the state
        // is unknown.
        _ => "unknown".to_string(),
    }
}

fn acc_alerts_status_aj(root: &Path) -> AJ {
    let doc = acc_alerts_doc(root);
    let notifications = doc.as_ref().and_then(|j| j.get("notifications")).and_then(|v| v.b()).unwrap_or(false);
    let permission = acc_alerts_permission(root);
    let system_blocked = doc
        .as_ref()
        .and_then(|j| j.get("system_blocked"))
        .and_then(|v| v.b())
        .unwrap_or(permission == "denied");
    let duplicates = doc.as_ref().and_then(|j| acc_j_u64(j.get("duplicates"))).unwrap_or(0);
    let system_alerts = doc.as_ref().and_then(|j| acc_j_u64(j.get("system_alerts"))).unwrap_or(0);
    let mut history: Vec<(String, alerts::AlertKind, u64)> = Vec::new();
    if let Some(J::Arr(items)) = doc.as_ref().and_then(|j| j.get("history")) {
        for it in items {
            let Some(kind_s) = it.get("kind").and_then(|v| v.s()) else { continue };
            let Some(kind) = alerts::AlertKind::from_str(kind_s) else { continue };
            let at = acc_j_u64(it.get("at")).unwrap_or(0);
            let id = it
                .get("id")
                .and_then(|v| v.s())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("{}-{}", kind.as_str(), at));
            history.push((id, kind, at));
        }
    }
    // Unique (kind, id) alert events (alerts::AlertLog::unique_event_count semantics).
    let mut uniq: Vec<(alerts::AlertKind, String)> = Vec::new();
    for (id, k, _) in &history {
        if !uniq.iter().any(|(k2, id2)| k2 == k && id2 == id) {
            uniq.push((*k, id.clone()));
        }
    }
    let hist_aj = AJ::Arr(
        history
            .iter()
            .map(|(id, k, at)| {
                AJ::obj(vec![
                    ("id", AJ::Str(id.clone())),
                    ("kind", AJ::Str(k.as_str().to_string())),
                    ("title", AJ::Str(k.public_title().to_string())),
                    ("body", AJ::Str(k.public_body().to_string())),
                    ("at", AJ::U(*at as u128)),
                ])
            })
            .collect(),
    );
    AJ::obj(vec![
        ("ok", AJ::Bool(true)),
        ("notifications", AJ::Bool(notifications)),
        ("permission", AJ::Str(permission)),
        ("system_blocked", AJ::Bool(system_blocked)),
        ("unique_event_count", AJ::U(uniq.len() as u128)),
        ("duplicates", AJ::U(duplicates as u128)),
        ("history", hist_aj),
        ("system_alerts", AJ::U(system_alerts as u128)),
    ])
}

fn acc_alerts_status_json(root: &Path) -> String {
    acc_alerts_status_aj(root).to_json()
}

// ---- automatic staking: conservative BondInputs ---------------------------------------------

/// Recovery pauses automatic staking: a live single-flight recovery, a pending restore, a
/// reviewable/in-progress/blocked wallet journal recovery, or a completed wallet recovery that
/// is newer than the current owner authorisation (fail closed: re-authorise after recovery).
fn acc_recovery_pending(root: &Path, engine: &autobond::Engine, facts: &AccWalletFacts) -> bool {
    if facts.recovering || facts.restore_pending {
        return true;
    }
    let (phase, at) = vote_journal::recovery_state(root, "wallet");
    match phase {
        Some("reviewable") | Some("in_progress") | Some("blocked") => true,
        Some("done") => engine.settings.enabled && at.map_or(false, |t| t > engine.settings.authorised_at),
        _ => false,
    }
}

/// Build the conservative live inputs for `autobond::Engine::evaluate/status`. Freshness:
/// * a watch-Live full-view snapshot supplies confirmed spendable/immature/bonded and makes the
///   observation fresh (the watch state machine already requires a synced node, a canonical
///   fresh scan and matching tip hashes);
/// * otherwise only an UNLOCKED wallet with a successful RPC session, no sync error, zero block
///   lag, the balance at the current node height and a synced node counts as fresh, and the
///   cached wallet balance atoms are used;
/// * a locked wallet without a live watch snapshot is never fresh (Paused/stale) because the
///   cached balance may be out of date; a locked wallet never authorises from a cache.
/// `fee_atoms` is the zero-fee estimate (the real stake job uses the CLI default zero fee), no
/// note/preparation permission is assumed before the owner-approved dry-run refresh, and the
/// locked bond-only capability is never requested (approval mode only).
fn acc_bond_inputs(
    root: &Path,
    engine: &autobond::Engine,
    node: &AccNodeInfo,
    watch: &AccWatchView,
    facts: &AccWalletFacts,
    node_synced: bool,
    now: u64,
) -> autobond::BondInputs {
    let _ = now;
    let mut ins = autobond::BondInputs::default();
    ins.auto = engine.settings.enabled;
    ins.locked_permission = false;
    ins.authorised = engine.settings.authorised;
    ins.term_approved = engine.settings.term_approved;
    ins.screen_locked = true;
    ins.spending_locked = !facts.unlocked;
    ins.online = node.online;
    ins.fee_atoms = 0;
    ins.max_fee_atoms = engine.settings.max_fee_atoms;
    ins.attestations = true;
    ins.prepared_note = false;
    ins.preparation_permitted = false;
    ins.notes_atoms = Vec::new();
    ins.prior_intent_unknown = false;
    ins.recovery_pending = acc_recovery_pending(root, engine, facts);
    let watch_live = watch.watch_enabled && watch.live;
    if watch_live {
        ins.fresh = true;
        ins.tip_matches = true;
        ins.free_spendable_atoms = watch.spendable_atoms.unwrap_or(0);
        ins.immature_atoms = watch.immature_atoms.unwrap_or(0);
        ins.bonded_atoms = watch.bonded_atoms.unwrap_or(0);
        ins.pending_reserved_atoms = watch.pending_out_atoms.unwrap_or(0);
    } else {
        let fresh = facts.unlocked
            && facts.rpc_running
            && node.online
            && node.height > 0
            && node_synced
            && !facts.sync_error_active
            && !facts.sync_error_present
            && !facts.balance_stale
            && facts.lag_blocks == Some(0)
            && facts.balance_height == Some(node.height)
            && facts.sync_height == Some(node.height);
        ins.fresh = fresh;
        ins.tip_matches = fresh;
        if fresh {
            ins.free_spendable_atoms = facts.balance_unlocked_atoms.unwrap_or(0);
            ins.immature_atoms = facts.balance_immature_atoms.unwrap_or(0);
            ins.bonded_atoms = acc_bonded_from_cache(root);
            ins.pending_reserved_atoms = facts.balance_pending_out_atoms.unwrap_or(0);
        }
    }
    ins
}

/// GET /api/autostake/status: load the durable engine, fail closed on identity mismatch,
/// reconcile unresolved intents, queue ONE durable proposal when the policy warrants a bond
/// (never signing), persist any change, and return the engine status JSON enriched with the
/// formatted fee limit and a short (non-secret) wallet identity fingerprint.
fn acc_autostake_status_json(b: &Arc<Base>, now: u64) -> String {
    let root = &b.root;
    let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let identity = b.wallet.identity_basis();
    let mut engine = acc_load_engine(root);
    let (_, mut changed) = acc_engine_bind(&mut engine, &identity, now);
    let node = acc_node_info(root);
    let synced = acc_node_synced(root, &node);
    let facts = acc_wallet_facts(b, &node, synced);
    let watch = acc_watch_view(b, now, Some(facts.unlocked));
    let ins = acc_bond_inputs(root, &engine, &node, &watch, &facts, synced, now);
    let owned = acc_submitting_job_owned(&b.wallet, root);
    if acc_reconcile_engine(root, &mut engine, now, !facts.busy && !owned) {
        changed = true;
    }
    let ev = engine.evaluate(&ins);
    if engine.pending.is_none() && ev.state == autobond::AutoState::Approval {
        if engine.queue_proposal(&ins, now, &node.tip_hash).is_ok() {
            changed = true;
        }
    }
    if changed {
        let _ = acc_persist_engine(root, &engine);
    }
    let base = engine.status_json(&ins);
    let short = acc_short_identity(&engine.settings.identity);
    acc_json_insert_fields(
        &base,
        &[
            ("fee_limit_z0", AJ::Str(autobond::fmt_z0_atoms(ins.max_fee_atoms))),
            ("wallet_identity", AJ::Str(short.clone())),
            ("identity", AJ::Str(short)),
        ],
    )
}

// ---- automatic staking: route helpers (pure enough for unit tests) --------------------------

/// Validate the owner-approved staking term: only the open-ended term is supported for
/// approval-mode automatic staking (the fixed-plan stake job executes an open-ended bond on a
/// chain with open-ended bonds; fixed terms are not offered here). Empty defaults to "open".
fn acc_validate_term(term: &str) -> Result<String, String> {
    let t = term.trim();
    if t.is_empty() || t == "open" {
        Ok("open".to_string())
    } else {
        Err("only the open-ended term (open) is supported for automatic staking".to_string())
    }
}

/// Parse/validate the owner fee limit: `max_fee_atoms` (whole atoms) and/or `max_fee_z0` (exact
/// decimal string) must agree; result capped at ACC_MAX_FEE_ATOMS (10 Z0). Returns None when
/// neither field is present and `required` is false.
fn acc_parse_fee_limit(j: &J, required: bool) -> Result<Option<u128>, String> {
    let atoms_v = j.get("max_fee_atoms").filter(|v| !matches!(v, J::Null));
    let z0_v = j.get("max_fee_z0").filter(|v| !matches!(v, J::Null));
    if atoms_v.is_none() && z0_v.is_none() {
        return if required {
            Err("max_fee_atoms or max_fee_z0 is required".to_string())
        } else {
            Ok(None)
        };
    }
    let from_atoms = match atoms_v {
        Some(v) => Some(acc_j_atoms(Some(v)).ok_or_else(|| "max_fee_atoms must be a non-negative whole number of atoms".to_string())?),
        None => None,
    };
    let from_z0 = match z0_v {
        Some(v) => {
            let s = v.s().ok_or_else(|| "max_fee_z0 must be an exact decimal Z0 string".to_string())?;
            Some(autobond::parse_z0_atoms(s.trim())?)
        }
        None => None,
    };
    if let (Some(a), Some(z)) = (from_atoms, from_z0) {
        if a != z {
            return Err("max_fee_atoms and max_fee_z0 disagree".to_string());
        }
    }
    let fee = from_atoms.or(from_z0).unwrap_or(0);
    if fee > ACC_MAX_FEE_ATOMS {
        return Err(format!(
            "max_fee_atoms exceeds the {} Z0 fee-limit cap",
            autobond::fmt_z0_atoms(ACC_MAX_FEE_ATOMS)
        ));
    }
    Ok(Some(fee))
}

fn acc_plan_aj(pl: &autobond::BondPlan) -> AJ {
    let prep = match &pl.prep {
        Some(p) => AJ::obj(vec![
            ("input_atoms", AJ::Arr(p.input_atoms.iter().map(|&x| AJ::U(x)).collect())),
            ("to_self_atoms", AJ::U(p.to_self_atoms)),
            ("change_atoms", AJ::U(p.change_atoms)),
            ("destination", AJ::Str("same_wallet_only".to_string())),
        ]),
        None => AJ::Null,
    };
    AJ::obj(vec![
        ("bond_atoms", AJ::U(pl.bond_atoms)),
        ("fee_atoms", AJ::U(pl.fee_atoms)),
        ("prep", prep),
        ("remaining_after_atoms", AJ::U(pl.remaining_after_atoms)),
        ("notes_after", AJ::Arr(pl.notes_after.iter().map(|&x| AJ::U(x)).collect())),
    ])
}

/// POST /api/autostake/enable {term?, max_fee_atoms?, max_fee_z0?}: requires the fresh-auth
/// window; binds the authorisation to the current stable wallet identity; persists 0600.
fn acc_route_autostake_enable(b: &Arc<Base>, body: &str, fresh: bool, now: u64) -> Result<String, String> {
    if !fresh {
        return Err(wallet::REAUTH_MSG.to_string());
    }
    let j = parse_json(body).unwrap_or(J::Null);
    let term = acc_validate_term(j.get("term").and_then(|v| v.s()).unwrap_or(""))?;
    let fee = acc_parse_fee_limit(&j, false)?.unwrap_or(0);
    let identity = b.wallet.identity_basis();
    if identity.is_empty() {
        return Err("wallet identity is not available; unlock the wallet with fresh authentication first".to_string());
    }
    {
        let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut engine = acc_load_engine(&b.root);
        engine.enable(&identity, &term, fee, true, now)?;
        acc_persist_engine(&b.root, &engine)?;
    }
    Ok(acc_autostake_status_json(b, now))
}

/// POST /api/autostake/fee {max_fee_atoms|max_fee_z0}: requires the fresh-auth window; updates
/// the fee limit only (enabled/authorised are kept). A bound identity mismatch fails closed.
fn acc_route_autostake_fee(b: &Arc<Base>, body: &str, fresh: bool, now: u64) -> Result<String, String> {
    if !fresh {
        return Err(wallet::REAUTH_MSG.to_string());
    }
    let j = parse_json(body).unwrap_or(J::Null);
    let fee = acc_parse_fee_limit(&j, true)?.unwrap_or(0);
    let identity = b.wallet.identity_basis();
    if identity.is_empty() {
        return Err("wallet identity is not available; unlock the wallet with fresh authentication first".to_string());
    }
    {
        let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut engine = acc_load_engine(&b.root);
        let (bound, _) = acc_engine_bind(&mut engine, &identity, now);
        if !engine.settings.identity.trim().is_empty() && !bound {
            let _ = acc_persist_engine(&b.root, &engine);
            return Err("wallet identity changed; automatic staking authorisation was revoked".to_string());
        }
        if engine.settings.max_fee_atoms != fee {
            engine.settings.fee_ack_atoms = 0;
            engine.settings.fee_ack_remainder_atoms = None;
        }
        engine.settings.max_fee_atoms = fee;
        acc_persist_engine(&b.root, &engine)?;
    }
    Ok(acc_autostake_status_json(b, now))
}

/// POST /api/autostake/disable: always allowed, immediate, no signature. A Proposed proposal is
/// cancelled; an approved-but-not-broadcast intent is stopped; a broadcast intent stays only
/// for reconciliation.
fn acc_route_autostake_disable(b: &Arc<Base>, now: u64) -> Result<String, String> {
    {
        let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut engine = acc_load_engine(&b.root);
        engine.disable(now)?;
        acc_persist_engine(&b.root, &engine)?;
    }
    Ok(acc_autostake_status_json(b, now))
}

/// POST /api/autostake/cancel: drops only a Proposed (or Stopped) proposal; never touches an
/// approved/broadcast intent and produces no signature.
fn acc_route_autostake_cancel(b: &Arc<Base>, now: u64) -> String {
    let cancelled = {
        let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut engine = acc_load_engine(&b.root);
        let cancelled = engine.cancel_proposal("owner cancelled", now);
        let _ = acc_persist_engine(&b.root, &engine);
        cancelled
    };
    let st = acc_autostake_status_json(b, now);
    acc_json_insert_fields(&st, &[("ok", AJ::Bool(true)), ("cancelled", AJ::Bool(cancelled))])
}

/// POST /api/autostake/reconcile: reconcile an unresolved intent against the cached bonds list
/// and wallet state. Never broadcasts anything and never creates a replacement.
fn acc_route_autostake_reconcile(b: &Arc<Base>, now: u64) -> String {
    {
        let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut engine = acc_load_engine(&b.root);
        let identity = b.wallet.identity_basis();
        let _ = acc_engine_bind(&mut engine, &identity, now);
        let busy = b.wallet.is_busy();
        let owned = acc_submitting_job_owned(&b.wallet, &b.root);
        if acc_reconcile_engine(&b.root, &mut engine, now, !busy && !owned) {
            let _ = acc_persist_engine(&b.root, &engine);
        }
    }
    acc_autostake_status_json(b, now)
}

/// Poll a wallet job until it is no longer running (job() takes and releases its own locks, so
/// no wallet mutex is held across the sleep). `Err("timeout")` when the bound expires.
fn acc_wait_wallet_job(wallet: &Arc<wallet::WalletMon>, id: u64, timeout_secs: u64) -> Result<(Option<i32>, String, String), String> {
    let t0 = Instant::now();
    loop {
        let raw = wallet.job(id)?;
        let j = parse_json(&raw).map_err(|_| "invalid wallet job response".to_string())?;
        let running = j.get("running").and_then(|v| v.b()).unwrap_or(false);
        if !running {
            let exit = j.get("exit").and_then(|v| v.f()).map(|v| v as i32);
            let out = j.get("out").and_then(|v| v.s()).unwrap_or("").to_string();
            let err = j.get("err").and_then(|v| v.s()).unwrap_or("").to_string();
            return Ok((exit, out, err));
        }
        if t0.elapsed() > Duration::from_secs(timeout_secs) {
            return Err("timeout".to_string());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

fn acc_redacted_tail(b: &Arc<Base>, text: &str, max_chars: usize) -> String {
    let secrets = log_secrets(b);
    acc_tail_chars(&insights::redact_log(text, &secrets), max_chars)
}

/// POSIX exit code encoded for the JSON response (negative signal codes collapse to 0).
fn acc_exit_aj(exit: Option<i32>) -> AJ {
    match exit {
        Some(c) if c >= 0 => AJ::U(c as u128),
        Some(_) => AJ::U(0),
        None => AJ::Null,
    }
}

/// POST /api/autostake/approve/prepare {allow_preparation?}: requires the fresh-auth window and
/// an unlocked wallet. Ensures ONE durable proposal exists, refreshes the plan through a
/// read-only stake dry-run (the normal wallet stake path with dry_run:true), records the
/// prepared flags for commit, and returns the preview. Nothing is signed or submitted here.
fn acc_route_autostake_prepare(b: &Arc<Base>, body: &str, fresh: bool, unlocked: bool, now: u64) -> Result<String, String> {
    if !fresh {
        return Err(wallet::REAUTH_MSG.to_string());
    }
    if !unlocked {
        return Err("unlock the wallet with fresh authentication first".to_string());
    }
    let j = parse_json(body).unwrap_or(J::Null);
    if j.get("allow_preparation").and_then(|v| v.b()).unwrap_or(false) {
        // Same-wallet preparation is only allowed when the owner explicitly approved the exact
        // preparation plan and its total fee. This approval build has no verified fee preview
        // for preparation, so it never signs a preparation payment: prepared notes only.
        return Err("same-wallet preparation is not available in this approval build (an exact prepared note is required)".to_string());
    }
    let identity = b.wallet.identity_basis();
    if identity.is_empty() {
        return Err("wallet identity is not available; unlock the wallet with fresh authentication first".to_string());
    }

    // 1. Ensure a durable pending proposal exists (no signature; one proposal at a time).
    {
        let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut engine = acc_load_engine(&b.root);
        let (bound, mut changed) = acc_engine_bind(&mut engine, &identity, now);
        if !engine.settings.identity.trim().is_empty() && !bound {
            if changed {
                let _ = acc_persist_engine(&b.root, &engine);
            }
            return Err("wallet identity mismatch; automatic staking authorisation was revoked".to_string());
        }
        let node = acc_node_info(&b.root);
        let synced = acc_node_synced(&b.root, &node);
        let facts = acc_wallet_facts(b, &node, synced);
        let watch = acc_watch_view(b, now, Some(facts.unlocked));
        let ins = acc_bond_inputs(&b.root, &engine, &node, &watch, &facts, synced, now);
        let owned = acc_submitting_job_owned(&b.wallet, &b.root);
        if acc_reconcile_engine(&b.root, &mut engine, now, !facts.busy && !owned) {
            changed = true;
        }
        if engine.pending.is_none() {
            let ev = engine.evaluate(&ins);
            if ev.state == autobond::AutoState::Approval {
                engine.queue_proposal(&ins, now, &node.tip_hash)?;
                changed = true;
            } else {
                if changed {
                    let _ = acc_persist_engine(&b.root, &engine);
                }
                return Err(format!("no bond proposal is required right now ({}): {}", ev.reason, ev.message));
            }
        }
        if changed {
            let _ = acc_persist_engine(&b.root, &engine);
        }
    }

    // 2. Refresh the plan with a read-only stake dry-run (no proof submitted; nothing signed).
    let dry_req = parse_json(r#"{"cmd":"stake","args":{"amount":"100","max_bonds":"1","dry_run":true}}"#).map_err(|e| e.to_string())?;
    let job_json = b.wallet.cmd(&dry_req)?;
    let job_id = parse_json(&job_json)
        .ok()
        .and_then(|jj| acc_j_u64(jj.get("id")))
        .ok_or_else(|| "the stake preview did not start".to_string())?;
    let (dry_exit, dry_out, dry_err) = match acc_wait_wallet_job(&b.wallet, job_id, ACC_DRY_RUN_TIMEOUT_SECS) {
        Ok(v) => v,
        Err(e) if e == "timeout" => return Err("the stake preview is still running; try again when it finishes".to_string()),
        Err(e) => return Err(e),
    };
    let combined = format!("{}\n{}", dry_out, dry_err).to_lowercase();
    let prep_tokens = ["prepar", "exact note", "no note", "need a note", "missing note", "consolidat", "splitting", "self-payment", "self payment"];
    let prep_hint = prep_tokens.iter().any(|t| combined.contains(t));
    // Positive evidence of a prepared exact note only: exit 0, the dry-run completion marker,
    // no preparation wording. Anything else is not treated as a prepared note (fail closed;
    // the CLI must never silently prepare/consolidate or pay an unapproved fee).
    let dry_ok = dry_exit == Some(0) && combined.contains("dry run: nothing created") && !prep_hint;
    if !dry_ok && dry_exit != Some(0) {
        let auth_tokens = ["reauth", "passphrase", "locked", "unlock", "authentication"];
        if prep_hint {
            // Needs same-wallet preparation; no note data is guessed here (prepared_note=false).
        } else if auth_tokens.iter().any(|t| combined.contains(t)) {
            return Err(format!("the stake preview could not run (wallet locked or authentication expired): {}", acc_redacted_tail(b, &combined, 1200)));
        } else {
            return Err(format!("the stake preview failed: {}", acc_redacted_tail(b, &combined, 1200)));
        }
    }
    let dry_json = AJ::obj(vec![
        ("ok", AJ::Bool(dry_ok)),
        ("exit", acc_exit_aj(dry_exit)),
        ("out_tail", AJ::Str(acc_redacted_tail(b, &dry_out, 1600))),
        ("err", AJ::Str(acc_redacted_tail(b, &dry_err, 1600))),
    ]);

    // 3. Record the refreshed preview state in the engine (still nothing signed).
    let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fresh_now = b.wallet.fresh_ok();
    if !fresh_now {
        return Err(wallet::REAUTH_MSG.to_string());
    }
    if !b.wallet.is_unlocked() {
        return Err("unlock the wallet with fresh authentication first".to_string());
    }
    let mut engine = acc_load_engine(&b.root);
    let (bound, _) = acc_engine_bind(&mut engine, &identity, now);
    if !engine.settings.identity.trim().is_empty() && !bound {
        let _ = acc_persist_engine(&b.root, &engine);
        return Err("wallet identity mismatch; automatic staking authorisation was revoked".to_string());
    }
    let node = acc_node_info(&b.root);
    let synced = acc_node_synced(&b.root, &node);
    let facts = acc_wallet_facts(b, &node, synced);
    let watch = acc_watch_view(b, now, Some(facts.unlocked));
    let mut refreshed = acc_bond_inputs(&b.root, &engine, &node, &watch, &facts, synced, now);
    refreshed.prepared_note = dry_ok;
    // Preparation payments are never authorised by this approval build (no verified fee
    // preview); fee_atoms stays 0 and the commit re-checks the plan is exactly 100 Z0, fee 0,
    // with no preparation.
    refreshed.preparation_permitted = false;
    refreshed.fee_atoms = 0;
    refreshed.notes_atoms = Vec::new();
    // Bind the proposal to the current chain tip hash: a tip that moved makes the preview
    // "changed" (the owner confirms the refreshed preview).
    engine.refresh_tip_hash(&node.tip_hash);
    let preview = match engine.prepare_approval(&refreshed, fresh_now, now) {
        Ok(p) => p,
        Err(e) => {
            let _ = acc_persist_engine(&b.root, &engine);
            return Err(e);
        }
    };
    if preview.plan.prep.is_some() {
        // Defensive: never offer a preparation payment that has no approved fee preview.
        let _ = acc_persist_engine(&b.root, &engine);
        return Err("same-wallet preparation is not available in this approval build (an exact prepared note is required)".to_string());
    }
    acc_persist_engine(&b.root, &engine)?;
    let prep_body = AJ::obj(vec![
        ("intent_id", AJ::U(preview.intent_id as u128)),
        ("prepared_note", AJ::Bool(refreshed.prepared_note)),
        ("preparation_permitted", AJ::Bool(refreshed.preparation_permitted)),
        ("fee_atoms", AJ::U(refreshed.fee_atoms)),
        ("max_fee_atoms", AJ::U(refreshed.max_fee_atoms)),
        ("notes_atoms", AJ::Arr(refreshed.notes_atoms.iter().map(|&x| AJ::U(x)).collect())),
        ("at", AJ::U(now as u128)),
    ])
    .to_json();
    acc_write_atomic(&b.root, ACC_AUTOSTAKE_PREP_FILE, &prep_body)?;
    Ok(AJ::obj(vec![
        ("ok", AJ::Bool(true)),
        ("intent_id", AJ::U(preview.intent_id as u128)),
        ("plan", acc_plan_aj(&preview.plan)),
        ("preview_changed", AJ::Bool(preview.preview_changed)),
        ("fee_disclosure", AJ::Bool(preview.fee_disclosure)),
        ("disclosure_text", AJ::Str(preview.disclosure_text.clone())),
        ("approval_required", AJ::Bool(preview.approval_required)),
        ("fresh_auth_required", AJ::Bool(preview.fresh_auth_required)),
        ("dry_run", dry_json),
    ])
    .to_json())
}

/// Interpret the official stake CLI stdout: Some(true) = at least one bond submitted, Some(false)
/// = the command finished without submitting (dry run / "0 bond(s) submitted"), None = unknown.
fn acc_stake_output_submitted(out: &str) -> Option<bool> {
    let lower = out.to_lowercase();
    if lower.contains("dry run") || lower.contains("nothing submitted") || lower.contains("nothing created") {
        return Some(false);
    }
    for line in lower.lines() {
        if let Some(pos) = line.find("bond(s) submitted") {
            let pre = line[..pos].trim();
            let num_tok = pre.split_whitespace().last().unwrap_or("");
            if let Ok(n) = num_tok.parse::<u64>() {
                return Some(n > 0);
            }
        }
    }
    None
}

/// Whether a FAILED stake command output shows the failure happened before any broadcast
/// (refusal / validation / lock / preview error with no positive submission line). Anything
/// ambiguous is treated as "may have been broadcast" -> Unknown (never a replacement).
fn acc_stake_failure_predates_broadcast(all_lower: &str) -> bool {
    if all_lower.contains("bond(s) submitted") && !all_lower.contains("0 bond(s) submitted") {
        return false;
    }
    const TOKENS: &[&str] = &[
        "nothing submitted",
        "not proving",
        "dry run",
        "refused",
        "error",
        "failed",
        "locked",
        "reauth",
        "passphrase",
        "insufficient",
        "not enough",
        "no note",
        "missing note",
        "cannot",
        "invalid",
        "unknown command",
        "usage:",
        "already",
        "busy",
        "no stake verifier",
        "term must be",
        "denomination must be",
        "bad amount",
        "bad max_bonds",
        "bad send_fee",
        "wallet mode",
        "explain",
    ];
    TOKENS.iter().any(|t| all_lower.contains(t))
}

/// POST /api/autostake/approve/commit {owner_confirmed_fee?}:
/// requires the fresh-auth window and an unlocked wallet. Rebuilds the current inputs, requires
/// the digest to match the prepared/queued intent (changed inputs, fees or tip -> Err "inputs
/// changed; fresh authentication and confirmation required"; no second dry-run is ever run
/// here), commits the approval (durable Submitting intent persisted BEFORE any signer starts)
/// and executes the fixed 100 Z0 bond plan ONLY through the normal wallet stake job. The plan
/// must be exactly one 100 Z0 bond with fee 0 and no preparation payment; client-supplied
/// `send_fee`/`allow_preparation` are refused (the fee cap cannot be bypassed by a request
/// field). Returns `{ok, intent_id, job_id, plan, confirmed:false, state:"submitting"}`; the
/// background thread records the outcome (never confirmed from the job exit alone: Pending ->
/// reconcile against the cached bonds list) and relocks the wallet.
fn acc_route_autostake_commit(b: &Arc<Base>, body: &str, fresh: bool, unlocked: bool, now: u64) -> Result<String, String> {
    if !fresh {
        return Err(wallet::REAUTH_MSG.to_string());
    }
    if !unlocked {
        return Err("unlock the wallet with fresh authentication first".to_string());
    }
    let j = parse_json(body).unwrap_or(J::Null);
    let owner_confirmed_fee = j.get("owner_confirmed_fee").and_then(|v| v.b()).unwrap_or(false);
    if j.get("send_fee").map_or(false, |v| !matches!(v, J::Null)) {
        // The approved fee cap is enforced by the policy; a request field may never choose an
        // arbitrary preparation/send fee that the owner did not approve.
        return Err("send_fee is not accepted: the bond fee is fixed by the approved policy".to_string());
    }
    if j.get("allow_preparation").and_then(|v| v.b()).unwrap_or(false) {
        return Err("same-wallet preparation is not available in this approval build (an exact prepared note is required)".to_string());
    }
    let identity = b.wallet.identity_basis();
    if identity.is_empty() {
        return Err("wallet identity is not available; unlock the wallet with fresh authentication first".to_string());
    }
    let commit = {
        let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut engine = acc_load_engine(&b.root);
        let (bound, changed) = acc_engine_bind(&mut engine, &identity, now);
        if !engine.settings.identity.trim().is_empty() && !bound {
            if changed {
                let _ = acc_persist_engine(&b.root, &engine);
            }
            return Err("wallet identity mismatch; automatic staking authorisation was revoked".to_string());
        }
        let (intent_id, state) = match engine.pending.as_ref() {
            Some(p) => (p.id, p.state),
            None => return Err("no pending bond proposal".to_string()),
        };
        if state != autobond::IntentState::Proposed {
            return Err(format!("proposal is {} and cannot be approved", state.as_str()));
        }
        let Some(prep_rec) = acc_load_prepared(&b.root, intent_id) else {
            return Err(
                "inputs changed; fresh authentication and confirmation required (no prepared preview is recorded — prepare the approval again)"
                    .to_string(),
            );
        };
        if prep_rec.preparation_permitted || prep_rec.fee_atoms != 0 {
            return Err("same-wallet preparation or a non-zero fee is not available in this approval build (an exact prepared note and zero fee are required)".to_string());
        }
        let node = acc_node_info(&b.root);
        let synced = acc_node_synced(&b.root, &node);
        let facts = acc_wallet_facts(b, &node, synced);
        let watch = acc_watch_view(b, now, Some(facts.unlocked));
        let mut refreshed = acc_bond_inputs(&b.root, &engine, &node, &watch, &facts, synced, now);
        refreshed.prepared_note = prep_rec.prepared_note;
        refreshed.preparation_permitted = false;
        refreshed.fee_atoms = 0;
        refreshed.notes_atoms = Vec::new();
        // A moved chain tip changes the digest basis, so commit_approval refuses below.
        engine.refresh_tip_hash(&node.tip_hash);
        let fresh_now = b.wallet.fresh_ok();
        if !fresh_now {
            return Err(wallet::REAUTH_MSG.to_string());
        }
        if !b.wallet.is_unlocked() {
            return Err("unlock the wallet with fresh authentication first".to_string());
        }
        match engine.commit_approval(&refreshed, fresh_now, owner_confirmed_fee, now) {
            Ok(c) => {
                if c.plan.prep.is_some() || c.plan.bond_atoms != autobond::BOND_ATOMS || c.plan.fee_atoms != 0 {
                    // Never execute a plan that differs from the approved fixed zero-fee bond.
                    let _ = engine.mark_failed(c.intent_id, "plan differs from the approved fixed 100 Z0 zero-fee bond", now);
                    let _ = acc_persist_engine(&b.root, &engine);
                    return Err("the approved plan changed and cannot be executed; request a fresh preview".to_string());
                }
                acc_persist_engine(&b.root, &engine)?;
                // Baseline of exact 100 Z0 bonds in the cached bonds list (for reconcile) and
                // the starting job marker are written INSIDE this same ACC_LOCK critical
                // section as the durable Submitting intent. A concurrent status/reconcile poll
                // (which needs ACC_LOCK) can therefore never observe Submitting without the
                // marker and resolve it to Unknown while the commit route is still between the
                // lock release and wallet.cmd below.
                let baseline = acc_bonds_cache_parse(&b.root).map(|(_, out)| (true, acc_parse_bond_rows(&out).idx_100));
                let _ = acc_save_bonds_before(&b.root, c.intent_id, baseline, now);
                acc_save_job_marker(&b.root, c.intent_id, 0, true, now_unix())?;
                c
            }
            Err(e) => {
                // commit_approval may cancel an ineligible proposal; persist that state too.
                let _ = acc_persist_engine(&b.root, &engine);
                return Err(if e.contains("inputs changed") {
                    "inputs changed; fresh authentication and confirmation required".to_string()
                } else {
                    e
                });
            }
        }
    };
    // Execute the fixed plan through the normal wallet stake job (syncer + prover while the
    // wallet is unlocked in the fresh-auth window). No other signer path exists here. The job
    // runs with the default zero bond fee and no preparation payment. The starting marker
    // written under ACC_LOCK above makes status/reconcile treat the intent as owned during the
    // short window before the job id is recorded below.
    let args: Vec<(String, AJ)> = vec![("amount".to_string(), AJ::Str("100".to_string())), ("max_bonds".to_string(), AJ::Str("1".to_string()))];
    let req_s = AJ::obj(vec![("cmd", AJ::Str("stake".to_string())), ("args", AJ::Obj(args))]).to_json();
    let req_j = parse_json(&req_s).map_err(|e| e.to_string())?;
    let job_id = match b.wallet.cmd(&req_j) {
        Err(e) => {
            let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut engine = acc_load_engine(&b.root);
            let _ = engine.mark_failed(commit.intent_id, &format!("stake command not started: {}", e), now_unix());
            let _ = acc_persist_engine(&b.root, &engine);
            let _ = fs::remove_file(b.root.join(ACC_AUTOSTAKE_JOB_FILE));
            return Err(format!("bond not created: {}", e));
        }
        Ok(job_json) => match parse_json(&job_json).ok().and_then(|jj| acc_j_u64(jj.get("id"))) {
            Some(id) => id,
            None => {
                let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                let mut engine = acc_load_engine(&b.root);
                let _ = engine.mark_unknown(commit.intent_id, now_unix());
                let _ = acc_persist_engine(&b.root, &engine);
                let _ = fs::remove_file(b.root.join(ACC_AUTOSTAKE_JOB_FILE));
                return Err("the stake job started without a job id; reconcile the intent before any retry".to_string());
            }
        },
    };
    // Record the job id in the marker before the watcher starts, so status/reconcile never
    // resolve the Submitting intent in the gap between the job ending and the watcher recording
    // the outcome.
    {
        let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = acc_save_job_marker(&b.root, commit.intent_id, job_id, false, now_unix());
    }
    // Background outcome watcher: job exit success only moves the intent to Pending (the bond
    // is confirmed later by reconcile against the confirmed bonds list); the wallet relocks.
    let wallet = Arc::clone(&b.wallet);
    let root = b.root.clone();
    let intent_id = commit.intent_id;
    let secrets = log_secrets(b);
    let _ = std::thread::Builder::new().name(format!("autostake-job-{job_id}")).spawn(move || {
        let outcome = acc_wait_wallet_job(&wallet, job_id, ACC_STAKE_JOB_TIMEOUT_SECS);
        let now2 = now_unix();
        let mut handled = false;
        if let Ok((exit, out, err)) = outcome {
            handled = true;
            let submitted = acc_stake_output_submitted(&out);
            let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut engine = acc_load_engine(&root);
            match (exit, submitted) {
                (Some(0), Some(false)) => {
                    let _ = engine.mark_failed(intent_id, "the stake command finished without submitting a bond", now2);
                }
                (Some(0), _) => {
                    let _ = engine.reconcile(intent_id, None, None, now2);
                }
                (_, Some(true)) => {
                    let _ = engine.reconcile(intent_id, None, None, now2);
                }
                _ => {
                    let all = format!("{}\n{}", out, err).to_lowercase();
                    if acc_stake_failure_predates_broadcast(&all) {
                        let raw = format!("{} {}", out.trim(), err.trim());
                        let reason = acc_tail_chars(&insights::redact_log(&raw, &secrets), 200);
                        let _ = engine.mark_failed(intent_id, &format!("stake command failed before broadcast: {}", reason), now2);
                    } else {
                        let _ = engine.mark_unknown(intent_id, now2);
                    }
                }
            }
            let _ = acc_persist_engine(&root, &engine);
            let _ = fs::remove_file(root.join(ACC_AUTOSTAKE_JOB_FILE));
        }
        if !handled {
            // Timeout/lost watcher: the outcome is unknown. Move the Submitting intent to
            // Unknown (never failed, never re-signed) and clear the marker so status/reconcile
            // can reconcile it once the original transaction is visible on chain.
            let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut engine = acc_load_engine(&root);
            let _ = engine.mark_unknown(intent_id, now2);
            let _ = acc_persist_engine(&root, &engine);
            let _ = fs::remove_file(root.join(ACC_AUTOSTAKE_JOB_FILE));
        }
        // Relock the spending session after the bond job (only when no other wallet job is
        // busy: wallet.lock() refuses while another operation is running).
        let _ = wallet.lock();
    });
    Ok(AJ::obj(vec![
        ("ok", AJ::Bool(true)),
        ("intent_id", AJ::U(commit.intent_id as u128)),
        ("job_id", AJ::U(job_id as u128)),
        ("plan", acc_plan_aj(&commit.plan)),
        ("confirmed", AJ::Bool(false)),
        ("state", AJ::Str("submitting".to_string())),
    ])
    .to_json())
}

// ---- watch routes ---------------------------------------------------------------------------

/// POST /api/watch/enable {fallback_seconds?}: requires the fresh-auth window, binds the
/// enrolment to the current wallet identity and persists run/watch.json (0600). The dashboard
/// never receives the view key through the HTTP API; when the Android side has not enrolled
/// the sealed view material yet the settings are saved and the status reports
/// `scanner_ready:false` with an explanatory notice (and Unavailable/Red until a snapshot).
fn acc_route_watch_enable(b: &Arc<Base>, body: &str, fresh: bool, now: u64) -> Result<String, String> {
    if !fresh {
        return Err(wallet::REAUTH_MSG.to_string());
    }
    let j = parse_json(body).unwrap_or(J::Null);
    let fb = match j.get("fallback_seconds") {
        None | Some(J::Null) => 0u64,
        Some(v) => acc_j_u64(Some(v)).ok_or_else(|| "fallback_seconds must be a whole number of seconds".to_string())?,
    };
    let identity = b.wallet.identity_basis();
    if identity.is_empty() {
        return Err("wallet identity is not available; unlock the wallet with fresh authentication first".to_string());
    }
    let (next, scanner_ready) = {
        let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let cur = acc_load_watch_settings(&b.root);
        // An enrolment bound to a different wallet identity is never silently re-bound: the
        // owner must disable first (the device ViewVault wipes the view material on the change).
        let cur_bound = cur.bound_identity.trim();
        if !cur_bound.is_empty() && cur_bound != identity {
            return Err("wallet identity changed; disable live balances first and re-enrol the view key before enabling".to_string());
        }
        let (mut next, ok) = viewwatch::enable_watch(&cur, true, fb, &identity, now);
        if !ok {
            return Err("could not enable live balances: wallet identity unavailable".to_string());
        }
        next.settings.auto = acc_autostake_enabled(&b.root, &identity, now);
        acc_write_atomic(&b.root, ACC_WATCH_FILE, &next.to_json())?;
        (next.clone(), acc_watch_scanner_ready(&b.root))
    };
    let view = acc_watch_view(b, now, None);
    let notice = if scanner_ready {
        AJ::Null
    } else {
        AJ::Str(
            "Live balances are enabled in the dashboard, but this device has no sealed full-view view material yet (the Android read-only scanner enrols it). Until the scanner writes its first snapshot the balance shows Unavailable (red)."
                .to_string(),
        )
    };
    Ok(acc_json_insert_fields(
        &view.json,
        &[
            ("scanner_ready", AJ::Bool(scanner_ready)),
            ("secret_accessible", AJ::Bool(next.secret_accessible)),
            ("notice", notice),
        ],
    ))
}

/// POST /api/watch/fallback {fallback_seconds}: requires the fresh-auth window. When watching
/// is enabled the interval is updated through enable_watch (clamped 30..600, unlock window
/// re-armed); when disabled the normalized interval is stored without enabling monitoring.
fn acc_route_watch_fallback(b: &Arc<Base>, body: &str, fresh: bool, now: u64) -> Result<String, String> {
    if !fresh {
        return Err(wallet::REAUTH_MSG.to_string());
    }
    let j = parse_json(body).unwrap_or(J::Null);
    let secs = match j.get("fallback_seconds") {
        Some(v) => acc_j_u64(Some(v)).ok_or_else(|| "fallback_seconds must be a whole number of seconds".to_string())?,
        None => return Err("fallback_seconds is required".to_string()),
    };
    let identity = b.wallet.identity_basis();
    {
        let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let cur = acc_load_watch_settings(&b.root);
        let next = if cur.settings.watch {
            if identity.is_empty() {
                return Err("wallet identity is not available; unlock the wallet first".to_string());
            }
            let cur_bound = cur.bound_identity.trim();
            if !cur_bound.is_empty() && cur_bound != identity {
                return Err("wallet identity mismatch; live balances are disabled".to_string());
            }
            let (mut n, ok) = viewwatch::enable_watch(&cur, true, secs, &identity, now);
            if !ok {
                return Err("could not update the fallback interval".to_string());
            }
            n.settings.auto = acc_autostake_enabled(&b.root, &identity, now);
            n
        } else {
            let mut n = cur.clone();
            n.settings.fallback_seconds = if secs == 0 {
                viewwatch::DEFAULT_FALLBACK_SECONDS
            } else {
                secs.clamp(viewwatch::MIN_FALLBACK_SECONDS, viewwatch::MAX_FALLBACK_SECONDS)
            };
            n.settings.auto = acc_autostake_enabled(&b.root, &identity, now);
            n
        };
        acc_write_atomic(&b.root, ACC_WATCH_FILE, &next.to_json())?;
    }
    Ok(acc_watch_view(b, now, None).json)
}

/// POST /api/watch/disable: always allowed, removes dashboard access immediately; wipes the
/// dashboard-side snapshot. `run/watch.sealed` is owned by the Android ViewVault and is NOT
/// deleted here (ViewVault.wipe is the device path); `secret_accessible` is recorded false.
fn acc_route_watch_disable(b: &Arc<Base>, now: u64) -> Result<String, String> {
    {
        let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let cur = acc_load_watch_settings(&b.root);
        let next = viewwatch::disable_watch(&cur, now);
        acc_write_atomic(&b.root, ACC_WATCH_FILE, &next.to_json())?;
        let _ = fs::remove_file(b.root.join(ACC_WATCH_SNAPSHOT_FILE));
    }
    let view = acc_watch_view(b, now, None);
    Ok(acc_json_insert_fields(&view.json, &[("secret_accessible", AJ::Bool(false))]))
}

// ---- alert routes ---------------------------------------------------------------------------

/// POST /api/alerts/settings {notifications:bool}: enabling requires the fresh-auth window;
/// disabling is always allowed. Persists run/alerts.json (0600), preserving any history /
/// permission fields written by the app.
fn acc_route_alerts_settings(b: &Arc<Base>, body: &str, fresh: bool, now: u64) -> Result<String, String> {
    let j = parse_json(body).map_err(|_| "invalid JSON".to_string())?;
    let want = j
        .get("notifications")
        .and_then(|v| v.b())
        .ok_or_else(|| "notifications must be true or false".to_string())?;
    if want && !fresh {
        return Err(wallet::REAUTH_MSG.to_string());
    }
    {
        let _g = ACC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut doc: Vec<(String, J)> = match acc_alerts_doc(&b.root) {
            Some(J::Obj(v)) => v,
            _ => Vec::new(),
        };
        let set = |v: &mut Vec<(String, J)>, k: &str, val: J| {
            if let Some(slot) = v.iter_mut().find(|(a, _)| a == k) {
                slot.1 = val;
            } else {
                v.push((k.to_string(), val));
            }
        };
        if !doc.iter().any(|(k, _)| k == "version") {
            set(&mut doc, "version", J::Num(1.0));
        }
        set(&mut doc, "notifications", J::Bool(want));
        if !doc.iter().any(|(k, _)| k == "permission") {
            // Android reports the real permission state; the dashboard never fabricates it.
            set(&mut doc, "permission", J::Str("unknown".to_string()));
        }
        set(&mut doc, "updated_at", J::Num(now as f64));
        acc_write_atomic(&b.root, ACC_ALERTS_FILE, &J::Obj(doc).to_json())?;
    }
    Ok(acc_alerts_status_json(&b.root))
}

// ---- Storage Saver contract view ------------------------------------------------------------

/// Bytes -> decimal GB (1 GB = 1e9 B) with 2 decimals, half-up, as an exact string.
fn acc_gb_cents_from_bytes(bytes: u64) -> String {
    let cents = ((bytes as u128) * 100 + 500_000_000) / 1_000_000_000;
    format!("{}.{:02}", cents / 100, cents % 100)
}

/// MiB/day -> decimal GB/day (`mib * 1.048576 / 1000`) with 2 decimals, half-up.
fn acc_gb2_from_mib_per_day(mib: f64) -> Option<String> {
    if !mib.is_finite() || mib <= 0.0 {
        return None;
    }
    let gb = mib * 1_048_576.0 / 1_000_000_000.0;
    let cents = (gb * 100.0).round() as u128;
    Some(format!("{}.{:02}", cents / 100, cents % 100))
}

/// Build the Storage Saver contract input from the same forecast inputs `/api/status`
/// evaluates. Measured physical growth is supplied ONLY when the app telemetry is fresh and in
/// the measured "estimate" state (`measured_physical_growth`); otherwise the allocated rate is
/// None and `contract_eval` reports insufficient_data with null forecast values. Projection
/// fields stay None (a model projection is never substituted for a measurement); the reclaim
/// warning stays false because failed-pass / rising-allocation evidence is not modelled here.
fn acc_storage_contract_input(fin: &forecast::Inputs, blocks_per_day: f64) -> forecast::ContractInput {
    let first_full = match &fin.scan {
        forecast::ScanInfo::Complete(c) => c.first_whole,
        _ => None,
    };
    let rate = fin.blocks_per_day_measured.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(blocks_per_day);
    let secs = if rate.is_finite() && rate > 0.0 { (86_400.0 / rate).round().max(1.0) as u64 } else { 30 };
    let allocated_gb_day = measured_physical_growth(&fin.phys_state, fin.phys_mib_per_day).and_then(acc_gb2_from_mib_per_day);
    let healthy = fin.last_prune_error.trim().is_empty() && fin.punch_supported != Some(false);
    forecast::ContractInput {
        depth: fin.depth,
        first_full,
        tip: fin.tip,
        seconds_per_block: secs,
        allocated_gb_day,
        logical_gb_day: None,
        free_gb: acc_gb_cents_from_bytes(fin.free_bytes),
        reserve_gb: acc_gb_cents_from_bytes(fin.reserve_bytes),
        observed_seconds: fin.phys_window_min.saturating_mul(60),
        healthy,
        projected_bytes_day: None,
        failed_passes: 0,
        allocated_still_rising: false,
    }
}

/// GET /api/storage/forecast: the contract JSON of the Storage Saver observation. Derived from
/// the same `/api/status` evaluation (`storage_saver.forecast.contract`) so the endpoint and
/// the embedded object can never disagree.
fn acc_storage_forecast_json(b: &Arc<Base>) -> String {
    let st = status(b);
    parse_json(&st)
        .ok()
        .and_then(|j| {
            j.get("storage_saver")
                .and_then(|s| s.get("forecast"))
                .and_then(|f| f.get("contract"))
                .cloned()
        })
        .map(|c| c.to_json())
        .unwrap_or_else(|| "{\"error\":\"storage forecast unavailable\"}".to_string())
}

// ---------------------------------------------------------------------------------------------
// Status
// ---------------------------------------------------------------------------------------------

struct Base {
    root: PathBuf,
    token: String,
    /// Device dashboard access token. Fresh installations get 256 bits (64 hex chars) from
    /// /dev/urandom; an existing valid token file is preserved across updates and restarts.
    /// Mutable so Settings → Access & security can regenerate it (old token and all sessions
    /// are invalidated atomically in `regenerate_dash_token`).
    dash_token: Mutex<String>,
    /// Per-process CSRF token embedded in the served pages; every authenticated POST must send
    /// it in the `X-Z0-CSRF` header (cross-site pages cannot read it, and the SameSite=Strict
    /// cookie is not sent cross-site either).
    csrf: String,
    /// Browser login sessions: SHA-256(session id) -> (created, last seen). Only the hash is
    /// kept here and in run/dashboard-sessions.json, so the persisted file never contains a
    /// usable session cookie. The Android WebView keeps using the device token cookie directly
    /// (loopback only).
    sessions: Mutex<HashMap<String, (u64, u64)>>,
    /// Last time the session map was written to run/dashboard-sessions.json (unix seconds).
    sessions_saved: Mutex<u64>,
    /// Failed login throttle: (window start, failures).
    login_fails: Mutex<(u64, u32)>,
    /// Composed pages (CSRF token injected once at start).
    ui_html: String,
    classic_html: String,
    cpu: Mutex<Option<(Instant, u64, u64)>>,
    storage: StorageMon,
    wallet: Arc<wallet::WalletMon>,
    /// Serialises the Storage Saver auto-activation tick (run/saver.auto.json, data/z0d.json
    /// edits and the single controlled graceful restart request in run/ctl).
    saver_lock: Mutex<()>,
    /// D1 height-progress clock (900 s): last height of the running z0d and when it last changed.
    progress: Mutex<HeightProgress>,
    /// WP2 C3 review (F025): when the running z0d pid was first observed (banner freshness when
    /// the process start time is unreadable).
    first_seen: Mutex<FirstSeen>,
}

const SESSION_IDLE_SECS: u64 = 12 * 3600;
const SESSION_ABS_SECS: u64 = 24 * 3600;
/// Fresh device tokens are 256-bit (32 random bytes, 64 hex chars).
const DASH_TOKEN_BYTES: usize = 32;
/// Browser session ids are 256-bit random values; only their SHA-256 is stored on disk.
const SESSION_ID_BYTES: usize = 32;
/// Minimum accepted token length in hex chars (an older 128-bit installation token has 32).
const MIN_TOKEN_HEX: usize = 32;
const MAX_TOKEN_HEX: usize = 128;

/// `n` random bytes from /dev/urandom. On Android and Linux the kernel CSPRNG always answers;
/// the splitmix64 fallback below only exists so non-unix test hosts without /dev/urandom still
/// get distinct values (it is NOT a cryptographic generator and is never used on Android).
fn rand_bytes(n: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        if f.read_exact(&mut buf).is_ok() {
            return buf;
        }
    }
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0x243f6a8885a308d3);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let mut x = nanos ^ ((std::process::id() as u64) << 32) ^ COUNTER.fetch_add(0x9e3779b97f4a7c15, Ordering::Relaxed);
    for chunk in buf.chunks_mut(8) {
        x = x.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^= z >> 31;
        let b = z.to_le_bytes();
        for (i, out) in chunk.iter_mut().enumerate() {
            *out = b[i];
        }
    }
    buf
}

fn rand_hex16() -> String {
    hex(&rand_bytes(16))
}

/// `n` random bytes as lower-case hex (2n characters).
fn rand_hex(n: usize) -> String {
    hex(&rand_bytes(n))
}

/// A fresh 256-bit device dashboard token (64 lower-case hex characters).
fn fresh_dash_token() -> String {
    hex(&rand_bytes(DASH_TOKEN_BYTES))
}

/// A token file is accepted only when it is plain ASCII hex of a sane length (legacy 128-bit
/// tokens are 32 chars; fresh 256-bit tokens are 64). Anything else (empty, corrupt, cookie
/// syntax) is replaced by a fresh 256-bit token on start.
fn valid_dash_token(t: &str) -> bool {
    t.len() >= MIN_TOKEN_HEX && t.len() <= MAX_TOKEN_HEX && t.len() % 2 == 0 && t.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Atomically write `<root>/run/dashboard-token` with owner-only permissions (0600 on unix).
fn write_token_file(root: &Path, token: &str) -> Result<(), String> {
    let run = root.join("run");
    fs::create_dir_all(&run).map_err(|e| format!("cannot create run dir: {e}"))?;
    let tmp = run.join("dashboard-token.tmp");
    let _ = fs::remove_file(&tmp);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp).map_err(|e| e.to_string())?;
        f.write_all(format!("{token}\n").as_bytes()).map_err(|e| e.to_string())?;
        let _ = f.sync_all();
        drop(f);
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        fs::write(&tmp, format!("{token}\n")).map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, run.join("dashboard-token")).map_err(|e| e.to_string())?;
    Ok(())
}

/// F077: tri-state hole-punch probe cache. `known` is the last definite answer (unix time,
/// supported); an unknown probe (the probe itself failed: None) is never stored as an answer,
/// the last known value stays visible and the probe is asked again after PUNCH_RETRY_SECS.
#[derive(Default)]
struct PunchProbe {
    known: Option<(u64, bool)>,
    next_try: u64,
}
/// How long a definite hole-punch answer is kept (seconds).
const PUNCH_ANSWER_TTL_SECS: u64 = 600;
/// How long to wait before asking again after a probe that gave no answer (seconds).
const PUNCH_RETRY_SECS: u64 = 30;

/// One dashboard storage sample (one per minute, last 6 h kept): unix time, blocks.z0 logical
/// bytes and allocated bytes, df available KB and the chain tip height. v3.2.0: allocated bytes
/// and height were added so the dashboard can report chain-only allocated growth and the
/// observed block cadence (seeded from soak.jsonl lines).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct GrowthSample {
    t: u64,
    logical: u64,
    avail_kb: u64,
    alloc: u64,
    height: u64,
}

/// v3.2.0 persisted forecast observation state (`run/storage.observe.json`, dashboard-owned):
/// when the retention window first became full, when a successful reclaim was first observed,
/// and the last prune counters so only new activity is attributed. Reset rules: policy change,
/// store reset, or a scan that lost first_whole.
#[derive(Clone, Debug, Default, PartialEq)]
struct ObserveState {
    policy_key: String,
    fill_complete_at: Option<u64>,
    fill_since: Option<u64>,
    last_success_at: Option<u64>,
    last_reclaim_at: Option<u64>,
    reclaim_ever: bool,
    last_events: u64,
    last_logged_bytes: u64,
    last_reclaimed_bytes: u64,
    last_gave_back: u64,
    last_event: String,
}

/// In-memory cache for the storage & pruning monitoring (Phase 14.7, v3.2.0 incremental index).
struct StorageMon {
    /// One sample per minute of (unix time, blocks.z0 logical, df avail KB, allocated, height), 6 h kept.
    samples: Mutex<VecDeque<GrowthSample>>,
    /// Incremental blocks.z0 record index: (tried, index). Tried=false => the background worker
    /// has not finished its first walk yet (scan Pending). tried && None => unreadable (Unavailable).
    scan: Mutex<(bool, Option<StoreIndex>)>,
    /// Hole-punch capability probe cache (tri-state, F077).
    punch: Mutex<PunchProbe>,
    /// Whether the soak.jsonl seeding was attempted.
    seeded: Mutex<bool>,
    /// Forecast observation state (persisted in run/storage.observe.json).
    observe: Mutex<ObserveState>,
    /// Whether the observe state was loaded from disk.
    observe_loaded: Mutex<bool>,
    /// Set when status() observed a prune log change: asks the scan worker to revalidate ring heads.
    ring_revalidate: Mutex<bool>,
    /// Set by the scan worker when blocks.z0 was replaced or shrank (resets the fill marker).
    store_reset: Mutex<bool>,
}

impl Default for StorageMon {
    fn default() -> Self {
        StorageMon {
            samples: Mutex::new(VecDeque::new()),
            scan: Mutex::new((false, None)),
            punch: Mutex::new(PunchProbe::default()),
            seeded: Mutex::new(false),
            observe: Mutex::new(ObserveState::default()),
            observe_loaded: Mutex::new(false),
            ring_revalidate: Mutex::new(false),
            store_reset: Mutex::new(false),
        }
    }
}

fn read_token(root: &Path) -> String {
    fs::read_to_string(root.join("data/rpc-token")).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// Load `<root>/run/dashboard-token`, or create it:
///  - an existing valid token file (plain hex, 32..128 chars) is preserved exactly, so tokens
///    survive every restart and app update;
///  - a fresh installation (or a missing/corrupt file) gets a new 256-bit token from
///    /dev/urandom, written atomically with mode 0600.
/// The token is never printed or logged.
fn load_or_make_dash_token(root: &Path) -> String {
    let p = root.join("run/dashboard-token");
    if let Ok(s) = fs::read_to_string(&p) {
        let t = s.trim().to_string();
        if valid_dash_token(&t) {
            // make sure an older file is not group/world readable
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o600));
            }
            return t;
        }
    }
    let t = fresh_dash_token();
    if let Err(e) = write_token_file(root, &t) {
        eprintln!("z0-dashboard: could not persist the new dashboard token: {e}");
    }
    t
}

/// Hash a session id for storage/lookup: the map key and the persisted file only ever hold
/// SHA-256(session id), never the cookie value itself.
fn session_key(sid: &str) -> String {
    sha256::sha256_hex(sid.as_bytes())
}

fn prune_sessions(map: &mut HashMap<String, (u64, u64)>, nowu: u64) {
    map.retain(|_, v| nowu.saturating_sub(v.1) < SESSION_IDLE_SECS && nowu.saturating_sub(v.0) < SESSION_ABS_SECS);
}

/// Load browser sessions saved by a previous dashboard process (same base dir). The file holds
/// `{"sessions":[{"h":"<sha256(sid)>","c":created,"s":last_seen"}]}` with mode 0600.
fn sessions_load(root: &Path) -> HashMap<String, (u64, u64)> {
    let mut out: HashMap<String, (u64, u64)> = HashMap::new();
    let Ok(raw) = fs::read_to_string(root.join("run/dashboard-sessions.json")) else { return out };
    let Ok(j) = parse_json(&raw) else { return out };
    let Some(J::Arr(items)) = j.get("sessions") else { return out };
    for it in items {
        let h = it.get("h").and_then(|v| v.s()).unwrap_or("");
        let c = it.get("c").and_then(|v| v.f()).unwrap_or(0.0) as u64;
        let s = it.get("s").and_then(|v| v.f()).unwrap_or(0.0) as u64;
        if h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()) && c > 0 && s >= c {
            out.insert(h.to_ascii_lowercase(), (c, s));
        }
    }
    prune_sessions(&mut out, now_unix());
    out
}

/// Persist the session map (hashes only) atomically with mode 0600.
fn sessions_save(root: &Path, map: &HashMap<String, (u64, u64)>) -> bool {
    let items: Vec<J> = map.iter().map(|(h, (c, s))| J::Obj(vec![("h".into(), J::Str(h.clone())), ("c".into(), J::Num(*c as f64)), ("s".into(), J::Num(*s as f64))])).collect();
    let body = J::Obj(vec![("sessions".into(), J::Arr(items))]).to_json();
    let run = root.join("run");
    let _ = fs::create_dir_all(&run);
    let tmp = run.join("dashboard-sessions.tmp");
    let _ = fs::remove_file(&tmp);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let ok = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp).and_then(|mut f| f.write_all(body.as_bytes())).is_ok();
        if !ok {
            return false;
        }
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        if fs::write(&tmp, &body).is_err() {
            return false;
        }
    }
    fs::rename(&tmp, run.join("dashboard-sessions.json")).is_ok()
}

/// Remember the current session map if it has not been written in the last 60 s (the login,
/// logout and regenerate paths always save immediately).
fn sessions_maybe_save(b: &Base, nowu: u64) {
    let mut last = b.sessions_saved.lock().unwrap_or_else(|e| e.into_inner());
    if nowu.saturating_sub(*last) < 60 {
        return;
    }
    *last = nowu;
    let snapshot = b.sessions.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let _ = sessions_save(&b.root, &snapshot);
}

/// Rotate the device dashboard token: a fresh 256-bit token is written atomically, the old
/// token stops being accepted, and every existing browser session is dropped. Returns the new
/// session id created for the caller so it stays signed in.
fn regenerate_dash_token(b: &Base) -> Result<String, String> {
    let newtok = fresh_dash_token();
    write_token_file(&b.root, &newtok)?;
    *b.dash_token.lock().unwrap_or_else(|e| e.into_inner()) = newtok;
    let mut s = b.sessions.lock().unwrap_or_else(|e| e.into_inner());
    s.clear();
    let sid = rand_hex(SESSION_ID_BYTES);
    let nowu = now_unix();
    s.insert(session_key(&sid), (nowu, nowu));
    *b.sessions_saved.lock().unwrap_or_else(|e| e.into_inner()) = nowu;
    let _ = sessions_save(&b.root, &s);
    Ok(sid)
}

/// Current device token (copy).
fn cur_dash_token(b: &Base) -> String {
    b.dash_token.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// F091: current credential values that must never appear in log text returned by the API: the
/// device dashboard token, the per-process CSRF token and the node-RPC / wallet-RPC bearer
/// tokens. Only token-shaped values (>= 16 characters of token alphabet) are returned.
fn log_secrets(b: &Base) -> Vec<String> {
    let mut v = vec![cur_dash_token(b), b.csrf.clone()];
    for p in ["data/rpc-token", "run/wallet-rpc-token"] {
        if let Ok(t) = fs::read_to_string(b.root.join(p)) {
            let t = t.trim();
            if !t.is_empty() {
                v.push(t.to_string());
            }
        }
    }
    v.retain(|s| s.len() >= 16 && s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'~' | b'+' | b'/' | b'=' | b'-')));
    v
}

/// F091/G8: redact the log-derived string fields of the wallet summary embedded in /api/status:
/// `busy_progress` (tail of a running job's output) and `last_error` (a wallet-rpc / wallet-daemon
/// log excerpt or z0-voter stderr excerpt). Other fields are left untouched.
fn redact_wallet_status_fields(j: &mut J, secrets: &[String]) {
    if let J::Obj(v) = j {
        for (k, val) in v.iter_mut() {
            if (k == "busy_progress" || k == "last_error") && matches!(val, J::Str(_)) {
                if let J::Str(s) = val {
                    *s = insights::redact_log(s, secrets);
                }
            }
            // v3.2.0: the daemon progress last_message is a daemon-log line (display only) and
            // is redacted at the same API boundary.
            if k == "daemon_progress" {
                if let J::Obj(dp) = val {
                    for (dk, dv) in dp.iter_mut() {
                        if dk == "last_message" {
                            if let J::Str(s) = dv {
                                *s = insights::redact_log(s, secrets);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// F026: a prune-related z0d.log line that reports a failure.
fn prune_line_is_error(l: &str) -> bool {
    l.contains("z0d: proof pruning") || l.contains("but the file system released no space")
}
/// F026: a prune-related z0d.log line that reports a successful prune pass or reclaim. Only
/// lines from proof pruning count: `dropped the proofs of N stored blocks (... MiB reclaimed)`
/// and `z0d: gave back ...`. WP2 C3 review: the startup statements fill line
/// (`z0d: statements index: N blocks added`) is emitted by the startup fill thread, not by
/// proof pruning, and must never clear a standing prune error after a restart.
fn prune_line_is_success(l: &str) -> bool {
    (l.contains("dropped the proofs of") && l.contains("MiB reclaimed"))
        || l.contains("z0d: gave back ")
}

/// F091/G8: select the last prune event / prune error line (and the event count) from the
/// REDACTED z0d.log tail — never from the raw file — so `last_prune_event`, `last_prune_error`
/// and the `storage_saver.detail` derived from it never carry raw credential text.
/// F026: the LATEST prune-related line decides: an error line sets `last_prune_error`, a later
/// success line (proofs dropped and reclaimed, bytes given back) clears it. Startup statements
/// fill lines are neutral (neither error nor success).
fn prune_log_summary(redacted_z0d_tail: &str) -> (String, String, usize) {
    let prune_events: Vec<&str> = redacted_z0d_tail.lines().filter(|l| l.contains("dropped the proofs of") || l.contains("proof pruning")).collect();
    let last_prune_event = prune_events.last().map(|s| s.trim().to_string()).unwrap_or_default();
    let mut last_err = "";
    for l in redacted_z0d_tail.lines() {
        if prune_line_is_error(l) {
            last_err = l.trim();
        } else if prune_line_is_success(l) {
            last_err = "";
        }
    }
    (last_prune_event, last_err.to_string(), prune_events.len())
}

/// App-lock setting (Settings → Access & security; read by the Android DashboardActivity):
/// run/app-lock.json = {"lock_on_screen_off": true}. Default: enabled.
fn app_lock_load(root: &Path) -> J {
    let lock = fs::read_to_string(root.join("run/app-lock.json"))
        .ok()
        .and_then(|s| parse_json(&s).ok())
        .and_then(|j| j.get("lock_on_screen_off").and_then(|v| v.b()))
        .unwrap_or(true);
    J::Obj(vec![("lock_on_screen_off".into(), J::Bool(lock))])
}

fn app_lock_save(root: &Path, body: &str) -> Result<String, String> {
    let j = parse_json(body).map_err(|_| "invalid JSON".to_string())?;
    let lock = j.get("lock_on_screen_off").and_then(|v| v.b()).ok_or("lock_on_screen_off must be true or false")?;
    let out = J::Obj(vec![("lock_on_screen_off".into(), J::Bool(lock))]).to_json();
    let run = root.join("run");
    let _ = fs::create_dir_all(&run);
    let tmp = run.join("app-lock.json.tmp");
    fs::write(&tmp, &out).map_err(|e| e.to_string())?;
    fs::rename(&tmp, run.join("app-lock.json")).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Gabara app update source: a GitHub repository (https://github.com/OWNER/REPO or OWNER/REPO),
/// stored in run/app-update-source.txt. When the file does not exist the default project
/// repository is used; an existing but empty file means the user cleared the source
/// ("Update source not configured").
const APP_UPDATE_SOURCE_FILE: &str = "run/app-update-source.txt";
const DEFAULT_APP_UPDATE_SOURCE: &str = "gabara88/gabara-z0-android";

fn normalize_update_repo(raw: &str) -> Option<String> {
    let s = raw.trim().trim_end_matches('/');
    let s = s.strip_prefix("https://github.com/").or_else(|| s.strip_prefix("http://github.com/")).or_else(|| s.strip_prefix("github.com/")).unwrap_or(s);
    let s = s.strip_suffix(".git").unwrap_or(s);
    let mut parts = s.split('/');
    let owner = parts.next()?;
    let repo = parts.next()?;
    let rest: Vec<&str> = parts.collect();
    // Accept the bare repository and its releases pages (…/releases, …/releases/latest, …/releases/tag/<tag>).
    let rest_ok = rest.is_empty()
        || rest == ["releases"]
        || rest == ["releases", "latest"]
        || (rest.len() >= 3 && rest[0] == "releases" && rest[1] == "tag");
    if !rest_ok || owner.is_empty() || repo.is_empty() {
        return None;
    }
    let ok = |x: &str| x.len() <= 100 && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.') && !x.starts_with('.');
    if ok(owner) && ok(repo) {
        Some(format!("{owner}/{repo}"))
    } else {
        None
    }
}

fn app_update_source(root: &Path) -> String {
    // Missing file = default project repository; an existing empty (cleared) or invalid file = none.
    match fs::read_to_string(root.join(APP_UPDATE_SOURCE_FILE)) {
        Ok(s) => normalize_update_repo(&s).unwrap_or_default(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => DEFAULT_APP_UPDATE_SOURCE.to_string(),
        Err(_) => String::new(),
    }
}

fn app_update_auto(root: &Path) -> bool {
    // default on; run/app-update-auto = "0" turns the periodic check off
    fs::read_to_string(root.join("run/app-update-auto")).map(|s| s.trim() != "0").unwrap_or(true)
}

/// Current Gabara app-update state for Settings → Updates and Node → Updates.
/// WP4 F145: a report whose `source` differs from the current update source (or a report while
/// no source is configured) is stale and treated as "not checked yet" — an in-flight check for
/// the previous source can no longer be shown against the new one.
/// WP4 F144: `install` is the outcome written by Android's UpdateInstallReceiver
/// (run/app-update-install.json: status, status_name, message, ok, at) or null.
fn app_update_state(root: &Path) -> String {
    let source = app_update_source(root);
    let mut report = json_or_null(fs::read_to_string(root.join("run/app-updates.json")).ok());
    if !matches!(report, J::Null) {
        let rep_source = report.get("source").and_then(|v| v.s()).unwrap_or("");
        if source.is_empty() || rep_source != source {
            report = J::Null;
        }
    }
    let install = json_or_null(fs::read_to_string(root.join("run/app-update-install.json")).ok());
    J::Obj(vec![
        ("configured".into(), J::Bool(!source.is_empty())),
        ("source".into(), if source.is_empty() { J::Null } else { J::Str(source) }),
        ("auto".into(), J::Bool(app_update_auto(root))),
        ("report".into(), report),
        ("install".into(), install),
    ])
    .to_json()
}

fn app_update_save_source(root: &Path, body: &str) -> Result<String, String> {
    let j = parse_json(body).map_err(|_| "invalid JSON".to_string())?;
    let raw = j.get("source").and_then(|v| v.s()).unwrap_or("").trim().to_string();
    let run = root.join("run");
    let _ = fs::create_dir_all(&run);
    if raw.is_empty() {
        // Clearing writes an empty file (instead of removing it) so the default repository does
        // not come back: the empty file means "Update source not configured".
        let tmp = run.join("app-update-source.tmp");
        fs::write(&tmp, "").map_err(|e| e.to_string())?;
        fs::rename(&tmp, root.join(APP_UPDATE_SOURCE_FILE)).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(root.join("run/app-updates.json"));
        return Ok(app_update_state(root));
    }
    let repo = normalize_update_repo(&raw).ok_or("use a GitHub repository URL like https://github.com/OWNER/REPO")?;
    let tmp = run.join("app-update-source.tmp");
    fs::write(&tmp, format!("{repo}\n")).map_err(|e| e.to_string())?;
    fs::rename(&tmp, root.join(APP_UPDATE_SOURCE_FILE)).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(root.join("run/app-updates.json"));
    Ok(app_update_state(root))
}

fn app_update_set_auto(root: &Path, body: &str) -> Result<String, String> {
    let j = parse_json(body).map_err(|_| "invalid JSON".to_string())?;
    let auto = j.get("auto").and_then(|v| v.b()).ok_or("auto must be true or false")?;
    let run = root.join("run");
    let _ = fs::create_dir_all(&run);
    let tmp = run.join("app-update-auto.tmp");
    fs::write(&tmp, if auto { "1\n" } else { "0\n" }).map_err(|e| e.to_string())?;
    fs::rename(&tmp, run.join("app-update-auto")).map_err(|e| e.to_string())?;
    Ok(app_update_state(root))
}

/// Run `bin/z0-updater --app` synchronously (up to ~25 s) and return the refreshed state.
fn app_update_check(root: &Path) -> Result<String, String> {
    let source = app_update_source(root);
    if source.is_empty() {
        return Ok(app_update_state(root));
    }
    // WP4 F144: a new update check clears the previous install outcome banner.
    let _ = fs::remove_file(root.join("run/app-update-install.json"));
    let bin = root.join("bin").join(if cfg!(windows) { "z0-updater.exe" } else { "z0-updater" });
    if !bin.is_file() {
        return Err("the bundled updater binary (bin/z0-updater) is missing".into());
    }
    let out = root.join("run/app-updates.json");
    let mut child = std::process::Command::new(&bin)
        .arg("--app")
        .arg("--out")
        .arg(&out)
        .arg("--source-file")
        .arg(root.join(APP_UPDATE_SOURCE_FILE))
        .arg("--version-file")
        .arg(root.join("run/app-version"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("could not start the updater: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(120)),
            Ok(None) => {
                let _ = child.kill();
                return Err("the update check timed out".into());
            }
            Err(e) => return Err(format!("update check failed: {e}")),
        }
    }
    Ok(app_update_state(root))
}

fn json_or_null(o: Option<String>) -> J {
    o.and_then(|s| parse_json(&s).ok()).unwrap_or(J::Null)
}

// ---------------------------------------------------------------------------------------------
// Storage & pruning monitoring (Phase 14.7) — read-only; separate from production deployment
// ---------------------------------------------------------------------------------------------

const BLOCKS_MAGIC: &[u8; 16] = b"Z0-BLOCKS-v2\n\0\0\0";
/// z0 3.0.0 default: proofs of the last day (2,880 blocks of 30 s; `prune::MIN_DEPTH`).
const DEFAULT_PRUNE_DEPTH: u64 = 2_880;
/// z0 3.0.2 compiled assume-valid checkpoint (blocks 1..=56,400; 53,000 in z0 3.0.1; 46,500 in
/// z0 3.0.0), bundled
/// in native/z0/crates/z0-node/checkpoints/main.bin; the unit test ties the two together.
const MAIN_COMPILED_CHECKPOINT: u64 = 56_400;
/// The running core version string that matches the bundled z0 3.0.2 core (getinfo `version` /
/// run/core-version: "3.0.2 (g634501b)"). The compiled checkpoint height is only claimed when
/// the running core reports exactly this version; a different core leaves it unknown.
const BUNDLED_CORE_VERSION: &str = "3.0.2 (g634501b)";

/// Prune-eligible height shown by the dashboard (F050/F060): None for archive mode or before
/// the first block; otherwise tip - depth, capped at the compiled assume-valid checkpoint for
/// the legacy checkpoint-only rule (z0d's `prune::bounds` checkpoint-only cap).
fn eligible_height_for(tip_h: u64, archive: bool, checkpoint_only: bool, depth: Option<u64>) -> Option<u64> {
    if archive || tip_h == 0 {
        return None;
    }
    let d = depth.unwrap_or(DEFAULT_PRUNE_DEPTH);
    Some(if checkpoint_only { tip_h.saturating_sub(d).min(MAIN_COMPILED_CHECKPOINT) } else { tip_h.saturating_sub(d) })
}
/// z0 2.2.0 stock profile, kept for existing installs: two weeks of proofs (40,320 blocks),
/// pruned only below the assume-valid checkpoint (`prune_without_finality: false`).
const LEGACY_STOCK_DEPTH: u64 = 40_320;
/// One-day storage profile (upstream z0 3.0.0 default plus the 256 MiB statements cache).
const ONE_DAY_DEPTH: u64 = 2_880;
const REORG_HORIZON_DASH: u64 = 20_160; // z0-node votes::REORG_HORIZON (undo data horizon)

/// Heights closer than this to the scanned tip are the "recent" window used by the growth model
/// (2,880 blocks = one day of 30 s blocks).
const RECENT_BLOCKS: u64 = 2_880;
/// Kind + header (181) + seal length (4): the fixed prefix of every record payload.
const RECORD_HEAD: u64 = 1 + 181 + 4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct StoreScan {
    records: u64,
    whole: u64,
    digest: u64,
    max_digest_height: u64,
    min_whole_height: u64,
    truncated: bool,
    /// Sum of the on-disk length of every whole (kind 1) record (`8 + len + 64`).
    whole_bytes: u64,
    /// Sum of the digest-form payload length of every digest (kind 2) record:
    /// `8 + RECORD_HEAD + seal + 8 + body_len + 64` (excludes the unused hole of a rewritten record).
    digest_actual_bytes: u64,
    /// Sum of the seal bytes of every digest record (for the statements-size estimate).
    digest_seal_bytes: u64,
    /// Whole records whose height is within the last RECENT_BLOCKS heights of the tip.
    recent_whole_count: u64,
    recent_whole_bytes: u64,
    /// Digest records in the same recent window, their actual bytes and their seal bytes.
    recent_digest_count: u64,
    recent_digest_bytes: u64,
    recent_digest_seal_bytes: u64,
}

fn read_at_exact<R: Read + Seek>(f: &mut R, at: u64, buf: &mut [u8]) -> bool {
    f.seek(std::io::SeekFrom::Start(at)).is_ok() && f.read_exact(buf).is_ok()
}

/// Walk the record headers of a blocks.z0 store (reading only the fixed head of each record and,
/// for digest records, the 8-byte body length): the file is a 16-byte magic followed by records
/// `len u64 BE | payload (kind u8 = 1 whole / 2 digest, header 181 B with the height u64 LE at
/// header offset 69) | check 64 B`. Stops at the first record that does not fit or decode;
/// `truncated` is true when the walk did not reach the end. Besides counting records it sums the
/// whole-record sizes and the actual digest-form sizes and keeps the last RECENT_BLOCKS heights
/// for the original-vs-optimised growth estimate.
fn scan_store_bytes<R: Read + Seek>(f: &mut R, file_len: u64) -> StoreScan {
    let mut out = StoreScan { min_whole_height: u64::MAX, truncated: true, ..Default::default() };
    let mut magic = [0u8; 16];
    if f.read_exact(&mut magic).is_err() || &magic != BLOCKS_MAGIC {
        return out;
    }
    let mut at: u64 = 16;
    let mut head = [0u8; RECORD_HEAD as usize];
    // (height, actual record bytes, seal bytes, is_whole) for the recent-window aggregation.
    let mut recs: Vec<(u64, u64, u64, bool)> = Vec::new();
    let mut max_height: u64 = 0;
    let mut complete = true;
    while at + 8 <= file_len {
        let mut lb = [0u8; 8];
        if !read_at_exact(f, at, &mut lb) {
            complete = false;
            break;
        }
        let len = u64::from_be_bytes(lb);
        if len < RECORD_HEAD || len > (2u64 << 30) || at.saturating_add(8 + len + 64) > file_len {
            complete = false;
            break;
        }
        if !read_at_exact(f, at + 8, &mut head) {
            complete = false;
            break;
        }
        let kind = head[0];
        let height = u64::from_le_bytes(head[70..78].try_into().unwrap_or([0u8; 8]));
        let mut actual = 8 + len + 64;
        let mut seal_len = 0u64;
        match kind {
            1 => {}
            2 => {
                seal_len = u32::from_be_bytes(head[182..186].try_into().unwrap_or([0; 4])) as u64;
                let mut bb = [0u8; 8];
                if !read_at_exact(f, at + 8 + RECORD_HEAD + seal_len, &mut bb) {
                    complete = false;
                    break;
                }
                let body_len = u64::from_be_bytes(bb);
                let Some(used) = RECORD_HEAD.checked_add(seal_len).and_then(|x| x.checked_add(8)).and_then(|x| x.checked_add(body_len)) else {
                    complete = false;
                    break;
                };
                if used > len {
                    complete = false;
                    break;
                }
                actual = 8 + used + 64;
            }
            _ => {
                complete = false;
                break;
            }
        }
        out.records += 1;
        if kind == 1 {
            out.whole += 1;
            out.whole_bytes += actual;
            if height < out.min_whole_height {
                out.min_whole_height = height;
            }
        } else {
            out.digest += 1;
            out.digest_actual_bytes += actual;
            out.digest_seal_bytes += seal_len;
            if height > out.max_digest_height {
                out.max_digest_height = height;
            }
        }
        if height > max_height {
            max_height = height;
        }
        recs.push((height, actual, seal_len, kind == 1));
        at += 8 + len + 64;
    }
    out.truncated = !complete || at != file_len;
    let recent_from = max_height.saturating_sub(RECENT_BLOCKS - 1);
    for (height, actual, seal, whole) in recs {
        if height == 0 || height < recent_from {
            continue;
        }
        if whole {
            out.recent_whole_count += 1;
            out.recent_whole_bytes += actual;
        } else {
            out.recent_digest_count += 1;
            out.recent_digest_bytes += actual;
            out.recent_digest_seal_bytes += seal;
        }
    }
    out
}

fn scan_store(path: &Path) -> Option<StoreScan> {
    let mut f = fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    Some(scan_store_bytes(&mut f, len))
}

// ---------------------------------------------------------------------------------------------
// v3.2.0 incremental blocks.z0 store index (background worker; status() never walks the store)
// ---------------------------------------------------------------------------------------------

/// Incremental record index of blocks.z0. Append-only growth continues from `file_len`; prune
/// passes rewrite records in place (whole -> digest, slot length unchanged), so the first whole
/// record is re-checked on every refresh and advanced past rewritten records, and recent-ring
/// heads are revalidated when a rewrite or a prune-log change is observed. Any inconsistency
/// (file shrank, inode changed, first record signature changed, a record no longer decodes)
/// falls back to one full walk. `torn` remembers a partial trailing record so a store that stays
/// cut mid-record is reported as truncated while a live append is simply picked up next time.
#[derive(Clone, Debug, Default)]
struct StoreIndex {
    scan_at: u64,
    /// Bytes covered by the index (the next record offset).
    file_len: u64,
    records: u64,
    whole: u64,
    digest: u64,
    max_digest_height: u64,
    /// Offset of the lowest full-proof record (0 = none).
    first_whole_offset: u64,
    /// Height of the lowest full-proof record (u64::MAX = none).
    first_whole_height: u64,
    whole_bytes: u64,
    digest_actual_bytes: u64,
    digest_seal_bytes: u64,
    max_height: u64,
    /// Recent window: (height, actual bytes, seal bytes, is_whole, offset).
    ring: VecDeque<(u64, u64, u64, bool, u64)>,
    truncated: bool,
    torn: Option<(u64, u64)>,
    file_id: Option<(u64, u64)>,
    /// First record signature (length, height) at offset 16: detects a replaced/restored store.
    /// The record KIND is deliberately excluded: pruning legitimately rewrites whole -> digest.
    first_sig: Option<(u64, u64)>,
}

impl StoreIndex {
    fn to_scan(&self) -> StoreScan {
        let mut out = StoreScan {
            records: self.records,
            whole: self.whole,
            digest: self.digest,
            max_digest_height: self.max_digest_height,
            min_whole_height: if self.first_whole_offset == 0 { u64::MAX } else { self.first_whole_height },
            truncated: self.truncated,
            whole_bytes: self.whole_bytes,
            digest_actual_bytes: self.digest_actual_bytes,
            digest_seal_bytes: self.digest_seal_bytes,
            ..Default::default()
        };
        for &(_, actual, seal, whole, _) in &self.ring {
            if whole {
                out.recent_whole_count += 1;
                out.recent_whole_bytes += actual;
            } else {
                out.recent_digest_count += 1;
                out.recent_digest_bytes += actual;
                out.recent_digest_seal_bytes += seal;
            }
        }
        out
    }
}

struct Rec {
    kind: u8,
    height: u64,
    len: u64,
    actual: u64,
    seal: u64,
    next: u64,
}

enum RecDecode {
    Ok(Rec),
    /// The record extends past the bytes present (live append or a cut tail).
    Torn,
    /// Not a decodable record (wrong length, unknown kind, bad digest body).
    Bad,
}

/// Decode one record header at `at` within `file_len` bytes (reads only the fixed head and,
/// for digest records, the body length — the same layout as scan_store_bytes).
fn decode_record<R: Read + Seek>(f: &mut R, at: u64, file_len: u64) -> RecDecode {
    if at + 8 > file_len {
        return RecDecode::Torn;
    }
    let mut lb = [0u8; 8];
    if !read_at_exact(f, at, &mut lb) {
        return RecDecode::Torn;
    }
    let len = u64::from_be_bytes(lb);
    if len < RECORD_HEAD || len > (2u64 << 30) {
        return RecDecode::Bad;
    }
    let total = match 8u64.checked_add(len).and_then(|x| x.checked_add(64)) {
        Some(t) => t,
        None => return RecDecode::Bad,
    };
    let next = match at.checked_add(total) {
        Some(n) => n,
        None => return RecDecode::Bad,
    };
    if next > file_len {
        return RecDecode::Torn;
    }
    let mut head = [0u8; RECORD_HEAD as usize];
    if !read_at_exact(f, at + 8, &mut head) {
        return RecDecode::Bad;
    }
    let kind = head[0];
    let height = u64::from_le_bytes(head[70..78].try_into().unwrap_or([0u8; 8]));
    match kind {
        1 => RecDecode::Ok(Rec { kind, height, len, actual: total, seal: 0, next }),
        2 => {
            let seal = u32::from_be_bytes(head[182..186].try_into().unwrap_or([0; 4])) as u64;
            let body_at = match at.checked_add(8 + RECORD_HEAD).and_then(|x| x.checked_add(seal)) {
                Some(b) => b,
                None => return RecDecode::Bad,
            };
            let mut bb = [0u8; 8];
            if body_at + 8 > at + 8 + len || !read_at_exact(f, body_at, &mut bb) {
                return RecDecode::Bad;
            }
            let body_len = u64::from_be_bytes(bb);
            let used = match RECORD_HEAD.checked_add(seal).and_then(|x| x.checked_add(8)).and_then(|x| x.checked_add(body_len)) {
                Some(u) if u <= len => u,
                _ => return RecDecode::Bad,
            };
            RecDecode::Ok(Rec { kind, height, len, actual: 8 + used + 64, seal, next })
        }
        _ => RecDecode::Bad,
    }
}

fn record_sig<R: Read + Seek>(f: &mut R, at: u64, file_len: u64) -> Option<(u64, u64)> {
    if at + 8 + RECORD_HEAD > file_len {
        return None;
    }
    let mut lb = [0u8; 8];
    let mut head = [0u8; RECORD_HEAD as usize];
    if !read_at_exact(f, at, &mut lb) || !read_at_exact(f, at + 8, &mut head) {
        return None;
    }
    let len = u64::from_be_bytes(lb);
    let height = u64::from_le_bytes(head[70..78].try_into().unwrap_or([0u8; 8]));
    Some((len, height))
}

fn file_identity(md: &fs::Metadata) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some((md.dev(), md.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = md;
        None
    }
}

fn index_apply(idx: &mut StoreIndex, r: &Rec, at: u64) {
    idx.records += 1;
    let whole = r.kind == 1;
    if whole {
        idx.whole += 1;
        idx.whole_bytes += r.actual;
        if idx.first_whole_offset == 0 {
            idx.first_whole_offset = at;
            idx.first_whole_height = r.height;
        }
    } else {
        idx.digest += 1;
        idx.digest_actual_bytes += r.actual;
        idx.digest_seal_bytes += r.seal;
        if r.height > idx.max_digest_height {
            idx.max_digest_height = r.height;
        }
    }
    if r.height > idx.max_height {
        idx.max_height = r.height;
    }
    let recent_from = idx.max_height.saturating_sub(RECENT_BLOCKS - 1);
    if r.height != 0 && r.height >= recent_from {
        idx.ring.push_back((r.height, r.actual, r.seal, whole, at));
    }
    while let Some(front) = idx.ring.front() {
        if front.0 < recent_from {
            idx.ring.pop_front();
        } else {
            break;
        }
    }
}

fn store_index_full<R: Read + Seek>(f: &mut R, file_len: u64, scan_at: u64) -> StoreIndex {
    let mut idx = StoreIndex { scan_at, truncated: true, first_whole_height: u64::MAX, ..Default::default() };
    // Always read the magic from the start: a full rebuild after an incremental probe shares the handle.
    if f.seek(std::io::SeekFrom::Start(0)).is_err() {
        return idx;
    }
    let mut magic = [0u8; 16];
    if f.read_exact(&mut magic).is_err() || &magic != BLOCKS_MAGIC {
        return idx;
    }
    idx.first_sig = record_sig(f, 16, file_len);
    let mut at: u64 = 16;
    let mut truncated = false;
    loop {
        if at >= file_len {
            break;
        }
        if at + 8 > file_len {
            idx.torn = Some((at, file_len));
            break;
        }
        match decode_record(f, at, file_len) {
            RecDecode::Ok(r) => {
                let next = r.next;
                index_apply(&mut idx, &r, at);
                at = next;
            }
            RecDecode::Torn => {
                idx.torn = Some((at, file_len));
                break;
            }
            RecDecode::Bad => {
                truncated = true;
                break;
            }
        }
    }
    idx.file_len = at;
    idx.truncated = truncated;
    idx
}

/// Update the store index from the previous one (None = first walk). Returns (index, reset):
/// reset is true when the store was replaced or shrank (a full rebuild happened after a previous
/// index existed), which clears the persisted fill-complete marker.
fn store_index_update(prev: Option<&StoreIndex>, path: &Path, now: u64, reval_ring: bool) -> (Option<StoreIndex>, bool) {
    let mut f = match fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return (None, false),
    };
    let md = match f.metadata() {
        Ok(m) => m,
        Err(_) => return (None, false),
    };
    let len = md.len();
    let fid = file_identity(&md);
    let Some(prev) = prev else {
        return (Some(store_index_full(&mut f, len, now)), false);
    };
    let mut need_full = false;
    let mut magic = [0u8; 16];
    if f.read_exact(&mut magic).is_err() || &magic != BLOCKS_MAGIC {
        return (Some(StoreIndex { scan_at: now, truncated: true, first_whole_height: u64::MAX, ..Default::default() }), false);
    }
    if len < prev.file_len {
        need_full = true;
    }
    if prev.file_id.is_some() && fid.is_some() && prev.file_id != fid {
        need_full = true;
    }
    let sig = record_sig(&mut f, 16, len);
    if prev.first_sig.is_some() && sig.is_some() && prev.first_sig != sig {
        need_full = true;
    }
    if need_full {
        let mut full = store_index_full(&mut f, len, now);
        full.file_id = fid;
        return (Some(full), true);
    }
    let mut idx = prev.clone();
    idx.scan_at = now;
    idx.file_id = fid;
    let covered_end = prev.file_len.min(len);
    // 1. advance the first whole record past in-place rewrites (whole -> digest, same slot)
    let mut converted: u64 = 0;
    if idx.first_whole_offset != 0 {
        loop {
            let off = idx.first_whole_offset;
            if off + 8 + RECORD_HEAD > covered_end {
                idx.first_whole_offset = 0;
                idx.first_whole_height = u64::MAX;
                break;
            }
            match decode_record(&mut f, off, covered_end) {
                RecDecode::Ok(r) => {
                    if r.kind == 1 {
                        idx.first_whole_height = r.height;
                        break;
                    }
                    let old_total = 8 + r.len + 64;
                    idx.whole = idx.whole.saturating_sub(1);
                    idx.digest += 1;
                    idx.whole_bytes = idx.whole_bytes.saturating_sub(old_total);
                    idx.digest_actual_bytes += r.actual;
                    idx.digest_seal_bytes += r.seal;
                    if r.height > idx.max_digest_height {
                        idx.max_digest_height = r.height;
                    }
                    for e in idx.ring.iter_mut() {
                        if e.4 == off && e.3 {
                            e.1 = r.actual;
                            e.2 = r.seal;
                            e.3 = false;
                        }
                    }
                    converted += 1;
                    let next = off + old_total;
                    if next + 8 + RECORD_HEAD > covered_end && next < covered_end {
                        idx.first_whole_offset = 0;
                        idx.first_whole_height = u64::MAX;
                        break;
                    }
                    if next >= covered_end {
                        idx.first_whole_offset = 0;
                        idx.first_whole_height = u64::MAX;
                        break;
                    }
                    idx.first_whole_offset = next;
                }
                _ => {
                    need_full = true;
                    break;
                }
            }
        }
    }
    if need_full {
        let mut full = store_index_full(&mut f, len, now);
        full.file_id = fid;
        return (Some(full), true);
    }
    // 2. revalidate whole ring entries after a rewrite or a prune log change
    if converted > 0 || reval_ring {
        let mut ring = std::mem::take(&mut idx.ring);
        let mut bad = false;
        for e in ring.iter_mut() {
            if !e.3 {
                continue;
            }
            match decode_record(&mut f, e.4, covered_end) {
                RecDecode::Ok(r) if r.kind == 1 => {}
                RecDecode::Ok(r) if r.kind == 2 => {
                    let old_total = 8 + r.len + 64;
                    idx.whole = idx.whole.saturating_sub(1);
                    idx.digest += 1;
                    idx.whole_bytes = idx.whole_bytes.saturating_sub(old_total);
                    idx.digest_actual_bytes += r.actual;
                    idx.digest_seal_bytes += r.seal;
                    if r.height > idx.max_digest_height {
                        idx.max_digest_height = r.height;
                    }
                    e.1 = r.actual;
                    e.2 = r.seal;
                    e.3 = false;
                }
                _ => {
                    bad = true;
                    break;
                }
            }
        }
        idx.ring = ring;
        if bad {
            let mut full = store_index_full(&mut f, len, now);
            full.file_id = fid;
            return (Some(full), true);
        }
    }
    // 3. append records added since the cursor
    let mut at = covered_end;
    let mut torn: Option<(u64, u64)> = None;
    let mut truncated = false;
    loop {
        if at >= len {
            break;
        }
        if at + 8 > len {
            torn = Some((at, len));
            break;
        }
        match decode_record(&mut f, at, len) {
            RecDecode::Ok(r) => {
                let next = r.next;
                index_apply(&mut idx, &r, at);
                at = next;
            }
            RecDecode::Torn => {
                torn = Some((at, len));
                break;
            }
            RecDecode::Bad => {
                truncated = true;
                break;
            }
        }
    }
    if let Some((tat, tlen)) = torn {
        if let Some((pat, plen)) = prev.torn {
            if pat == tat && plen == tlen {
                truncated = true;
            }
        }
    }
    idx.torn = torn;
    idx.file_len = at;
    idx.truncated = truncated;
    (Some(idx), false)
}

/// Background scan refresh: one full walk on the first call, then incremental updates.
fn refresh_store_index(b: &Base, now: u64) {
    let chain = b.root.join("data/blocks.z0");
    let reval = {
        let mut g = b.storage.ring_revalidate.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *g)
    };
    let prev = {
        let g = b.storage.scan.lock().unwrap_or_else(|e| e.into_inner());
        if g.0 { g.1.clone() } else { None }
    };
    let (next, reset) = store_index_update(prev.as_ref(), &chain, now, reval);
    {
        let mut g = b.storage.scan.lock().unwrap_or_else(|e| e.into_inner());
        g.0 = true;
        g.1 = next;
    }
    if reset {
        let mut r = b.storage.store_reset.lock().unwrap_or_else(|e| e.into_inner());
        *r = true;
    }
}

/// Load the persisted forecast observation state (`run/storage.observe.json`, dashboard-owned).
fn observe_load(root: &Path) -> ObserveState {
    let mut o = ObserveState::default();
    let j = fs::read_to_string(root.join("run/storage.observe.json")).ok().and_then(|s| parse_json(&s).ok());
    if let Some(j) = j {
        let u = |k: &str| j.get(k).and_then(|v| v.f()).filter(|v| v.is_finite() && *v > 0.0).map(|v| v as u64);
        o.policy_key = j.get("policy_key").and_then(|v| v.s()).unwrap_or("").to_string();
        o.fill_complete_at = u("fill_complete_at");
        o.fill_since = u("fill_since");
        o.last_success_at = u("last_success_at");
        o.last_reclaim_at = u("last_reclaim_at");
        o.reclaim_ever = j.get("reclaim_ever").and_then(|v| v.b()).unwrap_or(false);
        o.last_events = u("last_events").unwrap_or(0);
        o.last_logged_bytes = u("last_logged_bytes").unwrap_or(0);
        o.last_reclaimed_bytes = u("last_reclaimed_bytes").unwrap_or(0);
        o.last_gave_back = u("last_gave_back").unwrap_or(0);
        o.last_event = j.get("last_event").and_then(|v| v.s()).unwrap_or("").to_string();
    }
    if o.fill_since.is_none() {
        if let Ok(t) = fs::read_to_string(root.join("run/storage.fill-since")) {
            o.fill_since = t.trim().parse::<u64>().ok().filter(|v| *v > 0);
        }
    }
    o
}

fn observe_to_json(o: &ObserveState) -> String {
    let on = |v: Option<u64>| v.map(|x| J::Num(x as f64)).unwrap_or(J::Null);
    J::Obj(vec![
        ("v".into(), J::Num(forecast::OBSERVE_VERSION as f64)),
        ("policy_key".into(), J::Str(o.policy_key.clone())),
        ("fill_complete_at".into(), on(o.fill_complete_at)),
        ("fill_since".into(), on(o.fill_since)),
        ("last_success_at".into(), on(o.last_success_at)),
        ("last_reclaim_at".into(), on(o.last_reclaim_at)),
        ("reclaim_ever".into(), J::Bool(o.reclaim_ever)),
        ("last_events".into(), J::Num(o.last_events as f64)),
        ("last_logged_bytes".into(), J::Num(o.last_logged_bytes as f64)),
        ("last_reclaimed_bytes".into(), J::Num(o.last_reclaimed_bytes as f64)),
        ("last_gave_back".into(), J::Num(o.last_gave_back as f64)),
        ("last_event".into(), J::Str(o.last_event.clone())),
    ])
    .to_json()
}

/// Write `path` atomically only when its content differs (no disk churn).
fn write_if_changed_atomic(path: &Path, content: &str) -> bool {
    let same = fs::read_to_string(path).map(|s| s == content).unwrap_or(false);
    if same {
        return false;
    }
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    saver_write_atomic(path, content)
}

/// Forecast scan summary from the cached store index (no I/O).
fn scan_info_of(tried: bool, idx: Option<&StoreIndex>, now: u64) -> forecast::ScanInfo {
    if !tried {
        return forecast::ScanInfo::Pending;
    }
    let Some(i) = idx else {
        return forecast::ScanInfo::Unavailable;
    };
    if i.truncated {
        return forecast::ScanInfo::Truncated;
    }
    let sc = i.to_scan();
    forecast::ScanInfo::Complete(forecast::ScanComplete {
        age_secs: now.saturating_sub(i.scan_at),
        first_whole: (i.first_whole_offset != 0).then_some(i.first_whole_height),
        whole_blocks: i.whole,
        digest_blocks: i.digest,
        max_digest_height: (i.digest > 0).then_some(i.max_digest_height),
        recent_whole_count: sc.recent_whole_count,
        recent_whole_mean_bytes: (sc.recent_whole_count > 0).then(|| sc.recent_whole_bytes as f64 / sc.recent_whole_count as f64),
        recent_digest_count: sc.recent_digest_count,
        recent_digest_mean_bytes: (sc.recent_digest_count > 0).then(|| sc.recent_digest_bytes as f64 / sc.recent_digest_count as f64),
        recent_digest_seal_mean_bytes: (sc.recent_digest_count > 0).then(|| sc.recent_digest_seal_bytes as f64 / sc.recent_digest_count as f64),
        all_digest_mean_bytes: (i.digest > 0).then(|| i.digest_actual_bytes as f64 / i.digest as f64),
        all_digest_seal_mean_bytes: (i.digest > 0).then(|| i.digest_seal_bytes as f64 / i.digest as f64),
    })
}

/// Update the persisted forecast observation state from the current prune counters and return
/// a snapshot. New activity is only attributed when a counter INCREASES (log rotation/truncation
/// never looks like a pass); the timestamps are dashboard observation times, never z0d timing.
/// The fill-complete marker is cleared when the running policy changes, the store was replaced
/// or shrank, or the scan lost first_whole.
#[allow(clippy::too_many_arguments)]
fn observe_update(b: &Base, now: u64, policy_key: &str, scan_ok: bool, events: u64, logged: u64, reclaimed: u64, gave_back: u64, last_event: &str) -> ObserveState {
    let store_reset = {
        let mut g = b.storage.store_reset.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *g)
    };
    let mut ob = b.storage.observe.lock().unwrap_or_else(|e| e.into_inner());
    {
        let mut loaded = b.storage.observe_loaded.lock().unwrap_or_else(|e| e.into_inner());
        if !*loaded {
            *ob = observe_load(&b.root);
            *loaded = true;
        }
    }
    let mut dirty = false;
    if ob.policy_key != policy_key {
        if !ob.policy_key.is_empty() && !policy_key.is_empty() {
            // Running profile changed: the previous fill/reclaim observations do not apply.
            ob.fill_complete_at = None;
            ob.fill_since = None;
            ob.last_reclaim_at = None;
            ob.last_success_at = None;
            ob.reclaim_ever = false;
            let _ = fs::remove_file(b.root.join("run/storage.fill-since"));
            dirty = true;
        }
        ob.policy_key = policy_key.to_string();
        dirty = true;
    }
    if (store_reset || !scan_ok) && (ob.fill_complete_at.is_some() || ob.fill_since.is_some() || ob.reclaim_ever) {
        ob.fill_complete_at = None;
        ob.fill_since = None;
        ob.last_reclaim_at = None;
        ob.reclaim_ever = false;
        let _ = fs::remove_file(b.root.join("run/storage.fill-since"));
        dirty = true;
    }
    let success_line = last_event.contains("dropped the proofs of") && last_event.contains("MiB reclaimed");
    let activity = logged > ob.last_logged_bytes
        || reclaimed > ob.last_reclaimed_bytes
        || gave_back > ob.last_gave_back
        || (events > ob.last_events && success_line);
    if activity {
        ob.last_reclaim_at = Some(now);
        ob.reclaim_ever = true;
        if success_line || logged > ob.last_logged_bytes || gave_back > ob.last_gave_back || reclaimed > ob.last_reclaimed_bytes {
            ob.last_success_at = Some(now);
        }
        dirty = true;
    }
    if ob.last_events != events || ob.last_logged_bytes != logged || ob.last_reclaimed_bytes != reclaimed || ob.last_gave_back != gave_back || ob.last_event != last_event {
        ob.last_events = events;
        ob.last_logged_bytes = logged;
        ob.last_reclaimed_bytes = reclaimed;
        ob.last_gave_back = gave_back;
        ob.last_event = last_event.to_string();
        dirty = true;
    }
    if dirty {
        let _ = write_if_changed_atomic(&b.root.join("run/storage.observe.json"), &observe_to_json(&ob));
    }
    ob.clone()
}

/// (logical size in bytes, allocated bytes on disk). On Unix the allocated size comes from
/// st_blocks (512-byte units), so logical − allocated = bytes released by hole punching.
fn file_sizes(p: &Path) -> (u64, u64) {
    match fs::metadata(p) {
        Ok(m) => {
            let logical = m.len();
            #[cfg(unix)]
            let alloc = {
                use std::os::unix::fs::MetadataExt;
                m.blocks() * 512
            };
            #[cfg(not(unix))]
            let alloc = logical;
            (logical, alloc)
        }
        Err(_) => (0, 0),
    }
}

#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
extern "C" {
    fn fallocate(fd: i32, mode: i32, offset: i64, len: i64) -> i32;
}

/// F077: pure classification of the fallocate result (host-testable). Mirror of z0d's
/// `store::probe_punching`: a definite "unsupported" is only EOPNOTSUPP, ENOSYS or EINVAL
/// (Linux/Android numbers); any other errno, or rc 0 with no blocks released, is not an answer
/// (None) or a definite answer respectively. On success the answer is whether st_blocks fell.
#[cfg_attr(not(any(target_os = "android", all(target_os = "linux", target_env = "gnu"))), allow(dead_code))]
fn classify_punch(rc: i32, errno: i32, before: u64, after: u64) -> Option<bool> {
    const EOPNOTSUPP: i32 = 95;
    const ENOSYS: i32 = 38;
    const EINVAL: i32 = 22;
    if rc != 0 {
        return if matches!(errno, EOPNOTSUPP | ENOSYS | EINVAL) { Some(false) } else { None };
    }
    Some(after < before)
}

/// Probe whether hole punching releases space on the data directory's file system: a 256 KiB
/// temporary file is written, 192 KiB aligned are punched, st_blocks compared, and the probe
/// file removed. Touches no node file. Some(true)/Some(false) are definite answers (supported,
/// or the file system says no); None means the probe itself failed (create/write/sync/stat
/// error or another errno) and says nothing about punching: never cached as an answer.
fn probe_punch(dir: &Path) -> Option<bool> {
    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    {
        use std::os::unix::fs::MetadataExt;
        use std::os::unix::io::AsRawFd;
        let probe = dir.join(format!(".dash-punch-probe-{}", std::process::id()));
        let _ = fs::remove_file(&probe);
        let r = (|| -> Option<bool> {
            let mut f = fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&probe).ok()?;
            f.write_all(&vec![0xA5u8; 256 * 1024]).ok()?;
            f.sync_data().ok()?;
            let before = f.metadata().ok()?.blocks();
            let rc = unsafe { fallocate(f.as_raw_fd(), 0x02 | 0x01, 4096, 192 * 1024) };
            let errno = if rc != 0 { std::io::Error::last_os_error().raw_os_error().unwrap_or(0) } else { 0 };
            let after = f.metadata().ok()?.blocks();
            classify_punch(rc, errno, before, after)
        })();
        let _ = fs::remove_file(&probe);
        r
    }
    #[cfg(not(any(target_os = "android", all(target_os = "linux", target_env = "gnu"))))]
    {
        let _ = dir;
        Some(true)
    }
}

/// F077: cache rule (pure). A definite answer is kept PUNCH_ANSWER_TTL_SECS; None is never stored
/// as an answer, the last known value stays visible and the probe is asked again after
/// PUNCH_RETRY_SECS.
fn punch_cached(c: &mut PunchProbe, now: u64, probe: impl FnOnce() -> Option<bool>) -> Option<bool> {
    if let Some((t, v)) = c.known {
        if now.saturating_sub(t) <= PUNCH_ANSWER_TTL_SECS {
            return Some(v);
        }
    }
    if now < c.next_try {
        return c.known.map(|(_, v)| v);
    }
    match probe() {
        Some(v) => {
            c.known = Some((now, v));
            Some(v)
        }
        None => {
            c.next_try = now + PUNCH_RETRY_SECS;
            c.known.map(|(_, v)| v)
        }
    }
}

/// File system type of `path` from /proc/mounts (longest mount point that is a prefix).
fn fs_type_of(path: &Path) -> String {
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = canon.to_string_lossy().into_owned();
    let mut best: Option<(usize, String)> = None;
    for line in fs::read_to_string("/proc/mounts").unwrap_or_default().lines() {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 3 {
            continue;
        }
        let (mp, fst) = (p[1], p[2]);
        let hit = s == mp || (s.starts_with(mp) && (mp == "/" || s.as_bytes().get(mp.len()) == Some(&b'/')));
        if hit && best.as_ref().map_or(true, |(l, _)| mp.len() > *l) {
            best = Some((mp.len(), fst.to_string()));
        }
    }
    best.map(|(_, t)| t).unwrap_or_default()
}

/// Storage-related options of the running z0d (the Android storage patch's and upstream v3's).
#[derive(Clone, Debug, Default, PartialEq)]
struct NodeArgs {
    prune_depth: Option<u64>,
    archive: bool,
    prune_without_finality: bool,
    prune_checkpoint_only: bool,
    statements_cache_mb: Option<u64>,
}

/// `--prune-depth N`, `--prune-depth=N`, `--archive`, `--prune-without-finality`,
/// `--prune-checkpoint-only`, `--statements-cache-mb N` and `--statements-cache-mb=N` from a
/// command line.
fn parse_node_args(args: &[String]) -> NodeArgs {
    let mut out = NodeArgs::default();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--archive" {
            out.archive = true;
        } else if a == "--prune-without-finality" {
            out.prune_without_finality = true;
        } else if a == "--prune-checkpoint-only" {
            out.prune_checkpoint_only = true;
        } else if a == "--prune-depth" {
            if let Some(v) = args.get(i + 1).and_then(|x| x.parse::<u64>().ok()) {
                out.prune_depth = Some(v);
                i += 1;
            }
        } else if let Some(v) = a.strip_prefix("--prune-depth=") {
            if let Ok(n) = v.parse::<u64>() {
                out.prune_depth = Some(n);
            }
        } else if a == "--statements-cache-mb" {
            if let Some(v) = args.get(i + 1).and_then(|x| x.parse::<u64>().ok()) {
                out.statements_cache_mb = Some(v);
                i += 1;
            }
        } else if let Some(v) = a.strip_prefix("--statements-cache-mb=") {
            if let Ok(n) = v.parse::<u64>() {
                out.statements_cache_mb = Some(n);
            }
        }
        i += 1;
    }
    out
}

/// Effective storage configuration of the running z0d: its /proc/<pid>/cmdline, then
/// `data/z0d.json` (same precedence as z0d itself: a command-line value wins over the file).
/// z0 3.0.0 semantics: every non-archive node prunes (`prune_depth`; default one day = 2,880
/// blocks) past the assume-valid checkpoint; the legacy Gabara key `prune_without_finality:
/// false` keeps the 2.2.0 stock rule (proofs only below the checkpoint, two-week default).
#[derive(Clone, Debug, Default, PartialEq)]
struct PruneConfig {
    /// Configured prune depth; `None` means the default of the mode (2,880 past the checkpoint,
    /// 40,320 with `checkpoint_only`).
    depth: Option<u64>,
    archive: bool,
    /// True when an explicit `--prune-depth`/`prune_depth` was given.
    explicit: bool,
    /// `--prune-without-finality` / `prune_without_finality: true` (v2.2.0 name; the v3 default).
    without_finality: bool,
    /// Proofs only below the compiled assume-valid checkpoint (legacy stock; v2.2.0 default).
    checkpoint_only: bool,
    /// Bounded statements cache limit in MiB; `None` or 0 = stock unbounded index.
    cache_mb: Option<u64>,
}

/// The depth a configuration resolves to (None for archive mode).
fn config_depth(c: &PruneConfig) -> Option<u64> {
    if c.archive {
        None
    } else {
        Some(c.depth.unwrap_or(if c.checkpoint_only { LEGACY_STOCK_DEPTH } else { DEFAULT_PRUNE_DEPTH }))
    }
}

fn prune_config(root: &Path, z0d_pids: &[u32]) -> PruneConfig {
    let mut c = PruneConfig::default();
    if let Some(p) = z0d_pids.first() {
        if let Ok(raw) = fs::read(format!("/proc/{p}/cmdline")) {
            let args: Vec<String> = raw.split(|&b| b == 0).map(|s| String::from_utf8_lossy(s).into_owned()).collect();
            let a = parse_node_args(&args);
            c.depth = a.prune_depth;
            c.archive = a.archive;
            c.without_finality = a.prune_without_finality;
            c.checkpoint_only = a.prune_checkpoint_only;
            c.cache_mb = a.statements_cache_mb;
        }
    }
    if let Ok(j) = parse_json(&fs::read_to_string(root.join("data/z0d.json")).unwrap_or_default()) {
        if matches!(j.get("archive"), Some(J::Bool(true))) {
            c.archive = true;
        }
        match j.get("prune_without_finality") {
            Some(J::Bool(true)) => c.without_finality = true,
            // legacy Gabara key: false = the 2.2.0 stock rule (proofs below the checkpoint only)
            Some(J::Bool(false)) => c.checkpoint_only = true,
            _ => {}
        }
        if c.depth.is_none() {
            if let Some(n) = j.get("prune_depth").and_then(|v| v.f()) {
                c.depth = Some(n as u64);
            }
        }
        if c.cache_mb.is_none() {
            if let Some(n) = j.get("statements_cache_mb").and_then(|v| v.f()) {
                c.cache_mb = Some(n as u64);
            }
        }
    }
    c.explicit = c.depth.is_some();
    if c.archive {
        c.depth = None;
        c.explicit = false;
        c.without_finality = false;
        c.checkpoint_only = false;
    }
    if c.cache_mb == Some(0) {
        c.cache_mb = None;
    }
    c
}

/// Effective storage policy the *running* z0d announced in its startup log. `known` is false
/// when no startup block is present (z0d just started, log rotated/removed, or process not
/// ours): the dashboard then reports the storage status as unavailable instead of trusting the
/// config file as if it were already applied.
#[derive(Clone, Debug, Default, PartialEq)]
struct RunningPruneConfig {
    known: bool,
    archive: bool,
    /// Effective prune depth printed by z0d (None when archive mode).
    depth: Option<u64>,
    /// True when an explicit `--prune-depth` / `prune_depth` was loaded (not the default).
    explicit: bool,
    without_finality: bool,
    checkpoint_only: bool,
    cache_mb: Option<u64>,
    /// F135: the startup line says the bounded statements cache could not be compacted and the
    /// node continues with the unbounded index (cache_mb stays None: it runs unbounded).
    cache_failed: bool,
}

/// Parse the startup banner z0d writes right after loading its configuration. Only the block
/// after the last "z0d: P2P identity …" line is passed in, so old runs in the appended log are
/// never confused with the current process.
fn parse_running_prune_block(block: &str) -> RunningPruneConfig {
    let mut p = RunningPruneConfig::default();
    for line in block.lines() {
        let l = line.trim_end_matches('\r');
        if !p.known {
            // v3: "z0d: archive node: no proofs are dropped"; v2: "... every block is kept ..."
            if l.starts_with("z0d: archive node:") {
                p.known = true;
                p.archive = true;
                p.depth = None;
                p.explicit = false;
                p.without_finality = false;
                p.checkpoint_only = false;
            } else if let Some(rest) = l.strip_prefix("z0d: proofs of blocks ") {
                if let Some(d) = rest.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                    p.known = true;
                    p.depth = Some(d);
                    p.checkpoint_only = l.contains("under the checkpoint");
                    p.without_finality = l.contains("experimental --prune-without-finality");
                    p.explicit = p.depth != Some(DEFAULT_PRUNE_DEPTH) || l.contains("experimental --prune-without-finality") || l.contains("or the finalized height");
                }
            }
        }
        if let Some(rest) = l.strip_prefix("z0d: statements cache bounded to ") {
            if let Some(mb) = rest.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                p.cache_mb = Some(mb);
            }
        }
        // F135: the startup compaction failure is a confirmed fallback to the unbounded index
        // (the background "will retry" line is a different message and does not match).
        if l.starts_with("z0d: statements cache compaction failed (") && l.contains("continuing with the unbounded index") {
            p.cache_failed = true;
        }
    }
    p
}

/// Read the block starting at the last "z0d: P2P identity " line of z0d.log (searching backwards
/// in chunks so a long-running node does not require reading the whole log). Returns None when
/// the marker is absent or the file cannot be read.
fn read_last_startup_block(path: &Path) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len == 0 {
        return None;
    }
    const NEEDLE: &[u8] = b"z0d: P2P identity ";
    let chunk: u64 = 64 * 1024;
    let overlap = NEEDLE.len() as u64 - 1;
    let mut end = len;
    loop {
        let start = end.saturating_sub(chunk);
        let mut buf = vec![0u8; (end - start) as usize];
        f.seek(std::io::SeekFrom::Start(start)).ok()?;
        f.read_exact(&mut buf).ok()?;
        if let Some(pos) = buf.windows(NEEDLE.len()).rposition(|w| w == NEEDLE) {
            let marker = start + pos as u64;
            let take = (len - marker).min(48 * 1024) as usize;
            let mut out = vec![0u8; take];
            f.seek(std::io::SeekFrom::Start(marker)).ok()?;
            f.read_exact(&mut out).ok()?;
            return Some(String::from_utf8_lossy(&out).into_owned());
        }
        if start == 0 {
            return None;
        }
        end = start + overlap;
    }
}

/// True when the running z0d loaded exactly the configured storage policy (so no restart is
/// pending and no setting is only partially applied). A startup compaction failure the node
/// confirmed (F135: the bounded cache fell back to the stock unbounded index) matches a
/// configured cache: restarting would only repeat the same failure.
fn prune_policy_matches(c: &PruneConfig, r: &RunningPruneConfig) -> bool {
    if !r.known {
        return false;
    }
    let c_depth = config_depth(c);
    let r_depth = if r.archive { None } else { r.depth };
    let cache_matches = c.cache_mb == r.cache_mb || (r.cache_failed && r.cache_mb.is_none() && c.cache_mb.is_some());
    c.archive == r.archive
        && c_depth == r_depth
        && c.checkpoint_only == r.checkpoint_only
        && cache_matches
}

/// True while the last startup state in a z0d.log tail is the store-open replay: a
/// "z0d: loading blocks " line — or the "z0d: checkpoint not used (...); replaying the block
/// store" line that starts a full replay before the first percent is logged — after the last
/// "z0d: height ", "z0d: P2P identity " or "z0d: RPC on http" line of this or an earlier process.
fn log_shows_replay(tail: &str) -> bool {
    let mut replaying = false;
    for l in tail.lines() {
        let l = l.trim_end_matches('\r');
        if l.starts_with("z0d: loading blocks ") || (l.starts_with("z0d: checkpoint not used (") && l.contains("replaying the block store")) {
            replaying = true;
        } else if l.starts_with("z0d: height ") || l.starts_with("z0d: P2P identity ") || l.starts_with("z0d: RPC on http") {
            replaying = false;
        }
    }
    replaying
}

/// Whether the last startup banner (written at `log_mtime`) belongs to the current z0d process.
/// `age` is the seconds since the z0d process started — from /proc on a desktop, or from the
/// app's pid-matched, fresh uptime sample in run/manager.state on Android, where /proc is
/// denied to apps: the log must have been written at/after the process started (2 s tolerance).
/// When the start time cannot be determined at all (`age` None), the banner counts only when it
/// was written at/after `first_seen`, the epoch seconds this dashboard first observed the pid
/// (WP2 C3 review: a banner left by the previous z0d process is never current — it used to be
/// accepted, so a pre-existing banner counted as the new process's policy during the first 1 %
/// of a replay). An unreadable log mtime is never current.
fn banner_is_current(age: Option<f64>, log_mtime: Option<u64>, now: u64, first_seen: Option<u64>) -> bool {
    match (age, log_mtime) {
        (Some(a), Some(mt)) if a.is_finite() && a >= 0.0 => mt.saturating_add(2) >= now.saturating_sub(a as u64),
        (Some(_), Some(_)) => false,
        (None, Some(mt)) => first_seen.map_or(false, |fs| mt.saturating_add(2) >= fs),
        (_, None) => false,
    }
}

/// WP2 C3 review (F025): first time each z0d pid was observed by this dashboard process
/// (monotonic clock + the wall-clock epoch of the observation). It bridges the seconds after a
/// z0d spawn during which neither /proc nor a fresh pid-matched manager.state uptime exists.
#[derive(Default)]
struct FirstSeen {
    pid: Option<u32>,
    at: Option<Instant>,
    epoch: Option<u64>,
}

impl FirstSeen {
    /// Observe the running z0d pid; returns the epoch seconds at which this pid was first seen
    /// (None when no z0d runs). A new pid restarts the clock.
    fn observe(&mut self, pid: Option<u32>, now: Instant, now_epoch: u64) -> Option<u64> {
        let Some(pid) = pid else {
            self.pid = None;
            self.at = None;
            self.epoch = None;
            return None;
        };
        if self.pid != Some(pid) {
            self.pid = Some(pid);
            self.at = Some(now);
            self.epoch = Some(now_epoch);
        }
        self.epoch
    }
}

/// Bytes the prune passes of the z0d log tail reported as reclaimed: every
/// `z0d: dropped the proofs of N stored blocks (M MiB reclaimed)` line contributes M MiB.
fn parse_reclaimed_log_bytes(log: &str) -> u64 {
    let mut total = 0u64;
    for line in log.lines() {
        if !line.contains("dropped the proofs of") || !line.contains("MiB reclaimed") {
            continue;
        }
        let Some(before) = line.split("MiB reclaimed").next() else { continue };
        let before = before.trim_end();
        let Some(num) = before.rsplit(|c: char| !c.is_ascii_digit()).next() else { continue };
        if let Ok(mb) = num.parse::<f64>() {
            if mb.is_finite() && mb > 0.0 {
                total = total.saturating_add((mb * 1_048_576.0) as u64);
            }
        }
    }
    total
}

/// Record one growth sample (throttled to one per minute; the last 6 h are kept). On the first
/// call after start, existing samples are seeded from the new-format lines of logs/soak.jsonl
/// (logical bytes, allocated bytes, free KB and chain height when the line carries them).
fn note_sample(b: &Base, logical: u64, avail_kb: u64, alloc: u64, height: u64) {
    let now = now_unix();
    {
        let mut seeded = b.storage.seeded.lock().unwrap_or_else(|e| e.into_inner());
        if !*seeded {
            *seeded = true;
            let raw = fs::read_to_string(b.root.join("logs/soak.jsonl")).unwrap_or_default();
            let lines: Vec<&str> = raw.lines().rev().take(400).collect();
            let mut q = b.storage.samples.lock().unwrap_or_else(|e| e.into_inner());
            for line in lines.into_iter().rev() {
                if let Ok(j) = parse_json(line) {
                    let t = j.get("now").and_then(|v| v.f());
                    let l = j.get("storage").and_then(|s| s.get("chain_logical_bytes")).and_then(|v| v.f());
                    let a = j.get("storage").and_then(|s| s.get("chain_allocated_bytes")).and_then(|v| v.f());
                    let kb = j.get("system").and_then(|s| s.get("storage_avail_kb")).and_then(|v| v.f());
                    let h = j.get("node").and_then(|s| s.get("height")).and_then(|v| v.f());
                    if let (Some(t), Some(l)) = (t, l) {
                        if now.saturating_sub(t as u64) <= 6 * 3600 {
                            q.push_back(GrowthSample {
                                t: t as u64,
                                logical: l as u64,
                                avail_kb: kb.unwrap_or(0.0) as u64,
                                alloc: a.unwrap_or(0.0) as u64,
                                height: h.map(|v| v.max(0.0) as u64).unwrap_or(0),
                            });
                        }
                    }
                }
            }
            while let Some(s) = q.front() {
                if now.saturating_sub(s.t) > 6 * 3600 {
                    q.pop_front();
                } else {
                    break;
                }
            }
        }
    }
    if logical == 0 {
        return;
    }
    let mut q = b.storage.samples.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = q.back() {
        if now.saturating_sub(s.t) < 55 {
            return;
        }
    }
    q.push_back(GrowthSample { t: now, logical, avail_kb, alloc, height });
    while let Some(s) = q.front() {
        if now.saturating_sub(s.t) > 6 * 3600 {
            q.pop_front();
        } else {
            break;
        }
    }
}

/// Growth rate over the samples within the last 6 h: (MiB per day, window minutes) for the
/// value selected by `pick` (logical or allocated bytes of blocks.z0).
fn sample_growth_rate(samples: &VecDeque<GrowthSample>, now: u64, pick: impl Fn(&GrowthSample) -> u64) -> Option<(f64, u64)> {
    let first = samples.iter().find(|s| now.saturating_sub(s.t) <= 6 * 3600)?;
    let last = samples.back()?;
    let span = last.t.checked_sub(first.t)?;
    if span < 120 {
        return None;
    }
    let grew = pick(last).saturating_sub(pick(first));
    if grew == 0 {
        return None;
    }
    Some((grew as f64 / 1_048_576.0 * 86_400.0 / span as f64, span / 60))
}

/// Measured block cadence over the last 6 h of samples (blocks per day): needs a span of at
/// least 20 minutes and a height that grew. None when the samples cannot support it.
fn blocks_per_day_rate(samples: &VecDeque<GrowthSample>, now: u64) -> Option<f64> {
    let first = samples.iter().find(|s| now.saturating_sub(s.t) <= 6 * 3600 && s.height > 0)?;
    let last = samples.back()?;
    if last.height <= first.height {
        return None;
    }
    let span = last.t.checked_sub(first.t)?;
    if span < 1_200 {
        return None;
    }
    Some((last.height - first.height) as f64 * 86_400.0 / span as f64)
}

/// Legacy logical growth rate over the samples within the last 6 h: (MiB per day, window minutes).
fn growth_rate(samples: &VecDeque<GrowthSample>, now: u64) -> Option<(f64, u64)> {
    sample_growth_rate(samples, now, |s| s.logical)
}

/// Chain-only allocated growth (blocks.z0 st_blocks, MiB per day, window minutes).
fn chain_alloc_growth_rate(samples: &VecDeque<GrowthSample>, now: u64) -> Option<(f64, u64)> {
    sample_growth_rate(samples, now, |s| s.alloc)
}

/// Hashrate from one official z0-miner log line, in MH/s. The miner prints the number and the
/// unit as two tokens followed by an average:
///   [2026-01-01T00:00:00Z INFO  z0_miner::miner::cli] 210.50 KH/s (avg 205.25 KH/s, up 600s) | shares sent 12 ok 12 bad 0 | quantus blocks 0 | z0 blocks 0
/// Both "210.50 KH/s" and the combined "210.50KH/s" forms are accepted; units are H/s, KH/s,
/// MH/s and GH/s. Returns None when the line carries no hashrate (e.g. startup lines).
fn parse_hashrate_mh(line: &str) -> Option<f64> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    for (i, tok) in toks.iter().enumerate() {
        let lower = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '/').to_ascii_lowercase();
        let Some(pre) = lower.strip_suffix("h/s") else { continue };
        // pre is "<number><unit>" ("251.45k") or only "<unit>" ("k", "m", "g", "").
        let (num_s, mult) = match pre.chars().last() {
            Some('k') => (&pre[..pre.len() - 1], 1.0 / 1000.0),
            Some('m') => (&pre[..pre.len() - 1], 1.0),
            Some('g') => (&pre[..pre.len() - 1], 1000.0),
            _ => (pre, 1.0 / 1_000_000.0),
        };
        if let Ok(v) = num_s.parse::<f64>() {
            if v.is_finite() && v >= 0.0 {
                return Some(v * mult);
            }
        }
        // split form: the unit was its own token and the number is the previous token
        if num_s.is_empty() && i > 0 {
            let num = toks[i - 1].trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
            if let Ok(v) = num.parse::<f64>() {
                if v.is_finite() && v >= 0.0 {
                    return Some(v * mult);
                }
            }
        }
    }
    None
}

/// Parse the tail of logs/miner.log into (hashrate MH/s, shares sent, accepted, rejected,
/// z0 blocks). Hashrate is the last real value the miner reported; shares come from the last
/// "shares sent N ok N bad N | ... | z0 blocks N" status line. Nothing is ever synthesised:
/// absent lines stay None and the UI shows "—".
fn parse_miner_log(mlog: &str) -> (Option<f64>, Option<u64>, Option<u64>, Option<u64>, Option<u64>) {
    let mut hashrate_mh = None;
    for line in mlog.lines() {
        if let Some(h) = parse_hashrate_mh(line) {
            hashrate_mh = Some(h);
        }
    }
    let (mut m_sent, mut m_ok, mut m_bad, mut m_z0blk) = (None::<u64>, None::<u64>, None::<u64>, None::<u64>);
    for line in mlog.lines().rev() {
        if let Some(p) = line.split("shares sent").nth(1) {
            let t: Vec<&str> = p.split_whitespace().collect();
            if t.len() >= 5 {
                m_sent = t[0].parse().ok();
                m_ok = t[2].parse().ok();
                m_bad = t[4].parse().ok();
                if let Some(z) = line.split("z0 blocks").nth(1) {
                    m_z0blk = z.trim().split_whitespace().next().and_then(|x| x.parse::<u64>().ok());
                }
                break;
            }
        }
    }
    (hashrate_mh, m_sent, m_ok, m_bad, m_z0blk)
}

// ---------------------------------------------------------------------------------------------
// Gabara Storage Saver (rc11): default-on automatic activation on fresh installations after the
// first full sync is reliably caught up, the permanent ON/OFF switch state, and at most one
// controlled graceful restart per activation attempt (run/ctl "restart" handled by NodeService).
// ---------------------------------------------------------------------------------------------
const SAVER_DEPTH: u64 = 20_160;
const SAVER_CACHE_MB: u64 = 256;
/// Tip block age (seconds) up to which the local tip still counts as current (D1 sync rule;
/// replaces the old web UI 120 s rule).
const SAVER_SYNC_TIP_MAX_AGE_SECS: f64 = 600.0;
/// D1: height unchanged for this long while running and answering -> "stalled" (the watchdog's
/// progress clock, 15 min).
const SYNC_PROGRESS_STALL_SECS: u64 = 900;
/// `run/manager.state` is trusted for the replay flags / progress evidence only when this fresh
/// (3 x the 30 s state write period).
const MANAGER_STATE_FRESH_SECS: u64 = 90;
/// Auto activation requires the caught-up conditions to hold for this long, with height advancing.
const SAVER_SYNC_VERIFY_SECS: u64 = 600;
/// An observation gap longer than this restarts the auto verification window.
const SAVER_SYNC_MAX_GAP_SECS: u64 = 180;
const SAVER_RESTART_MIN_INTERVAL_SECS: u64 = 120;
const SAVER_MAX_RESTART_ATTEMPTS: u32 = 2;
const SAVER_RESTART_CONFIRM_SECS: u64 = 300;
/// Restarts are deferred while the voter journal changed within this many seconds.
const SAVER_VOTE_QUIET_SECS: u64 = 120;
const SAVER_AUTO_FILE: &str = "run/saver.auto.json";

/// Persisted Storage Saver auto state (`run/saver.auto.json`).
#[derive(Clone, Debug, Default, PartialEq)]
struct SaverAuto {
    /// True on a fresh installation: Storage Saver is enabled by default and activates after sync.
    auto: bool,
    /// None = no explicit user choice (auto, or untouched existing install), Some(true) = ON, Some(false) = OFF.
    user_on: Option<bool>,
    /// Depth of the profile Storage Saver applies (0 = not chosen yet): 20,160 for the
    /// seven-day Storage Saver (explicit ON, or an install that already activated in 2.2.0),
    /// 2,880 for the one-day profile a fresh z0 3.0.0 installation arms automatically.
    profile_depth: u64,
    verify_since: u64,
    verify_height: u64,
    verify_last_at: u64,
    verified_at: u64,
    attempts: u32,
    attempt_last_at: u64,
    activated_at: u64,
    error: String,
    error_at: u64,
    initialized_at: u64,
    /// Fingerprint of the storage keys Storage Saver last wrote (or adopted) in data/z0d.json;
    /// empty = none recorded (legacy state, restored neutral state, or never wrote).
    fingerprint: String,
    /// Fingerprint of an owner-managed configuration the user explicitly confirmed replacing
    /// with a Storage Saver profile; consumed by the next successful write.
    claim: String,
}

fn saver_auto_json(a: &SaverAuto) -> J {
    J::Obj(vec![
        ("v".into(), J::Num(2.0)),
        ("auto".into(), J::Bool(a.auto)),
        ("user".into(), J::Str(match a.user_on { Some(true) => "on".into(), Some(false) => "off".into(), None => "auto".into() })),
        ("verify_since".into(), J::Num(a.verify_since as f64)),
        ("verify_height".into(), J::Num(a.verify_height as f64)),
        ("verify_last_at".into(), J::Num(a.verify_last_at as f64)),
        ("verified_at".into(), J::Num(a.verified_at as f64)),
        ("attempts".into(), J::Num(a.attempts as f64)),
        ("attempt_last_at".into(), J::Num(a.attempt_last_at as f64)),
        ("activated_at".into(), J::Num(a.activated_at as f64)),
        ("profile_depth".into(), J::Num(a.profile_depth as f64)),
        ("error".into(), if a.error.is_empty() { J::Null } else { J::Str(a.error.clone()) }),
        ("error_at".into(), J::Num(a.error_at as f64)),
        ("initialized_at".into(), J::Num(a.initialized_at as f64)),
        ("fingerprint".into(), if a.fingerprint.is_empty() { J::Null } else { J::Str(a.fingerprint.clone()) }),
        ("claim".into(), if a.claim.is_empty() { J::Null } else { J::Str(a.claim.clone()) }),
    ])
}

fn saver_auto_load(root: &Path) -> Option<SaverAuto> {
    let raw = fs::read_to_string(root.join(SAVER_AUTO_FILE)).ok()?;
    let j = parse_json(&raw).ok()?;
    let n = |k: &str| j.get(k).and_then(|v| v.f()).filter(|v| v.is_finite() && *v >= 0.0).map(|v| v as u64).unwrap_or(0);
    let user_on = match j.get("user").and_then(|v| v.s()) { Some("on") => Some(true), Some("off") => Some(false), _ => None };
    Some(SaverAuto {
        auto: j.get("auto").and_then(|v| v.b()).unwrap_or(false),
        user_on,
        verify_since: n("verify_since"),
        verify_height: n("verify_height"),
        verify_last_at: n("verify_last_at"),
        verified_at: n("verified_at"),
        attempts: j.get("attempts").and_then(|v| v.f()).unwrap_or(0.0).max(0.0) as u32,
        attempt_last_at: n("attempt_last_at"),
        activated_at: n("activated_at"),
        profile_depth: n("profile_depth"),
        error: j.get("error").and_then(|v| v.s()).unwrap_or("").to_string(),
        error_at: n("error_at"),
        initialized_at: n("initialized_at"),
        fingerprint: j.get("fingerprint").and_then(|v| v.s()).unwrap_or("").to_string(),
        claim: j.get("claim").and_then(|v| v.s()).unwrap_or("").to_string(),
    })
}

fn saver_write_atomic(path: &Path, content: &str) -> bool {
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, content).is_ok() && fs::rename(&tmp, path).is_ok()
}

fn saver_auto_save(root: &Path, a: &SaverAuto) -> bool {
    saver_write_atomic(&root.join(SAVER_AUTO_FILE), &saver_auto_json(a).to_json())
}

/// `run/install.json` written by NodeService on first start: `fresh` is true only when the app
/// data directory did not exist before (a brand-new installation). None on older builds/tests.
fn read_install_fresh(root: &Path) -> Option<bool> {
    let raw = fs::read_to_string(root.join("run/install.json")).ok()?;
    parse_json(&raw).ok()?.get("fresh").and_then(|v| v.b())
}

fn prune_is_saver(c: &PruneConfig) -> bool {
    config_is_profile(c, SAVER_DEPTH)
}
/// The profile with `depth` blocks of proofs and the 256 MiB statements cache (not archive,
/// not checkpoint-only).
fn config_is_profile(c: &PruneConfig, depth: u64) -> bool {
    !c.archive && c.depth == Some(depth) && !c.checkpoint_only && c.cache_mb == Some(SAVER_CACHE_MB)
}
/// The one-day profile: 2,880 blocks of proofs (the upstream z0 3.0.0 default depth) and the
/// 256 MiB statements cache.
fn config_is_one_day(c: &PruneConfig) -> bool {
    config_is_profile(c, ONE_DAY_DEPTH)
}
/// Stock defaults of z0 3.0.0: no prune keys (one day of proofs past the checkpoint, unbounded
/// statements cache).
fn config_is_stock_one_day(c: &PruneConfig) -> bool {
    !c.archive && c.depth.is_none() && !c.checkpoint_only && c.cache_mb.is_none()
}
/// The z0 2.2.0 stock profile, kept for existing installs and used by Storage Saver OFF: two
/// weeks of proofs (40,320 blocks), only below the assume-valid checkpoint, unbounded cache.
fn config_is_legacy_stock(c: &PruneConfig) -> bool {
    // The depth resolves exactly like config_depth: a 2.2.0-style file with
    // prune_without_finality:false and no explicit prune_depth is the 40,320-block stock rule too.
    !c.archive && config_depth(c) == Some(LEGACY_STOCK_DEPTH) && c.checkpoint_only && c.cache_mb.is_none()
}
fn running_is_profile(r: &RunningPruneConfig, depth: u64) -> bool {
    // F135: a node that confirmed at startup that the bounded cache could not be compacted runs
    // the stock unbounded index; it still runs this profile (no restart loop for the cache).
    let cache_ok = r.cache_mb == Some(SAVER_CACHE_MB) || (r.cache_failed && r.cache_mb.is_none());
    r.known && !r.archive && r.depth == Some(depth) && !r.checkpoint_only && cache_ok
}
fn running_is_saver(r: &RunningPruneConfig) -> bool {
    running_is_profile(r, SAVER_DEPTH)
}
fn running_is_one_day(r: &RunningPruneConfig) -> bool {
    running_is_profile(r, ONE_DAY_DEPTH)
}
fn running_is_legacy_stock(r: &RunningPruneConfig) -> bool {
    r.known && !r.archive && !r.cache_failed && r.depth == Some(LEGACY_STOCK_DEPTH) && r.checkpoint_only && r.cache_mb.is_none()
}
fn running_is_stock_one_day(r: &RunningPruneConfig) -> bool {
    r.known && !r.archive && !r.cache_failed && r.depth == Some(DEFAULT_PRUNE_DEPTH) && !r.checkpoint_only && r.cache_mb.is_none()
}
/// Pruning is active on every non-archive node of z0 3.0.0; "on" here keeps its old meaning of
/// a bounded profile (depth or statements cache) for the legacy status fields.
fn running_pruning_on(r: &RunningPruneConfig) -> bool {
    r.known && !r.archive && (r.cache_mb.is_some() || r.depth.is_some_and(|d| d != DEFAULT_PRUNE_DEPTH) || r.checkpoint_only)
}
fn config_pruning_on(c: &PruneConfig) -> bool {
    !c.archive && (c.explicit || c.checkpoint_only || c.cache_mb.is_some())
}
fn saver_custom_config_present(c: &PruneConfig) -> bool {
    c.explicit || c.archive || c.cache_mb.is_some() || c.checkpoint_only
}

/// One of Storage Saver's own exact retention profiles: the seven-day (20,160 + 256 MiB cache),
/// the one-day (2,880 + 256 MiB cache) or the 2.2.0 stock profile Storage Saver OFF writes.
fn saver_managed_profile(c: &PruneConfig) -> bool {
    config_is_profile(c, SAVER_DEPTH) || config_is_profile(c, ONE_DAY_DEPTH) || config_is_legacy_stock(c)
}

/// Semantic fingerprint of the storage keys that decide z0d's pruning policy (unrelated keys
/// and formatting are ignored; the depth resolves exactly like `config_depth`).
fn storage_fingerprint(c: &PruneConfig) -> String {
    let cache = match c.cache_mb {
        Some(mb) => format!("cache{mb}"),
        None => "nocache".into(),
    };
    if c.archive {
        return if c.cache_mb.is_some() { format!("archive:{cache}") } else { "archive".into() };
    }
    let depth = config_depth(c).unwrap_or(DEFAULT_PRUNE_DEPTH);
    format!("d{depth}:{}:{cache}", if c.checkpoint_only { "checkpoint" } else { "finality" })
}

/// Who owns the storage keys currently in data/z0d.json, relative to the recorded fingerprint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaverConfigOwner {
    /// Keys equal the recorded fingerprint, or one of Storage Saver's own profiles on a legacy
    /// state that has no fingerprint yet (adopted without rewriting).
    Saver,
    /// No storage keys at all (the z0 3.0.0 stock default) on a state without a fingerprint.
    StockDefault,
    /// Custom keys, archive mode, or an edit that differs from what Storage Saver wrote.
    Owner,
}

fn saver_config_owner(a: &SaverAuto, c: &PruneConfig) -> SaverConfigOwner {
    if !a.fingerprint.is_empty() {
        if storage_fingerprint(c) == a.fingerprint {
            SaverConfigOwner::Saver
        } else {
            SaverConfigOwner::Owner
        }
    } else if config_is_profile(c, SAVER_DEPTH) || config_is_profile(c, ONE_DAY_DEPTH) {
        SaverConfigOwner::Saver
    } else if config_is_legacy_stock(c) {
        // Legacy 2.2.0 stock is only re-targeted by an explicit user ON.
        if a.user_on == Some(true) {
            SaverConfigOwner::Saver
        } else {
            SaverConfigOwner::Owner
        }
    } else if config_is_stock_one_day(c) {
        SaverConfigOwner::StockDefault
    } else {
        SaverConfigOwner::Owner
    }
}

/// Clear the restart/error bookkeeping and any claim so a stand-down leaves no pending action.
fn saver_stand_down(a: &mut SaverAuto) -> bool {
    let mut changed = false;
    if a.attempts != 0 {
        a.attempts = 0;
        changed = true;
    }
    if a.attempt_last_at != 0 {
        a.attempt_last_at = 0;
        changed = true;
    }
    if !a.error.is_empty() {
        a.error.clear();
        changed = true;
    }
    if a.error_at != 0 {
        a.error_at = 0;
        changed = true;
    }
    if !a.claim.is_empty() {
        a.claim.clear();
        changed = true;
    }
    changed
}

/// An explicit, confirmed ON / retention-profile choice in the app may replace the exact
/// owner-managed configuration currently in data/z0d.json once (the next successful write
/// consumes the claim; a later hand edit is protected again).
fn saver_record_claim(root: &Path, a: &mut SaverAuto) {
    let c = prune_config(root, &[]);
    a.claim = if saver_config_owner(a, &c) == SaverConfigOwner::Owner { storage_fingerprint(&c) } else { String::new() };
}

/// Under Storage Saver OFF, the configurations Storage Saver itself manages: its own profiles
/// and legacy stock — but only while the recorded fingerprint (if any) still matches. A
/// fingerprinted state whose data/z0d.json was edited to something else is the owner's and is
/// left untouched (F003).
fn saver_off_managed(a: &SaverAuto, c: &PruneConfig) -> bool {
    if a.fingerprint.is_empty() {
        saver_managed_profile(c)
    } else {
        storage_fingerprint(c) == a.fingerprint
    }
}

/// Under Storage Saver OFF: a configuration Storage Saver does not manage and that is not the
/// keyless z0 3.0.0 stock default (which OFF simply leaves absent/unwritten, F075).
fn saver_off_custom(a: &SaverAuto, c: &PruneConfig) -> bool {
    !saver_off_managed(a, c) && !(a.fingerprint.is_empty() && config_is_stock_one_day(c))
}

fn saver_z0d_read(root: &Path) -> Result<Option<Vec<(String, J)>>, String> {
    let p = root.join("data/z0d.json");
    if !p.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&p).map_err(|e| format!("cannot read data/z0d.json: {e}"))?;
    if raw.trim().is_empty() {
        return Ok(Some(Vec::new()));
    }
    match parse_json(&raw).map_err(|_| "data/z0d.json is not valid JSON".to_string())? {
        J::Obj(v) => Ok(Some(v)),
        _ => Err("data/z0d.json is not a JSON object".into()),
    }
}

fn obj_set(v: &mut Vec<(String, J)>, k: &str, val: J) {
    if let Some(slot) = v.iter_mut().find(|(a, _)| a == k) {
        slot.1 = val;
    } else {
        v.push((k.to_string(), val));
    }
}

fn obj_remove(v: &mut Vec<(String, J)>, k: &str) {
    v.retain(|(a, _)| a != k);
}

/// Write the Storage Saver profile with `depth` blocks of proofs (20,160 seven days, or 2,880
/// the one-day profile) and the 256 MiB statements cache; archive mode is switched off.
/// Called by saver_tick only for a Storage Saver-owned configuration, the stock default, or an
/// explicitly confirmed (claimed) owner choice, so archive is never removed implicitly.
/// Returns the fingerprint of the storage keys now on disk.
fn saver_z0d_set_profile(root: &Path, depth: u64) -> Result<String, String> {
    let mut v = saver_z0d_read(root)?.unwrap_or_default();
    if matches!(v.iter().find(|(a, _)| a == "archive").map(|(_, b)| b), Some(J::Bool(true))) {
        obj_remove(&mut v, "archive");
    }
    obj_set(&mut v, "prune_depth", J::Num(depth as f64));
    obj_set(&mut v, "prune_without_finality", J::Bool(true));
    obj_set(&mut v, "statements_cache_mb", J::Num(SAVER_CACHE_MB as f64));
    if saver_write_atomic(&root.join("data/z0d.json"), &J::Obj(v).to_json()) {
        Ok(storage_fingerprint(&prune_config(root, &[])))
    } else {
        Err("cannot write data/z0d.json".into())
    }
}

/// Storage Saver OFF (and the 2.2.0 stock profile kept for existing installs): two weeks of
/// proofs below the assume-valid checkpoint, unbounded statements cache. In z0 3.0.0 removing
/// the keys would mean the MORE aggressive one-day default, so OFF writes this explicit
/// profile instead. Archive mode is left untouched.
/// Returns the fingerprint of the storage keys written, or `Ok(None)` when archive mode left
/// the file untouched.
fn saver_z0d_set_legacy_stock(root: &Path) -> Result<Option<String>, String> {
    let mut v = saver_z0d_read(root)?.unwrap_or_default();
    if matches!(v.iter().find(|(a, _)| a == "archive").map(|(_, b)| b), Some(J::Bool(true))) {
        return Ok(None);
    }
    obj_set(&mut v, "prune_depth", J::Num(LEGACY_STOCK_DEPTH as f64));
    obj_set(&mut v, "prune_without_finality", J::Bool(false));
    obj_remove(&mut v, "statements_cache_mb");
    if saver_write_atomic(&root.join("data/z0d.json"), &J::Obj(v).to_json()) {
        Ok(Some(storage_fingerprint(&prune_config(root, &[]))))
    } else {
        Err("cannot write data/z0d.json".into())
    }
}

fn saver_write_ctl_restart(root: &Path) -> bool {
    let tmp = root.join("run/ctl.tmp");
    let dst = root.join("run/ctl");
    fs::write(&tmp, "restart").is_ok() && fs::rename(&tmp, &dst).is_ok()
}

/// Observation inputs of one Storage Saver evaluation (all read-only; unit tests build these).
#[derive(Clone, Debug)]
struct SaverObs {
    now: u64,
    install_fresh: Option<bool>,
    node_running: bool,
    rpc_ok: bool,
    height: u64,
    peers_out: Option<u64>,
    tip_age: Option<f64>,
    stalled: Option<bool>,
    wallet_busy: bool,
    voter_voting_recent: bool,
    node_user_stopped: bool,
    low_storage_stop: bool,
    running_known: bool,
    running: RunningPruneConfig,
    configured: PruneConfig,
    /// True while NodeService reports the first replay of saved blocks after an update
    /// (`run/manager.state` replay_active): restart requests wait until the replay ends.
    replay_active: bool,
    /// Height unchanged for >= 900 s while running and answering (D1 progress stall).
    progress_stalled: bool,
}

/// Inputs of the one synchronisation state rule (WP2 D1). Mirrored identically by
/// `SyncPolicy.evaluate` in the Android app and `syncEvaluate` in dashboard/src/ui.js.
#[derive(Clone, Copy, Debug)]
struct SyncInputs {
    running: bool,
    rpc_ok: bool,
    height: u64,
    replay_active: bool,
    low_storage_stop: bool,
    peers_out: Option<u64>,
    tip_age: Option<f64>,
    tip_stalled: Option<bool>,
    progress_stalled: bool,
}

/// The single synchronisation state rule (WP2 D1), first match wins:
/// paused, offline, replaying, starting, no_peers, stalled, unknown, synced, catching_up.
/// The low-storage hold stops z0d, so "paused" is checked BEFORE "offline": a node held stopped
/// by the low-storage guard is "paused", and "offline" is only returned when low_storage_stop
/// is false. "synced" requires a running node answering RPC, height > 0, not replaying/paused,
/// at least one outbound peer, fresh stall data (tip_stalled == false, tip_age <= 600 s) and no
/// progress stall. Missing stall data (or a non-finite tip age) is "unknown", never "synced"; a
/// stalled tip older than 600 s while catching up is "catching_up", not "stalled".
fn sync_state(i: &SyncInputs) -> &'static str {
    if i.low_storage_stop {
        return "paused";
    }
    if !i.running {
        return "offline";
    }
    if i.replay_active {
        return "replaying";
    }
    if !i.rpc_ok || i.height == 0 {
        return "starting";
    }
    if matches!(i.peers_out, Some(p) if p < 1) {
        return "no_peers";
    }
    let tip_old = matches!((i.tip_stalled, i.tip_age), (Some(true), Some(a)) if a.is_finite() && a >= 0.0 && a <= SAVER_SYNC_TIP_MAX_AGE_SECS);
    if i.progress_stalled || tip_old {
        return "stalled";
    }
    let age_ok = matches!(i.tip_age, Some(a) if a.is_finite() && a >= 0.0);
    if i.peers_out.is_none() || !age_ok || i.tip_stalled.is_none() {
        return "unknown";
    }
    if i.tip_stalled == Some(false) && i.tip_age.unwrap_or(f64::INFINITY) <= SAVER_SYNC_TIP_MAX_AGE_SECS && i.peers_out.unwrap_or(0) >= 1 {
        return "synced";
    }
    "catching_up"
}

impl SaverObs {
    fn sync_inputs(&self) -> SyncInputs {
        SyncInputs {
            running: self.node_running,
            rpc_ok: self.rpc_ok,
            height: self.height,
            replay_active: self.replay_active,
            low_storage_stop: self.low_storage_stop,
            peers_out: self.peers_out,
            tip_age: self.tip_age,
            tip_stalled: self.stalled,
            progress_stalled: self.progress_stalled,
        }
    }
}

/// Caught up with the network: the D1 sync state is "synced" (D1: caught_up == synced).
fn saver_caught_up(o: &SaverObs) -> bool {
    sync_state(&o.sync_inputs()) == "synced"
}

/// WP2 F076: the measured physical (allocated) growth rate is the optimised growth only in the
/// "estimate" forecast state; a finite positive rate is kept as it is (a tiny fraction of a MiB
/// per day is never rounded away or treated as missing).
fn measured_physical_growth(phys_state: &str, rate_mb_day: Option<f64>) -> Option<f64> {
    if phys_state == "estimate" {
        rate_mb_day.filter(|v| v.is_finite() && *v > 0.0)
    } else {
        None
    }
}

/// WP2 F076: the measured physical lifespan (days to the stop reserve) only in the "estimate"
/// state; 0.0 (available at or below the reserve) is a valid value, not a missing one.
fn measured_physical_lifespan(phys_state: &str, days: Option<f64>) -> Option<f64> {
    if phys_state == "estimate" {
        days.filter(|v| v.is_finite() && *v >= 0.0)
    } else {
        None
    }
}

/// Server-side height-progress clock (900 s): the height last observed and when it last changed,
/// per z0d pid. The clock survives RPC hiccups and resets only when z0d's pid changes/disappears.
#[derive(Default)]
struct HeightProgress {
    pid: Option<u32>,
    height: u64,
    since: Option<Instant>,
}

impl HeightProgress {
    /// Observe the running z0d pid and the height it reports (None = no RPC answer yet). Returns
    /// the number of seconds the height has been unchanged, or None when no z0d / no height.
    fn observe(&mut self, pid: Option<u32>, height: Option<u64>, now: Instant) -> Option<u64> {
        let Some(pid) = pid else {
            self.pid = None;
            self.height = 0;
            self.since = None;
            return None;
        };
        if self.pid != Some(pid) {
            self.pid = Some(pid);
            self.height = 0;
            self.since = None;
        }
        let h = height?;
        if h == 0 {
            return None;
        }
        if self.height != h || self.since.is_none() {
            self.height = h;
            self.since = Some(now);
            return Some(0);
        }
        Some(now.saturating_duration_since(self.since.unwrap_or(now)).as_secs())
    }
}

/// Progress evidence from a fresh `run/manager.state` that describes the same running z0d height:
/// Some((progress_stalled, height_unchanged_secs)). Anything stale, stopped or about another
/// height gives None (the server tracker alone decides then).
fn manager_progress_evidence(m: &J, fresh: bool, running: bool, rpc_ok: bool, height: u64) -> Option<(bool, u64)> {
    if !fresh || !running || !rpc_ok || height == 0 || m.get("stopped").and_then(|v| v.b()) == Some(true) {
        return None;
    }
    if m.get("rpc_ok").and_then(|v| v.b()) != Some(true) {
        return None;
    }
    let mh = m.get("height").and_then(|v| v.f())?;
    if mh < 0.0 || mh as u64 != height {
        return None;
    }
    let secs = m.get("height_unchanged_secs").and_then(|v| v.f()).filter(|v| v.is_finite() && *v >= 0.0)? as u64;
    Some((secs >= SYNC_PROGRESS_STALL_SECS, secs))
}

/// Combine the server tracker clock and the manager.state evidence: stalled when either says so,
/// and the longer of the two clocks.
fn combine_progress(tracker: Option<u64>, ev: Option<(bool, u64)>) -> (bool, Option<u64>) {
    let stalled = tracker.map_or(false, |s| s >= SYNC_PROGRESS_STALL_SECS) || ev.map_or(false, |(p, _)| p);
    let secs = match (tracker, ev.map(|(_, s)| s)) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    (stalled, secs)
}

/// One Storage Saver evaluation. Returns the updated state and whether data/z0d.json changed.
fn saver_tick(root: &Path, o: &SaverObs) -> (SaverAuto, bool) {
    let mut cfg_changed = false;
    let mut a = match saver_auto_load(root) {
        Some(a) => a,
        None => match o.install_fresh {
            Some(f) => SaverAuto { auto: f, initialized_at: o.now, ..Default::default() },
            None => return (SaverAuto::default(), false),
        },
    };
    let mut dirty = a.initialized_at == 0;
    if a.initialized_at == 0 {
        a.initialized_at = o.now;
    }
    // Auto mode never overrides an existing custom storage configuration: stand down once.
    if a.user_on.is_none() && a.auto && a.verified_at == 0 && !prune_is_saver(&o.configured) && !config_is_one_day(&o.configured) && saver_custom_config_present(&o.configured) {
        a.auto = false;
        dirty = true;
    }
    let desired: Option<bool> = match a.user_on {
        Some(v) => Some(v),
        None if a.auto => Some(true),
        None => None,
    };
    let mut requests_restart = false;
    match desired {
        None => {}
        Some(true) => {
            if a.verified_at == 0 {
                let caught = saver_caught_up(o);
                if a.user_on == Some(true) {
                    // Explicit user switch: verify immediately when the node is caught up.
                    if caught {
                        a.verified_at = o.now;
                        dirty = true;
                    }
                    if a.verify_since != 0 || a.verify_height != 0 {
                        a.verify_since = 0;
                        a.verify_height = 0;
                        dirty = true;
                    }
                    if a.verify_last_at != o.now {
                        a.verify_last_at = o.now;
                        dirty = true;
                    }
                } else if caught {
                    if a.verify_since == 0 || o.now < a.verify_since || o.now.saturating_sub(a.verify_last_at) > SAVER_SYNC_MAX_GAP_SECS {
                        a.verify_since = o.now;
                        a.verify_height = o.height;
                        dirty = true;
                    }
                    if a.verify_last_at != o.now {
                        a.verify_last_at = o.now;
                        dirty = true;
                    }
                    if o.now.saturating_sub(a.verify_since) >= SAVER_SYNC_VERIFY_SECS {
                        if o.height > a.verify_height {
                            a.verified_at = o.now;
                            dirty = true;
                        } else {
                            // no new block during the window: stalled sync, keep verifying
                            a.verify_since = o.now;
                            a.verify_height = o.height;
                            dirty = true;
                        }
                    }
                } else {
                    if a.verify_since != 0 || a.verify_height != 0 {
                        a.verify_since = 0;
                        a.verify_height = 0;
                        dirty = true;
                    }
                    if a.verify_last_at != o.now {
                        a.verify_last_at = o.now;
                        dirty = true;
                    }
                }
            }
            if a.verified_at > 0 {
                // The profile depth: 20,160 blocks (seven days) for the explicit Storage Saver
                // switch and for installations that already activated a profile under 2.2.0;
                // 2,880 blocks (one day, the z0 3.0.0 default) for the automatic mode of a
                // fresh installation.
                if a.profile_depth == 0 {
                    a.profile_depth = if a.user_on == Some(true) || a.activated_at > 0 || o.configured.depth == Some(SAVER_DEPTH) { SAVER_DEPTH } else { ONE_DAY_DEPTH };
                    dirty = true;
                }
                let target = a.profile_depth;
                // An unreadable or non-JSON data/z0d.json is never overwritten, restarted for or
                // reclassified as an owner configuration: report the parse error instead.
                if let Err(e) = saver_z0d_read(root) {
                    if a.error != e {
                        a.error = e;
                        a.error_at = o.now;
                        dirty = true;
                    }
                } else {
                // The claim was recorded from the file contents (file-only fingerprint); the
                // tick compares the configured policy, which may include command-line prune flags.
                // Accept either spelling for the one-shot claim, but when the two differ the
                // claimed file is still written once (the explicit, confirmed replacement).
                let file_fp = storage_fingerprint(&prune_config(root, &[]));
                let cfg_fp = storage_fingerprint(&o.configured);
                let owner = saver_config_owner(&a, &o.configured);
                let claimed = owner == SaverConfigOwner::Owner && !a.claim.is_empty() && (a.claim == cfg_fp || a.claim == file_fp);
                let claimed_file = claimed && a.claim != cfg_fp;
                if owner == SaverConfigOwner::Owner && !claimed {
                    // Owner-managed storage configuration (archive, custom depth/cache, or an
                    // edit that differs from what Storage Saver wrote): never overwrite it and
                    // never restart the node for it — stand down and report the custom policy.
                    if saver_stand_down(&mut a) {
                        dirty = true;
                    }
                } else {
                let mut cfg_now_saver = config_is_profile(&o.configured, target) && !claimed_file;
                if !a.claim.is_empty() && owner != SaverConfigOwner::Owner {
                    a.claim.clear();
                    dirty = true;
                }
                if owner == SaverConfigOwner::Saver && a.fingerprint != cfg_fp {
                    // Legacy state without a fingerprint whose keys are one of Storage Saver's
                    // own profiles: adopt it without rewriting data/z0d.json.
                    a.fingerprint = cfg_fp.clone();
                    dirty = true;
                }
                if !cfg_now_saver {
                    match saver_z0d_set_profile(root, target) {
                        Ok(fp) => {
                            a.fingerprint = fp;
                            a.claim.clear();
                            cfg_now_saver = true;
                            cfg_changed = true;
                            dirty = true;
                        }
                        Err(e) => {
                            if a.error != e {
                                a.error = e;
                                a.error_at = o.now;
                                dirty = true;
                            }
                        }
                    }
                } else if !a.claim.is_empty() || a.fingerprint != cfg_fp {
                    a.fingerprint = cfg_fp;
                    a.claim.clear();
                    dirty = true;
                }
                if cfg_now_saver {
                    // F025: the running policy is trusted only when it is known (a current
                    // startup banner and no replay in progress); a stale banner is never the
                    // running profile and never triggers a restart.
                    if o.running_known && running_is_profile(&o.running, target) {
                        if a.activated_at == 0 {
                            a.activated_at = o.now;
                            dirty = true;
                        }
                        if a.attempts != 0 || a.attempt_last_at != 0 {
                            a.attempts = 0;
                            a.attempt_last_at = 0;
                            dirty = true;
                        }
                        if !a.error.is_empty() || a.error_at != 0 {
                            a.error.clear();
                            a.error_at = 0;
                            dirty = true;
                        }
                    } else if o.node_running && o.running_known && !o.node_user_stopped && !o.low_storage_stop {
                        let defer = o.wallet_busy || o.voter_voting_recent || o.replay_active;
                        let in_flight = a.attempt_last_at > 0 && o.now.saturating_sub(a.attempt_last_at) < SAVER_RESTART_CONFIRM_SECS;
                        if !defer && !in_flight {
                            if a.attempts >= SAVER_MAX_RESTART_ATTEMPTS {
                                if a.error.is_empty() {
                                    a.error = "Storage Saver could not be applied after two graceful restarts — check data/z0d.json and the z0d log".into();
                                    a.error_at = o.now;
                                    dirty = true;
                                }
                            } else if a.attempt_last_at == 0 || o.now.saturating_sub(a.attempt_last_at) >= SAVER_RESTART_MIN_INTERVAL_SECS {
                                requests_restart = true;
                            }
                        }
                    }
                }
                }
                }
            }
        }
        Some(false) => {
            // Storage Saver OFF = the z0 2.2.0 stock retention (two weeks of proofs, only below
            // the assume-valid checkpoint, unbounded statements cache). In z0 3.0.0 removing
            // the prune keys would select the MORE aggressive one-day default, so the explicit
            // stock profile is written instead. Only configurations Storage Saver itself manages
            // (saver_off_managed: its profiles / the stock default while the recorded fingerprint
            // matches, or a legacy state without fingerprint) are converted; any other
            // configuration (archive, custom depth/cache, or a hand edit that differs from the
            // recorded fingerprint) is the owner's and is left untouched — no write, no restart.
            if let Err(e) = saver_z0d_read(root) {
                if a.error != e {
                    a.error = e;
                    a.error_at = o.now;
                    dirty = true;
                }
            } else if saver_off_managed(&a, &o.configured) {
                let cfg_fp = storage_fingerprint(&o.configured);
                if a.fingerprint != cfg_fp {
                    a.fingerprint = cfg_fp.clone();
                    dirty = true;
                }
                if !o.configured.archive && !config_is_legacy_stock(&o.configured) {
                    match saver_z0d_set_legacy_stock(root) {
                        Ok(Some(fp)) => {
                            a.fingerprint = fp;
                            cfg_changed = true;
                            dirty = true;
                        }
                        Ok(None) => {}
                        Err(e) => {
                            if a.error != e {
                                a.error = e;
                                a.error_at = o.now;
                                dirty = true;
                            }
                        }
                    }
                }
                let matches = o.running.known && prune_policy_matches(&o.configured, &o.running);
                if o.node_running && o.running_known && !o.node_user_stopped && !o.low_storage_stop && !matches && !cfg_changed {
                    let defer = o.wallet_busy || o.voter_voting_recent || o.replay_active;
                    let in_flight = a.attempt_last_at > 0 && o.now.saturating_sub(a.attempt_last_at) < SAVER_RESTART_CONFIRM_SECS;
                    if !defer && !in_flight {
                        if a.attempts >= SAVER_MAX_RESTART_ATTEMPTS {
                            if a.error.is_empty() {
                                a.error = "Could not stop Storage Saver after two graceful restarts — check the running node".into();
                                a.error_at = o.now;
                                dirty = true;
                            }
                        } else if a.attempt_last_at == 0 || o.now.saturating_sub(a.attempt_last_at) >= SAVER_RESTART_MIN_INTERVAL_SECS {
                            requests_restart = true;
                        }
                    }
                } else if (matches || cfg_changed) && (a.attempts != 0 || a.attempt_last_at != 0) {
                    a.attempts = 0;
                    a.attempt_last_at = 0;
                    dirty = true;
                }
            } else if a.fingerprint.is_empty() && config_is_stock_one_day(&o.configured) {
                // No storage keys and no recorded fingerprint: OFF leaves data/z0d.json absent
                // (no file is written). If the running node still loads another known policy,
                // one graceful restart drops it to the z0 3.0.0 default (F075: never a permanent
                // "Restart required").
                if !a.claim.is_empty() {
                    a.claim.clear();
                    dirty = true;
                }
                let matches = o.running.known && prune_policy_matches(&o.configured, &o.running);
                if o.node_running && o.running_known && !o.node_user_stopped && !o.low_storage_stop && !matches {
                    let defer = o.wallet_busy || o.voter_voting_recent || o.replay_active;
                    let in_flight = a.attempt_last_at > 0 && o.now.saturating_sub(a.attempt_last_at) < SAVER_RESTART_CONFIRM_SECS;
                    if !defer && !in_flight {
                        if a.attempts >= SAVER_MAX_RESTART_ATTEMPTS {
                            if a.error.is_empty() {
                                a.error = "Could not stop Storage Saver after two graceful restarts — check the running node".into();
                                a.error_at = o.now;
                                dirty = true;
                            }
                        } else if a.attempt_last_at == 0 || o.now.saturating_sub(a.attempt_last_at) >= SAVER_RESTART_MIN_INTERVAL_SECS {
                            requests_restart = true;
                        }
                    }
                } else if (matches || !o.node_running || !o.running_known) && (a.attempts != 0 || a.attempt_last_at != 0) {
                    a.attempts = 0;
                    a.attempt_last_at = 0;
                    dirty = true;
                }
            } else if saver_stand_down(&mut a) {
                dirty = true;
            }
        }
    }
    if requests_restart {
        if saver_write_ctl_restart(root) {
            a.attempts = a.attempts.saturating_add(1);
            a.attempt_last_at = o.now;
            if !a.error.is_empty() {
                a.error.clear();
                a.error_at = 0;
            }
            dirty = true;
        } else if a.error.is_empty() {
            a.error = "cannot request a graceful node restart (run/ctl)".into();
            a.error_at = o.now;
            dirty = true;
        }
    }
    if dirty {
        saver_auto_save(root, &a);
    }
    (a, cfg_changed)
}

/// Status object exposed as `storage_saver` in /api/status (five displayed states: active,
/// waiting, pending, disabled, error) and written to run/storage-saver.json for the native screen.
fn saver_view(a: &SaverAuto, o: &SaverObs, last_prune_error: &str, punch_supported: Option<bool>) -> J {
    let caught = saver_caught_up(o);
    // F025: a stale or absent startup banner is never the running policy: without
    // running_known every running_* claim reads from an empty (unknown) configuration.
    let no_run = RunningPruneConfig::default();
    let run = if o.running_known { &o.running } else { &no_run };
    let running_saver = running_is_saver(run);
    let running_one_day = running_is_one_day(run);
    let running_legacy = running_is_legacy_stock(run);
    let running_stock = running_is_stock_one_day(run);
    let running_archive = run.known && run.archive;
    let running_prune = run.known && !run.archive;
    let cfg_saver = prune_is_saver(&o.configured);
    let pending_restart = o.node_running && o.running_known && !prune_policy_matches(&o.configured, run);
    let desired: Option<bool> = match a.user_on {
        Some(v) => Some(v),
        None if a.auto => Some(true),
        None => None,
    };
    let target_depth = if a.profile_depth != 0 {
        a.profile_depth
    } else if a.user_on == Some(true) || a.activated_at > 0 || o.configured.depth == Some(SAVER_DEPTH) {
        SAVER_DEPTH
    } else {
        ONE_DAY_DEPTH
    };
    let running_target = running_is_profile(run, target_depth);
    // Ownership of the storage keys in data/z0d.json (F003/F075): a configuration Storage Saver
    // did not write (archive, custom pruning keys, or a hand edit after activation) is the
    // owner's — it is never overwritten, never restarted for, and never reported as active.
    let cfg_managed = saver_managed_profile(&o.configured);
    let cfg_plain = cfg_managed || (a.fingerprint.is_empty() && config_is_stock_one_day(&o.configured));
    let cfg_owner = saver_config_owner(a, &o.configured);
    let cfg_fp = storage_fingerprint(&o.configured);
    let claimed = desired == Some(true) && cfg_owner == SaverConfigOwner::Owner && !a.claim.is_empty() && a.claim == cfg_fp;
    let owner_managed = cfg_owner == SaverConfigOwner::Owner && !claimed;
    // Owner-managed storage keys (F003/F075): a configuration the recorded fingerprint does not
    // cover (archive, custom depth/cache, a hand edit onto another profile, or legacy stock under
    // an automatic state). Under OFF only saver_off_managed's configurations are Storage
    // Saver's; everything else is kept unchanged and reported as Disabled (custom/archive).
    let custom_policy = match desired {
        Some(false) => saver_off_custom(a, &o.configured),
        _ => !cfg_plain || owner_managed,
    };
    let switch_on = match desired {
        Some(_) if owner_managed => false,
        Some(v) => v,
        None => running_saver || running_one_day || cfg_saver || config_is_one_day(&o.configured) || (running_prune && !running_legacy && !running_stock && !pending_restart),
    };
    let has_err = a.error_at > 0 && !a.error.is_empty();
    // F135: the node confirmed at startup that the bounded statements cache could not be
    // compacted and it continues with the stock unbounded index (WP2 C3 review: the active
    // detail must not say "Statements cache bounded to 256 MiB" in that case, and the node only
    // retries the compaction at its next start — no background retry runs after the reset).
    let cache_failed_now = o.running_known && o.running.cache_failed && o.running.cache_mb.is_none();
    let active_detail = |kind: &str| -> String {
        match kind {
            "saver" => "Full proofs are kept for the latest 20,160 blocks (seven days). Older proofs are rewritten to digest form and may be removed; a reorganisation deeper than 20,160 blocks is not followed.".into(),
            "one-day" => format!(
                "One-day profile (upstream z0 3.0.0 default): full proofs are kept for the latest 2,880 blocks (about one day). Older proofs are removed; a reorganisation deeper than that is not followed.{}",
                if cache_failed_now { "" } else { " Statements cache bounded to 256 MiB." }
            ),
            _ => "Proof pruning is active with a custom storage policy — see Effective policy.".into(),
        }
    };
    let unsupported = "The data filesystem does not support hole punching, so pruning cannot release space on this volume.";
    let legacy_detail = "Gabara Storage Saver is off. Stock retention (z0 2.2.0): full proofs are kept for the latest 40,320 blocks (two weeks) and are only pruned below the assume-valid checkpoint; statements cache unbounded.";
    let stock_detail = "Gabara Storage Saver is off. Stock default of z0 3.0.0: one day of proofs (2,880 blocks) and an unbounded statements cache.";
    let archive_detail = "Archive mode is on: every block is kept with its proofs; nothing is pruned.";
    let pending_disable = || -> (&'static str, &'static str, String) { ("pending", "pending-restart", "Restart required to finish disabling Storage Saver.".into()) };
    // F025: the node runs but its storage policy cannot be confirmed (replaying, or no startup
    // banner from the current z0d): never claim Active, Disabled or that a restart is applied.
    let unconfirmed = |o: &SaverObs| -> (&'static str, &'static str, String) {
        let d = if o.replay_active {
            "Activation pending — the node is replaying its saved blocks; the running storage policy is confirmed when the replay finishes. No restart is requested."
        } else {
            "Activation pending — the running node's storage policy cannot be confirmed yet (no startup banner from the current z0d in logs/z0d.log). No restart is requested until it is."
        };
        ("pending", "pending-unconfirmed", d.into())
    };
    // A data/z0d.json read/parse/write error is reported as Error before any ownership branch
    // (a corrupt file must not be described as a kept custom configuration).
    let z0d_err = has_err && (a.error.starts_with("data/z0d.json") || a.error.starts_with("cannot read data/z0d.json") || a.error.starts_with("cannot write data/z0d.json"));
    let (state, sub, mut detail): (&str, &str, String) = if z0d_err {
        ("error", "error", a.error.clone())
    } else if desired == Some(false) {
        if custom_policy && o.configured.archive {
            ("disabled", "archive", archive_detail.into())
        } else if custom_policy {
            ("disabled", "custom", "Gabara Storage Saver is off. The storage policy in data/z0d.json is a custom configuration (or was edited outside Storage Saver); it is kept unchanged — Storage Saver does not modify or overwrite it; no restart is requested. Edit data/z0d.json by hand to change it.".into())
        } else if pending_restart {
            pending_disable()
        } else if o.configured.archive || running_archive {
            ("disabled", "archive", archive_detail.into())
        } else if running_legacy || config_is_legacy_stock(&o.configured) {
            ("disabled", "stock-legacy", legacy_detail.into())
        } else if running_stock || config_is_stock_one_day(&o.configured) {
            ("disabled", "stock-one-day", stock_detail.into())
        } else if running_prune {
            pending_disable()
        } else {
            ("disabled", "disabled", "Gabara Storage Saver is off.".into())
        }
    } else if desired == Some(true) {
        if owner_managed {
            let d = if o.configured.archive {
                "Storage Saver stood down: archive mode is on in data/z0d.json (or the storage settings were edited outside the app). Archive mode is kept and is never removed automatically; the node is not restarted. Edit data/z0d.json by hand, or explicitly choose a Storage Saver profile, to enable Storage Saver again."
            } else if config_is_legacy_stock(&o.configured) && cfg_managed {
                "Storage Saver stood down: the storage policy in data/z0d.json is the z0 2.2.0 stock retention profile (40,320 blocks, pruned only below the checkpoint). It is kept and is not overwritten; no restart is requested. Choose a Storage Saver profile explicitly, or edit data/z0d.json, to let Storage Saver manage storage again."
            } else {
                "Storage Saver stood down: the storage policy in data/z0d.json is not the profile Storage Saver last wrote (custom pruning keys, a hand edit, or a command-line prune flag). The configured policy is kept and is not overwritten; no restart is requested. Edit data/z0d.json by hand, or explicitly choose a Storage Saver profile, to let Storage Saver manage storage again."
            };
            ("disabled", if o.configured.archive { "archive" } else { "custom" }, d.into())
        } else if running_target && !pending_restart {
            if !last_prune_error.is_empty() {
                ("error", "failing", last_prune_error.to_string())
            } else if punch_supported == Some(false) {
                ("error", "unsupported", unsupported.into())
            } else if o.low_storage_stop {
                ("pending", "pending-restart", "Low-storage stop is active — the node is paused to protect your data; Storage Saver applies when it resumes.".into())
            } else {
                ("active", "active", active_detail(if target_depth == SAVER_DEPTH { "saver" } else { "one-day" }))
            }
        } else if has_err && !running_target {
            ("error", "error", a.error.clone())
        } else if a.verified_at == 0 {
            let d = if !o.node_running {
                "Waiting for the node to start and finish its initial sync with the network."
            } else if !o.rpc_ok {
                "Waiting for the node RPC — initial sync has not finished yet."
            } else if !caught {
                "Waiting for initial sync — the node has not caught up with the network yet."
            } else {
                "Verifying the caught-up node before activating Storage Saver (peers connected, fresh tip, blocks advancing)."
            };
            ("waiting", "waiting-sync", d.into())
        } else if o.node_running && !o.running_known && !o.node_user_stopped && !o.low_storage_stop {
            unconfirmed(o).into()
        } else {
            let d = if o.wallet_busy {
                "Activation pending — deferred while a wallet operation is in progress.".into()
            } else if o.voter_voting_recent {
                "Activation pending — deferred during voting duties.".into()
            } else if o.replay_active {
                "Activation pending — deferred while the node replays its stored blocks after the update.".into()
            } else if !o.node_running {
                "Activation pending — the saved Storage Saver profile applies when the node starts.".into()
            } else if o.node_user_stopped || o.low_storage_stop {
                "Activation pending — the node is stopped; Storage Saver applies when it starts again.".into()
            } else {
                "Activation pending — one graceful node restart applies the saved Storage Saver profile.".into()
            };
            ("pending", "pending-activate", d)
        }
    } else if running_archive {
        ("disabled", "archive", archive_detail.into())
    } else if running_legacy {
        ("disabled", "stock-legacy", legacy_detail.into())
    } else if running_stock && !pending_restart {
        ("disabled", "stock-one-day", stock_detail.into())
    } else if running_saver || running_one_day {
        if !last_prune_error.is_empty() {
            ("error", "failing", last_prune_error.to_string())
        } else if punch_supported == Some(false) {
            ("error", "unsupported", unsupported.into())
        } else if pending_restart {
            ("pending", "pending-restart", "Saved settings differ from the running node. Restart the node to apply the saved profile.".into())
        } else {
            ("active", "active", active_detail(if running_saver { "saver" } else { "one-day" }))
        }
    } else if running_prune {
        if !last_prune_error.is_empty() {
            ("error", "failing", last_prune_error.to_string())
        } else if punch_supported == Some(false) {
            ("error", "unsupported", unsupported.into())
        } else if pending_restart {
            ("pending", "pending-restart", "Saved settings differ from the running node. Restart the node to apply the saved profile.".into())
        } else {
            ("active", "active", active_detail("custom"))
        }
    } else if o.node_running && !o.running_known && !o.node_user_stopped && !o.low_storage_stop && (config_pruning_on(&o.configured) || o.configured.archive) {
        unconfirmed(o).into()
    } else if config_pruning_on(&o.configured) || o.configured.archive {
        let d = if o.node_running {
            "Saved settings differ from the running node. Restart the node to apply the saved profile."
        } else {
            "The saved Storage Saver profile applies when the node starts."
        };
        ("pending", "pending-restart", d.into())
    } else {
        ("disabled", "disabled", "Gabara Storage Saver is off.".into())
    };
    // F135: the node confirmed at startup that the bounded statements cache could not be
    // compacted and it continues with the stock unbounded index: say so in the active detail.
    // The node does not retry in this process (the compaction thread runs only while a limit is
    // active); the next node start retries the compaction.
    if state == "active" && cache_failed_now {
        detail.push_str(" Statements cache is unbounded: compaction failed at startup and the node continues with the stock index (it retries at the next node start).");
    }
    let label = match state {
        "active" => "Active",
        "waiting" => "Waiting for initial sync",
        "pending" => "Activation pending",
        "error" => "Error",
        _ => "Disabled",
    };
    let user = match a.user_on {
        Some(true) => "on",
        Some(false) => "off",
        None => "auto",
    };
    let (pdepth, pwithout, pcache) = if run.known && !run.archive {
        (run.depth.unwrap_or(DEFAULT_PRUNE_DEPTH), !run.checkpoint_only, run.cache_mb.unwrap_or(0))
    } else if let Some(d) = config_depth(&o.configured) {
        (d, !o.configured.checkpoint_only, o.configured.cache_mb.unwrap_or(0))
    } else if o.configured.archive {
        (0, false, 0)
    } else {
        (DEFAULT_PRUNE_DEPTH, true, 0)
    };
    J::Obj(vec![
        ("state".into(), J::Str(state.into())),
        ("label".into(), J::Str(label.into())),
        ("sub".into(), J::Str(sub.into())),
        ("detail".into(), J::Str(detail)),
        ("switch_on".into(), J::Bool(switch_on)),
        ("auto".into(), J::Bool(a.auto)),
        ("user".into(), J::Str(user.into())),
        ("verified".into(), J::Bool(a.verified_at > 0)),
        ("attempts".into(), J::Num(a.attempts as f64)),
        ("error".into(), if has_err { J::Str(a.error.clone()) } else { J::Null }),
        ("caught_up".into(), J::Bool(caught)),
        ("profile_depth".into(), J::Num(target_depth as f64)),
        ("profile".into(), J::Obj(vec![
            ("prune_depth".into(), J::Num(pdepth as f64)),
            ("prune_without_finality".into(), J::Bool(pwithout)),
            ("statements_cache_mb".into(), J::Num(pcache as f64)),
        ])),
        ("custom_policy".into(), J::Bool(custom_policy)),
        ("saver_managed".into(), J::Bool(cfg_managed)),
    ])
}

/// The permanent ON/OFF switch: persist the explicit user decision. The tick (run by status())
/// applies or removes the profile and performs at most one controlled graceful restart.
fn saver_set_enabled(b: &Arc<Base>, enabled: bool) -> Result<(), String> {
    let _g = b.saver_lock.lock().unwrap_or_else(|e| e.into_inner());
    let root = &b.root;
    let now = now_unix();
    let mut a = saver_auto_load(root).unwrap_or_else(|| SaverAuto { auto: read_install_fresh(root) == Some(true), initialized_at: now, ..Default::default() });
    a.user_on = Some(enabled);
    // Explicit ON = the seven-day Storage Saver profile (20,160 blocks); OFF clears the chosen
    // profile (the tick then writes the 2.2.0 stock retention).
    a.profile_depth = if enabled { SAVER_DEPTH } else { 0 };
    // An explicit ON may replace the exact owner-managed configuration once (confirmed by the
    // UI dialog); OFF never claims or rewrites a custom/archive configuration.
    if enabled {
        saver_record_claim(root, &mut a);
    } else {
        a.claim.clear();
    }
    a.attempts = 0;
    a.attempt_last_at = 0;
    a.error.clear();
    a.error_at = 0;
    if !enabled {
        a.verified_at = 0;
        a.verify_since = 0;
        a.verify_height = 0;
    }
    if a.initialized_at == 0 {
        a.initialized_at = now;
    }
    if saver_auto_save(root, &a) {
        Ok(())
    } else {
        Err("cannot write run/saver.auto.json".into())
    }
}

/// Optional storage profile choice for existing installations (POST /api/storage/profile):
/// "one-day" arms the one-day profile (2,880 blocks + 256 MiB cache, the upstream z0 3.0.0
/// default depth) as an explicit, consented choice; "seven-day" is the Storage Saver ON
/// profile; "stock" is Storage Saver OFF (2.2.0 stock retention, 40,320 blocks checkpoint-only).
fn saver_set_profile(b: &Arc<Base>, depth: u64) -> Result<(), String> {
    let _g = b.saver_lock.lock().unwrap_or_else(|e| e.into_inner());
    let root = &b.root;
    let now = now_unix();
    let mut a = saver_auto_load(root).unwrap_or_else(|| SaverAuto { auto: read_install_fresh(root) == Some(true), initialized_at: now, ..Default::default() });
    a.user_on = Some(true);
    a.profile_depth = depth;
    // An explicit profile choice may replace the exact owner-managed configuration once.
    saver_record_claim(root, &mut a);
    a.attempts = 0;
    a.attempt_last_at = 0;
    a.error.clear();
    a.error_at = 0;
    // An explicit profile choice is applied at once (no 10-minute caught-up verification wait).
    if a.verified_at == 0 {
        a.verified_at = now;
    }
    if a.initialized_at == 0 {
        a.initialized_at = now;
    }
    if saver_auto_save(root, &a) {
        Ok(())
    } else {
        Err("cannot write run/saver.auto.json".into())
    }
}

fn status(b: &Arc<Base>) -> String {
    let root = &b.root;
    let rpc_tok = read_token(root);
    let info = if rpc_tok.is_empty() { None } else { rpc(&rpc_tok, "getinfo") };
    let stall = if rpc_tok.is_empty() { None } else { rpc(&rpc_tok, "getstallreport") };
    let staking_rpc = if rpc_tok.is_empty() { None } else { rpc(&rpc_tok, "getstakinginfo") };
    // Active payment/stake-air suites for the wallet's prover-readiness display (and the CLI
    // job builder uses the same parser).
    let pay_suites = if rpc_tok.is_empty() { None } else { rpc(&rpc_tok, "getpaymentsuites") };
    let stake_suites = if rpc_tok.is_empty() { None } else { rpc(&rpc_tok, "getstakesuites") };
    // v3.2.0: finality parameters (`getfinality.params.key_period_blocks` / `weekly_from`) for
    // the recovery voter path and diagnostics. Only asked when the node already answered
    // getinfo, so an offline node costs no extra timeout.
    let finality_rpc = if info.is_some() { rpc(&rpc_tok, "getfinality") } else { None };
    let node_pa2_active = pay_suites.as_ref().and_then(|r| wallet::parse_active_suite(r, "pa2"));
    let node_sa2_active = stake_suites.as_ref().and_then(|r| wallet::parse_active_suite(r, "sa2"));
    // The Android app's watchdog writes run/manager.state every 30 s with the battery, thermal,
    // uptime and CPU telemetry that the app sandbox can read (the dashboard's own /proc/stat,
    // /proc/uptime and dumpsys calls are denied on Android 16 and simply come back empty).
    let mstate = json_or_null(fs::read_to_string(root.join("run/manager.state")).ok());
    let mnum = |k: &str| mstate.get(k).and_then(|v| v.f());
    let mbool = |k: &str| mstate.get(k).and_then(|v| v.b()).unwrap_or(false);
    let mstr = |k: &str| mstate.get(k).and_then(|v| v.s().map(|s| s.to_string())).unwrap_or_default();

    let z0d_pids = pids_named("z0d");
    let voter_pids = pids_named("z0-voter");
    let miner_pids = pids_named("z0-miner");
    let dash_pids = pids_named("z0-dashboard");
    // Build information: the app version (run/app-version written by NodeService, else the
    // compile-time Z0_BUILD_VERSION) and the upstream z0 release the app was bundled against.
    let app_version = fs::read_to_string(root.join("run/app-version"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| BUILD_VERSION.to_string());
    let upstream_z0 = fs::read_to_string(root.join("data/installed-releases.json"))
        .ok()
        .and_then(|s| parse_json(&s).ok())
        .and_then(|j| j.get("z0-Network/z0").and_then(|v| v.s().map(|s| s.to_string())))
        .unwrap_or_default();
    // Embedded core version of this app build (run/core-version written by the v3 migration,
    // else manager.state), the version the running z0d reports in getinfo, and the first-replay
    // progress / migration state the Android service reports in run/manager.state.
    let core_version = fs::read_to_string(root.join("run/core-version"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let s = mstr("core_version");
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        })
        .unwrap_or_default();
    let core_running_version = info
        .as_ref()
        .and_then(|i| i.get("version"))
        .and_then(|v| v.s().map(|s| s.to_string()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| mstr("core_running_version"));
    // D1: the replay flags and the manager.state progress evidence are trusted only while the
    // state is fresh (written every 30 s; 90 s tolerance). A stale manager.state is ignored.
    let mstate_updated = mnum("updated").unwrap_or(0.0);
    let now_stat = now_unix() as f64;
    let mstate_fresh = mstate_updated > 0.0 && now_stat >= mstate_updated && now_stat - mstate_updated <= MANAGER_STATE_FRESH_SECS as f64;
    let mstate_replay = mstate_fresh && mbool("replay_active");
    // F025: the log detector is independent of manager.state: a "z0d: loading blocks " line
    // after the last startup/height/P2P/RPC line while a z0d process exists is a replay even
    // when manager.state is missing or stale.
    let log_path = root.join("logs/z0d.log");
    let log_mtime = fs::metadata(&log_path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    let log_replaying = !z0d_pids.is_empty() && log_shows_replay(&tail_file(&log_path, 256_000));
    let replay_active = mstate_replay || log_replaying;
    let replay_kind = if mstate_replay {
        match mstr("replay_kind").as_str() {
            "first_after_update" | "restart" => mstr("replay_kind"),
            _ => String::new(),
        }
    } else {
        String::new()
    };
    let replay_percent = if mstate_replay { mnum("replay_percent") } else { None };
    let replayed_blocks = mnum("replayed_blocks");
    let migration = json_or_null(fs::read_to_string(root.join("run/migration-v3.json")).ok());
    // WP2 C2 (D3/F108): the keeper heartbeat tri-state and pid-matched, fresh manager.state
    // uptimes (an old process's uptime is never shown for a respawned process).
    let now_c2 = now_unix();
    let (keeper_alive, keeper_age) = keeper_state(root, now_c2);
    let z0d_uptime = z0d_pids.first().and_then(|p| proc_uptime_secs(*p))
        .or_else(|| mstate_uptime(&mstate, "z0d_pid", "z0d_uptime_s", "z0d_uptime_at", z0d_pids.first().copied(), now_c2));
    let voter_uptime = voter_pids.first().and_then(|p| proc_uptime_secs(*p))
        .or_else(|| mstate_uptime(&mstate, "voter_pid", "voter_uptime_s", "voter_uptime_at", voter_pids.first().copied(), now_c2));
    let dash_uptime = dash_pids.first().and_then(|p| proc_uptime_secs(*p))
        .or_else(|| mstate_uptime(&mstate, "dashboard_pid", "dash_uptime_s", "dash_uptime_at", dash_pids.first().copied(), now_c2));
    let miner_uptime = miner_pids.first().and_then(|p| proc_uptime_secs(*p))
        .or_else(|| mstate_uptime(&mstate, "miner_pid", "miner_uptime_s", "miner_uptime_at", miner_pids.first().copied(), now_c2));

    // --- CPU: delta of /proc/stat ---
    let mut cpu_pct = J::Null;
    if let Ok(stat) = fs::read_to_string("/proc/stat") {
        if let Some(line) = stat.lines().next() {
            let v: Vec<u64> = line.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
            if v.len() >= 4 {
                let idle = v[3] + v.get(4).copied().unwrap_or(0);
                // Fields: user nice system idle iowait irq softirq steal guest guest_nice. guest is
                // already included in user/nice, so summing all fields double counted it (CPU% > 100).
                let total: u64 = v.iter().take(8).sum();
                let mut g = b.cpu.lock().unwrap_or_else(|e| e.into_inner());
                if let Some((t0, tot0, id0)) = *g {
                    let dt = total.saturating_sub(tot0);
                    let di = idle.saturating_sub(id0);
                    if dt > 0 && t0.elapsed() >= Duration::from_millis(200) {
                        cpu_pct = J::Num(((dt - di) as f64) * 100.0 / dt as f64);
                        *g = Some((Instant::now(), total, idle));
                    } else if let Some(n) = cpu_pct.f() {
                        cpu_pct = J::Num(n);
                    }
                } else {
                    *g = Some((Instant::now(), total, idle));
                }
            }
        }
    }

    // WP2 C2 (F083): CPU value + honest source label ("device" all cores on a desktop, "z0d"
    // one core = 100 % from the app telemetry on Android, null when neither is available).
    let (cpu_pct, cpu_source) = cpu_with_source(cpu_pct, mnum("cpu_percent"));

    // --- memory ---
    let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let kv = |k: &str| -> Option<f64> {
        meminfo.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<f64>().ok())
    };
    let mem_total = kv("MemTotal:").unwrap_or(0.0);
    let mem_avail = kv("MemAvailable:").unwrap_or(0.0);
    let swap_total = kv("SwapTotal:").unwrap_or(0.0);
    let swap_free = kv("SwapFree:").unwrap_or(0.0);

    // --- uptime / load ---
    let uptime: f64 = uptime_secs(now_unix()).filter(|v| *v > 1.0).or_else(|| mnum("uptime_secs")).unwrap_or(0.0);
    let load = fs::read_to_string("/proc/loadavg").unwrap_or_default();

    // --- storage (df -k of the base dir) ---
    let df = cmd_out("df", &["-k", &root.to_string_lossy()]);
    let (stor_total, stor_used, stor_avail) = df.lines().last().map(|l| {
        let p: Vec<&str> = l.split_whitespace().collect();
        let g = |i: usize| p.get(i).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
        (g(1), g(2), g(3))
    }).unwrap_or((0.0, 0.0, 0.0));

    // --- battery ---
    // On Android the app sandbox cannot run dumpsys/ip (they always come back empty) and the
    // app's manager.state already carries battery, thermal and power telemetry. Skipping the
    // forks there avoids spawning short-lived helper children on every status request (each fork
    // briefly carries the z0-dashboard cmdline, which the service's duplicate check must ignore).
    let on_android = cfg!(target_os = "android");
    let bat = if on_android { String::new() } else { cmd_out("dumpsys", &["battery"]) };
    let bfield = |k: &str| -> Option<String> {
        bat.lines().find(|l| l.trim_start().starts_with(k)).and_then(|l| l.split(':').nth(1)).map(|s| s.trim().to_string())
    };
    let bat_level = bfield("level:").and_then(|s| s.parse::<f64>().ok()).or_else(|| mnum("battery_level"));
    let bat_temp = bfield("temperature:").and_then(|s| s.parse::<f64>().ok()).map(|t| t / 10.0).filter(|t| *t >= 0.0).or_else(|| mstate_reading(&mstate, "battery_temp"));
    let bat_status = bfield("status:").and_then(|s| s.parse::<u32>().ok()).map(|s| match s {
        2 => "charging",
        3 => "discharging",
        4 => "not charging",
        5 => "full",
        _ => "unknown",
    }).or_else(|| {
        let s = mstr("battery_status");
        match s.as_str() {
            "" => None,
            "charging" => Some("charging"),
            "discharging" => Some("discharging"),
            "not charging" => Some("not charging"),
            "full" => Some("full"),
            _ => Some("unknown"),
        }
    });
    let bat_usb = bat.lines().any(|l| l.contains("USB powered: true")) || mbool("usb_powered");
    let bat_ac = bat.lines().any(|l| l.contains("AC powered: true")) || mbool("ac_powered");

    // --- thermal ---
    let therm = if on_android { String::new() } else { cmd_out("dumpsys", &["thermalservice"]) };
    let mut tstatus: Option<f64> = None;
    let mut temps: Vec<(String, f64)> = Vec::new();
    let mut in_hal = false;
    for l in therm.lines() {
        let t = l.trim();
        if let Some(r) = t.strip_prefix("Thermal Status:") {
            tstatus = r.trim().parse::<f64>().ok();
        }
        if t.starts_with("Current temperatures from HAL") {
            in_hal = true;
            continue;
        }
        if in_hal && t.starts_with("TemperatureThreshold") {
            in_hal = false;
        }
        if in_hal && t.contains("mValue=") {
            let val = t.split("mValue=").nth(1).and_then(|x| x.split(',').next()).and_then(|x| x.parse::<f64>().ok());
            let name = t.split("mName=").nth(1).and_then(|x| x.split(',').next()).map(|s| s.to_string());
            if let (Some(v), Some(n)) = (val, name) {
                if v > -10.0 {
                    temps.push((n, v));
                }
            }
        }
    }
    let tstatus = tstatus.or_else(|| mstate_reading(&mstate, "thermal"));

    // --- wifi ip ---
    let ipout = if on_android { String::new() } else { cmd_out("ip", &["-o", "-4", "addr", "show", "wlan0"]) };
    let ip = ipout.split("inet ").nth(1).and_then(|x| x.split('/').next()).unwrap_or("").to_string();

    // --- logs ---
    // F091: every log tail returned by /api/status is redacted at this API boundary (the raw
    // files on disk are not rewritten).
    let secrets = log_secrets(b);
    let zlog = insights::redact_log(&tail_file(&root.join("logs/z0d.log"), 60_000), &secrets);
    let last_lines: Vec<&str> = zlog.lines().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect();
    let err_lines: Vec<&str> = zlog
        .lines()
        .filter(|l| {
            let l = l.to_ascii_lowercase();
            l.contains("error") || l.contains("refused") || l.contains("failed") || l.contains("panic") || l.contains("stalled") || l.contains("warn") || l.contains("fatal")
        })
        .rev()
        .take(25)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    // voter output is inherited into z0d.log: lines "key <n>: <status>"
    let mut votes_lines: Vec<&str> = zlog.lines().filter(|l| l.trim_start().starts_with("key ")).collect();
    votes_lines.sort();
    votes_lines.dedup();
    let last_vote = zlog.lines().rev().find(|l| l.trim_start().starts_with("key ")).unwrap_or("").trim().to_string();
    let voter_waiting = zlog.lines().rev().take(50).any(|l| l.contains("waiting for z0d"));
    // miner hashrate / shares from logs/miner.log (real z0-miner output only — see the parser).
    // WP3 F036: the hashrate is reported only while the miner is running AND its last status
    // line is fresh (<= 60 s); share counters are kept but labelled as the last run in the UI.
    let mlog_path = root.join("logs/miner.log");
    let mlog_mtime = fs::metadata(&mlog_path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64);
    let mlog = tail_file(&mlog_path, 40_000);
    let (mr_hashrate_mh, m_sent, m_ok, m_bad, m_z0blk, m_fresh) = parse_miner_log_status(&mlog, now_c2 as i64, mlog_mtime);
    let miner_running = !miner_pids.is_empty();
    let hashrate_mh = if miner_running && m_fresh { mr_hashrate_mh } else { None };
    // WP3 F004 (D2): run/miner.want is the owner's enabled request (one-shot: Stop miner,
    // stop-all and service destroy delete it); the live file is authoritative over the
    // manager.state sample.
    let miner_want = root.join("run/miner.want").exists();
    // WP3 F005: saved config (run/miner.json) vs the arguments the running miner was spawned
    // with (run/miner.active.json, written by NodeService.startMiner).
    let opt_json = |name: &str| -> Option<J> { fs::read_to_string(root.join(name)).ok().and_then(|s| parse_json(&s).ok()) };
    let miner_cfg_j: Option<J> = opt_json("run/miner.json");
    let miner_has_address = miner_cfg_j.as_ref().and_then(|j| j.get("address")).and_then(|v| v.s()).map(|a| !a.trim().is_empty()).unwrap_or(false);
    let miner_active: Option<J> = match opt_json("run/miner.active.json") {
        Some(a) if miner_running => {
            let pid_ok = match a.get("pid").and_then(|v| v.f()) {
                Some(p) if p > 0.0 => miner_pids.first().map(|m| *m as f64 == p).unwrap_or(false),
                _ => true,
            };
            let has_addr = a.get("address").and_then(|v| v.s()).map(|s| !s.trim().is_empty()).unwrap_or(false);
            if pid_ok && has_addr { Some(a) } else { None }
        }
        _ => None,
    };
    let miner_pending_restart = match (&miner_cfg_j, &miner_active) {
        (Some(c), Some(a)) if miner_running => miner_restart_pending(c, a),
        _ => false,
    };
    let perf_j = perf_load(root);
    // WP3 F088: the effective CPU workers (configured, capped by the Performance profile).
    let saved_workers = miner_cfg_j.as_ref().map(|c| (c.get("cpu_workers").and_then(|v| v.f()).unwrap_or(1.0) as u64).clamp(1, 64) as u32).unwrap_or(1);
    let (eff_workers, perf_cap, perf_cap_profile) = if let Some(a) = &miner_active {
        // WP3 review fix (F088): the active file's cap counts only when it reduced the workers.
        active_miner_workers(a)
    } else {
        match perf_miner_cap(&perf_j) {
            Some((cap, prof)) if cap < saved_workers => (cap, Some(cap), Some(prof)),
            _ => (saved_workers, None, None),
        }
    };
    let miner_temp_limit = miner_temp_limit_effective(miner_cfg_j.as_ref());

    // finality from getinfo
    let fin = info.as_ref().and_then(|i| i.get("finality"));
    let weekly = fin.and_then(|f| f.get("weekly"));
    let staking = info.as_ref().and_then(|i| i.get("staking"));
    let height = info.as_ref().and_then(|i| i.get("height")).cloned().unwrap_or(J::Null);
    let peers = info.as_ref().and_then(|i| i.get("peers")).cloned().unwrap_or(J::Null);
    let lane_age = stall.as_ref().and_then(|s| s.get("lanes")).and_then(|l| {
        let mut ages: Vec<f64> = Vec::new();
        if let J::Arr(a) = l {
            for x in a {
                if let Some(age) = x.get("age").and_then(|v| v.f()) {
                    ages.push(age);
                }
            }
        }
        ages.into_iter().fold(None, |m: Option<f64>, a| Some(m.map_or(a, |m| m.min(a))))
    });
    let moving = stall.as_ref().and_then(|s| s.get("stalled")).cloned();

    // ---- storage & pruning monitoring (Phase 14.7) ----
    let chain_path = root.join("data/blocks.z0");
    let (chain_logical, chain_alloc) = file_sizes(&chain_path);
    let reclaimed = chain_logical.saturating_sub(chain_alloc);
    let (stmts_bytes, _) = file_sizes(&root.join("data/blocks.z0.statements"));
    let (ckpt_bytes, _) = file_sizes(&root.join("data/checkpoint.z0"));
    let (prune_journal_bytes, _) = file_sizes(&root.join("data/blocks.z0.prune"));
    let tip_h = info.as_ref().and_then(|i| i.get("height")).and_then(|v| v.f()).map(|v| v as u64).unwrap_or(0);
    note_sample(b, chain_logical, stor_avail as u64, chain_alloc, tip_h);
    let (growth_mbd, growth_win, chain_alloc_mbd, chain_alloc_win, blocks_per_day_measured) = {
        let q = b.storage.samples.lock().unwrap_or_else(|e| e.into_inner());
        let nowu = now_unix();
        let (g, w) = growth_rate(&q, nowu).map_or((None, 0u64), |(r, w)| (Some(r), w));
        let (ca, cw) = chain_alloc_growth_rate(&q, nowu).map_or((None, 0u64), |(r, w)| (Some(r), w));
        (g, w, ca, cw, blocks_per_day_rate(&q, nowu))
    };
    // v3.2.0: status() never walks blocks.z0 synchronously. The background worker maintains the
    // incremental store index (first walk on start, then appended records + first-whole check).
    let (scan_tried, scan_index): (bool, Option<StoreIndex>) = {
        let g = b.storage.scan.lock().unwrap_or_else(|e| e.into_inner());
        (g.0, g.1.clone())
    };
    let scan: Option<StoreScan> = scan_index.as_ref().filter(|i| !i.truncated).map(|i| i.to_scan());
    let punch_supported: Option<bool> = {
        let mut g = b.storage.punch.lock().unwrap_or_else(|e| e.into_inner());
        punch_cached(&mut g, now_unix(), || probe_punch(&root.join("data")))
    };
    // Storage Saver (Gabara storage feature): the configured policy comes from the z0d command
    // line + data/z0d.json; the policy actually loaded by the running node comes from its latest
    // startup banner in logs/z0d.log. Active state is reported only when the running node agrees
    // with the configuration; a difference is "restart required", never a fully active profile.
    let configured = prune_config(root, &z0d_pids);
    let running = if z0d_pids.is_empty() {
        RunningPruneConfig::default()
    } else {
        read_last_startup_block(&log_path).map(|b| parse_running_prune_block(&b)).unwrap_or_default()
    };
    // F025 + WP2 C3 review: the startup banner counts as the running policy only when it was
    // written by the current z0d process: not older than its start time (2 s tolerance), using
    // /proc on a desktop or the app's pid-matched fresh uptime sample from run/manager.state on
    // Android (z0d_uptime, computed above); when neither is available, not older than the first
    // time this dashboard observed the pid (a pre-existing banner from the previous process is
    // never current). It must also not be inside the store-open replay (loading blocks / a
    // replay that started with "checkpoint not used").
    let z0d_first_seen = {
        let mut g = b.first_seen.lock().unwrap_or_else(|e| e.into_inner());
        g.observe(z0d_pids.first().copied(), Instant::now(), now_unix())
    };
    let banner_current = !z0d_pids.is_empty() && banner_is_current(z0d_uptime, log_mtime, now_unix(), z0d_first_seen);
    let running_known = !z0d_pids.is_empty() && running.known && banner_current && !log_replaying;
    let prune_running_source = if running_known { "z0d-startup-log" } else if log_replaying { "replaying" } else { "unavailable" };
    let pending_restart = !z0d_pids.is_empty() && running_known && !prune_policy_matches(&configured, &running);
    let cfg_depth: Option<u64> = config_depth(&configured);
    let applied = if running_known {
        PruneConfig {
            depth: running.depth,
            archive: running.archive,
            explicit: running.explicit,
            without_finality: running.without_finality,
            checkpoint_only: running.checkpoint_only,
            cache_mb: running.cache_mb,
        }
    } else {
        configured.clone()
    };
    let archive = applied.archive;
    let checkpoint_only = applied.checkpoint_only;
    let explicit_depth = applied.explicit;
    // z0 3.0.0: every non-archive node drops proofs past the checkpoint; only the legacy
    // checkpoint-only rule (`prune_without_finality: false`) stays below the checkpoint.
    let without_finality = !archive && !checkpoint_only;
    let prune_depth: Option<u64> = config_depth(&applied);
    let cache_mb: Option<u64> = applied.cache_mb;
    let fin_h = fin.and_then(|f| f.get("finalized_height")).and_then(|v| v.f()).map(|v| v as u64).unwrap_or(0);
    let tip_h = info.as_ref().and_then(|i| i.get("height")).and_then(|v| v.f()).map(|v| v as u64).unwrap_or(0);
    // Pruning is active on every non-archive node (depth default 2,880 blocks; 40,320 with the
    // legacy checkpoint-only rule). `prune_experimental` is kept for the status schema: an
    // explicit depth pruned past the checkpoint.
    let prune_experimental = !archive && explicit_depth && !checkpoint_only;
    let prune_enabled = !archive;
    let eligible = eligible_height_for(tip_h, archive, checkpoint_only, prune_depth);
    // F091/G8: the prune scan reads the REDACTED z0d.log tail (last_prune_event /
    // last_prune_error are returned by /api/status and copied into storage_saver.detail).
    let plog = insights::redact_log(&tail_file(&root.join("logs/z0d.log"), 400_000), &secrets);
    let (last_prune_event, last_prune_error, prune_events_len) = prune_log_summary(&plog);
    let reclaimed_logged = parse_reclaimed_log_bytes(&plog);
    let fs_type = fs_type_of(&root.join("data"));
    let free_mb = stor_avail / 1024.0;
    let (days_left, full_at) = match growth_mbd {
        Some(r) if r > 0.0 && free_mb > 0.0 => (J::Num(free_mb / r), J::Num(now_unix() as f64 + free_mb / r * 86_400.0)),
        _ => (J::Null, J::Null),
    };
    let num_or_null = |v: Option<u64>| v.map(|x| J::Num(x as f64)).unwrap_or(J::Null);
    let os_s = |v: &str| if v.is_empty() { J::Null } else { J::Str(v.to_string()) };

    // ---- storage optimisation model (RC9): original vs optimised growth and lifespan ----
    // The app's StoragePolicy (manager.state.storage) measures physical allocated growth; the
    // dashboard's own samples measure the logical file growth (every appended block lengthens
    // blocks.z0 even when old records are rewritten in place, so the logical rate is the
    // unpruned append rate). When pruning is active and the allocated forecast is stable
    // ("estimate"), that measured physical rate is the optimised growth; otherwise the optimised
    // rate is modelled from the digest-form records in the store's recent window:
    //   per day = (digest record bytes + statements index bytes) x blocks/day
    // where statements bytes/block = digest record bytes - seal bytes + 23 (header + entry check
    // overhead; measured 36,647 B against 39,549.5 - 2,925.6 + 23 = 36,646.9 B on 2026-12-29).
    let est = mstate.get("storage");
    let est_f = |k: &str| est.and_then(|e| e.get(k)).and_then(|v| v.f()).filter(|v| v.is_finite());
    let est_s = |k: &str| est.and_then(|e| e.get(k)).and_then(|v| v.s().map(|s| s.to_string())).unwrap_or_default();
    let phys_state = est_s("forecast_state");
    // F076: keep fractional measured values (tiny positive rates and 0.0 days included); they
    // are used only in the "estimate" state (flat/shrinking/variable carry null).
    let phys_mbd = est_f("physical_mb_per_day");
    let phys_days_stop = est_f("days_to_stop_physical");
    let g_p = measured_physical_growth(&phys_state, phys_mbd);
    let l_p = measured_physical_lifespan(&phys_state, phys_days_stop);
    let est_days_stop = est_f("days_to_stop").filter(|v| *v > 0.0);
    let stop_threshold_mb = est_f("stop_threshold_mb").unwrap_or(5120.0);
    let avail_mb = est_f("available_mb").unwrap_or(free_mb);
    let bps = info
        .as_ref()
        .and_then(|i| i.get("block_target_seconds"))
        .and_then(|v| v.f())
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(30.0);
    let blocks_per_day = 86_400.0 / bps;
    let recent_whole_mean = scan.and_then(|s| (s.recent_whole_count > 0).then(|| s.recent_whole_bytes as f64 / s.recent_whole_count as f64));
    let recent_digest_mean = scan.and_then(|s| (s.recent_digest_count > 0).then(|| s.recent_digest_bytes as f64 / s.recent_digest_count as f64));
    let recent_digest_seal_mean = scan.and_then(|s| (s.recent_digest_count > 0).then(|| s.recent_digest_seal_bytes as f64 / s.recent_digest_count as f64));
    // When no digest record is in the recent window (stock pruning: the existing digest records
    // are old), fall back to the mean over all stored digest records for the projection and
    // label that source distinctly (they are an older, smaller cohort).
    let all_digest_mean = scan.and_then(|s| (s.digest > 0).then(|| s.digest_actual_bytes as f64 / s.digest as f64));
    let all_digest_seal_mean = scan.and_then(|s| (s.digest > 0).then(|| s.digest_seal_bytes as f64 / s.digest as f64));
    let (digest_mean_used, digest_seal_used, digest_src): (Option<f64>, Option<f64>, &'static str) = if recent_digest_mean.is_some() {
        (recent_digest_mean, recent_digest_seal_mean, "model_digest")
    } else {
        (all_digest_mean, all_digest_seal_mean, "model_digest_all")
    };
    let growth_original: Option<(f64, &'static str)> = if let Some(g) = growth_mbd {
        Some((g, "measured_logical"))
    } else {
        recent_whole_mean.map(|m| (m * blocks_per_day / 1_048_576.0, "model_whole_blocks"))
    };
    let optimised_model: Option<f64> = match (digest_mean_used, digest_seal_used) {
        (Some(d), Some(seal)) => {
            let per_block = d + (d - seal + 23.0).max(0.0);
            Some(per_block * blocks_per_day / 1_048_576.0)
        }
        _ => None,
    };
    let growth_optimised: Option<(f64, &'static str)> = if prune_enabled && g_p.is_some() {
        Some((g_p.unwrap_or(0.0), "measured_physical"))
    } else {
        optimised_model.map(|v| (v, digest_src))
    };
    let usable_mb = (avail_mb - stop_threshold_mb).max(0.0);
    let lifespan: Option<(f64, &'static str)> = if prune_enabled {
        if let Some(d) = l_p {
            Some((d, "measured_physical"))
        } else {
            optimised_model.filter(|v| *v > 0.0).map(|v| (usable_mb / v, "model_optimised"))
        }
    } else if let Some(d) = est_days_stop {
        Some((d, "measured_logical"))
    } else {
        growth_mbd.filter(|v| *v > 0.0).map(|g| (usable_mb / g, "measured_logical"))
    };
    let num_opt = |v: Option<f64>| v.filter(|x| x.is_finite()).map(J::Num).unwrap_or(J::Null);
    let growth_measured_physical = g_p;
    let mut storage_json = J::Obj(vec![
        ("chain_file".into(), J::Str("data/blocks.z0".into())),
        ("chain_logical_bytes".into(), J::Num(chain_logical as f64)),
        ("chain_allocated_bytes".into(), J::Num(chain_alloc as f64)),
        ("reclaimed_bytes".into(), J::Num(reclaimed as f64)),
        ("statements_bytes".into(), J::Num(stmts_bytes as f64)),
        ("checkpoint_bytes".into(), J::Num(ckpt_bytes as f64)),
        ("prune_journal_bytes".into(), J::Num(prune_journal_bytes as f64)),
        ("fs_type".into(), os_s(&fs_type)),
        ("punch_supported".into(), match punch_supported { Some(v) => J::Bool(v), None => J::Null }),
        ("punch_supported_unknown".into(), J::Bool(punch_supported.is_none())),
        ("prune_depth".into(), num_or_null(prune_depth)),
        ("archive".into(), J::Bool(archive)),
        ("past_checkpoint".into(), J::Bool(!archive && !checkpoint_only)),
        ("prune_without_finality".into(), J::Bool(without_finality)),
        ("prune_checkpoint_only".into(), J::Bool(checkpoint_only)),
        ("prune_experimental".into(), J::Bool(prune_experimental)),
        ("prune_enabled".into(), J::Bool(prune_enabled)),
        ("prune_mode".into(), J::Str(if archive { "archive" } else if checkpoint_only { "checkpoint-only" } else if explicit_depth { "depth" } else { "stock" }.into())),
        ("statements_cache_enabled".into(), J::Bool(cache_mb.is_some())),
        ("statements_cache_limit_mb".into(), num_or_null(cache_mb)),
        ("statements_cache_limit_bytes".into(), cache_mb.map(|mb| J::Num(mb as f64 * 1_048_576.0)).unwrap_or(J::Null)),
        // Running-vs-configured storage policy (derived from z0d's latest startup block).
        ("prune_running_known".into(), J::Bool(running_known)),
        ("prune_running_source".into(), J::Str(prune_running_source.into())),
        ("prune_running_archive".into(), J::Bool(running_known && running.archive)),
        ("prune_running_depth".into(), num_or_null(if running_known && !running.archive { running.depth } else { None })),
        ("prune_running_explicit".into(), J::Bool(running_known && running.explicit)),
        ("prune_running_without_finality".into(), J::Bool(running_known && running.without_finality)),
        ("prune_running_checkpoint_only".into(), J::Bool(running_known && running.checkpoint_only)),
        ("prune_running_cache_failed".into(), J::Bool(running_known && running.cache_failed && running.cache_mb.is_none())),
        ("statements_cache_running_mb".into(), num_or_null(if running_known { running.cache_mb } else { None })),
        ("prune_pending_restart".into(), J::Bool(pending_restart)),
        ("prune_configured_archive".into(), J::Bool(configured.archive)),
        ("prune_configured_depth".into(), num_or_null(cfg_depth)),
        ("prune_configured_explicit".into(), J::Bool(configured.explicit)),
        ("prune_configured_without_finality".into(), J::Bool(configured.without_finality)),
        ("prune_configured_checkpoint_only".into(), J::Bool(configured.checkpoint_only)),
        ("statements_cache_configured_mb".into(), num_or_null(configured.cache_mb)),
        ("reclaimed_logged_bytes".into(), J::Num(reclaimed_logged as f64)),
        ("finalized_height".into(), J::Num(fin_h as f64)),
        ("tip_height".into(), J::Num(tip_h as f64)),
        ("eligible_height".into(), num_or_null(eligible)),
        ("whole_blocks".into(), num_or_null(scan.map(|s| s.whole))),
        ("digest_blocks".into(), num_or_null(scan.map(|s| s.digest))),
        ("max_digest_height".into(), num_or_null(scan.map(|s| s.max_digest_height))),
        ("min_whole_height".into(), num_or_null(scan.and_then(|s| (s.min_whole_height != u64::MAX).then_some(s.min_whole_height)))),
        ("scan_truncated".into(), scan.map(|s| J::Bool(s.truncated)).unwrap_or(J::Null)),
        ("growth_mb_per_day".into(), growth_mbd.map(J::Num).unwrap_or(J::Null)),
        ("growth_window_min".into(), J::Num(growth_win as f64)),
        ("free_mb".into(), J::Num(free_mb)),
        ("days_left".into(), days_left),
        ("full_at".into(), full_at),
        ("last_prune_event".into(), os_s(&last_prune_event)),
        ("last_prune_error".into(), os_s(&last_prune_error)),
        ("prune_events_in_log".into(), J::Num(prune_events_len as f64)),
        ("blocks_per_day".into(), J::Num(blocks_per_day)),
        ("recent_whole_count".into(), num_or_null(scan.map(|s| s.recent_whole_count))),
        ("recent_whole_bytes".into(), num_or_null(scan.map(|s| s.recent_whole_bytes))),
        ("recent_whole_mean_bytes".into(), num_opt(recent_whole_mean)),
        ("recent_digest_count".into(), num_or_null(scan.map(|s| s.recent_digest_count))),
        ("recent_digest_bytes".into(), num_or_null(scan.map(|s| s.recent_digest_bytes))),
        ("recent_digest_mean_bytes".into(), num_opt(recent_digest_mean)),
        ("recent_digest_seal_mean_bytes".into(), num_opt(recent_digest_seal_mean)),
        ("digest_mean_bytes_all".into(), num_opt(all_digest_mean)),
        ("digest_mean_seal_bytes_all".into(), num_opt(all_digest_seal_mean)),
        ("digest_model_cohort".into(), os_s(digest_src)),
        ("growth_original_mb_per_day".into(), num_opt(growth_original.map(|(v, _)| v))),
        ("growth_original_source".into(), os_s(growth_original.map(|(_, s)| s).unwrap_or(""))),
        ("growth_optimised_mb_per_day".into(), num_opt(growth_optimised.map(|(v, _)| v))),
        ("growth_optimised_source".into(), os_s(growth_optimised.map(|(_, s)| s).unwrap_or(""))),
        ("growth_measured_logical_mb_per_day".into(), growth_mbd.filter(|v| v.is_finite()).map(J::Num).unwrap_or(J::Null)),
        ("growth_measured_physical_mb_per_day".into(), num_opt(growth_measured_physical)),
        ("growth_measured_physical_state".into(), os_s(&phys_state)),
        ("lifespan_days".into(), num_opt(lifespan.map(|(v, _)| v))),
        ("lifespan_source".into(), os_s(lifespan.map(|(_, s)| s).unwrap_or(""))),
    ]);

    // ---- WP2 D1: the one synchronisation state, Storage Saver caught-up and wallet summary ----
    // Inputs: live getinfo (peers.outbound) and getstallreport (top-level tip_age/stalled), the
    // fresh manager.state replay flag, the low-storage flag and the height-progress clock (the
    // server tracker plus fresh manager.state evidence). Missing stall data stays None -> the
    // D1 rule returns "unknown", never "synced".
    let peers_out: Option<u64> = peers.get("outbound").and_then(|v| v.f()).filter(|v| v.is_finite() && *v >= 0.0).map(|v| v as u64);
    let node_tip_age: Option<f64> = stall.as_ref().and_then(|s| s.get("tip_age")).and_then(|v| v.f()).filter(|v| v.is_finite() && *v >= 0.0);
    let node_low_storage = root.join("run/low_storage.flag").exists() || est.and_then(|e| e.get("low_storage_stop")).and_then(|v| v.b()).unwrap_or(false);
    let tracker_secs = b
        .progress
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .observe(z0d_pids.first().copied(), if info.is_some() && tip_h > 0 { Some(tip_h) } else { None }, Instant::now());
    let evidence = manager_progress_evidence(&mstate, mstate_fresh, !z0d_pids.is_empty(), info.is_some(), tip_h);
    let (progress_stalled, height_unchanged_secs) = combine_progress(tracker_secs, evidence);
    let tip_stalled = moving.as_ref().and_then(|v| v.b());
    let sync_in = SyncInputs {
        running: !z0d_pids.is_empty(),
        rpc_ok: info.is_some(),
        height: tip_h,
        replay_active,
        low_storage_stop: node_low_storage,
        peers_out,
        tip_age: node_tip_age,
        tip_stalled,
        progress_stalled,
    };
    let sync_st = sync_state(&sync_in);
    let caught_up = sync_st == "synced";
    let tip_lanes_late = match stall.as_ref().and_then(|s| s.get("lanes")) {
        Some(J::Arr(a)) => J::Arr(
            a.iter()
                .filter(|l| l.get("late").and_then(|v| v.b()) == Some(true))
                .filter_map(|l| l.get("family").and_then(|v| v.s()).map(|f| J::Str(f.to_string())))
                .collect(),
        ),
        _ => J::Null,
    };
    let wallet_summary_str = b.wallet.summary_json(height.f().map(|v| v as u64), node_pa2_active.clone(), node_sa2_active.clone(), sync_st);
    let mut wallet_json = parse_json(&wallet_summary_str).unwrap_or(J::Null);
    // F091/G8: the wallet summary carries log-derived strings (busy_progress = job output tail,
    // last_error = wallet-rpc/daemon log excerpt) — redact them at the API boundary.
    redact_wallet_status_fields(&mut wallet_json, &secrets);
    let wallet_busy = wallet_json.get("busy_job").map_or(false, |v| !matches!(v, J::Null));
    let votes_mtime = fs::metadata(root.join("data/voter/votes"))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let saver_now = now_unix();
    let obs0 = SaverObs {
        now: saver_now,
        install_fresh: read_install_fresh(root),
        node_running: !z0d_pids.is_empty(),
        rpc_ok: info.is_some(),
        height: tip_h,
        peers_out,
        tip_age: node_tip_age,
        stalled: tip_stalled,
        wallet_busy,
        voter_voting_recent: !voter_pids.is_empty() && votes_mtime > 0 && saver_now.saturating_sub(votes_mtime) <= SAVER_VOTE_QUIET_SECS,
        node_user_stopped: root.join("run/stopped").exists() || root.join("run/user-stopped").exists(),
        low_storage_stop: node_low_storage,
        running_known,
        running: running.clone(),
        configured: configured.clone(),
        replay_active,
        progress_stalled,
    };
    let (saver_a, saver_cfg_changed) = {
        let _g = b.saver_lock.lock().unwrap_or_else(|e| e.into_inner());
        saver_tick(root, &obs0)
    };
    let mut obs = obs0;
    if saver_cfg_changed {
        obs.configured = prune_config(root, &z0d_pids);
    }
    let mut saver_j = saver_view(&saver_a, &obs, &last_prune_error, punch_supported);

    // ---- v3.2.0 Storage Saver forecast (pure model in forecast.rs; read-only) ----
    // One deterministic phase + forecast over the running profile, the actual stored full-proof
    // records, the local tip, the reorg boundary, the compiled checkpoint policy and the
    // measured allocated growth. Observation state is persisted in run/storage.observe.json;
    // run/storage.fill-since tells the Android service when the post-fill measurement window
    // starts. Nothing here writes data/z0d.json, requests a restart or triggers pruning.
    let now_fc = now_unix();
    let core_matches_bundled = {
        let v = core_running_version.trim();
        !v.is_empty() && v == BUNDLED_CORE_VERSION
    };
    let checkpoint_h: Option<u64> = if core_matches_bundled { Some(MAIN_COMPILED_CHECKPOINT) } else { None };
    let reorg_j = fin.and_then(|f| f.get("reorg"));
    let reorg_rpc_horizon = reorg_j.and_then(|r| r.get("horizon_blocks")).and_then(|v| v.f()).filter(|v| v.is_finite() && *v >= 0.0).map(|v| v as u64);
    let reorg_beyond = reorg_j.and_then(|r| r.get("beyond_horizon")).and_then(|v| v.f()).filter(|v| v.is_finite() && *v >= 0.0).map(|v| v as u64);
    let reorg_deepest = reorg_j.and_then(|r| r.get("deepest")).and_then(|v| v.f()).filter(|v| v.is_finite() && *v >= 0.0).map(|v| v as u64);
    let scan_info = scan_info_of(scan_tried, scan_index.as_ref(), now_fc);
    let scan_ok = matches!(&scan_info, forecast::ScanInfo::Complete(c) if c.age_secs <= forecast::SCAN_STALE_SECS && c.first_whole.is_some());
    let policy_key = if running_known && !running.archive {
        format!("d{}:{}:c{}", prune_depth.unwrap_or(0), if checkpoint_only { "checkpoint" } else { "finality" }, cache_mb.unwrap_or(0))
    } else {
        String::new()
    };
    let gave_back_count = plog.lines().filter(|l| l.contains("z0d: gave back ")).count() as u64;
    // A Pending scan (the background worker's first walk after a dashboard restart) keeps the
    // persisted fill-complete marker; only a decisive scan that lost first_whole clears it.
    let scan_keeps_marker = match &scan_info {
        forecast::ScanInfo::Pending => true,
        _ => scan_ok,
    };
    let mut ob = observe_update(b, now_fc, &policy_key, scan_keeps_marker, prune_events_len as u64, reclaimed_logged, reclaimed, gave_back_count, &last_prune_event);
    // App telemetry (manager.state) is trusted only while fresh; a stale file contributes no
    // app-wide rate, so the model falls back to the whole-record projection or an honest unknown.
    let app_fresh = mstate_fresh;
    let est_num = |k: &str| if app_fresh { est_f(k) } else { None };
    let est_str = |k: &str| if app_fresh { est_s(k) } else { String::new() };
    let reserve_bytes = est_num("stop_threshold_mb").filter(|v| *v > 0.0).map(|mb| (mb * 1_048_576.0) as u64).unwrap_or(forecast::STOP_RESERVE_BYTES);
    let free_bytes: u64 = (stor_avail * 1024.0).max(0.0) as u64;
    let mut fin_i = forecast::Inputs {
        now: now_fc,
        node_running: !z0d_pids.is_empty(),
        rpc_ok: info.is_some(),
        replaying: replay_active,
        caught_up,
        low_storage_stop: node_low_storage,
        pending_restart,
        policy_known: running_known,
        running_archive: running.archive,
        checkpoint_only: running.checkpoint_only,
        depth: running.depth,
        cache_mb: if running.cache_failed && running.cache_mb.is_none() { None } else { running.cache_mb },
        cache_failed: running.cache_failed && running.cache_mb.is_none(),
        configured_archive: configured.archive,
        configured_checkpoint_only: configured.checkpoint_only,
        configured_depth: cfg_depth,
        saver_active: false,
        tip: tip_h,
        finalized: fin_h,
        block_target_secs: bps,
        blocks_per_day_measured,
        checkpoint_h,
        reorg_rpc_horizon,
        reorg_beyond_horizon: reorg_beyond,
        reorg_deepest,
        scan: scan_info.clone(),
        free_bytes,
        reserve_bytes,
        phys_state: est_str("forecast_state"),
        phys_mib_per_day: est_num("physical_mb_per_day"),
        phys_window_min: est_num("physical_window_min").unwrap_or(0.0).max(0.0) as u64,
        phys_samples: est_num("physical_samples").unwrap_or(0.0).max(0.0) as u64,
        phys_low_mib_per_day: est_num("physical_rate_low_mb_per_day"),
        phys_high_mib_per_day: est_num("physical_rate_high_mb_per_day"),
        post_fill_state: est_str("post_fill_state"),
        post_fill_mib_per_day: est_num("post_fill_mb_per_day"),
        post_fill_window_min: est_num("post_fill_window_min").unwrap_or(0.0).max(0.0) as u64,
        post_fill_samples: est_num("post_fill_samples").unwrap_or(0.0).max(0.0) as u64,
        post_fill_low_mib_per_day: est_num("post_fill_rate_low_mb_per_day"),
        post_fill_high_mib_per_day: est_num("post_fill_rate_high_mb_per_day"),
        last_prune_error: last_prune_error.clone(),
        last_prune_event: last_prune_event.clone(),
        punch_supported,
        reclaimed_logged_bytes: reclaimed_logged,
        reclaimed_bytes: reclaimed,
        prune_events_in_log: prune_events_len as u64,
        last_success_at: ob.last_success_at,
        last_reclaim_at: ob.last_reclaim_at,
        reclaim_ever: ob.reclaim_ever,
        fill_complete_at: ob.fill_complete_at,
        post_fill_since: ob.fill_since,
        statements_bytes: stmts_bytes,
    };
    let mut fc = forecast::evaluate(&fin_i);
    // Persist the first observation of a full retention window (cleared on policy change, store
    // reset or a scan that lost first_whole).
    if fc.fill_complete && fin_i.fill_complete_at.is_none() && scan_ok && running_known && !running.archive {
        let mut g = b.storage.observe.lock().unwrap_or_else(|e| e.into_inner());
        if g.fill_complete_at.is_none() && g.policy_key == policy_key {
            g.fill_complete_at = Some(now_fc);
            let _ = write_if_changed_atomic(&root.join("run/storage.observe.json"), &observe_to_json(&g));
        }
        if let Some(t) = g.fill_complete_at {
            ob.fill_complete_at = Some(t);
            fin_i.fill_complete_at = Some(t);
            fc = forecast::evaluate(&fin_i);
        }
    }
    // The app post-fill window marker: once the window is full AND a reclaim pass was observed.
    if fc.fill_complete && fin_i.fill_complete_at.is_some() && scan_ok && running_known && !running.archive {
        let mut g = b.storage.observe.lock().unwrap_or_else(|e| e.into_inner());
        if g.policy_key == policy_key {
            if g.fill_since.is_none() && (g.reclaim_ever || g.last_reclaim_at.is_some()) {
                g.fill_since = Some(now_fc);
                let _ = write_if_changed_atomic(&root.join("run/storage.observe.json"), &observe_to_json(&g));
            }
            if let Some(t) = g.fill_since {
                let _ = write_if_changed_atomic(&root.join("run/storage.fill-since"), &format!("{t}\n"));
                if fin_i.post_fill_since != Some(t) {
                    ob.fill_since = Some(t);
                    fin_i.post_fill_since = Some(t);
                    fc = forecast::evaluate(&fin_i);
                }
            }
        }
    }
    // Storage Saver wording: once the saver view reports Active, re-evaluate so the summary says
    // "Storage Saver is active" (the forecast itself never depends on the switch, only the words).
    let saver_active_now = saver_j.get("state").and_then(|v| v.s()) == Some("active");
    if saver_active_now && !fin_i.saver_active {
        fin_i.saver_active = true;
        fc = forecast::evaluate(&fin_i);
    }
    let forecast_json = parse_json(&fc.to_json()).unwrap_or(J::Null);
    // v3.2.0 Storage Saver contract view: derived from the final forecast inputs above, so the
    // embedded object and GET /api/storage/forecast (which reads this field) always agree.
    let contract_json = forecast::contract_eval(&acc_storage_contract_input(&fin_i, blocks_per_day)).to_json();
    if let J::Obj(ref mut v) = storage_json {
        // eligible_height keeps its name and meaning (highest prune-eligible height) but now
        // follows the reorg boundary and checkpoint policy; the legacy helper stays as fallback.
        for (k, val) in v.iter_mut() {
            if k == "eligible_height" {
                *val = num_or_null(fc.cutoff.or(eligible));
            }
        }
        v.push(("forecast".into(), forecast_json.clone()));
        v.push(("scan".into(), forecast_json.get("scan").cloned().unwrap_or(J::Null)));
        v.push(("prune".into(), forecast_json.get("prune").cloned().unwrap_or(J::Null)));
        v.push(("reorg".into(), forecast_json.get("reorg").cloned().unwrap_or(J::Null)));
        v.push(("checkpoint".into(), forecast_json.get("checkpoint").cloned().unwrap_or(J::Null)));
        v.push(("post_fill".into(), forecast_json.get("post_fill").cloned().unwrap_or(J::Null)));
        v.push(("forecast_phase".into(), J::Str(fc.phase.into())));
        v.push(("chain_allocated_growth_mb_per_day".into(), num_opt(chain_alloc_mbd)));
        v.push(("chain_allocated_growth_window_min".into(), J::Num(chain_alloc_win as f64)));
        v.push(("blocks_per_day_measured".into(), num_opt(blocks_per_day_measured)));
        let sync_phase = if saver_caught_up(&obs) { "synced" } else if obs.node_running && obs.rpc_ok { "syncing" } else { "offline" };
        v.push(("sync_phase".into(), J::Str(sync_phase.into())));
    }
    // storage_saver carries the forecast phase and the single readable summary (API/native/sidecar).
    if let J::Obj(ref mut v) = saver_j {
        v.push(("phase".into(), J::Str(fc.phase.into())));
        v.push(("phase_label".into(), J::Str(fc.phase_label.clone())));
        v.push(("summary".into(), J::Str(fc.summary.clone())));
        v.push(("forecast_headline".into(), J::Str(fc.headline.clone())));
        v.push(("reserve_first".into(), J::Bool(fc.reserve_first)));
        // v3.2.0: storage_saver.forecast.contract (existing fields above untouched).
        let contract_obj = parse_json(&contract_json).unwrap_or(J::Null);
        v.push(("forecast".into(), J::Obj(vec![("contract".into(), contract_obj)])));
    }
    // Compact state file read by the Android native node screen (run/storage-saver.json).
    {
        let mut mini = match &saver_j { J::Obj(v) => v.clone(), _ => Vec::new() };
        mini.retain(|(k, _)| matches!(k.as_str(), "state" | "label" | "sub" | "detail" | "switch_on" | "auto" | "user" | "phase" | "phase_label" | "summary" | "forecast_headline"));
        mini.push(("updated".into(), J::Num(saver_now as f64)));
        mini.push(("chain_height".into(), J::Num(tip_h as f64)));
        let content = J::Obj(mini).to_json();
        let p = root.join("run/storage-saver.json");
        let same = fs::read_to_string(&p).map(|s| s == content).unwrap_or(false);
        if !same {
            let _ = saver_write_atomic(&p, &content);
        }
    }
    let voter_key = root.join("data/voter/voter.key").exists();
    let voter_paired = root.join("data/voter/voter.json").exists();

    // ---- wallet / staking daemon (wallet mode) ----
    let wallet_pids = pids_named("z0-wallet");
    let wallet_want = root.join("run/wallet.want").exists();
    let wallet_file = root.join("data/wallet/wallet.json").exists();
    let wallet_pass = root.join("data/wallet/passphrase").exists();
    let job_done = fs::read_to_string(root.join("run/job.done")).unwrap_or_default().trim().to_string();
    let job_cmd = job_done.strip_prefix("cmd=").and_then(|r| r.split_whitespace().next()).unwrap_or("").to_string();
    let tail_chars = |s: String, n: usize| -> String {
        let len = s.chars().count();
        if len > n {
            s.chars().skip(len - n).collect()
        } else {
            s
        }
    };
    // F091/G8: redact BEFORE truncating — a cut inside a Bearer/token value would drop the
    // marker and leave the token suffix unmasked.
    let job_out = if job_cmd.is_empty() { String::new() } else { tail_chars(insights::redact_log(&fs::read_to_string(root.join(format!("logs/job-{job_cmd}.out"))).unwrap_or_default(), &secrets), 6000) };
    let job_err = if job_cmd.is_empty() { String::new() } else { tail_chars(insights::redact_log(&fs::read_to_string(root.join(format!("logs/job-{job_cmd}.err"))).unwrap_or_default(), &secrets), 2500) };
    let wlog = insights::redact_log(&tail_file(&root.join("logs/wallet.log"), 12_000), &secrets);
    let wlog_tail: Vec<&str> = wlog.lines().rev().take(25).collect::<Vec<_>>().into_iter().rev().collect();
    // ---- updates report (written by z0-updater every 6 h) ----
    let updates = json_or_null(fs::read_to_string(root.join("run/updates.json")).ok());
    // WP2 C2 (F032): migration state reported by the service while it waits/blocks (the node
    // card and the dashboard banner use it; normally no dashboard runs during a migration).
    // WP2 C2 review (G6): trusted only while manager.state is fresh (D-spec 90 s, like the
    // replay flags) and no z0d is running - once the service has moved on a leftover payload
    // never reports a pending/blocked update.
    let (mig_pending, mig_blocked, mig_reason, mig_note) = migration_view(
        mstate_fresh,
        mbool("migration_pending"),
        mbool("migration_blocked"),
        &mstr("migration_reason"),
        &mstr("migration_note"),
        !z0d_pids.is_empty(),
    );

    let o = |v: Option<f64>| v.map(J::Num).unwrap_or(J::Null);
    let os = |v: &str| if v.is_empty() { J::Null } else { J::Str(v.to_string()) };

    let mut miner_obj = vec![
        ("running".into(), J::Bool(miner_running)),
        ("pid".into(), o(miner_pids.first().map(|p| *p as f64))),
        // On Android /proc/uptime is unreadable to apps, so the app's watchdog writes miner
        // uptimes into manager.state (used only when the pid matches and the sample is fresh).
        ("uptime_secs".into(), o(miner_uptime)),
        // WP3 F089: configured = run/miner.json carries a reward address (the legacy
        // run/miner.args file is no longer written or read for this flag).
        ("configured".into(), J::Bool(miner_has_address)),
        ("hashrate_mh".into(), o(hashrate_mh)),
        ("hashrate_fresh".into(), J::Bool(miner_running && m_fresh && hashrate_mh.is_some())),
        ("shares_sent".into(), m_sent.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ("shares_ok".into(), m_ok.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ("shares_bad".into(), m_bad.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ("z0_blocks".into(), m_z0blk.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ("config".into(), miner_cfg_j.clone().unwrap_or(J::Null)),
        // (saved run/miner.json; null when absent or unparseable)
        // WP3 F005: the argv the running miner was spawned with (null when no miner runs) and
        // whether the saved config differs from it (a Restart is needed to apply the change).
        ("active".into(), miner_active.clone().unwrap_or(J::Null)),
        ("pending_restart".into(), J::Bool(miner_pending_restart)),
        // WP3 F088: effective CPU workers and the Performance profile that capped them.
        ("effective_workers".into(), J::Num(eff_workers as f64)),
        ("perf_cap".into(), perf_cap.map(|c| J::Num(c as f64)).unwrap_or(J::Null)),
        ("perf_profile".into(), perf_cap_profile.map(J::Str).unwrap_or(J::Null)),
        // WP3 F035: effective battery-temperature limit (configured value clamped to 30..45 °C).
        ("temp_limit_effective".into(), J::Num(miner_temp_limit)),
    ];
    // WP2 F034 + WP3 F004: want (from run/miner.want) / paused / paused_reason /
    // paused_detail / paused_since / rate_limited.
    miner_obj.extend(miner_state_fields(&mstate, miner_want));

    // ---- v3.2.0 guided vote-journal recovery: typed probe, backup currency, eligibility ----
    // One cached read-only probe covers both journals (bounded by the 2 s probe timeout and
    // reused for up to 10 s while the cache key is unchanged). The probe objects carry only
    // whitelisted contract fields; the node chain comes from this status's own getinfo answer.
    let node_chain = info.as_ref().and_then(|i| i.get("chain_id")).and_then(|v| v.s()).map(|s| s.to_string());
    let epoch_blocks = staking_rpc.as_ref().and_then(|s| s.get("epoch_blocks")).and_then(|v| v.f()).filter(|v| v.is_finite() && *v > 0.0).map(|v| v as u64);
    let key_period_blocks = finality_rpc
        .as_ref()
        .and_then(|f| f.get("params"))
        .and_then(|p| p.get("key_period_blocks"))
        .and_then(|v| v.f())
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| v as u64);
    b.wallet.note_vote_params(epoch_blocks, key_period_blocks);
    let vj_payload = parse_json(&b.wallet.vote_journal_status(node_chain.as_deref(), !voter_pids.is_empty(), false)).unwrap_or(J::Null);
    let wallet_vj = vj_payload.get("wallet").cloned().unwrap_or(J::Null);
    let voter_vj = vj_payload.get("voter").cloned().unwrap_or(J::Null);
    let backup_j = vj_payload.get("backup").cloned().unwrap_or(J::Null);
    if let J::Obj(ref mut v) = wallet_json {
        v.push(("vote_journal".into(), wallet_vj));
    }
    let node_json = J::Obj(vec![
        ("running".into(), J::Bool(!z0d_pids.is_empty())),
        ("pid".into(), o(z0d_pids.first().map(|p| *p as f64))),
        ("uptime_secs".into(), o(z0d_uptime)),
        ("rpc_ok".into(), J::Bool(info.is_some())),
        ("version".into(), info.as_ref().and_then(|i| i.get("version")).cloned().unwrap_or(J::Null)),
        ("network".into(), info.as_ref().and_then(|i| i.get("network")).cloned().unwrap_or(J::Null)),
        ("genesis_time".into(), info.as_ref().and_then(|i| i.get("genesis_time")).cloned().unwrap_or(J::Null)),
        ("block_target_seconds".into(), info.as_ref().and_then(|i| i.get("block_target_seconds")).cloned().unwrap_or(J::Null)),
        ("height".into(), height.clone()),
        ("mempool".into(), info.as_ref().and_then(|i| i.get("mempool")).cloned().unwrap_or(J::Null)),
        ("peers".into(), peers.clone()),
        ("finalized_height".into(), info.as_ref().and_then(|i| i.get("finalized_height")).cloned().unwrap_or(J::Null)),
        ("epoch".into(), staking.and_then(|s| s.get("epoch")).cloned().unwrap_or(J::Null)),
        ("next_epoch".into(), staking.and_then(|s| s.get("epoch")).and_then(|e| e.f()).map(|e| J::Num(e + 1.0)).unwrap_or(J::Null)),
        ("eligible_weight_atoms".into(), staking.and_then(|s| s.get("eligible_weight")).cloned().unwrap_or(J::Null)),
        ("tip_age_secs".into(), o(node_tip_age)),
        ("tip_lane_age_secs".into(), o(lane_age)),
        ("stalled".into(), moving.clone().unwrap_or(J::Null)),
        ("stall_reasons".into(), stall.as_ref().and_then(|s| s.get("reasons")).cloned().unwrap_or(J::Null)),
        ("tip_lanes_late".into(), tip_lanes_late),
        ("sync_state".into(), J::Str(sync_st.into())),
        ("caught_up".into(), J::Bool(caught_up)),
        ("progress_stalled".into(), J::Bool(progress_stalled)),
        ("height_unchanged_secs".into(), o(height_unchanged_secs.map(|v| v as f64))),
    ]);
    let voter_json = J::Obj(vec![
        ("running".into(), J::Bool(!voter_pids.is_empty())),
        ("pid".into(), o(voter_pids.first().map(|p| *p as f64))),
        ("uptime_secs".into(), o(voter_uptime)),
        // WP2 F108: voter pid alive while z0d is absent = a stopping/orphaned voter
        ("stopping".into(), J::Bool(voter_stopping(&voter_pids, &z0d_pids))),
        ("key_exists".into(), J::Bool(voter_key)),
        ("initialized".into(), J::Bool(voter_paired)),
        ("waiting_for_node".into(), J::Bool(voter_waiting)),
        ("votes_reported".into(), J::Num(votes_lines.len() as f64)),
        ("last_vote_line".into(), os(&last_vote)),
        ("vote_journal".into(), voter_vj),
    ]);
    // Signing eligibility is a pure display computation over the status fields assembled above.
    let signing_eligibility = signing_eligibility_json(&wallet_json, &voter_json, &node_json, &backup_j, now_unix());
    // v3.2.0 additive status objects: the read-only live-balance snapshot (same contract as
    // GET /api/watch/status; the wallet's already-computed unlocked flag avoids a second tick)
    // and the wallet alert settings/history (GET /api/alerts/status). Both are pre-serialised
    // with exact integer atoms and carried verbatim as J::Raw.
    let wallet_unlocked = wallet_json.get("unlocked").and_then(|v| v.b());
    let watch_raw = acc_watch_view(b, now_unix(), wallet_unlocked).json;
    let alerts_raw = acc_alerts_status_json(root);

    let obj = J::Obj(vec![
        ("now".into(), J::Num(now_unix() as f64)),
        ("app_version".into(), J::Str(app_version)),
        // Strength of the device dashboard token (128 = legacy 32-hex token, 256 = fresh install).
        ("auth_bits".into(), J::Num((cur_dash_token(b).len() * 4) as f64)),
        ("upstream_z0_version".into(), os(&upstream_z0)),
        ("core_version".into(), os(&core_version)),
        ("core_running_version".into(), os(&core_running_version)),
        ("core_replay_active".into(), J::Bool(replay_active)),
        ("core_replay_kind".into(), os(&replay_kind)),
        ("core_replay_percent".into(), o(replay_percent)),
        ("core_replayed_blocks".into(), o(replayed_blocks)),
        ("migration".into(), migration),
        // WP2 C2 (D3): tri-state keeper (true running / false NOT running / null unknown) and
        // the heartbeat age in seconds (null when no heartbeat / unparseable).
        ("keeper_alive".into(), keeper_alive.map(J::Bool).unwrap_or(J::Null)),
        ("keeper_heartbeat_age_secs".into(), o(keeper_age.map(|a| a as f64))),
        // WP2 C2 (F032): migration state reported by the service (additive).
        ("migration_pending".into(), J::Bool(mig_pending)),
        ("migration_blocked".into(), J::Bool(mig_blocked)),
        ("migration_reason".into(), os(&mig_reason)),
        ("migration_note".into(), os(&mig_note)),
        // (gated by migration_view above: fresh manager.state and z0d not running)
        ("updates".into(), updates),
        ("storage".into(), storage_json),
        ("storage_saver".into(), saver_j),
        ("node".into(), node_json),
        ("finality".into(), J::Obj(vec![
            ("enabled".into(), fin.and_then(|f| f.get("enabled")).cloned().unwrap_or(J::Null)),
            ("active".into(), fin.and_then(|f| f.get("active")).cloned().unwrap_or(J::Null)),
            ("mode".into(), fin.and_then(|f| f.get("mode")).cloned().unwrap_or(J::Null)),
            ("justified_height".into(), fin.and_then(|f| f.get("justified_height")).cloned().unwrap_or(J::Null)),
            ("finalized_height".into(), fin.and_then(|f| f.get("finalized_height")).cloned().unwrap_or(J::Null)),
            ("period".into(), fin.and_then(|f| f.get("period")).cloned().unwrap_or(J::Null)),
            ("period_keys".into(), fin.and_then(|f| f.get("period_keys")).cloned().unwrap_or(J::Null)),
            ("denominator".into(), fin.and_then(|f| f.get("denominator")).cloned().unwrap_or(J::Null)),
            ("stake_floor_met".into(), fin.and_then(|f| f.get("stake_floor_met")).cloned().unwrap_or(J::Null)),
            ("offences".into(), fin.and_then(|f| f.get("offences")).cloned().unwrap_or(J::Null)),
            ("vote_pool".into(), fin.and_then(|f| f.get("vote_pool")).cloned().unwrap_or(J::Null)),
            ("weekly".into(), weekly.cloned().unwrap_or(J::Null)),
            // v3.2.0: `getfinality.params` (null when the node did not answer or has no
            // finality parameters).
            ("params".into(), finality_params_json(finality_rpc.as_ref())),
        ])),
        ("voter".into(), voter_json),
        ("miner".into(), J::Obj(miner_obj)),
        ("miner_config".into(), json_or_null(fs::read_to_string(root.join("run/miner.json")).ok())),
        // WP3 F005: true while the saved config differs from the running miner's spawn args.
        ("miner_config_pending_restart".into(), J::Bool(miner_pending_restart)),
        ("onboarding".into(), json_or_null(fs::read_to_string(root.join("run/onboarding.json")).ok())),
        ("wallet".into(), wallet_json),
        // v3.2.0 additional scope (additive): live-balance snapshot and wallet alert status.
        ("watch".into(), J::Raw(watch_raw)),
        ("alerts".into(), J::Raw(alerts_raw)),
        // v3.2.0: backup currency (`run/backup.last.json` manifest vs live journals) and the
        // pure status-field signing eligibility (top level, additive).
        ("backup".into(), backup_j),
        ("signing_eligibility".into(), signing_eligibility),
        ("staking".into(), staking_rpc.clone().unwrap_or(J::Null)),
        // Phase 21: hardware/OS details written by NodeService into manager.state.
        ("device".into(), mstate.get("device").cloned().unwrap_or(J::Null)),
        ("perf".into(), perf_j),
        ("wallet_legacy".into(), J::Obj(vec![
            ("want".into(), J::Bool(wallet_want)),
            ("file".into(), J::Bool(wallet_file)),
            ("passphrase_file".into(), J::Bool(wallet_pass)),
            ("daemon_running".into(), J::Bool(!wallet_pids.is_empty())),
            ("daemon_pid".into(), o(wallet_pids.first().map(|p| *p as f64))),
            ("job".into(), J::Str(job_done.clone())),
            ("job_out".into(), J::Str(job_out)),
            ("job_err".into(), J::Str(job_err)),
            ("log_tail".into(), J::Arr(wlog_tail.iter().map(|s| J::Str(s.to_string())).collect())),
        ])),
        ("system".into(), J::Obj(vec![
            ("cpu_percent".into(), cpu_pct),
            // WP2 F083: "device" (all cores), "z0d" (one core = 100 %) or null
            ("cpu_source".into(), cpu_source.map(|s| J::Str(s.into())).unwrap_or(J::Null)),
            ("loadavg".into(), os(load.trim())),
            ("mem_total_kb".into(), J::Num(mem_total)),
            ("mem_available_kb".into(), J::Num(mem_avail)),
            ("swap_total_kb".into(), J::Num(swap_total)),
            ("swap_free_kb".into(), J::Num(swap_free)),
            ("storage_total_kb".into(), J::Num(stor_total)),
            ("storage_used_kb".into(), J::Num(stor_used)),
            ("storage_avail_kb".into(), J::Num(stor_avail)),
            ("uptime_secs".into(), J::Num(uptime)),
            ("battery_level".into(), o(bat_level)),
            ("battery_temp_c".into(), o(bat_temp)),
            ("battery_status".into(), bat_status.map(|s| J::Str(s.into())).unwrap_or(J::Null)),
            ("usb_powered".into(), J::Bool(bat_usb)),
            ("ac_powered".into(), J::Bool(bat_ac)),
            ("thermal_status".into(), o(tstatus)),
            ("temps".into(), J::Obj(temps.iter().map(|(n, v)| (n.clone(), J::Num(*v))).collect())),
            ("ip".into(), os(&ip)),
            ("dashboard_pids".into(), J::Num(dash_pids.len() as f64)),
            ("dashboard_uptime_secs".into(), o(dash_uptime)),
            // Android app telemetry (run/manager.state written by NodeService every 30 s)
            ("restarts_z0d".into(), mstate.get("restarts_z0d").cloned().unwrap_or(J::Null)),
            ("network_up".into(), mstate.get("net").cloned().unwrap_or(J::Null)),
            ("storage_est".into(), mstate.get("storage").cloned().unwrap_or(J::Null)),
        ])),
        ("log_tail".into(), J::Arr(last_lines.iter().map(|s| J::Str(s.to_string())).collect())),
        ("error_lines".into(), J::Arr(err_lines.iter().map(|s| J::Str(s.to_string())).collect())),
    ]);
    obj.to_json()
}

/// v3.2.0: `finality.params` from the node's `getfinality` answer (`params.key_period_blocks`,
/// `params.weekly_from`) — `null` when the node did not answer or has no finality parameters.
fn finality_params_json(getfinality: Option<&J>) -> J {
    let p = getfinality.and_then(|r| r.get("params"));
    let kp = p.and_then(|q| q.get("key_period_blocks")).and_then(|v| v.f()).filter(|v| v.is_finite() && *v > 0.0);
    match kp {
        Some(k) => {
            let wf = p.and_then(|q| q.get("weekly_from")).and_then(|v| v.f()).filter(|v| v.is_finite() && *v >= 0.0);
            J::Obj(vec![("key_period_blocks".into(), J::Num(k)), ("weekly_from".into(), wf.map(J::Num).unwrap_or(J::Null))])
        }
        None => J::Null,
    }
}

/// v3.2.0 signing eligibility: a pure computation over the `/api/status` fields already
/// assembled (no I/O). `eligible` is true only when `reasons` is empty. Reasons:
/// * `wallet_locked` — wallet not unlocked; `wallet_not_full` — mode is not full;
/// * `restore_pending`, `update_pending`, `busy_job`, `daemon_starting`, `daemon_running`,
///   `recovery_running` — conflicting / already-running operations;
/// * `journal_host_mismatch_wallet` / `journal_host_mismatch_voter` — a recoverable foreign
///   vote journal (confirmed host mismatch or the live-missing resume variant);
/// * `journal_not_verified` — a journal is `unavailable` or in any other state that neither
///   matches this device (`ok`), is a fresh/absent journal (`missing`) nor is a recoverable
///   mismatch (fail closed when the probe cannot classify the journal);
/// * `archive_pre_existing` — a host-mismatch journal has a preserved archive that is not an
///   identical copy (the helper refuses `pre_existing_archive`);
/// * `node_offline` (not running or RPC failed), `node_not_synced` (sync state != synced);
/// * `wallet_sync_stale` — wallet sync stale or a sync error is active;
/// * `backup_not_current` — a journal exists but `run/backup.last.json` is missing or its
///   manifest does not match every journal present;
/// * `keystore_missing` — only when the status explicitly reports it (never invented here).
fn signing_eligibility_json(wallet: &J, voter: &J, node: &J, backup: &J, nowu: u64) -> J {
    let mut reasons: Vec<&'static str> = Vec::new();
    let wb = |k: &str| wallet.get(k).and_then(|v| v.b()).unwrap_or(false);
    let wstatus = |k: &str| wallet.get(k).and_then(|v| v.s()).unwrap_or("").to_string();
    if wallet.get("unlocked").and_then(|v| v.b()) != Some(true) {
        reasons.push("wallet_locked");
    }
    if wstatus("mode") != "full" {
        reasons.push("wallet_not_full");
    }
    if wb("restore_pending") {
        reasons.push("restore_pending");
    }
    if wb("update_pending") {
        reasons.push("update_pending");
    }
    if !matches!(wallet.get("busy_job"), None | Some(J::Null)) {
        reasons.push("busy_job");
    }
    if wb("daemon_starting") {
        reasons.push("daemon_starting");
    }
    if wb("daemon_running") {
        reasons.push("daemon_running");
    }
    if wb("recovering") {
        reasons.push("recovery_running");
    }
    // Vote journals (wallet + voter): a recoverable mismatch is named; any state that is
    // neither `ok` nor `missing` (including `unavailable`) is "not verified". A host mismatch
    // whose preserved archive is not an identical copy is additionally `archive_pre_existing`.
    let wvj = wallet.get("vote_journal");
    let vvj = voter.get("vote_journal");
    let mut journal_not_verified = false;
    let mut archive_pre_existing = false;
    for (vj, reason) in [(wvj, "journal_host_mismatch_wallet"), (vvj, "journal_host_mismatch_voter")] {
        let status = vj.and_then(|v| v.get("status")).and_then(|v| v.s()).unwrap_or("unavailable");
        let recoverable = vj.and_then(|v| v.get("recoverable")).and_then(|v| v.b()).unwrap_or(false);
        if recoverable {
            reasons.push(reason);
        } else if status != "ok" && status != "missing" {
            journal_not_verified = true;
        }
        if status == "host_mismatch" {
            if let Some(aside) = vj.and_then(|v| v.get("aside")) {
                let present = aside.get("present").and_then(|v| v.b()).unwrap_or(false);
                let identical = aside.get("identical_to_live").and_then(|v| v.b());
                if present && identical != Some(true) {
                    archive_pre_existing = true;
                }
            }
        }
    }
    if journal_not_verified {
        reasons.push("journal_not_verified");
    }
    if archive_pre_existing {
        reasons.push("archive_pre_existing");
    }
    let node_online = node.get("running").and_then(|v| v.b()) == Some(true) && node.get("rpc_ok").and_then(|v| v.b()) == Some(true);
    if !node_online {
        reasons.push("node_offline");
    }
    if node.get("sync_state").and_then(|v| v.s()) != Some("synced") {
        reasons.push("node_not_synced");
    }
    let sync = wallet.get("sync");
    let sync_fresh = sync.and_then(|s| s.get("balance_stale")).and_then(|v| v.b()) == Some(false) && sync.and_then(|s| s.get("error_active")).and_then(|v| v.b()) != Some(true);
    if !sync_fresh {
        reasons.push("wallet_sync_stale");
    }
    // Backup currency: only required when there is a vote journal to protect. A missing journal
    // (fresh wallet / no voter) does not need a manifest entry; every journal present must
    // match the last exported manifest.
    let w_present = wvj.and_then(|v| v.get("status")).and_then(|v| v.s()).map_or(true, |s| s != "missing");
    let v_present = vvj.and_then(|v| v.get("status")).and_then(|v| v.s()).map_or(true, |s| s != "missing");
    if w_present || v_present {
        let last = backup.get("last").filter(|l| matches!(l, J::Obj(_)));
        let m = last.and_then(|l| l.get("manifest_journal_match"));
        let match_ok = |kind: &str, present: bool| !present || m.and_then(|x| x.get(kind)).and_then(|v| v.b()) == Some(true);
        let current = last.is_some() && match_ok("wallet", w_present) && match_ok("voter", v_present);
        if !current {
            reasons.push("backup_not_current");
        }
    }
    // Keystore state is not part of /api/status today: only honor it when explicitly known.
    if wallet.get("keystore_missing").and_then(|v| v.b()) == Some(true) {
        reasons.push("keystore_missing");
    }
    reasons.dedup();
    J::Obj(vec![
        ("eligible".into(), J::Bool(reasons.is_empty())),
        ("reasons".into(), J::Arr(reasons.iter().map(|r| J::Str(r.to_string())).collect())),
        ("computed_at".into(), J::Num(nowu as f64)),
    ])
}

// ---------------------------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------------------------

struct Req {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    body: String,
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                let h = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|x| u8::from_str_radix(x, 16).ok());
                match h {
                    Some(v) => {
                        out.push(v);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn parse_query(q: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for kv in q.split('&') {
        if kv.is_empty() {
            continue;
        }
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        m.insert(pct_decode(k), pct_decode(v));
    }
    m
}

/// F094: maximum request body accepted on any route except /login (keeps the 200-contact address
/// book — ~0.9 MiB worst case — and the sealed-key restore payload working).
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
/// /login only carries a token (form or {"token":"..."}, well under 1 KiB).
const MAX_LOGIN_BODY_BYTES: usize = 16 * 1024;
/// Request header block cap (unchanged from the pre-hardening reader).
const MAX_HEADER_BYTES: usize = 65_536;

fn body_limit_for(path: &str) -> usize {
    if path == "/login" {
        MAX_LOGIN_BODY_BYTES
    } else {
        MAX_BODY_BYTES
    }
}

/// Read one HTTP request. `Err("")` means the peer closed or timed out (no response);
/// `Err("400 Bad Request")` / `Err("413 Payload Too Large")` are HTTP statuses `handle()` answers.
/// The body cap is enforced from Content-Length before any body byte is read and again while
/// reading, so pre-auth requests cannot make the handler read without bound.
fn read_req(s: &mut TcpStream) -> Result<Req, &'static str> {
    const BAD: &str = "400 Bad Request";
    const TOO_LARGE: &str = "413 Payload Too Large";
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        let n = match s.read(&mut tmp) {
            Ok(0) => return Err(""),
            Ok(n) => n,
            Err(_) => return Err(""),
        };
        buf.extend_from_slice(&tmp[..n]);
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = p + 4;
            break;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err(BAD);
        }
    }
    if header_end > MAX_HEADER_BYTES {
        return Err(BAD);
    }
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.lines();
    let request_line = lines.next().ok_or(BAD)?;
    let mut rl = request_line.split_whitespace();
    let method = rl.next().ok_or(BAD)?.to_string();
    let target = rl.next().ok_or(BAD)?.to_string();
    let (path_s, query_s) = target.split_once('?').unwrap_or((target.as_str(), ""));
    let path = path_s.to_string();
    let query = parse_query(query_s);
    let mut headers = HashMap::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let clen: usize = match headers.get("content-length") {
        Some(v) => v.trim().parse::<usize>().map_err(|_| BAD)?,
        None => 0,
    };
    let limit = body_limit_for(&path);
    if clen > limit {
        return Err(TOO_LARGE);
    }
    let mut body = buf[header_end..].to_vec();
    if body.len() > limit {
        return Err(TOO_LARGE);
    }
    while body.len() < clen {
        let n = match s.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => return Err(""),
        };
        body.extend_from_slice(&tmp[..n]);
        if body.len() > limit {
            return Err(TOO_LARGE);
        }
    }
    body.truncate(clen);
    Ok(Req { method, path, query, headers, body: String::from_utf8_lossy(&body).to_string() })
}

fn cookie_token(r: &Req) -> Option<String> {
    let c = r.headers.get("cookie")?;
    for part in c.split(';') {
        let p = part.trim();
        if let Some(v) = p.strip_prefix("z0dash=") {
            return Some(v.to_string());
        }
    }
    None
}

/// Constant-time byte comparison (tokens, passphrases).
pub(crate) fn ct_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    let mut d = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        d |= (*a.get(i).unwrap_or(&0) ^ *b.get(i).unwrap_or(&0)) as usize;
    }
    d == 0
}

fn ct_eq(a: &str, b: &str) -> bool {
    ct_eq_bytes(a.as_bytes(), b.as_bytes())
}

/// Authenticated if the cookie is a live browser session (looked up by SHA-256 of the cookie
/// value, so the raw session id is never stored), or the device dashboard token itself (the
/// Android WebView bridge sets `z0dash=<dashboard-token>` for the loopback origin).
fn authed(b: &Base, r: &Req) -> bool {
    let Some(t) = cookie_token(r) else { return false };
    if ct_eq(&t, &cur_dash_token(b)) {
        return true;
    }
    let nowu = now_unix();
    let key = session_key(&t);
    let hit = {
        let mut s = b.sessions.lock().unwrap_or_else(|e| e.into_inner());
        prune_sessions(&mut s, nowu);
        if let Some(v) = s.get_mut(&key) {
            v.1 = nowu;
            true
        } else {
            false
        }
    };
    if hit {
        sessions_maybe_save(b, nowu);
    }
    hit
}

/// Create a new browser session (256-bit random id; only its SHA-256 hash is kept in memory
/// and written to run/dashboard-sessions.json so the session survives dashboard restarts).
fn new_session(b: &Base) -> String {
    let sid = rand_hex(SESSION_ID_BYTES);
    let nowu = now_unix();
    let mut s = b.sessions.lock().unwrap_or_else(|e| e.into_inner());
    prune_sessions(&mut s, nowu);
    s.insert(session_key(&sid), (nowu, nowu));
    *b.sessions_saved.lock().unwrap_or_else(|e| e.into_inner()) = nowu;
    let _ = sessions_save(&b.root, &s);
    sid
}

/// Same-origin guard for state-changing requests: the browser/WebView Origin (when sent) must be
/// the loopback dashboard. Combined with the SameSite=Strict cookie and the CSRF header.
fn origin_ok(r: &Req) -> bool {
    match r.headers.get("origin") {
        None => true,
        Some(o) => o == "http://127.0.0.1:8080" || o == "http://localhost:8080" || o == "http://127.0.0.1:18080" || o.starts_with("http://127.0.0.1:") || o.starts_with("http://localhost:"),
    }
}

fn respond(s: &mut TcpStream, status: &str, ctype: &str, extra: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n{extra}\r\n{body}",
        body.len()
    );
    let _ = s.write_all(resp.as_bytes());
    let _ = s.flush();
}

/// Binary response (bundled brand logo); same security headers as `respond`.
fn respond_bytes(s: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: public, max-age=86400\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
    let _ = s.flush();
}

// ------------------------------------------------------------------------------------------------
// Performance profiles (Phase 21): run/perf.json
// ------------------------------------------------------------------------------------------------

/// Profiles offered in Settings → Performance. They tune only non-essential app behaviour
/// (dashboard refresh interval, animations, chart refresh, optional miner thread cap and log
/// retention) — consensus verification, syncing, attestation and voting are never touched.
pub const PERF_PROFILES: &[&str] = &["auto", "low", "balanced", "high", "server", "custom"];

fn perf_default() -> J {
    J::Obj(vec![
        ("profile".into(), J::Str("auto".into())),
        ("poll_secs".into(), J::Null),
        ("reduce_anim".into(), J::Bool(false)),
        ("miner_max_workers".into(), J::Null),
    ])
}

/// Current performance profile (defaults + clamped fields; never fails).
fn perf_load(root: &Path) -> J {
    let Some(j) = fs::read_to_string(root.join("run/perf.json")).ok().and_then(|raw| parse_json(&raw).ok()) else {
        return perf_default();
    };
    let prof = j.get("profile").and_then(|v| v.s()).unwrap_or("auto").to_string();
    let profile = if PERF_PROFILES.contains(&prof.as_str()) { prof } else { "auto".into() };
    let poll = j.get("poll_secs").and_then(|v| v.f()).filter(|p| (3.0..=60.0).contains(p)).map(|p| J::Num(p.floor()));
    let reduce = j.get("reduce_anim").and_then(|v| v.b()).unwrap_or(false);
    let mw = j.get("miner_max_workers").and_then(|v| v.f()).filter(|p| (1.0..=64.0).contains(p)).map(|p| J::Num(p.floor()));
    J::Obj(vec![
        ("profile".into(), J::Str(profile)),
        ("poll_secs".into(), poll.unwrap_or(J::Null)),
        ("reduce_anim".into(), J::Bool(reduce)),
        ("miner_max_workers".into(), mw.unwrap_or(J::Null)),
    ])
}

/// Validate and persist a performance profile from Settings → Performance.
fn perf_save(root: &Path, body: &str) -> Result<String, String> {
    let j = parse_json(body).map_err(|_| "invalid JSON".to_string())?;
    let profile = j.get("profile").and_then(|v| v.s()).unwrap_or("").to_string();
    if !PERF_PROFILES.contains(&profile.as_str()) {
        return Err("profile must be auto, low, balanced, high, server or custom".into());
    }
    let poll = match j.get("poll_secs") {
        None | Some(J::Null) => J::Null,
        Some(v) => {
            let p = v.f().ok_or("poll_secs must be a number")?;
            if !(3.0..=60.0).contains(&p) {
                return Err("poll_secs must be between 3 and 60".into());
            }
            J::Num(p.floor())
        }
    };
    let reduce = match j.get("reduce_anim") {
        None => false,
        Some(v) => v.b().ok_or("reduce_anim must be true or false")?,
    };
    let mw = match j.get("miner_max_workers") {
        None | Some(J::Null) => J::Null,
        Some(v) => {
            let p = v.f().ok_or("miner_max_workers must be a number")?;
            if !(1.0..=64.0).contains(&p) {
                return Err("miner_max_workers must be between 1 and 64".into());
            }
            J::Num(p.floor())
        }
    };
    let obj = J::Obj(vec![
        ("profile".into(), J::Str(profile)),
        ("poll_secs".into(), poll),
        ("reduce_anim".into(), J::Bool(reduce)),
        ("miner_max_workers".into(), mw),
    ]);
    let out = obj.to_json();
    let _ = fs::create_dir_all(root.join("run"));
    let tmp = root.join("run/perf.json.tmp");
    fs::write(&tmp, &out).map_err(|e| e.to_string())?;
    fs::rename(&tmp, root.join("run/perf.json")).map_err(|e| e.to_string())?;
    Ok(out)
}

fn handle(b: &Arc<Base>, mut s: TcpStream) {
    let r = match read_req(&mut s) {
        Ok(r) => r,
        Err("") => return,
        Err(status) => {
            let body = if status.starts_with("413") { "{\"error\":\"request body too large\"}" } else { "{\"error\":\"bad request\"}" };
            respond(&mut s, status, "application/json", "", body);
            return;
        }
    };
    let path = r.path.as_str();
    if r.method == "POST" && path == "/login" {
        // body: token=<hex> (form) or {"token":"..."}
        let token = if r.body.trim_start().starts_with('{') {
            // F094: malformed or over-deep JSON is a 400 and never counts as a token attempt.
            match parse_json(&r.body) {
                Ok(j) => j.get("token").and_then(|t| t.s().map(|x| x.to_string())).unwrap_or_default(),
                Err(_) => {
                    respond(&mut s, "400 Bad Request", "text/plain; charset=utf-8", "", "bad request");
                    return;
                }
            }
        } else {
            r.body
                .split('&')
                .find_map(|kv| kv.strip_prefix("token="))
                .map(|v| pct_decode(v))
                .unwrap_or_default()
        };
        let token = token.trim().to_string();
        // Throttle guessing: after 8 failures in 10 minutes the login waits 1.5 s per attempt.
        let fails = {
            let mut g = b.login_fails.lock().unwrap_or_else(|e| e.into_inner());
            if now_unix().saturating_sub(g.0) > 600 {
                *g = (now_unix(), 0);
            }
            g.1
        };
        if fails >= 8 {
            std::thread::sleep(Duration::from_millis(1500));
        }
        if ct_eq(&token, &cur_dash_token(b)) {
            let mut g = b.login_fails.lock().unwrap_or_else(|e| e.into_inner());
            *g = (now_unix(), 0);
            let sid = new_session(b);
            // Max-Age matches the absolute session lifetime; the server expires idle sessions.
            let extra = format!("Set-Cookie: z0dash={sid}; Path=/; HttpOnly; SameSite=Strict; Max-Age={SESSION_ABS_SECS}\r\nLocation: /");
            respond(&mut s, "303 See Other", "text/plain", &extra, "");
            return;
        } else {
            let mut g = b.login_fails.lock().unwrap_or_else(|e| e.into_inner());
            g.1 = g.1.saturating_add(1);
            drop(g);
            std::thread::sleep(Duration::from_millis(350));
            respond(&mut s, "401 Unauthorized", "text/html; charset=utf-8", "", LOGIN_HTML_ERR);
            return;
        }
    }
    if path == "/logout" {
        if let Some(t) = cookie_token(&r) {
            let mut sess = b.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sess.remove(&session_key(&t));
            *b.sessions_saved.lock().unwrap_or_else(|e| e.into_inner()) = now_unix();
            let _ = sessions_save(&b.root, &sess);
        }
        respond(&mut s, "303 See Other", "text/plain", "Set-Cookie: z0dash=; Max-Age=0; Path=/; HttpOnly; SameSite=Strict\r\nLocation: /", "");
        return;
    }
    if !authed(b, &r) {
        if path.starts_with("/api/") {
            respond(&mut s, "401 Unauthorized", "application/json", "", "{\"error\":\"auth\"}");
        } else {
            respond(&mut s, "200 OK", "text/html; charset=utf-8", "", LOGIN_HTML);
        }
        return;
    }
    // CSRF guard for every authenticated state-changing request: the per-process token from the
    // page's <meta name="csrf"> must be echoed in X-Z0-CSRF, and a browser Origin must be loopback.
    if r.method != "GET" && r.method != "HEAD" {
        let hdr_ok = r.headers.get("x-z0-csrf").map(|v| ct_eq(v, &b.csrf)).unwrap_or(false);
        if !hdr_ok || !origin_ok(&r) {
            respond(&mut s, "403 Forbidden", "application/json", "", "{\"error\":\"csrf\"}");
            return;
        }
    }
    match (r.method.as_str(), path) {
        ("GET", "/") => respond(&mut s, "200 OK", "text/html; charset=utf-8", "", &b.ui_html),
        ("GET", "/classic") => respond(&mut s, "200 OK", "text/html; charset=utf-8", "", &b.classic_html),
        ("GET", "/brand/logo.jpg") => respond_bytes(&mut s, "200 OK", "image/jpeg", LOGO_JPG),
        ("GET", "/api/history") => {
            let j = insights::history_json(&b.root, &r.query);
            respond(&mut s, "200 OK", "application/json", "", &j);
        }
        ("GET", "/api/logs") => {
            let j = insights::logs_json(&b.root, &r.query, &log_secrets(b));
            respond(&mut s, "200 OK", "application/json", "", &j);
        }
        ("GET", "/api/wallet/bonds") => jreply(&mut s, Ok(b.wallet.bonds_cache())),
        ("GET", "/api/addressbook") => {
            let p = b.root.join("run/addressbook.json");
            let body = fs::read_to_string(&p).ok().and_then(|s| parse_json(&s).ok()).map(|j| j.to_json()).unwrap_or_else(|| "{\"contacts\":[]}".into());
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        ("POST", "/api/addressbook") => match insights::validate_addressbook(&r.body) {
            Ok(body) => {
                let tmp = b.root.join("run/addressbook.json.tmp");
                let ok = fs::write(&tmp, &body).is_ok() && fs::rename(&tmp, b.root.join("run/addressbook.json")).is_ok();
                if ok {
                    respond(&mut s, "200 OK", "application/json", "", &body);
                } else {
                    jreply(&mut s, Err("cannot save the address book".into()));
                }
            }
            Err(e) => jreply(&mut s, Err(e)),
        },
        ("POST", "/api/auth/fresh") => {
            let pass = parse_json(&r.body).ok().and_then(|j| j.get("passphrase").and_then(|p| p.s().map(|x| x.to_string()))).unwrap_or_default();
            jreply(&mut s, b.wallet.fresh_auth(&pass));
        }
        // ---- Dashboard access token (Settings → Access & security) ----
        ("GET", "/api/auth/token") => {
            let t = cur_dash_token(b);
            let bits = t.len() * 4;
            let body = J::Obj(vec![("token".into(), J::Str(t)), ("bits".into(), J::Num(bits as f64)), ("chars".into(), J::Num(bits as f64 / 4.0))]).to_json();
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        ("POST", "/api/auth/regenerate") => match regenerate_dash_token(b) {
            Ok(sid) => {
                // The caller keeps working through a fresh session cookie; every other session
                // and the old device token are invalid from this moment on.
                let extra = format!("Set-Cookie: z0dash={sid}; Path=/; HttpOnly; SameSite=Strict; Max-Age={SESSION_ABS_SECS}\r\n");
                let bits = cur_dash_token(b).len() * 4;
                let body = J::Obj(vec![
                    ("ok".into(), J::Bool(true)),
                    ("token_bits".into(), J::Num(bits as f64)),
                    ("sessions_invalidated".into(), J::Bool(true)),
                ])
                .to_json();
                respond(&mut s, "200 OK", "application/json", &extra, &body);
            }
            Err(e) => jreply(&mut s, Err(e)),
        },
        // ---- Device-lock dashboard protection (read natively by DashboardActivity) ----
        ("GET", "/api/app-lock") => respond(&mut s, "200 OK", "application/json", "", &app_lock_load(&b.root).to_json()),
        ("POST", "/api/app-lock") => jreply(&mut s, app_lock_save(&b.root, &r.body)),
        // ---- Gabara application updates (separate from official z0 upstream releases) ----
        ("GET", "/api/app-update") => respond(&mut s, "200 OK", "application/json", "", &app_update_state(&b.root)),
        ("POST", "/api/app-update/source") => jreply(&mut s, app_update_save_source(&b.root, &r.body)),
        ("POST", "/api/app-update/auto") => jreply(&mut s, app_update_set_auto(&b.root, &r.body)),
        ("POST", "/api/app-update/check") => jreply(&mut s, app_update_check(&b.root)),
        ("GET", "/api/perf") => respond(&mut s, "200 OK", "application/json", "", &perf_load(&b.root).to_json()),
        ("POST", "/api/perf") => jreply(&mut s, perf_save(&b.root, &r.body)),
        ("GET", "/api/status") => {
            let j = status(b);
            respond(&mut s, "200 OK", "application/json", "", &j);
        }
        ("POST", "/api/control") => {
            let action = parse_json(&r.body).ok().and_then(|j| j.get("action").and_then(|a| a.s().map(|x| x.to_string()))).unwrap_or_default();
            // wallet-enable / wallet-disable are written directly by the dashboard
            if action == "wallet-enable" || action == "wallet-disable" {
                let want = b.root.join("run/wallet.want");
                let done = if action == "wallet-enable" { fs::write(&want, b"1\n").is_ok() } else { fs::remove_file(&want).is_ok() || !want.exists() };
                let body = if done { format!("{{\"ok\":true,\"action\":{}}}", jstr(&action)) } else { "{\"ok\":false}".into() };
                respond(&mut s, "200 OK", "application/json", "", &body);
                return;
            }
            let ok = matches!(action.as_str(), "start" | "stop" | "restart" | "miner-start" | "miner-stop" | "miner-restart" | "stop-all");
            if !ok {
                respond(&mut s, "400 Bad Request", "application/json", "", "{\"error\":\"bad action\"}");
                return;
            }
            // "start" while the node is already running is a no-op: it must never trigger a
            // restart of anything (an accidental Start tap while staking is active used to reach
            // the service and, via its duplicate-dashboard handling, could orphan the daemon).
            if action == "start" && !pids_named("z0d").is_empty() {
                let body = format!("{{\"ok\":true,\"action\":{},\"noop\":true}}", jstr(&action));
                respond(&mut s, "200 OK", "application/json", "", &body);
                return;
            }
            let tmp = b.root.join("run/ctl.tmp");
            let dst = b.root.join("run/ctl");
            let done = fs::write(&tmp, &action).is_ok() && fs::rename(&tmp, &dst).is_ok();
            let body = if done { format!("{{\"ok\":true,\"action\":{}}}", jstr(&action)) } else { "{\"ok\":false}".into() };
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        ("POST", "/api/storage/saver") => {
            // Permanent ON/OFF switch for Gabara Storage Saver (rc11): persists the user's
            // decision, then runs the normal status evaluation so the profile is written or
            // removed and at most one controlled graceful restart is requested when safe.
            let j = parse_json(&r.body).unwrap_or(J::Null);
            match j.get("enabled").and_then(|v| v.b()) {
                None => respond(&mut s, "400 Bad Request", "application/json", "", "{\"error\":\"enabled must be true or false\"}"),
                Some(en) => match saver_set_enabled(b, en) {
                    Ok(_) => {
                        let st = status(b);
                        let sv = parse_json(&st).ok().and_then(|x| x.get("storage_saver").cloned()).unwrap_or(J::Null);
                        let body = J::Obj(vec![("ok".into(), J::Bool(true)), ("enabled".into(), J::Bool(en)), ("storage_saver".into(), sv)]).to_json();
                        respond(&mut s, "200 OK", "application/json", "", &body);
                    }
                    Err(e) => jreply(&mut s, Err(e)),
                },
            }
        }
        ("POST", "/api/storage/profile") => {
            // Optional storage profile for existing installations: an explicit, consented
            // choice. "one-day" = 2,880 blocks + 256 MiB cache (the upstream z0 3.0.0 default
            // depth, shorter reorganisation window); "seven-day" = the Storage Saver profile
            // (20,160 blocks); "stock" = Storage Saver OFF (the 2.2.0 stock retention, 40,320
            // blocks, proofs only below the checkpoint).
            let j = parse_json(&r.body).unwrap_or(J::Null);
            let prof = j.get("profile").and_then(|v| v.s()).unwrap_or("").to_string();
            let res = match prof.as_str() {
                "one-day" => saver_set_profile(b, ONE_DAY_DEPTH),
                "seven-day" => saver_set_enabled(b, true),
                "stock" => saver_set_enabled(b, false),
                _ => {
                    respond(&mut s, "400 Bad Request", "application/json", "", "{\"error\":\"profile must be one-day, seven-day or stock\"}");
                    return;
                }
            };
            match res {
                Ok(_) => {
                    let st = status(b);
                    let sv = parse_json(&st).ok().and_then(|x| x.get("storage_saver").cloned()).unwrap_or(J::Null);
                    let body = J::Obj(vec![("ok".into(), J::Bool(true)), ("profile".into(), J::Str(prof)), ("storage_saver".into(), sv)]).to_json();
                    respond(&mut s, "200 OK", "application/json", "", &body);
                }
                Err(e) => jreply(&mut s, Err(e)),
            }
        }
        ("POST", "/api/walletjob") => {
            let cmd = parse_json(&r.body).ok().and_then(|j| j.get("cmd").and_then(|a| a.s().map(|x| x.to_string()))).unwrap_or_default();
            let ok = matches!(cmd.as_str(), "balance" | "bonds" | "transfers" | "notes" | "addresses" | "address" | "pending");
            if !ok {
                respond(&mut s, "400 Bad Request", "application/json", "", "{\"error\":\"bad cmd\"}");
                return;
            }
            let tmp = b.root.join("run/walletjob.tmp");
            let dst = b.root.join("run/walletjob");
            // remove the previous done marker so the UI can tell the new job's result apart
            let _ = fs::remove_file(b.root.join("run/job.done"));
            let done = fs::write(&tmp, &cmd).is_ok() && fs::rename(&tmp, &dst).is_ok();
            let body = if done { format!("{{\"ok\":true,\"cmd\":{}}}", jstr(&cmd)) } else { "{\"ok\":false}".into() };
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        // ---- Phase 17: wallet bridge, node read proxy, QR, miner/onboarding/settings ----
        // WP4 F148: tiny authenticated wallet-busy probe for the native install guard and the PC
        // deploy script — in-memory summary state only, no node/wallet RPC (answers in ms even
        // while /api/status waits on a slow z0d).
        ("GET", "/api/wallet/busy") => respond(&mut s, "200 OK", "application/json", "", &b.wallet.busy_json()),
        ("POST", "/api/wallet/unlock") => {
            let pass = parse_json(&r.body).ok().and_then(|j| j.get("passphrase").and_then(|p| p.s().map(|x| x.to_string()))).unwrap_or_default();
            jreply(&mut s, b.wallet.unlock(&pass));
        }
        ("POST", "/api/wallet/lock") => jreply(&mut s, b.wallet.lock()),
        ("POST", "/api/wallet/rpc") => {
            let j = parse_json(&r.body).unwrap_or(J::Null);
            jreply(&mut s, b.wallet.rpc(&j));
        }
        ("POST", "/api/wallet/cmd") => {
            let j = parse_json(&r.body).unwrap_or(J::Null);
            jreply(&mut s, b.wallet.cmd(&j));
        }
        ("POST", "/api/wallet/job") => {
            let id = parse_json(&r.body).ok().and_then(|j| j.get("id").and_then(|v| v.f())).unwrap_or(0.0) as u64;
            jreply(&mut s, b.wallet.job(id));
        }
        ("GET", "/api/wallet/jobs") => jreply(&mut s, Ok(b.wallet.jobs_list())),
        ("POST", "/api/wallet/daemon") => {
            let j = parse_json(&r.body).unwrap_or(J::Null);
            jreply(&mut s, b.wallet.daemon_action(&j));
        }
        ("POST", "/api/wallet/mode") => {
            let m = parse_json(&r.body).ok().and_then(|j| j.get("mode").and_then(|v| v.s().map(|x| x.to_string()))).unwrap_or_default();
            jreply(&mut s, b.wallet.set_mode(&m));
        }
        // ---- v3.2.0 guided vote-journal recovery (session + CSRF protected by the guards above) ----
        ("POST", "/api/wallet/vote-journal/status") => {
            let j = parse_json(&r.body).unwrap_or(J::Null);
            let refresh = j.get("refresh").and_then(|v| v.b()).unwrap_or(false);
            let body = b.wallet.vote_journal_status(node_chain_for_route(&b.root).as_deref(), !pids_named("z0-voter").is_empty(), refresh);
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        ("POST", "/api/wallet/vote-journal/prepare") => {
            let j = parse_json(&r.body).unwrap_or(J::Null);
            let info = node_getinfo_for_route(&b.root);
            let node_chain = info.as_ref().and_then(|i| i.get("chain_id")).and_then(|v| v.s()).map(|s| s.to_string());
            let body = b.wallet.vote_journal_prepare(&j, info.is_some(), node_chain.as_deref(), !pids_named("z0-voter").is_empty());
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        ("POST", "/api/wallet/vote-journal/recover") => {
            let j = parse_json(&r.body).unwrap_or(J::Null);
            let body = b.wallet.vote_journal_recover(&j, node_chain_for_route(&b.root).as_deref(), !pids_named("z0-voter").is_empty());
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        ("POST", "/api/node/rpc") => {
            let j = parse_json(&r.body).unwrap_or(J::Null);
            jreply(&mut s, b.wallet.node_rpc(&j));
        }
        ("POST", "/api/qr") => {
            let j = parse_json(&r.body).unwrap_or(J::Null);
            let text = j.get("text").and_then(|v| v.s()).unwrap_or("").to_string();
            let byte = j.get("byte").and_then(|v| v.b()).unwrap_or(false);
            match wallet::qr_svg(&text, byte) {
                Ok(svg) => jreply(&mut s, Ok(J::Obj(vec![("svg".into(), J::Str(svg))]).to_json())),
                Err(e) => jreply(&mut s, Err(e)),
            }
        }
        ("POST", "/api/settings/lock_minutes") => {
            let v = (parse_json(&r.body).ok().and_then(|j| j.get("minutes").and_then(|x| x.f())).unwrap_or(15.0) as u64).min(240);
            let done = fs::write(b.root.join("run/wallet.lock_minutes"), format!("{v}\n")).is_ok();
            let body = J::Obj(vec![("ok".into(), J::Bool(done)), ("minutes".into(), J::Num(v as f64))]).to_json();
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        ("GET", "/api/miner/config") => {
            let body = fs::read_to_string(b.root.join("run/miner.json")).unwrap_or_else(|_| "{}".into());
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        ("POST", "/api/miner/config") => {
            let j = parse_json(&r.body).unwrap_or(J::Null);
            match write_miner_config(&b.root, &j) {
                Ok(cfg) => jreply(&mut s, Ok(cfg)),
                Err(e) => jreply(&mut s, Err(e)),
            }
        }
        ("GET", "/api/onboarding") => {
            let body = fs::read_to_string(b.root.join("run/onboarding.json")).unwrap_or_else(|_| "{\"done\":false}".into());
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        ("POST", "/api/onboarding") => {
            let j = parse_json(&r.body).unwrap_or(J::Null);
            let profile = j.get("profile").and_then(|v| v.s()).unwrap_or("").to_string();
            let ok_profile = matches!(profile.as_str(), "node" | "node-voter" | "node-wallet-staking" | "node-mining" | "complete");
            if !ok_profile {
                jreply(&mut s, Err("unknown onboarding profile".into()));
                return;
            }
            if let Some(m) = j.get("wallet_mode").and_then(|v| v.s()) {
                if let Err(e) = b.wallet.set_mode(m) {
                    jreply(&mut s, Err(e));
                    return;
                }
            }
            let obj = J::Obj(vec![("done".into(), J::Bool(true)), ("profile".into(), J::Str(profile)), ("at".into(), J::Num(now_unix() as f64))]);
            let tmp = b.root.join("run/onboarding.json.tmp");
            let done = fs::write(&tmp, obj.to_json()).is_ok() && fs::rename(&tmp, b.root.join("run/onboarding.json")).is_ok();
            jreply(&mut s, if done { Ok(obj.to_json()) } else { Err("cannot write onboarding state".into()) });
        }
        ("POST", "/api/onboarding/reset") => {
            let _ = fs::remove_file(b.root.join("run/onboarding.json"));
            jreply(&mut s, Ok("{\"ok\":true}".into()));
        }
        ("GET", "/api/wallet/logs") => {
            let sec = log_secrets(b);
            let obj = J::Obj(vec![
                ("daemon".into(), J::Str(insights::redact_log(&b.wallet.daemon_log_tail(5000), &sec))),
                ("rpc".into(), J::Str(insights::redact_log(&b.wallet.rpc_log_tail(3000), &sec))),
            ]);
            respond(&mut s, "200 OK", "application/json", "", &obj.to_json());
        }
        // ---- v3.2.0 additional scope: automatic staking (approval mode only), live balances
        // while locked (read-only full view key), wallet alert settings and the Storage Saver
        // contract view. All are authenticated by the guards above; state-changing routes also
        // require the CSRF header and (where noted) the fresh-auth window / unlocked wallet.
        ("GET", "/api/autostake/status") => {
            let body = acc_autostake_status_json(b, now_unix());
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        // Requires the fresh-auth window (fresh_ok); binds to the stable wallet identity.
        ("POST", "/api/autostake/enable") => jreply(&mut s, acc_route_autostake_enable(b, &r.body, b.wallet.fresh_ok(), now_unix())),
        // Requires the fresh-auth window; updates only the approved fee limit.
        ("POST", "/api/autostake/fee") => jreply(&mut s, acc_route_autostake_fee(b, &r.body, b.wallet.fresh_ok(), now_unix())),
        // Always allowed; immediate revoke, no signature.
        ("POST", "/api/autostake/disable") => jreply(&mut s, acc_route_autostake_disable(b, now_unix())),
        // Requires the fresh-auth window + unlocked wallet; dry-run preview only (no signing).
        ("POST", "/api/autostake/approve/prepare") => {
            jreply(&mut s, acc_route_autostake_prepare(b, &r.body, b.wallet.fresh_ok(), b.wallet.is_unlocked(), now_unix()))
        }
        // Requires the fresh-auth window + unlocked wallet; executes the fixed plan via the
        // normal wallet stake job and relocks afterwards. Never confirmed without reconcile.
        ("POST", "/api/autostake/approve/commit") => {
            jreply(&mut s, acc_route_autostake_commit(b, &r.body, b.wallet.fresh_ok(), b.wallet.is_unlocked(), now_unix()))
        }
        ("POST", "/api/autostake/cancel") => {
            let body = acc_route_autostake_cancel(b, now_unix());
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        ("POST", "/api/autostake/reconcile") => {
            let body = acc_route_autostake_reconcile(b, now_unix());
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        ("GET", "/api/watch/status") => {
            let body = acc_watch_view(b, now_unix(), None).json;
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        // Requires the fresh-auth window; persists identity-bound watch settings (no view key
        // is ever received through this API).
        ("POST", "/api/watch/enable") => jreply(&mut s, acc_route_watch_enable(b, &r.body, b.wallet.fresh_ok(), now_unix())),
        // Requires the fresh-auth window; changes the fallback interval (30..600 s).
        ("POST", "/api/watch/fallback") => jreply(&mut s, acc_route_watch_fallback(b, &r.body, b.wallet.fresh_ok(), now_unix())),
        // Always allowed; removes dashboard access immediately (ViewVault owns the sealed file).
        ("POST", "/api/watch/disable") => jreply(&mut s, acc_route_watch_disable(b, now_unix())),
        ("GET", "/api/alerts/status") => {
            let body = acc_alerts_status_json(&b.root);
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        // Enabling requires the fresh-auth window; disabling is always allowed.
        ("POST", "/api/alerts/settings") => jreply(&mut s, acc_route_alerts_settings(b, &r.body, b.wallet.fresh_ok(), now_unix())),
        ("GET", "/api/storage/forecast") => {
            let body = acc_storage_forecast_json(b);
            respond(&mut s, "200 OK", "application/json", "", &body);
        }
        _ => respond(&mut s, "404 Not Found", "text/plain", "", "not found"),
    }
}

fn jreply(s: &mut TcpStream, r: Result<String, String>) {
    match r {
        Ok(body) => respond(s, "200 OK", "application/json", "", &body),
        Err(e) => {
            let body = J::Obj(vec![("error".into(), J::Str(e))]).to_json();
            respond(s, "200 OK", "application/json", "", &body);
        }
    }
}

/// Validate and store `run/miner.json` for the optional pool miner (NodeService reads it).
/// WP3 F033: the reward address must match the documented z0 mainnet address format (Bech32m
/// z01…, 2873 characters, valid checksum) and is stored in the canonical lower-case form
/// (z0-address encodes lower case and z0-miner's prefix check is case-sensitive, so an
/// all-upper address pasted from the Receive QR is accepted and saved as its lower-case form;
/// WP3 review fix). WP3 F087: the pool site must be an https:// URL (or
/// empty for the default) — the miner sends the pool configuration request and the reward
/// address registration to it, so http:// would expose them in clear text. WP3 F035: the
/// battery-temperature limit is clamped to the service's 30..45 °C range (hard ceiling 45 °C).
fn write_miner_config(root: &Path, j: &J) -> Result<String, String> {
    let s = |k: &str| j.get(k).and_then(|v| v.s()).map(|x| x.trim().to_string());
    let b = |k: &str, d: bool| j.get(k).and_then(|v| v.b()).unwrap_or(d);
    let address = s("address").unwrap_or_default();
    validate_z0_mainnet_address(&address)?;
    // Canonical lower case: z0-miner checks address.starts_with("z01") case-sensitively.
    let address = address.to_ascii_lowercase();
    let pool_site = s("pool_site").filter(|x| !x.is_empty()).unwrap_or_else(|| "https://pool.z0.network".into());
    if pool_site.len() > 200 || !pool_site.chars().all(|c| c.is_ascii_alphanumeric() || ".:/_-".contains(c)) {
        return Err("pool site must be an https:// URL (letters, digits, . : / _ - only)".into());
    }
    if !pool_site.starts_with("https://") || pool_site.len() <= "https://".len() {
        return Err("pool site must start with https:// — http:// is not accepted because the pool configuration and your reward address would be sent in clear text".into());
    }
    let rig = s("rig").filter(|x| !x.is_empty()).unwrap_or_else(|| "rig1".into());
    if rig.len() > 24 || !rig.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err("rig name: up to 24 letters, digits, _ or -".into());
    }
    let cpu_workers = (j.get("cpu_workers").and_then(|v| v.f()).unwrap_or(1.0) as u64).clamp(1, 64);
    let temp_limit_c = (j.get("temp_limit_c").and_then(|v| v.f()).unwrap_or(40.0) as u64).clamp(30, 45);
    let charging_only = b("charging_only", true);
    let obj = J::Obj(vec![
        ("address".into(), J::Str(address)),
        ("pool_site".into(), J::Str(pool_site)),
        ("rig".into(), J::Str(rig)),
        ("cpu_workers".into(), J::Num(cpu_workers as f64)),
        ("temp_limit_c".into(), J::Num(temp_limit_c as f64)),
        ("charging_only".into(), J::Bool(charging_only)),
    ]);
    let tmp = root.join("run/miner.json.tmp");
    fs::write(&tmp, obj.to_json()).map_err(|e| e.to_string())?;
    fs::rename(&tmp, root.join("run/miner.json")).map_err(|e| e.to_string())?;
    Ok(J::Obj(vec![("ok".into(), J::Bool(true)), ("config".into(), obj)]).to_json())
}

// ---------------------------------------------------------------------------------------------
// HTML
// ---------------------------------------------------------------------------------------------

/// Gabara brand emblem for the Settings → About (About the Developer) section: a 720×405 JPEG
/// compiled into the binary so the page never needs the network (served from
/// `dashboard/src/ui_logo.jpg`).
const LOGO_JPG: &[u8] = include_bytes!("ui_logo.jpg");

const LOGIN_HTML: &str = r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<meta name="color-scheme" content="dark"><title>Gabara z0 Node — sign in</title><style>
:root{--bg:#070b14;--card:#0e1524;--bd:rgba(148,163,184,.16);--fg:#e8eefc;--mut:#8ea0bd;--em:#34d399;--eb:#4f8cff}
*{box-sizing:border-box}
body{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;padding:20px;color:var(--fg);font-family:system-ui,-apple-system,"Segoe UI",Roboto,Helvetica,Arial,sans-serif;background:radial-gradient(1100px 620px at 12% -10%,rgba(52,211,153,.16),transparent 60%),radial-gradient(900px 560px at 105% 105%,rgba(79,140,255,.18),transparent 55%),var(--bg)}
.card{width:min(400px,100%);background:linear-gradient(180deg,rgba(20,30,50,.92),rgba(13,20,36,.96));border:1px solid var(--bd);border-radius:22px;padding:30px 26px 24px;box-shadow:0 30px 80px rgba(0,0,0,.5),inset 0 1px 0 rgba(255,255,255,.05)}
.brand{display:flex;align-items:center;gap:13px;margin-bottom:22px}
.logo{width:46px;height:46px;border-radius:14px;display:grid;place-items:center;font-weight:800;font-size:15px;letter-spacing:.02em;color:#04150f;background:linear-gradient(135deg,#a7f3d0,#34d399 55%,#22d3ee);box-shadow:0 8px 24px rgba(52,211,153,.35)}
.brand h1{font-size:19px;margin:0;letter-spacing:-.01em}
.brand p{margin:1px 0 0;color:var(--mut);font-size:12.5px}
label{display:block;font-size:12.5px;color:var(--mut);margin:0 0 6px}
input{width:100%;padding:12px 13px;border-radius:12px;border:1px solid var(--bd);background:rgba(5,9,17,.75);color:var(--fg);font-size:16px;outline:none}
input:focus{border-color:rgba(52,211,153,.6);box-shadow:0 0 0 3px rgba(52,211,153,.16)}
button{margin-top:14px;width:100%;padding:12px 14px;border-radius:12px;border:0;background:linear-gradient(135deg,#22c55e,#10b981);color:#03130c;font-weight:700;font-size:15px;cursor:pointer;letter-spacing:.01em}
button:active{transform:translateY(1px)}
.err{color:#fca5a5;font-size:13px;margin-top:12px;background:rgba(248,113,113,.12);border:1px solid rgba(248,113,113,.3);border-radius:10px;padding:8px 10px}
.help{margin-top:18px;padding-top:14px;border-top:1px solid var(--bd);color:var(--mut);font-size:12px;line-height:1.5}
.help code{display:block;margin-top:6px;padding:8px 10px;border-radius:9px;background:rgba(5,9,17,.8);border:1px solid var(--bd);color:#cbd5e1;font-family:ui-monospace,SFMono-Regular,Consolas,monospace;font-size:11.5px;word-break:break-all}
.forgot{margin:0 0 0 6px;width:auto;padding:0;border:0;background:none;color:#7dd3fc;font-weight:500;font-size:12px;text-decoration:underline;cursor:pointer}
.fh{margin-top:8px;color:#cbd5e1;line-height:1.5;font-size:12px}
</style></head><body>
<form class="card" method="post" action="/login">
<div class="brand"><div class="logo">Z0</div><div><h1>Gabara z0 Node</h1><p>Local control panel · wallet, staking &amp; voting, node</p></div></div>
<label for="tok">Dashboard access token</label>
<input id="tok" name="token" type="password" placeholder="Paste the token from this device" autocomplete="current-password" autofocus>
<button type="submit">Sign in</button>
<div class="help">Access is limited to this device (127.0.0.1) and needs the per-device token, which never leaves the device. In the Gabara Z0 Node app the dashboard signs in automatically; the token is shown in the app under Settings &rarr; Access &amp; security.<button type="button" class="forgot" onclick="z0Forgot()">Forgot access token?</button><div id="forgotHelp" class="fh" hidden></div></div>
</form>
<script>
function z0Forgot(){var h=document.getElementById('forgotHelp');try{if(window.Z0Native&&typeof Z0Native.recoverAccess==='function'){h.hidden=false;h.textContent='Confirm your device PIN, password or biometric…';Z0Native.recoverAccess();return;}}catch(e){}h.hidden=false;h.textContent='Open the Gabara Z0 Node app on this device: it signs in automatically. Inside the app, tap “Forgot access token?” on this sign-in page and confirm your device PIN, password or biometric, or open Settings → Access & security.';}
window.z0RecoverFailed=function(m){var h=document.getElementById('forgotHelp');if(h){h.hidden=false;h.textContent=m||'Device lock was not confirmed.';}};
</script></body></html>"#;

const LOGIN_HTML_ERR: &str = r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<meta name="color-scheme" content="dark"><title>Gabara z0 Node — sign in</title><style>
:root{--bg:#070b14;--card:#0e1524;--bd:rgba(148,163,184,.16);--fg:#e8eefc;--mut:#8ea0bd}
*{box-sizing:border-box}
body{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;padding:20px;color:var(--fg);font-family:system-ui,-apple-system,"Segoe UI",Roboto,Helvetica,Arial,sans-serif;background:radial-gradient(1100px 620px at 12% -10%,rgba(52,211,153,.16),transparent 60%),radial-gradient(900px 560px at 105% 105%,rgba(79,140,255,.18),transparent 55%),var(--bg)}
.card{width:min(400px,100%);background:linear-gradient(180deg,rgba(20,30,50,.92),rgba(13,20,36,.96));border:1px solid var(--bd);border-radius:22px;padding:30px 26px 24px;box-shadow:0 30px 80px rgba(0,0,0,.5)}
.brand{display:flex;align-items:center;gap:13px;margin-bottom:22px}
.logo{width:46px;height:46px;border-radius:14px;display:grid;place-items:center;font-weight:800;font-size:15px;color:#04150f;background:linear-gradient(135deg,#a7f3d0,#34d399 55%,#22d3ee);box-shadow:0 8px 24px rgba(52,211,153,.35)}
.brand h1{font-size:19px;margin:0}.brand p{margin:1px 0 0;color:var(--mut);font-size:12.5px}
label{display:block;font-size:12.5px;color:var(--mut);margin:0 0 6px}
input{width:100%;padding:12px 13px;border-radius:12px;border:1px solid var(--bd);background:rgba(5,9,17,.75);color:var(--fg);font-size:16px;outline:none}
input:focus{border-color:rgba(52,211,153,.6);box-shadow:0 0 0 3px rgba(52,211,153,.16)}
button{margin-top:14px;width:100%;padding:12px 14px;border-radius:12px;border:0;background:linear-gradient(135deg,#22c55e,#10b981);color:#03130c;font-weight:700;font-size:15px;cursor:pointer}
.err{color:#fca5a5;font-size:13px;margin-top:12px;background:rgba(248,113,113,.12);border:1px solid rgba(248,113,113,.3);border-radius:10px;padding:8px 10px}
.help{margin-top:18px;padding-top:14px;border-top:1px solid var(--bd);color:var(--mut);font-size:12px;line-height:1.5}
.forgot{margin:0 0 0 6px;width:auto;padding:0;border:0;background:none;color:#7dd3fc;font-weight:500;font-size:12px;text-decoration:underline;cursor:pointer}
.fh{margin-top:8px;color:#cbd5e1;line-height:1.5;font-size:12px}
</style></head><body>
<form class="card" method="post" action="/login">
<div class="brand"><div class="logo">Z0</div><div><h1>Gabara z0 Node</h1><p>Local control panel</p></div></div>
<label for="tok">Dashboard access token</label>
<input id="tok" name="token" type="password" placeholder="Dashboard token" autocomplete="current-password" autofocus>
<button type="submit">Sign in</button>
<div class="err">That token was not accepted — check it and try again.</div>
<div class="help"><button type="button" class="forgot" onclick="z0Forgot()">Forgot access token?</button><div id="forgotHelp" class="fh" hidden></div></div>
</form>
<script>
function z0Forgot(){var h=document.getElementById('forgotHelp');try{if(window.Z0Native&&typeof Z0Native.recoverAccess==='function'){h.hidden=false;h.textContent='Confirm your device PIN, password or biometric…';Z0Native.recoverAccess();return;}}catch(e){}h.hidden=false;h.textContent='Open the Gabara Z0 Node app on this device: it signs in automatically. Inside the app, tap “Forgot access token?” on this sign-in page and confirm your device PIN, password or biometric, or open Settings → Access & security.';}
window.z0RecoverFailed=function(m){var h=document.getElementById('forgotHelp');if(h){h.hidden=false;h.textContent=m||'Device lock was not confirmed.';}};
</script></body></html>"#;

/// Dashboard v7 (Phase 18, v2.2.0-rc1): the design-system interface. `ui.html` is the page
/// template with placeholders for the bundled local assets (no CDN, no external fonts, no
/// network requests): `ui.css` (design tokens + components), `ui_icons.svg` (inline icon
/// sprite), `ui.js` (state layer, components, charts, views) and the per-process CSRF token.
fn compose_ui(csrf: &str) -> String {
    include_str!("ui.html")
        .replace("/*__Z0_CSS__*/", include_str!("ui.css"))
        .replace("<!--__Z0_ICONS__-->", include_str!("ui_icons.svg"))
        .replace("/*__Z0_WALLET_EYE_JS__*/", include_str!("gabara-wallet-eye.js"))
        .replace("/*__Z0_JS__*/", include_str!("ui.js"))
        .replace("__Z0_CSRF__", csrf)
}

fn compose_classic(csrf: &str) -> String {
    DASH_HTML.replace("__Z0_CSRF__", csrf)
}

/// Dashboard v5 (v2.0.0-rc1), still reachable at `/classic`.
const DASH_HTML: &str = r##"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Gabara Z0 Node</title><style>
:root{--bg:#0e1116;--card:#161b22;--bd:#30363d;--fg:#e6edf3;--mut:#8b949e;--ok:#3fb950;--bad:#f85149;--warn:#d29922;--acc:#58a6ff}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font-family:system-ui,-apple-system,Segoe UI,sans-serif;font-size:14px}
header{display:flex;align-items:center;gap:12px;padding:12px 16px;border-bottom:1px solid var(--bd);position:sticky;top:0;background:var(--bg);z-index:2}
header h1{font-size:16px;margin:0;flex:1}main{padding:14px;max-width:1100px;margin:0 auto}
.grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(250px,1fr));gap:12px}
.card{background:var(--card);border:1px solid var(--bd);border-radius:10px;padding:12px 14px;min-width:0}
.card h2{font-size:12px;text-transform:uppercase;letter-spacing:.06em;color:var(--mut);margin:0 0 8px}
.row{display:flex;justify-content:space-between;gap:10px;padding:3px 0;border-bottom:1px dashed #21262d;font-size:13.5px}
.row:last-child{border-bottom:0}.row span:first-child{color:var(--mut)}.row span:last-child{font-variant-numeric:tabular-nums;text-align:right;word-break:break-word}
.ok{color:var(--ok)}.bad{color:var(--bad)}.warn{color:var(--warn)}.mut{color:var(--mut)}
.btn{padding:7px 12px;border-radius:8px;border:1px solid var(--bd);background:#21262d;color:var(--fg);font-size:13px;cursor:pointer}
.btn.pri{background:#238636;border-color:#2ea043}.btn.dan{background:#8b2c2c;border-color:#b03a3a}.btn:active{opacity:.7}
.ctl{display:flex;flex-wrap:wrap;gap:8px;margin:12px 0}
pre{background:#0d1117;border:1px solid var(--bd);border-radius:8px;padding:10px;overflow:auto;font-size:11.5px;line-height:1.45;max-height:280px;margin:0;white-space:pre-wrap;word-break:break-all}
.errlist{color:#ffb3ad}.big{font-size:20px;font-weight:600}
.muted{color:var(--mut);font-size:12px}input.tok{padding:7px;border-radius:8px;border:1px solid var(--bd);background:#0d1117;color:var(--fg)}
</style></head><body>
<header><h1>Gabara z0 Node</h1><span id="ver" class="muted"></span><span id="clock" class="muted"></span><a href="/logout" id="logoutLink" class="btn" style="text-decoration:none">Log out</a></header>
<main>
<div class="ctl">
  <button class="btn pri" onclick="ctl('start')">Start node</button>
  <button class="btn" onclick="ctl('restart')">Restart</button>
  <button class="btn dan" onclick="if(confirm('Stop the z0 node and voter?'))ctl('stop')">Stop node</button>
  <span style="flex:1"></span>
  <button class="btn" onclick="ctl('miner-start')">Start miner</button>
  <button class="btn dan" onclick="ctl('miner-stop')">Stop miner</button>
</div>
<div class="grid" id="grid"></div>
<h2 style="font-size:12px;text-transform:uppercase;letter-spacing:.06em;color:var(--mut);margin:16px 0 6px">Wallet console — read-only z0-wallet commands (the staking daemon is paused for the job)</h2>
<div class="ctl">
  <button class="btn" onclick="wjob('balance')">Balance</button>
  <button class="btn" onclick="wjob('bonds')">Bonds</button>
  <button class="btn" onclick="wjob('transfers')">Transfers</button>
  <button class="btn" onclick="wjob('notes')">Notes</button>
  <button class="btn" onclick="wjob('addresses')">Addresses</button>
  <button class="btn" onclick="wjob('pending')">Pending</button>
</div>
<div class="muted" id="jobinfo">no job yet</div>
<pre id="jobout">—</pre>
<pre class="errlist" id="joberr" style="margin-top:8px;display:none"></pre>
<h2 style="font-size:12px;text-transform:uppercase;letter-spacing:.06em;color:var(--mut);margin:16px 0 6px">Staking daemon log (logs/wallet.log)</h2>
<pre id="wlog">—</pre>
<h2 style="font-size:12px;text-transform:uppercase;letter-spacing:.06em;color:var(--mut);margin:16px 0 6px">Recent errors / warnings</h2>
<pre class="errlist" id="errs">—</pre>
<h2 style="font-size:12px;text-transform:uppercase;letter-spacing:.06em;color:var(--mut);margin:16px 0 6px">Log tail (z0d + voter)</h2>
<pre id="log">—</pre>
<p class="muted">Figures come from the node RPC, the z0-wallet CLI on the tablet (wallet mode) and Android battery/thermal services. The tablet keeps the encrypted wallet only when you put it in data/wallet; no spending happens without your passphrase file.</p>
</main>
<script>
const CSRF="__Z0_CSRF__";
const $=id=>document.getElementById(id);
function esc(s){return String(s).replace(/[&<>"]/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[c]))}
function row(k,v,cls){return `<div class="row"><span>${esc(k)}</span><span class="${cls||''}">${v}</span></div>`}
function kvRow(a){return a===true?row('Keeper watchdog','<span class="ok">running</span>','ok'):a===false?row('Keeper watchdog','<span class="bad">NOT running</span>','bad'):row('Keeper watchdog','<span class="mut">unknown (not reported)</span>','mut')}
function card(t,body){return `<div class="card"><h2>${esc(t)}</h2>${body}</div>`}
function fmtBytes(kb){if(!kb)return '—';const u=['KB','MB','GB','TB'];let i=0,v=kb;while(v>=1024&&i<u.length-1){v/=1024;i++}return v.toFixed(i?1:0)+' '+u[i]}
function fmtDur(s){if(s==null)return '—';s=Math.floor(s);const d=Math.floor(s/86400),h=Math.floor(s%86400/3600),m=Math.floor(s%3600/60);return (d?d+'d ':'')+h+'h '+m+'m'}
function fmtHr(mh){const v=Number(mh);if(mh==null||!isFinite(v)||v<0)return '—';if(v>=0.1)return v.toFixed(2)+' MH/s';if(v>=0.001)return (v*1000).toFixed(v*1000>=100?1:2)+' KH/s';if(v>0)return Math.round(v*1e6).toLocaleString()+' H/s';return '0 H/s'}
if(window.Z0Native&&$('logoutLink'))$('logoutLink').style.display='none';
function z0(atoms){if(atoms==null)return '—';return (atoms/1e8).toLocaleString(undefined,{maximumFractionDigits:2})+' Z0'}
async function ctl(a){try{const r=await fetch('/api/control',{method:'POST',headers:{'Content-Type':'application/json','X-Z0-CSRF':CSRF},body:JSON.stringify({action:a})});if(!r.ok)throw 0}catch(e){alert('control failed')}}
async function wjob(cmd){
 try{
  const r=await fetch('/api/walletjob',{method:'POST',headers:{'Content-Type':'application/json','X-Z0-CSRF':CSRF},body:JSON.stringify({cmd})});
  if(!r.ok) throw 0;
  $('jobinfo').textContent='job queued: '+cmd+' …'; $('jobout').textContent='…'; $('joberr').style.display='none';
  let n=0; const iv=setInterval(()=>{ tick(); if(++n>14) clearInterval(iv); },1500);
 }catch(e){alert('wallet job failed')}
}
async function tick(){
 try{
  const r=await fetch('/api/status');if(r.status===401){location.reload();return}
  const s=await r.json();const n=s.node,f=s.finality,v=s.voter,m=s.miner,y=s.system,wal=s.wallet_legacy||{};
  $('clock').textContent=new Date().toLocaleTimeString();
  $('ver').textContent='app '+(s.app_version||'?')+((s.core_version||s.upstream_z0_version)?' · core '+(s.core_version||s.upstream_z0_version):'');
  let h='';
  // WP2 D1: the server's sync_state is shown as-is; the last block age uses the top-level stall
  // report tip_age (600 s threshold, the same SAVER_SYNC_TIP_MAX_AGE_SECS rule as the v7 UI),
  // falling back to the lane age only for an old payload.
  const ta=n.tip_age_secs!=null?n.tip_age_secs:n.tip_lane_age_secs;
  h+=card('Node', row('Status', n.running?(n.rpc_ok?'<span class="ok">running · RPC ok</span>':'<span class="warn">running · RPC starting/unreachable</span>'):'<span class="bad">stopped</span>')
    +row('App build', esc(s.app_version||'—')+' · embedded core '+esc(s.core_version||'—')+' · upstream z0 '+esc(s.upstream_z0_version||'—'))
    +row('Node uptime', n.uptime_secs!=null?fmtDur(n.uptime_secs):'—')
    +row('Height', n.height!=null?Number(n.height).toLocaleString():'—')
    +row('Finalized', n.finalized_height!=null?Number(n.finalized_height).toLocaleString():'—')
    +row('Connected peers', n.peers&&n.peers.count!=null?`${n.peers.count} (in ${n.peers.inbound} / out ${n.peers.outbound})`:'—')
    +row('Last block age', ta!=null?fmtDur(ta):'—', ta!=null?(ta<=600?'ok':'warn'):'')
    +row('Sync state', n.sync_state?esc(String(n.sync_state)):'—', n.sync_state==='synced'?'ok':(n.sync_state==='offline'?'bad':'warn'))
    +row('Mempool', n.mempool!=null?n.mempool+' tx':'—')
    +row('Version / net', (n.version||'—')+' · '+(n.network||'—'))
    +row('Epoch', (n.epoch!=null?n.epoch+' → next '+(n.epoch+1):'—'))
    +row('Eligible stake', n.eligible_weight_atoms!=null?z0(n.eligible_weight_atoms):'—')
  );
  const w=f.weekly||{};
  const reg=w.registration;
  h+=card('Voter & finality', row('Voter process', v.running?(v.stopping?'<span class="warn">stopping (node is down)</span>':'<span class="ok">running (pid '+v.pid+')</span>'):'<span class="bad">not running</span>')
    +row('Voter uptime', v.uptime_secs!=null?fmtDur(v.uptime_secs):'—')
    +row('Voter key', v.key_exists?'<span class="ok">created</span>':'<span class="warn">not created</span>')
    +row('Voter journal', v.initialized?'<span class="ok">votes journal present</span>':'<span class="warn">not initialized</span>')
    +row('Votes reported', v.votes_reported)
    +row('Last vote line', v.last_vote_line?esc(v.last_vote_line):'—')
    +row('Finality mode', f.mode?esc(f.mode):'—', f.mode==='checkpoint'?'ok':(f.mode==='conflict'?'bad':'warn'))
    +row('Justified height', f.justified_height!=null?Number(f.justified_height).toLocaleString():'—')
    +row('Period keys', f.period_keys!=null?f.period_keys+' registered':'—')
    +row('Weekly keys from block', w.from_height!=null?Number(w.from_height).toLocaleString():'—')
    +row('Weekly keys registered', w.registration? `${reg.registered} this week (week ${reg.week}, blocks ${reg.first_height}–${reg.last_height})`:'—')
    +row('Offences', Array.isArray(f.offences)?f.offences.length:0, (f.offences&&f.offences.length)?'bad':'ok')
  );
  h+=card('System', kvRow(s.keeper_alive)
    +row(y.cpu_source==='z0d'?'z0d CPU (one core = 100 %)':'CPU', y.cpu_percent!=null?y.cpu_percent.toFixed(1)+' %':'—')
    +row('Load average', y.loadavg||'—')
    +row('RAM available', fmtBytes(y.mem_available_kb)+' of '+fmtBytes(y.mem_total_kb))
    +row('Swap free', fmtBytes(y.swap_free_kb)+' of '+fmtBytes(y.swap_total_kb))
    +row('Storage free', fmtBytes(y.storage_avail_kb)+' of '+fmtBytes(y.storage_total_kb))
    +row('Uptime', fmtDur(y.uptime_secs))
    +row('IP (wlan0)', y.ip||'—')
    +row('Watchdog restarts (since service start)', y.restarts_z0d!=null?String(y.restarts_z0d):'—')
  );
  const st=s.storage||{};
  h+=card('Storage & pruning — Gabara Storage Saver', row('Chain logical', st.chain_logical_bytes!=null?fmtBytes(st.chain_logical_bytes/1024):'—')
    +row('Allocated on disk', st.chain_allocated_bytes!=null?fmtBytes(st.chain_allocated_bytes/1024):'—')
    +row('Reclaimed (punched)', st.reclaimed_bytes>0?fmtBytes(st.reclaimed_bytes/1024):(st.reclaimed_bytes!=null?'0 KB':'—'), st.reclaimed_bytes>0?'ok':'mut')
    +row('Statements index', fmtBytes((st.statements_bytes||0)/1024))
    +row('Checkpoint', fmtBytes((st.checkpoint_bytes||0)/1024))
    +row('Filesystem', (st.fs_type?esc(st.fs_type):'—')+' · hole punch '+(st.punch_supported===true?'<span class="ok">supported</span>':st.punch_supported===false?'<span class="warn">not supported</span>':'<span class="mut">unknown (checking)</span>'))
    +row('Prune depth', st.archive?'<span class="mut">archive (no pruning)</span>':(st.prune_depth!=null?Number(st.prune_depth).toLocaleString()+' blocks'+(st.past_checkpoint?' (past checkpoint)':' (checkpoint only)'):'—'))
    +row('Finalized height', st.finalized_height!=null?Number(st.finalized_height).toLocaleString():'—')
    +row('Prune-eligible ≤', st.eligible_height!=null?Number(st.eligible_height).toLocaleString():'—')
    +row('Whole / digest blocks', (st.whole_blocks!=null?Number(st.whole_blocks).toLocaleString():'—')+' / '+(st.digest_blocks!=null?Number(st.digest_blocks).toLocaleString():'—'))
    +row('Digest up to height', st.digest_blocks>0&&st.max_digest_height!=null?Number(st.max_digest_height).toLocaleString():'—')
    +row('Growth', st.growth_mb_per_day!=null?st.growth_mb_per_day.toFixed(1)+' MB/day'+(st.growth_window_min?` (${st.growth_window_min} min)`:''):'— (warming up)')
    +row('Retention phase', (st.forecast&&st.forecast.phase_label)?esc(st.forecast.phase_label):'—')
    +row('Time to the stop reserve', (st.forecast&&st.forecast.reserve_first===true)?((st.forecast.reserve_first_time_days!=null)?'~'+Number(st.forecast.reserve_first_time_days).toFixed(1)+' days (reached before fill)':'reserve reached before fill — time unknown'):((st.forecast&&st.forecast.time_to_reserve&&st.forecast.time_to_reserve.days!=null)?'~'+Number(st.forecast.time_to_reserve.days).toFixed(1)+' days':'not estimable yet'), (st.forecast&&st.forecast.reserve_first===true)?'warn':'')
    +row('Prune events', st.last_prune_event?esc(st.last_prune_event):'none')
    +(st.last_prune_error?row('Prune error', esc(st.last_prune_error),'bad'):'')
  );
  const t=y.temps||{};
  const ts=['AP','SKIN','BAT','USB'].filter(k=>t[k]!=null).map(k=>`${k} ${t[k]}°C`).join(' · ')||'—';
  const batOk=y.ac_powered||y.usb_powered;
  h+=card('Battery & thermal', row('Battery', y.battery_level!=null?y.battery_level+' %'+(y.battery_status?' ('+y.battery_status+')':''):'—', batOk?'ok':'warn')
    +row('Battery temp', y.battery_temp_c!=null?y.battery_temp_c+' °C':'—')
    +row('Thermal status', y.thermal_status!=null?y.thermal_status+' (0 nominal)':'—', y.thermal_status>0?'warn':'ok')
    +row('Temps', ts)
    +row('Power', y.ac_powered?'AC powered':(y.usb_powered?'USB powered':'battery only'), batOk?'ok':'bad')
  );
  h+=card('Miner (optional)', row('Miner process', m.running?'<span class="ok">running</span>':(m.want?(m.paused?'<span class="warn">enabled — paused</span> — '+esc(m.paused_detail||m.paused_reason||''):'<span class="warn">enabled — waiting to start</span>'+(m.paused_detail?' — '+esc(m.paused_detail):'')):'<span class="mut">stopped</span>'))
    +row('Configured', m.configured?'<span class="ok">yes (run/miner.json)</span>':'<span class="mut">no</span>')
    +row('Hashrate', m.hashrate_mh!=null?esc(fmtHr(m.hashrate_mh)):'—')
    +row('Shares (last run)', m.shares_sent!=null?esc(String(m.shares_sent))+' sent · '+esc(String(m.shares_ok))+' accepted · '+esc(String(m.shares_bad))+' rejected':'—')
    +(m.active&&m.active.address?row('Active reward address', esc(String(m.active.address).slice(0,14))+'…'+esc(String(m.active.address).slice(-8))+' · rig '+esc(String(m.active.rig||'rig1'))):'')
    +(m.pending_restart?row('Saved changes','<span class="warn">pending — press Restart on the Mining page to apply</span>'):'')
    +row('CPU workers', esc(String(m.effective_workers!=null?m.effective_workers:(m.config&&m.config.cpu_workers)||1))+(m.perf_cap!=null?' (capped by profile '+esc(String(m.perf_profile||''))+'; configured '+esc(String((m.config&&m.config.cpu_workers)||''))+')':(m.config&&m.config.cpu_workers!=null?' configured':'')))
  );
  {
    const u=s.updates||null;
    let uh='';
    if(u && Array.isArray(u.items)){
      uh+=row('Last checked', u.checked_at?new Date(u.checked_at*1000).toLocaleString():'—');
      u.items.forEach(it=>{
        if(it.latest==null){ uh+=row(it.repo, '<span class="warn">check failed (installed '+(esc(it.installed)||'?')+')</span>'); }
        else {
          const st = it.update_available===true ? ' <span class="warn">UPDATE AVAILABLE</span>' : (it.update_available===false ? ' <span class="ok">up to date</span>' : '');
          uh+=row(it.repo, esc(it.installed||'?')+' → '+esc(it.latest)+st);
        }
      });
      if(u.error) uh+=row('Error', esc(u.error), 'bad');
      if(u.update_available) uh+='<div class="warn" style="margin-top:6px">A newer official release exists. Official releases ship x86_64 binaries only — rebuild and deploy for the tablet on the PC with: <code>bash scripts/update_android.sh --build</code></div>';
      else uh+='<div class="muted" style="margin-top:6px">Checked every 6 h. Official releases are x86_64 — a newer tag is rebuilt for the tablet on the PC (<code>scripts/update_android.sh --build</code>).</div>';
    } else {
      uh='<div class="muted">no check yet — the supervisor runs z0-updater within 2 minutes of start</div>';
    }
    h+=card('Updates', uh);
  }
  h+=card('Wallet & staking', row('Wallet mode', wal.want?'<span class="ok">on</span>':'<span class="mut">off</span>')
    +row('Wallet file', wal.file?'<span class="ok">present</span>':'<span class="warn">missing</span>')
    +row('Passphrase file', wal.passphrase_file?'<span class="ok">present</span>':'<span class="warn">missing</span>')
    +row('Staking daemon', wal.daemon_running?'<span class="ok">running (pid '+wal.daemon_pid+')</span>':'<span class="mut">stopped</span>')
    +row('Last job', wal.job?esc(wal.job):'—')
    +(wal.want
      ? '<div class="ctl" style="margin:8px 0 0"><button class="btn dan" onclick="if(confirm(\'Disable wallet mode and stop the staking daemon?\'))ctl(\'wallet-disable\')">Disable wallet daemon</button></div>'
      : '<div class="ctl" style="margin:8px 0 0"><button class="btn pri" onclick="ctl(\'wallet-enable\')">Enable wallet daemon</button></div>')
  );
  $('grid').innerHTML=h;
  $('log').textContent=(s.log_tail||[]).join('\n')||'—';
  $('errs').textContent=(s.error_lines||[]).join('\n')||'—';
  if(wal.job){ $('jobinfo').textContent='last job: '+wal.job; }
  $('jobout').textContent=(wal.job_out&&wal.job_out.length)?wal.job_out:'—';
  if(wal.job_err&&wal.job_err.length){ $('joberr').style.display='block'; $('joberr').textContent=wal.job_err; } else { $('joberr').style.display='none'; }
  $('wlog').textContent=(wal.log_tail||[]).join('\n')||'—';
 }catch(e){$('clock').textContent='connection lost'}
}
tick();setInterval(tick,3000);
</script></body></html>"##;

// ---------------------------------------------------------------------------------------------
// main
// ---------------------------------------------------------------------------------------------

fn main() {
    let mut root = PathBuf::from("/data/local/tmp/z0");
    // Loopback by default: the dashboard is never reachable from other devices unless an
    // operator explicitly passes --listen. The Android service also passes 127.0.0.1:8080.
    let mut listen = "127.0.0.1:8080".to_string();
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--base" if i + 1 < args.len() => {
                root = PathBuf::from(&args[i + 1]);
                i += 1;
            }
            "--listen" if i + 1 < args.len() => {
                listen = args[i + 1].clone();
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    let _ = fs::create_dir_all(root.join("run"));
    let dash_token = load_or_make_dash_token(&root);
    let csrf = rand_hex16();
    let ui_html = compose_ui(&csrf);
    let classic_html = compose_classic(&csrf);
    let seeded = insights::seed_history(&root);
    if seeded > 0 {
        eprintln!("z0-dashboard: telemetry history seeded from soak.jsonl ({seeded} samples)");
    }
    let saved_sessions = sessions_load(&root);
    if !saved_sessions.is_empty() {
        eprintln!("z0-dashboard: restored {} remembered browser session(s)", saved_sessions.len());
    }
    let base = Arc::new(Base {
        root: root.clone(),
        token: String::new(),
        dash_token: Mutex::new(dash_token),
        csrf,
        sessions: Mutex::new(saved_sessions),
        sessions_saved: Mutex::new(now_unix()),
        login_fails: Mutex::new((0, 0)),
        ui_html,
        classic_html,
        cpu: Mutex::new(None),
        storage: StorageMon::default(),
        wallet: Arc::new(wallet::WalletMon::new(&root)),
        saver_lock: Mutex::new(()),
        progress: Mutex::new(HeightProgress::default()),
        first_seen: Mutex::new(FirstSeen::default()),
    });
    let _ = &base.token;
    // v3.2.0: background incremental blocks.z0 store index (one full walk on start, then
    // appended records + first-whole/prune-rewrite checks every 60 s). status() never walks the
    // store, so a refresh stays cheap.
    {
        let b = base.clone();
        std::thread::spawn(move || loop {
            refresh_store_index(&b, now_unix());
            std::thread::sleep(Duration::from_secs(60));
        });
    }
    eprintln!("z0-dashboard: listening on {listen} (base {}, token file {})", root.display(), root.join("run/dashboard-token").display());
    // Soak log: one JSON status line per minute into logs/soak.jsonl (kept for the 24 h test
    // and later); rotated to soak.jsonl.1 at 5 MB. The same sample is compacted into
    // logs/history.jsonl for the dashboard's historical charts (Phase 18).
    {
        let b = base.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(60));
            let line = status(&b);
            let p = b.root.join("logs/soak.jsonl");
            if let Ok(md) = fs::metadata(&p) {
                if md.len() > 5_000_000 {
                    let _ = fs::rename(&p, b.root.join("logs/soak.jsonl.1"));
                }
            }
            if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&p) {
                let _ = f.write_all(line.as_bytes());
                let _ = f.write_all(b"\n");
            }
            insights::write_history(&b.root, &line);
        });
    }
    let listener = match TcpListener::bind(&listen) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("z0-dashboard: bind {listen}: {e}");
            std::process::exit(1);
        }
    };
    for conn in listener.incoming() {
        match conn {
            Ok(s) => {
                let b = base.clone();
                std::thread::spawn(move || handle(&b, s));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A minimal blocks.z0 image: magic + records of (kind, height, payload len).
    fn min_store(recs: &[(u8, u64, u64)]) -> Vec<u8> {
        let mut v = BLOCKS_MAGIC.to_vec();
        for &(kind, height, len) in recs {
            let mut payload = vec![0u8; len as usize];
            payload[0] = kind;
            payload[70..78].copy_from_slice(&height.to_le_bytes());
            v.extend_from_slice(&len.to_be_bytes());
            v.extend_from_slice(&payload);
            v.extend_from_slice(&[0u8; 64]);
        }
        v
    }

    #[test]
    fn counts_whole_and_digest_records_by_kind_and_height() {
        let buf = min_store(&[(1, 10, 200), (2, 11, 300), (1, 12, 256)]);
        let n = buf.len() as u64;
        let s = scan_store_bytes(&mut Cursor::new(buf.clone()), n);
        assert_eq!((s.records, s.whole, s.digest, s.max_digest_height, s.min_whole_height, s.truncated), (3, 2, 1, 11, 10, false));
        // a cut record stops the walk and marks the scan truncated
        let s = scan_store_bytes(&mut Cursor::new(buf.clone()), n - 10);
        assert_eq!((s.records, s.truncated), (2, true));
        // a wrong magic walks nothing
        let mut bad = buf.clone();
        bad[0] = b'X';
        let s = scan_store_bytes(&mut Cursor::new(bad), n);
        assert_eq!((s.records, s.truncated), (0, true));
    }

    #[test]
    fn growth_rate_over_the_window() {
        let gs = |t: u64, logical: u64, alloc: u64, height: u64| GrowthSample { t, logical, avail_kb: 0, alloc, height };
        let mut q: VecDeque<GrowthSample> = VecDeque::new();
        assert_eq!(growth_rate(&q, 1000), None);
        q.push_back(gs(1000, 1_000_000_000, 500_000_000, 100));
        q.push_back(gs(1060, 1_100_000_000, 510_000_000, 102));
        assert_eq!(growth_rate(&q, 1060), None, "under two minutes is not enough");
        q.push_back(gs(4600, 1_000_000_000 + 300 * 1_048_576, 500_000_000 + 150 * 1_048_576, 200));
        let (mbd, win) = growth_rate(&q, 4600).unwrap();
        assert!((mbd - 7200.0).abs() < 1.0, "{mbd}");
        assert_eq!(win, 60);
        // chain-only allocated growth uses the same window
        let (ca, cw) = chain_alloc_growth_rate(&q, 4600).unwrap();
        assert!((ca - 3600.0).abs() < 1.0, "{ca}");
        assert_eq!(cw, 60);
        // measured block cadence: 100 blocks over 60 min = 2,400 blocks/day
        let bpd = blocks_per_day_rate(&q, 4600).unwrap();
        assert!((bpd - 2400.0).abs() < 1.0, "{bpd}");
        // under 20 minutes of samples is not enough for a cadence
        let mut short: VecDeque<GrowthSample> = VecDeque::new();
        short.push_back(gs(1000, 10, 10, 100));
        short.push_back(gs(1600, 20, 20, 110));
        assert_eq!(blocks_per_day_rate(&short, 1600), None);
        assert_eq!(blocks_per_day_rate(&short, 1600), None);
        // samples older than 6 h are ignored: a lone recent sample gives no rate
        let mut q2: VecDeque<GrowthSample> = VecDeque::new();
        q2.push_back(gs(0, 1, 1, 1));
        q2.push_back(gs(30000, 1_100_000, 1_050_000, 5_000));
        assert_eq!(growth_rate(&q2, 30000), None);
    }

    #[test]
    fn store_index_full_walk_append_prune_rewrite_and_invalidation() {
        let dir = std::env::temp_dir().join(format!("z0-store-index-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("blocks.z0");
        // 5 whole records, heights 100..104, payload len 400
        let recs: Vec<(u8, u64, u64)> = (0..5).map(|i| (1u8, 100 + i, 400u64)).collect();
        let mut buf = min_store(&recs);
        fs::write(&path, &buf).unwrap();
        let rec_len = 8 + 400 + 64;
        let (idx0, reset0) = store_index_update(None, &path, 1000, false);
        let mut idx = idx0.unwrap();
        assert!(!reset0, "the first walk is not a reset");
        assert_eq!((idx.records, idx.whole, idx.digest, idx.truncated), (5, 5, 0, false));
        assert_eq!((idx.first_whole_height, idx.first_whole_offset), (100, 16));
        let sc = idx.to_scan();
        assert_eq!((sc.min_whole_height, sc.recent_whole_count, sc.recent_whole_bytes), (100, 5, 5 * rec_len as u64));

        // append two more whole records: incremental (records 0..5 untouched)
        let more = min_store(&[(1, 105, 400), (1, 106, 400)]);
        buf.extend_from_slice(&more[16..]);
        fs::write(&path, &buf).unwrap();
        let (idx1, reset1) = store_index_update(Some(&idx), &path, 1060, false);
        idx = idx1.unwrap();
        assert!(!reset1);
        assert_eq!((idx.records, idx.whole, idx.digest, idx.first_whole_height), (7, 7, 0, 100));
        let sc1 = idx.to_scan();
        assert_eq!((sc1.recent_whole_count, sc1.recent_whole_bytes), (7, 7 * rec_len as u64));

        // prune rewrites records 100 and 101 in place (whole -> digest, seal 32, body 100)
        for k in 0..2usize {
            let p = 16 + k * rec_len as usize + 8;
            buf[p] = 2;
            buf[p + 182..p + 186].copy_from_slice(&32u32.to_be_bytes());
            let body_at = p + 186 + 32;
            buf[body_at..body_at + 8].copy_from_slice(&100u64.to_be_bytes());
        }
        fs::write(&path, &buf).unwrap();
        let (idx2, reset2) = store_index_update(Some(&idx), &path, 1120, false);
        idx = idx2.unwrap();
        assert!(!reset2);
        assert_eq!((idx.records, idx.whole, idx.digest), (7, 5, 2));
        assert_eq!((idx.first_whole_height, idx.first_whole_offset), (102, 16 + 2 * rec_len as u64));
        assert_eq!(idx.max_digest_height, 101);
        let digest_actual = 8 + (186 + 32 + 8 + 100) + 64;
        let sc2 = idx.to_scan();
        assert_eq!(sc2.whole_bytes, 5 * rec_len as u64);
        assert_eq!(sc2.digest_actual_bytes, 2 * digest_actual as u64);
        assert_eq!((sc2.recent_whole_count, sc2.recent_digest_count, sc2.min_whole_height), (5, 2, 102));

        // no change: the next refresh is identical (no re-walk drift)
        let (idx3, _) = store_index_update(Some(&idx), &path, 1180, false);
        assert_eq!(idx3.unwrap().to_scan(), sc2);

        // a torn trailing record (cut mid-record): picked up later, not an error on the first read
        let cut = buf[..buf.len() - 10].to_vec();
        fs::write(&path, &cut).unwrap();
        let (idx4, _) = store_index_update(Some(&idx), &path, 1240, false);
        let i4 = idx4.unwrap();
        assert!(!i4.truncated, "a torn tail is live-append tolerance on the first refresh: truncated={} torn={:?} records={} file_len={} cut_len={}", i4.truncated, i4.torn, i4.records, i4.file_len, cut.len());
        assert_eq!(i4.records, 6, "the incomplete record is not counted");
        // the same torn tail on the next refresh is a genuinely truncated store
        let (idx5, _) = store_index_update(Some(&i4), &path, 1300, false);
        let i5 = idx5.unwrap();
        assert!(i5.truncated, "unchanged torn tail -> truncated store");
        assert!(matches!(scan_info_of(true, Some(&i5), 1300), forecast::ScanInfo::Truncated));

        // a shorter replacement store (resync/restore) triggers a full rebuild + reset flag
        let small = min_store(&[(1, 500, 400)]);
        fs::write(&path, &small).unwrap();
        let (idx6, reset6) = store_index_update(Some(&i4), &path, 1360, false);
        let i6 = idx6.unwrap();
        assert!(reset6, "a shrunken/replaced store resets the fill marker");
        assert_eq!((i6.records, i6.whole, i6.first_whole_height, i6.truncated), (1, 1, 500, false));

        // a missing file is unavailable (never a fabricated empty scan)
        let (gone, reset7) = store_index_update(Some(&i6), &dir.join("missing.z0"), 1420, false);
        assert!(gone.is_none() && !reset7);
        assert_eq!(scan_info_of(true, None, 1420), forecast::ScanInfo::Unavailable);
        assert_eq!(scan_info_of(false, None, 1420), forecast::ScanInfo::Pending);

        // bad magic is a truncated/unreadable store, not a complete empty one
        fs::write(&path, b"NOT-A-Z0-STORE!!").unwrap();
        let (bad, _) = store_index_update(Some(&i6), &path, 1480, false);
        assert!(bad.unwrap().truncated);
        let _ = fs::remove_dir_all(&dir);
    }

    fn fc_test_base(tag: &str) -> (Arc<Base>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("z0-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("logs")).unwrap();
        fs::create_dir_all(dir.join("data")).unwrap();
        let b = Arc::new(Base {
            root: dir.clone(),
            token: String::new(),
            dash_token: Mutex::new(String::new()),
            csrf: "test".into(),
            sessions: Mutex::new(HashMap::new()),
            sessions_saved: Mutex::new(0),
            login_fails: Mutex::new((0, 0)),
            ui_html: String::new(),
            classic_html: String::new(),
            cpu: Mutex::new(None),
            storage: StorageMon::default(),
            wallet: Arc::new(wallet::WalletMon::new(&dir)),
            saver_lock: Mutex::new(()),
            progress: Mutex::new(HeightProgress::default()),
            first_seen: Mutex::new(FirstSeen::default()),
        });
        (b, dir)
    }

    #[test]
    fn forecast_inputs_from_status_fixture_and_observe_rules() {
        // The pure model regression fixture is driven through the dashboard's own status():
        // a synthetic base with a blocks.z0 store (whole records 53,001..53,004), a fresh
        // manager.state and the 3.0.2 startup banner. No device, no wallet, no node.
        let (b, dir) = fc_test_base("fc-status");
        let recs: Vec<(u8, u64, u64)> = vec![(2, 53_000, 400), (1, 53_001, 400), (1, 53_002, 400)];
        fs::write(dir.join("data/blocks.z0"), min_store(&recs)).unwrap();
        let now = now_unix();
        fs::write(dir.join("run/manager.state"), format!(
            r#"{{"updated":{now},"height":57793,"rpc_ok":true,"core_running_version":"3.0.2 (g634501b)","storage":{{"forecast_state":"estimate","physical_mb_per_day":6322.87548828125,"physical_window_min":355,"physical_samples":36,"stop_threshold_mb":5120,"available_mb":71525,"low_storage_stop":false}}}}"#
        )).unwrap();
        // refresh the store index synchronously (the background thread is not running in tests)
        refresh_store_index(&b, now);
        let st = parse_json(&status(&b)).unwrap();
        let fc = st.get("storage").and_then(|s| s.get("forecast")).expect("storage.forecast");
        // Without a running z0d the phase is paused (node_paused) and no cutoff/rate is claimed.
        assert_eq!(fc.get("phase").and_then(|v| v.s()), Some("paused_blocked"));
        assert_eq!(fc.get("reason").and_then(|v| v.s()), Some("node_paused"));
        assert_eq!(fc.get("cutoff"), Some(&J::Null));
        assert_eq!(fc.get("time_to_reserve").and_then(|t| t.get("days")), Some(&J::Null));
        assert_eq!(fc.get("scenario").and_then(|t| t.get("applicable")).and_then(|v| v.b()), Some(false));
        // The store scan fields still come from the incremental index (legacy + scan object)
        let scan = st.get("storage").and_then(|s| s.get("scan")).unwrap();
        assert_eq!(scan.get("first_whole_height").and_then(|v| v.f()), Some(53_001.0));
        assert_eq!(scan.get("whole_blocks").and_then(|v| v.f()), Some(2.0));
        // The legacy storage fields stay present and backwards compatible
        let storage = st.get("storage").unwrap();
        assert!(storage.get("lifespan_days").is_some() && storage.get("growth_optimised_mb_per_day").is_some());
        assert_eq!(storage.get("min_whole_height").and_then(|v| v.f()), Some(53_001.0));
        assert!(storage.get("reorg").is_some() && storage.get("checkpoint").is_some() && storage.get("prune").is_some() && storage.get("post_fill").is_some());
        // Saver phase/summary are exposed on storage_saver and in the sidecar
        let ss = st.get("storage_saver").unwrap();
        assert_eq!(ss.get("phase").and_then(|v| v.s()), Some("paused_blocked"));
        assert!(ss.get("summary").and_then(|v| v.s()).map_or(false, |s| !s.is_empty()));
        assert!(ss.get("forecast_headline").and_then(|v| v.s()).is_some());
        let side = fs::read_to_string(dir.join("run/storage-saver.json")).unwrap();
        assert!(side.contains("\"phase\":\"paused_blocked\""), "{side}");
        assert!(side.contains("\"summary\":"), "{side}");
        // Observe state: fill_complete_at persisted once the window is full (seed it by hand:
        // running policy confirmed is not reachable in this synthetic base without a process).
        fs::write(
            dir.join("run/storage.observe.json"),
            r#"{"v":1,"policy_key":"d2880:finality:c256","fill_complete_at":5000,"fill_since":5100,"last_events":0,"last_logged_bytes":0,"last_reclaimed_bytes":0,"last_gave_back":0,"last_event":""}"#,
        ).unwrap();
        *b.storage.observe_loaded.lock().unwrap() = false;
        let ob = observe_update(&b, 20_000, "d2880:finality:c256", true, 0, 0, 0, 0, "");
        assert_eq!(ob.fill_complete_at, Some(5000));
        assert_eq!(ob.fill_since, Some(5100));
        // new success line (counter increase) is attributed to now; the same counters later are not
        let ev = "z0d: dropped the proofs of 1 stored blocks (2 MiB reclaimed)";
        let ob = observe_update(&b, 20_060, "d2880:finality:c256", true, 1, 2_097_152, 0, 0, ev);
        assert!(ob.reclaim_ever);
        assert_eq!((ob.last_reclaim_at, ob.last_success_at), (Some(20_060), Some(20_060)));
        let ob = observe_update(&b, 20_600, "d2880:finality:c256", true, 1, 2_097_152, 0, 0, ev);
        assert_eq!(ob.last_reclaim_at, Some(20_060), "no new activity is attributed twice");
        // log rotation/truncation lowers the counters: never looks like a pass
        let ob = observe_update(&b, 21_200, "d2880:finality:c256", true, 0, 0, 0, 0, "");
        assert_eq!(ob.last_reclaim_at, Some(20_060));
        // a scan that loses first_whole clears the fill marker and the fill-since file
        let ob = observe_update(&b, 21_300, "d2880:finality:c256", false, 0, 0, 0, 0, "");
        assert!(ob.fill_complete_at.is_none() && ob.fill_since.is_none() && !ob.reclaim_ever);
        // a policy change clears the previous profile's observation
        fs::write(
            dir.join("run/storage.observe.json"),
            r#"{"v":1,"policy_key":"d2880:finality:c256","fill_complete_at":5000,"fill_since":5100,"reclaim_ever":true,"last_reclaim_at":7000,"last_events":0,"last_logged_bytes":0,"last_reclaimed_bytes":0,"last_gave_back":0,"last_event":""}"#,
        ).unwrap();
        *b.storage.observe_loaded.lock().unwrap() = false;
        let ob = observe_update(&b, 21_400, "d20160:finality:c256", true, 0, 0, 0, 0, "");
        assert!(ob.fill_complete_at.is_none() && ob.fill_since.is_none() && ob.last_reclaim_at.is_none() && !ob.reclaim_ever);
        assert_eq!(ob.policy_key, "d20160:finality:c256");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn node_args_are_read_from_the_command_line() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(parse_node_args(&a(&["z0d", "--network", "main", "data"])), NodeArgs::default());
        assert_eq!(parse_node_args(&a(&["z0d", "--prune-depth", "20160"])), NodeArgs { prune_depth: Some(20160), ..Default::default() });
        assert_eq!(parse_node_args(&a(&["z0d", "--prune-depth=40320"])), NodeArgs { prune_depth: Some(40320), ..Default::default() });
        assert_eq!(parse_node_args(&a(&["z0d", "--archive"])), NodeArgs { archive: true, ..Default::default() });
        assert_eq!(
            parse_node_args(&a(&["z0d", "--prune-depth", "20160", "--prune-without-finality", "--statements-cache-mb", "256"])),
            NodeArgs { prune_depth: Some(20160), prune_without_finality: true, statements_cache_mb: Some(256), ..Default::default() }
        );
        assert_eq!(
            parse_node_args(&a(&["z0d", "--statements-cache-mb=512", "--prune-without-finality"])),
            NodeArgs { statements_cache_mb: Some(512), prune_without_finality: true, ..Default::default() }
        );
        assert_eq!(parse_node_args(&a(&["z0d", "--prune-checkpoint-only", "--prune-depth", "40320"])), NodeArgs { prune_depth: Some(40320), prune_checkpoint_only: true, ..Default::default() });
    }

    #[test]
    fn prune_config_reads_z0d_json_with_command_line_precedence() {
        let dir = std::env::temp_dir().join(format!("z0-prune-cfg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("data")).unwrap();
        // no file: z0d defaults
        assert_eq!(prune_config(&dir, &[]), PruneConfig::default());
        // the RC9 optimised configuration from z0d.json
        fs::write(dir.join("data/z0d.json"), r#"{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}"#).unwrap();
        let c = prune_config(&dir, &[]);
        assert_eq!((c.depth, c.explicit, c.archive, c.without_finality, c.checkpoint_only, c.cache_mb), (Some(20160), true, false, true, false, Some(256)));
        // legacy Gabara key prune_without_finality: false = the 2.2.0 stock rule (proofs below the checkpoint only)
        fs::write(dir.join("data/z0d.json"), r#"{"prune_depth":40320,"prune_without_finality":false}"#).unwrap();
        let c = prune_config(&dir, &[]);
        assert_eq!((c.depth, c.explicit, c.without_finality, c.checkpoint_only), (Some(40320), true, false, true));
        // a custom depth without the key: v3 prunes past the checkpoint at that depth
        fs::write(dir.join("data/z0d.json"), r#"{"prune_depth":20160,"proxy":"127.0.0.1:9050"}"#).unwrap();
        let c = prune_config(&dir, &[]);
        assert_eq!((c.depth, c.without_finality, c.checkpoint_only, c.cache_mb), (Some(20160), false, false, None));
        // archive wins and hides pruning; 0 cache MiB means unbounded (stock)
        fs::write(dir.join("data/z0d.json"), r#"{"archive":true,"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":0}"#).unwrap();
        let c = prune_config(&dir, &[]);
        assert_eq!((c.depth, c.explicit, c.archive, c.without_finality, c.checkpoint_only, c.cache_mb), (None, false, true, false, false, None));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn running_prune_banner_parses_stock_explicit_checkpoint_and_cache() {
        // legacy checkpoint-only banner (prune_without_finality: false, depth 40320)
        let legacy = "z0d: P2P identity aa (data/p2p-identity)\n\
                     z0d: proofs of blocks 40320 below the tip and under the checkpoint are dropped (--archive keeps them)\n\
                     z0d: mempool up to 64 MiB\n";
        assert_eq!(
            parse_running_prune_block(legacy),
            RunningPruneConfig { known: true, archive: false, depth: Some(40320), explicit: true, without_finality: false, checkpoint_only: true, cache_mb: None, cache_failed: false }
        );
        // z0 3.0.0 stock default banner: one day of proofs past the checkpoint, no cache bound
        let stock = "z0d: P2P identity aa\n\
                     z0d: proofs of blocks 2880 below the tip are dropped (--archive keeps them)\n";
        assert_eq!(
            parse_running_prune_block(stock),
            RunningPruneConfig { known: true, archive: false, depth: Some(2880), explicit: false, without_finality: false, checkpoint_only: false, cache_mb: None, cache_failed: false }
        );
        // the seven-day Storage Saver profile: depth 20160 past the checkpoint + 256 MiB cache
        let active = "z0d: P2P identity aa\n\
                      z0d: proofs of blocks 20160 below the tip are dropped (--archive keeps them)\n\
                      z0d: statements cache bounded to 256 MiB (oldest entries dropped first; misses are rebuilt from the block store)\n";
        assert_eq!(
            parse_running_prune_block(active),
            RunningPruneConfig { known: true, archive: false, depth: Some(20160), explicit: true, without_finality: false, checkpoint_only: false, cache_mb: Some(256), cache_failed: false }
        );
        // the v3 archive banner and the 2.2.0 wording both mean archive mode
        let archive = "z0d: archive node: no proofs are dropped\n";
        assert_eq!(
            parse_running_prune_block(archive),
            RunningPruneConfig { known: true, archive: true, depth: None, explicit: false, without_finality: false, checkpoint_only: false, cache_mb: None, cache_failed: false }
        );
        let archive_v2 = "z0d: archive node: every block is kept with its proofs\n";
        assert_eq!(parse_running_prune_block(archive_v2), parse_running_prune_block(archive));
        // an arbitrary log fragment is not mistaken for a startup banner
        assert!(!parse_running_prune_block("z0d: peer 1.2.3.4:9931 is full\n").known);
    }

    #[test]
    fn active_storage_saver_profile_matches_running_node_and_detects_restart_needed() {
        let dir = std::env::temp_dir().join(format!("z0-saver-cfg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("data")).unwrap();
        fs::create_dir_all(dir.join("logs")).unwrap();
        let json = r#"{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}"#;
        fs::write(dir.join("data/z0d.json"), json).unwrap();
        let cfg = prune_config(&dir, &[123]);
        let startup = "z0d: P2P identity aa\n\
                       z0d: proofs of blocks 20160 below the tip are dropped (--archive keeps them)\n\
                       z0d: statements cache bounded to 256 MiB (oldest entries dropped first; misses are rebuilt from the block store)\n";
        // first run in the appended log: an older stock start followed by 70 KB of peer chatter
        let mut log = String::from("z0d: P2P identity old\n");
        log.push_str("z0d: proofs of blocks 40320 below the tip and under the checkpoint are dropped (--archive keeps them)\n");
        for i in 0..700 {
            log.push_str(&format!("z0d: peer 10.0.0.{}:9931 is full; trying the peers it named\n", i % 250));
        }
        log.push_str(startup);
        for i in 0..1500 {
            log.push_str(&format!("z0d: peer 10.1.0.{}:9931 is full; trying the peers it named\n", i % 250));
        }
        fs::write(dir.join("logs/z0d.log"), &log).unwrap();
        let block = read_last_startup_block(&dir.join("logs/z0d.log")).expect("startup block");
        let running = parse_running_prune_block(&block);
        assert_eq!((running.depth, running.explicit, running.without_finality, running.checkpoint_only, running.cache_mb), (Some(20160), true, false, false, Some(256)));
        assert!(prune_policy_matches(&cfg, &running), "all three configured settings are active on the running node");
        // a config-preserving refresh/restart leaves z0d.json byte-identical and still matching
        assert_eq!(fs::read_to_string(dir.join("data/z0d.json")).unwrap(), json);
        assert_eq!(prune_config(&dir, &[123]), cfg);
        // partial application: running node has depth + without finality but no bounded cache
        let partial = "z0d: P2P identity aa\n\
                       z0d: proofs of blocks 20160 below the tip are dropped (--archive keeps them)\n";
        assert!(!prune_policy_matches(&cfg, &parse_running_prune_block(partial)));
        // changed config while the old process still runs: restart pending, not active
        fs::write(dir.join("data/z0d.json"), r#"{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":512}"#).unwrap();
        let changed = prune_config(&dir, &[123]);
        assert!(!prune_policy_matches(&changed, &running));
        // after restart the new banner matches the new configuration again
        let restarted = "z0d: P2P identity aa\n\
                         z0d: proofs of blocks 20160 below the tip are dropped (--archive keeps them)\n\
                         z0d: statements cache bounded to 512 MiB (oldest entries dropped first; misses are rebuilt from the block store)\n";
        assert!(prune_policy_matches(&changed, &parse_running_prune_block(restarted)));
        // stopped node / no startup marker: unknown, never assumed active
        assert!(!parse_running_prune_block("").known);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reclaimed_bytes_are_summed_from_the_prune_log_lines() {
        let log = "z0d: dropped the proofs of 100 stored blocks (348 MiB reclaimed)\n\
                   z0d: dropped the proofs of 5 stored blocks but the file system released no space\n\
                   z0d: proofs of blocks 20160 below the tip are dropped\n\
                   z0d: dropped the proofs of 34 stored blocks (117 MiB reclaimed)\n";
        assert_eq!(parse_reclaimed_log_bytes(log), (348 + 117) * 1_048_576);
        assert_eq!(parse_reclaimed_log_bytes("no prune events here"), 0);
        assert_eq!(parse_reclaimed_log_bytes("z0d: dropped the proofs of 1 stored blocks (0 MiB reclaimed)\n"), 0);
    }

    #[test]
    fn scan_store_reports_sizes_and_recent_window_means() {
        // kind 1 height 10 len 2000; kind 2 height 11 len 1000 seal 5 body 700; kind 1 height 12 len 3000
        let mut v = BLOCKS_MAGIC.to_vec();
        let mut push = |kind: u8, height: u64, len: usize, seal: u32, body: u64| {
            let mut payload = vec![0u8; len];
            payload[0] = kind;
            payload[70..78].copy_from_slice(&height.to_le_bytes());
            if kind == 2 {
                payload[182..186].copy_from_slice(&seal.to_be_bytes());
                payload[186 + seal as usize..194 + seal as usize].copy_from_slice(&body.to_be_bytes());
            }
            v.extend_from_slice(&(len as u64).to_be_bytes());
            v.extend_from_slice(&payload);
            v.extend_from_slice(&[0u8; 64]);
        };
        push(1, 10, 2000, 0, 0);
        push(2, 11, 1000, 5, 700);
        push(1, 12, 3000, 0, 0);
        drop(push);
        let n = v.len() as u64;
        let s = scan_store_bytes(&mut Cursor::new(v), n);
        assert!(!s.truncated);
        assert_eq!((s.records, s.whole, s.digest), (3, 2, 1));
        assert_eq!(s.whole_bytes, (8 + 2000 + 64) + (8 + 3000 + 64));
        let digest_actual = 8 + (186 + 5 + 8 + 700) + 64;
        assert_eq!(s.digest_actual_bytes, digest_actual);
        assert_eq!(s.digest_seal_bytes, 5);
        // all three heights are within the last 2,880 of tip 12
        assert_eq!((s.recent_whole_count, s.recent_whole_bytes), (2, s.whole_bytes));
        assert_eq!((s.recent_digest_count, s.recent_digest_bytes, s.recent_digest_seal_bytes), (1, digest_actual, 5));
    }

    #[test]
    fn starttime_is_read_from_proc_stat_after_the_command_name() {
        // fields 1..: pid, (comm with spaces and parens), state, ppid ... itrealvalue (fields
        // 4..21 = 18 numbers), starttime = field 22 = 424242, vsize, rss
        let stat = "1234 (z0d (node) x) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 424242 999 100";
        assert_eq!(parse_stat_starttime(stat), Some(424_242));
        assert_eq!(parse_stat_starttime("no parens 1 2 3"), None);
        assert_eq!(parse_stat_starttime("1 (x) S 1 2"), None);
    }

    #[test]
    fn query_strings_are_parsed_and_decoded() {
        let q = parse_query("file=wallet-daemon&q=hello+world%21&level=error&limit=50&empty=");
        assert_eq!(q.get("file").map(|s| s.as_str()), Some("wallet-daemon"));
        assert_eq!(q.get("q").map(|s| s.as_str()), Some("hello world!"));
        assert_eq!(q.get("level").map(|s| s.as_str()), Some("error"));
        assert_eq!(q.get("limit").map(|s| s.as_str()), Some("50"));
        assert_eq!(q.get("empty").map(|s| s.as_str()), Some(""));
        assert_eq!(pct_decode("a%2Fb%zz%"), "a/b%zz%");
        assert!(parse_query("").is_empty());
    }

    #[test]
    fn constant_time_compare_works_for_tokens_and_passphrases() {
        assert!(ct_eq_bytes(b"secret-token", b"secret-token"));
        assert!(!ct_eq_bytes(b"secret-token", b"secret-tokeN"));
        assert!(!ct_eq_bytes(b"short", b"longer-value"));
        assert!(ct_eq_bytes(b"", b""));
        assert!(ct_eq("abc", "abc"));
        assert!(!ct_eq("abc", "abd"));
    }

    #[test]
    fn origin_and_csrf_helpers() {
        let req = |origin: Option<&str>, csrf: Option<&str>| {
            let mut h = HashMap::new();
            if let Some(o) = origin {
                h.insert("origin".to_string(), o.to_string());
            }
            if let Some(c) = csrf {
                h.insert("x-z0-csrf".to_string(), c.to_string());
            }
            Req { method: "POST".into(), path: "/api/x".into(), query: HashMap::new(), headers: h, body: String::new() }
        };
        assert!(origin_ok(&req(None, None)));
        assert!(origin_ok(&req(Some("http://127.0.0.1:8080"), None)));
        assert!(origin_ok(&req(Some("http://localhost:8080"), None)));
        assert!(!origin_ok(&req(Some("http://evil.example"), None)));
        assert!(!origin_ok(&req(Some("https://127.0.0.1:8080"), None)));
        let r = req(Some("http://127.0.0.1:8080"), Some("abc"));
        assert!(ct_eq(r.headers.get("x-z0-csrf").map(|s| s.as_str()).unwrap_or(""), "abc"));
    }
}

#[cfg(test)]
mod perf_tests {
    use super::*;

    #[test]
    fn perf_profile_roundtrip_and_validation() {
        let dir = std::env::temp_dir().join(format!("z0-perf-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // default when no file exists
        let d = perf_load(&dir);
        assert_eq!(d.get("profile").and_then(|v| v.s()), Some("auto"));
        // save a custom profile and read it back
        let out = perf_save(&dir, r#"{"profile":"custom","poll_secs":12.9,"reduce_anim":true,"miner_max_workers":2.7}"#).unwrap();
        assert!(out.contains("\"poll_secs\":12"));
        let l = perf_load(&dir);
        assert_eq!(l.get("profile").and_then(|v| v.s()), Some("custom"));
        assert_eq!(l.get("poll_secs").and_then(|v| v.f()), Some(12.0));
        assert_eq!(l.get("reduce_anim").and_then(|v| v.b()), Some(true));
        assert_eq!(l.get("miner_max_workers").and_then(|v| v.f()), Some(2.0));
        // validation errors
        assert!(perf_save(&dir, r#"{"profile":"turbo"}"#).is_err());
        assert!(perf_save(&dir, r#"{"profile":"custom","poll_secs":1}"#).is_err());
        assert!(perf_save(&dir, r#"{"profile":"custom","poll_secs":999}"#).is_err());
        assert!(perf_save(&dir, r#"{"profile":"low","miner_max_workers":0}"#).is_err());
        assert!(perf_save(&dir, r#"{"profile":"low","reduce_anim":"yes"}"#).is_err());
        // a corrupt file falls back to the defaults
        fs::write(dir.join("run/perf.json"), "not json").unwrap();
        assert_eq!(perf_load(&dir).get("profile").and_then(|v| v.s()), Some("auto"));
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod security_tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("z0-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        dir
    }

    #[test]
    fn fresh_token_is_256_bit_hex_and_persists_across_restarts() {
        let dir = temp_dir("token");
        // Fresh installation: no token file -> 32 random bytes = 64 hex chars (256 bits).
        let t1 = load_or_make_dash_token(&dir);
        assert_eq!(t1.len(), 64);
        assert!(t1.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(fs::read_to_string(dir.join("run/dashboard-token")).unwrap().trim(), t1);
        // A restart (or app update that keeps app data) preserves the token exactly.
        let t2 = load_or_make_dash_token(&dir);
        assert_eq!(t1, t2);
        // Two fresh installations get different tokens.
        let dir2 = temp_dir("token2");
        let t3 = load_or_make_dash_token(&dir2);
        assert_eq!(t3.len(), 64);
        assert_ne!(t1, t3);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join("run/dashboard-token")).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "token file must be owner-only");
        }
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&dir2);
    }

    #[test]
    fn existing_valid_tokens_are_preserved_and_corrupt_ones_replaced() {
        let dir = temp_dir("legacy");
        // An older 128-bit installation token (32 hex chars) is kept: rotating the live tablet's
        // token on upgrade would break the saved token file / open PC sessions.
        let legacy = "0123456789abcdef0123456789abcdef";
        fs::write(dir.join("run/dashboard-token"), format!("{legacy}\n")).unwrap();
        assert_eq!(load_or_make_dash_token(&dir), legacy);
        // Garbage (non-hex, too short, cookie syntax) is replaced by a fresh 256-bit token.
        for bad in ["short", "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz", "abc; Path=/; evil", ""] {
            fs::write(dir.join("run/dashboard-token"), bad).unwrap();
            let t = load_or_make_dash_token(&dir);
            assert_eq!(t.len(), 64, "bad token {bad:?} should be replaced");
            assert!(valid_dash_token(&t));
        }
        assert!(valid_dash_token("0123456789abcdef0123456789abcdef"));
        assert!(!valid_dash_token("not-hex-but-long-enough-0123456789"));
        assert!(!valid_dash_token("abc"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn regenerate_replaces_file_and_invalidates_old_sessions() {
        let dir = temp_dir("regen");
        let old = load_or_make_dash_token(&dir);
        let old_sid = rand_hex(SESSION_ID_BYTES);
        let mut map: HashMap<String, (u64, u64)> = HashMap::new();
        let nowu = now_unix();
        map.insert(session_key(&old_sid), (nowu, nowu));
        assert!(sessions_save(&dir, &map));
        // The persisted file holds hashes only — never the raw session id.
        let disk = fs::read_to_string(dir.join("run/dashboard-sessions.json")).unwrap();
        assert!(!disk.contains(&old_sid), "raw session id must not be persisted");
        assert!(disk.contains(&session_key(&old_sid)));
        // Simulate the rotation: new token file written, sessions cleared, new session added.
        let new = fresh_dash_token();
        write_token_file(&dir, &new).unwrap();
        assert_ne!(old, new);
        map.clear();
        let new_sid = rand_hex(SESSION_ID_BYTES);
        map.insert(session_key(&new_sid), (nowu, nowu));
        assert!(sessions_save(&dir, &map));
        // Reload: only the new session survives; the old session hash is gone.
        let loaded = sessions_load(&dir);
        assert!(loaded.contains_key(&session_key(&new_sid)));
        assert!(!loaded.contains_key(&session_key(&old_sid)));
        assert_eq!(fs::read_to_string(dir.join("run/dashboard-token")).unwrap().trim(), new);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = fs::metadata(dir.join("run/dashboard-sessions.json")).unwrap().permissions().mode() & 0o777;
            assert_eq!(m, 0o600, "session file must be owner-only");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sessions_roundtrip_and_expiry() {
        let dir = temp_dir("sessions");
        let nowu = now_unix();
        let mut map: HashMap<String, (u64, u64)> = HashMap::new();
        let fresh_sid = rand_hex(SESSION_ID_BYTES);
        let idle_sid = rand_hex(SESSION_ID_BYTES);
        let old_sid = rand_hex(SESSION_ID_BYTES);
        map.insert(session_key(&fresh_sid), (nowu, nowu));
        map.insert(session_key(&idle_sid), (nowu - SESSION_IDLE_SECS - 5, nowu - SESSION_IDLE_SECS - 5));
        map.insert(session_key(&old_sid), (nowu - SESSION_ABS_SECS - 5, nowu - 10));
        assert!(sessions_save(&dir, &map));
        let loaded = sessions_load(&dir);
        assert_eq!(loaded.len(), 1, "idle and expired sessions are dropped on load");
        assert!(loaded.contains_key(&session_key(&fresh_sid)));
        // malformed files are ignored, not fatal
        fs::write(dir.join("run/dashboard-sessions.json"), "not json").unwrap();
        assert!(sessions_load(&dir).is_empty());
        fs::write(dir.join("run/dashboard-sessions.json"), r#"{"sessions":[{"h":"../../etc/passwd","c":1,"s":2},{"h":"zz","c":1,"s":2}]}"#).unwrap();
        assert!(sessions_load(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn app_updates_default_to_the_project_repo_and_can_be_overridden_or_cleared() {
        let dir = temp_dir("appupdate");
        // Fresh install (no source file): the default project repository is used, automatic
        // checks are on by default and there is no report yet.
        let st = app_update_state(&dir);
        let j = parse_json(&st).unwrap();
        assert_eq!(j.get("configured").and_then(|v| v.b()), Some(true));
        assert_eq!(j.get("source").and_then(|v| v.s()), Some("gabara88/gabara-z0-android"));
        assert_eq!(j.get("auto").and_then(|v| v.b()), Some(true));
        assert_eq!(j.get("report").cloned(), Some(J::Null));
        assert_eq!(app_update_source(&dir), DEFAULT_APP_UPDATE_SOURCE);
        // With the default source configured a check tries to run the bundled updater; it fails
        // loudly when the binary is missing instead of silently doing nothing.
        let chk = app_update_check(&dir);
        assert!(chk.unwrap_err().contains("z0-updater"));
        assert!(!dir.join("run/app-updates.json").exists());
        // Setting a source accepts a GitHub URL or OWNER/REPO and normalises it.
        let st3 = app_update_save_source(&dir, r#"{"source":"https://github.com/Gabara88/gabara-z0-android/releases"}"#).unwrap();
        assert!(st3.contains("\"configured\":true"));
        assert!(st3.contains("\"source\":\"Gabara88/gabara-z0-android\""));
        assert_eq!(fs::read_to_string(dir.join("run/app-update-source.txt")).unwrap().trim(), "Gabara88/gabara-z0-android");
        assert_eq!(app_update_save_source(&dir, r#"{"source":"gabara88/gabara-z0-android.git"}"#).unwrap().contains("\"source\":\"gabara88/gabara-z0-android\""), true);
        assert_eq!(app_update_save_source(&dir, r#"{"source":"owner/repo"}"#).unwrap().contains("\"source\":\"owner/repo\""), true);
        // Rejections: other hosts, paths, spaces, missing repo.
        for bad in ["https://evil.example/owner/repo", "owner", "owner/repo/extra", "https://github.com/owner/re po", "owner/.."] {
            let r = app_update_save_source(&dir, &format!("{{\"source\":{}}}", jstr(bad)));
            assert!(r.is_err(), "bad source {bad:?} should be rejected");
            assert_eq!(app_update_source(&dir), "owner/repo");
        }
        // Auto-check toggle.
        let a = app_update_set_auto(&dir, r#"{"auto":false}"#).unwrap();
        assert!(a.contains("\"auto\":false"));
        assert!(!app_update_auto(&dir));
        assert!(app_update_set_auto(&dir, r#"{"auto":"yes"}"#).is_err());
        assert!(app_update_set_auto(&dir, r#"{"auto":true}"#).unwrap().contains("\"auto\":true"));
        // Clearing writes an empty source file (so the default does not silently come back) and
        // removes any stale report; a check while cleared is a no-op.
        fs::write(dir.join("run/app-updates.json"), "{}").unwrap();
        let cleared = app_update_save_source(&dir, r#"{"source":""}"#).unwrap();
        assert!(cleared.contains("\"configured\":false"));
        assert!(cleared.contains("\"source\":null"));
        assert_eq!(fs::read_to_string(dir.join("run/app-update-source.txt")).unwrap(), "");
        assert!(!dir.join("run/app-updates.json").exists());
        assert_eq!(app_update_source(&dir), "");
        let noop = app_update_check(&dir).unwrap();
        assert!(noop.contains("\"configured\":false"));
        assert!(!dir.join("run/app-updates.json").exists());
        // Saving the default repository explicitly restores the configured state.
        assert!(app_update_save_source(&dir, r#"{"source":"gabara88/gabara-z0-android"}"#).unwrap().contains("\"source\":\"gabara88/gabara-z0-android\""));
        let _ = fs::remove_dir_all(&dir);
    }

    /// WP4 F145/F144: a report written for a different update source is stale and not served;
    /// the install outcome file is exposed as `install` and cleared by a new check.
    #[test]
    fn app_update_state_drops_stale_source_reports_and_exposes_install_outcome() {
        let dir = temp_dir("appupdate-wp4");
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::write(dir.join("run/app-update-source.txt"), "owner/repo\n").unwrap();
        fs::write(dir.join("run/app-updates.json"), r#"{"ok":true,"source":"owner/repo","latest":"3.1.0","update_available":true}"#).unwrap();
        let j = parse_json(&app_update_state(&dir)).unwrap();
        assert_eq!(j.path("report.source").and_then(|v| v.s()), Some("owner/repo"), "matching source report is served");
        // A report from the previous source (in-flight check finishing after a source change) is stale.
        fs::write(dir.join("run/app-updates.json"), r#"{"ok":true,"source":"other/repo","latest":"3.1.0","update_available":true}"#).unwrap();
        let j = parse_json(&app_update_state(&dir)).unwrap();
        assert_eq!(j.get("report").cloned(), Some(J::Null), "report for another source is treated as stale");
        assert_eq!(j.get("install").cloned(), Some(J::Null), "no install outcome yet");
        // Receiver outcome (F144).
        fs::write(dir.join("run/app-update-install.json"), r#"{"ok":false,"status":3,"status_name":"cancelled","message":"user cancelled","at":1700000000}"#).unwrap();
        fs::write(dir.join("run/app-updates.json"), r#"{"ok":true,"source":"owner/repo","update_available":false}"#).unwrap();
        let j = parse_json(&app_update_state(&dir)).unwrap();
        assert_eq!(j.path("install.status").and_then(|v| v.f()), Some(3.0));
        assert_eq!(j.path("install.ok").and_then(|v| v.b()), Some(false));
        assert_eq!(j.path("report.source").and_then(|v| v.s()), Some("owner/repo"));
        // A new manual check clears the previous install outcome before running the updater.
        let _ = app_update_check(&dir);
        assert!(!dir.join("run/app-update-install.json").exists(), "a new check clears the old install outcome");
        // A report while no source is configured is never served.
        fs::write(dir.join("run/app-update-source.txt"), "").unwrap();
        let j = parse_json(&app_update_state(&dir)).unwrap();
        assert_eq!(j.get("configured").and_then(|v| v.b()), Some(false));
        assert_eq!(j.get("report").cloned(), Some(J::Null));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn app_lock_setting_defaults_on_and_validates() {
        let dir = temp_dir("applock");
        assert_eq!(app_lock_load(&dir).get("lock_on_screen_off").and_then(|v| v.b()), Some(true));
        let off = app_lock_save(&dir, r#"{"lock_on_screen_off":false}"#).unwrap();
        assert!(off.contains("false"));
        assert_eq!(app_lock_load(&dir).get("lock_on_screen_off").and_then(|v| v.b()), Some(false));
        assert!(app_lock_save(&dir, r#"{"lock_on_screen_off":"no"}"#).is_err());
        assert!(app_lock_save(&dir, "nope").is_err());
        assert_eq!(app_lock_load(&dir).get("lock_on_screen_off").and_then(|v| v.b()), Some(false));
        // corrupt file falls back to the safe default (locked)
        fs::write(dir.join("run/app-lock.json"), "garbage").unwrap();
        assert_eq!(app_lock_load(&dir).get("lock_on_screen_off").and_then(|v| v.b()), Some(true));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn miner_log_hashrate_and_shares_are_parsed_from_miner_output() {
        // Synthetic sample lines with the official z0-miner output format.
        let log = "\
[2026-01-01T00:00:00Z INFO  z0_miner::miner::cli] network z0-main, pool https://pool.z0.network, lane mine.z0.network:7777, worker example-worker.rig1
[2026-01-01T00:00:00Z INFO  z0_miner::miner::cli] engine cpu: 1 worker thread(s)
[2026-01-01T00:00:10Z INFO  z0_miner::miner::cli] 180.25 KH/s (avg 180.25 KH/s, up 10s) | shares sent 0 ok 0 bad 0 | quantus blocks 0 | z0 blocks 0
[2026-01-01T00:10:00Z INFO  z0_miner::miner::cli] 240.50 KH/s (avg 238.75 KH/s, up 600s) | shares sent 12 ok 12 bad 0 | quantus blocks 0 | z0 blocks 0
";
        let (h, sent, ok, bad, zblk) = parse_miner_log(log);
        let h = h.expect("hashrate must be parsed (number and unit are separate tokens)");
        assert!((h - 0.24050).abs() < 1e-9, "240.50 KH/s = 0.24050 MH/s, got {h}");
        assert_eq!((sent, ok, bad, zblk), (Some(12), Some(12), Some(0), Some(0)));
        // No status lines at all -> nothing is invented.
        assert_eq!(parse_miner_log("[INFO] connecting to pool 1.2.3.4:7777"), (None, None, None, None, None));
        // Unit variants, combined and split forms, and the last value wins.
        assert_eq!(parse_hashrate_mh("1.5 MH/s"), Some(1.5));
        assert_eq!(parse_hashrate_mh("0.5GH/s"), Some(500.0));
        assert_eq!(parse_hashrate_mh("250 KH/s"), Some(0.25));
        assert_eq!(parse_hashrate_mh("250KH/s"), Some(0.25));
        assert!((parse_hashrate_mh("1234 H/s").unwrap() - 0.001234).abs() < 1e-12);
        assert_eq!(parse_hashrate_mh("no rate here"), None);
        let multi = " 100 KH/s | x\n 200.5 KH/s | shares sent 7 ok 6 bad 1 | quantus blocks 0 | z0 blocks 2\n";
        let (h, sent, ok, bad, zblk) = parse_miner_log(multi);
        assert_eq!(h, Some(0.2005));
        assert_eq!((sent, ok, bad, zblk), (Some(7), Some(6), Some(1), Some(2)));
    }

    #[test]
    fn update_repo_normalisation() {
        assert_eq!(normalize_update_repo("https://github.com/owner/repo"), Some("owner/repo".into()));
        assert_eq!(normalize_update_repo("https://github.com/owner/repo/"), Some("owner/repo".into()));
        assert_eq!(normalize_update_repo("https://github.com/owner/repo/releases"), Some("owner/repo".into()));
        assert_eq!(normalize_update_repo("https://github.com/owner/repo/releases/latest"), Some("owner/repo".into()));
        assert_eq!(normalize_update_repo("https://github.com/owner/repo/releases/tag/v2.2.0"), Some("owner/repo".into()));
        assert_eq!(normalize_update_repo("github.com/owner/repo.git"), Some("owner/repo".into()));
        assert_eq!(normalize_update_repo("owner/repo"), Some("owner/repo".into()));
        assert_eq!(normalize_update_repo("  owner/repo  "), Some("owner/repo".into()));
        assert_eq!(normalize_update_repo("https://gitlab.com/owner/repo"), None);
        assert_eq!(normalize_update_repo("https://github.com/owner"), None);
        assert_eq!(normalize_update_repo("https://github.com/owner/repo/tree/main"), None);
        assert_eq!(normalize_update_repo("owner/re po"), None);
        assert_eq!(normalize_update_repo(""), None);
    }

    /// F094: the JSON parser bounds nesting depth (64 containers) so a pre-auth body such as
    /// '{[[[' cannot overflow the handler thread stack.
    #[test]
    fn json_parser_rejects_excessive_nesting() {
        // 64 nested arrays / objects still parse.
        let ok = parse_json(&format!("{}{}", "[".repeat(64), "]".repeat(64)));
        assert!(matches!(ok, Ok(J::Arr(_))), "64 nested arrays parse: {ok:?}");
        let ok = parse_json(&format!("{}1{}", "{\"a\":".repeat(64), "}".repeat(64)));
        assert!(matches!(ok, Ok(J::Obj(_))), "64 nested objects parse: {ok:?}");
        // 65 nested arrays and 65 nested objects are rejected with the depth error.
        let e = parse_json(&format!("{}{}", "[".repeat(65), "]".repeat(65))).unwrap_err();
        assert_eq!(e, "json nesting too deep");
        let e = parse_json(&format!("{}1{}", "{\"a\":".repeat(65), "}".repeat(65))).unwrap_err();
        assert_eq!(e, "json nesting too deep");
        // The attack prefix '{' + 200 nested '[' is rejected without recursing beyond the limit.
        let e = parse_json(&format!("{{{}{}}}", "[".repeat(200), "]".repeat(200))).unwrap_err();
        assert_eq!(e, "json nesting too deep", "attack prefix rejected at the depth limit, not by stack overflow");
        // Ordinary JSON still parses unchanged.
        let j = parse_json(r#"{"token":"abc","n":[1,{"k":true}],"s":"x y"}"#).unwrap();
        assert_eq!(j.get("token").and_then(|v| v.s()), Some("abc"));
        assert_eq!(j.get("n").and_then(|v| v.idx(1)).and_then(|v| v.get("k")).and_then(|v| v.b()), Some(true));
    }

    /// Serve `raw` from a loopback client and call read_req on the server side of the connection.
    /// The client keeps the connection open (no EOF) until read_req has returned, so the body
    /// caps must be decided from the headers; returns the result and how long read_req took.
    fn read_req_over_loopback(raw: Vec<u8>) -> (Result<Req, &'static str>, Duration) {
        use std::sync::atomic::{AtomicBool, Ordering};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let done = Arc::new(AtomicBool::new(false));
        let d2 = Arc::clone(&done);
        let h = std::thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            let _ = c.set_write_timeout(Some(Duration::from_millis(500)));
            let _ = c.write_all(&raw);
            while !d2.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let mut c = TcpStream::connect(addr).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let t0 = Instant::now();
        let r = read_req(&mut c);
        let elapsed = t0.elapsed();
        done.store(true, Ordering::Relaxed);
        drop(c);
        let _ = h.join();
        (r, elapsed)
    }

    /// F094: request body caps — 16 KiB for /login, 2 MiB for every other route — are enforced
    /// from Content-Length before any body is read, and a malformed Content-Length is a 400.
    #[test]
    fn request_body_limit_and_login_malformed_json() {
        assert_eq!(body_limit_for("/login"), 16 * 1024);
        assert_eq!(body_limit_for("/api/wallet/cmd"), 2 * 1024 * 1024);
        assert_eq!(body_limit_for("/api/auth/fresh"), 2 * 1024 * 1024);
        assert_eq!(MAX_LOGIN_BODY_BYTES, 16_384);
        assert_eq!(MAX_BODY_BYTES, 2_097_152);
        // Oversized /login body: 413 from the headers alone (no 5 s wait for the body).
        let (r, t) = read_req_over_loopback(b"POST /login HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 16385\r\n\r\n".to_vec());
        assert_eq!(r.err(), Some("413 Payload Too Large"));
        assert!(t < Duration::from_millis(1000), "413 answered immediately from Content-Length ({t:?})");
        // Oversized body on any other route: 413 from the headers alone.
        let (r, t) = read_req_over_loopback(b"POST /api/x HTTP/1.1\r\nHost: x\r\nContent-Length: 2097153\r\n\r\n".to_vec());
        assert_eq!(r.err(), Some("413 Payload Too Large"));
        assert!(t < Duration::from_millis(1000), "413 answered immediately from Content-Length ({t:?})");
        // A non-numeric Content-Length is a 400.
        let (r, _) = read_req_over_loopback(b"POST /login HTTP/1.1\r\nHost: x\r\nContent-Length: 12abc\r\n\r\n".to_vec());
        assert_eq!(r.err(), Some("400 Bad Request"));
        // A missing request line is a 400.
        let (r, _) = read_req_over_loopback(b"\r\n\r\n".to_vec());
        assert_eq!(r.err(), Some("400 Bad Request"));
        // A header block over 64 KiB is a 400.
        let (r, _) = read_req_over_loopback(vec![b'A'; 70_000]);
        assert_eq!(r.err(), Some("400 Bad Request"));
        // A normal POST within the limits parses with its body intact.
        let body = r#"{"cmd":"bonds"}"#;
        let raw = format!("POST /api/wallet/cmd HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}", body.len(), body);
        let (r, _) = read_req_over_loopback(raw.into_bytes());
        let req = r.expect("a normal POST within the limits is accepted");
        assert_eq!((req.method.as_str(), req.path.as_str()), ("POST", "/api/wallet/cmd"));
        assert_eq!(req.body, body);
        // /login at exactly its 16 KiB limit is accepted; the body is read up to Content-Length.
        let body = vec![b'a'; 16_384];
        let mut raw = b"POST /login HTTP/1.1\r\nHost: x\r\nContent-Length: 16384\r\n\r\n".to_vec();
        raw.extend_from_slice(&body);
        let (r, _) = read_req_over_loopback(raw);
        let req = r.expect("/login body of exactly 16 KiB is accepted");
        assert_eq!(req.path, "/login");
        assert_eq!(req.body.len(), 16_384);
    }

    // ---- WP2 C2: keeper heartbeat (D3), pid-matched uptimes (F108), CPU source (F083),
    // voter stopping and the miner guard view (F034) ----

    #[test]
    fn c2_keeper_heartbeat_true_false_null_and_age() {
        let dir = temp_dir("c2keeper");
        let run = dir.join("run");
        fs::write(run.join("keeper.heartbeat"), format!("{} 123\n", 1000 - 3)).unwrap();
        assert_eq!(keeper_state(&dir, 1000), (Some(true), Some(3)));
        fs::write(run.join("keeper.heartbeat"), format!("{} 123\n", 1000 - 10)).unwrap();
        assert_eq!(keeper_state(&dir, 1000), (Some(true), Some(10)), "10 s old is still fresh (boundary)");
        fs::write(run.join("keeper.heartbeat"), format!("{} 123\n", 1000 - 11)).unwrap();
        assert_eq!(keeper_state(&dir, 1000), (Some(false), Some(11)), "11 s old is stale");
        fs::remove_file(run.join("keeper.heartbeat")).unwrap();
        assert_eq!(keeper_state(&dir, 1000), (None, None), "no heartbeat and no keeper.pid -> unknown");
        fs::write(run.join("keeper.heartbeat"), "abc 1\n").unwrap();
        assert_eq!(keeper_state(&dir, 1000), (Some(false), None), "unparseable heartbeat -> NOT running, no age");
        fs::write(run.join("keeper.heartbeat"), format!("{} 123\n", 1100)).unwrap();
        assert_eq!(keeper_state(&dir, 1000), (Some(true), Some(0)), "a future epoch clamps to age 0 (alive)");
        // A stale heartbeat wins over a live keeper.pid: the heartbeat is the liveness signal.
        fs::write(run.join("keeper.pid"), std::process::id().to_string()).unwrap();
        fs::write(run.join("keeper.heartbeat"), format!("{} 123\n", 1000 - 30)).unwrap();
        assert_eq!(keeper_state(&dir, 1000), (Some(false), Some(30)), "stale heartbeat wins, no /proc probe");
        // A fresh heartbeat wins over a dead keeper.pid.
        fs::write(run.join("keeper.pid"), "999999".to_string()).unwrap();
        fs::write(run.join("keeper.heartbeat"), format!("{} 123\n", 1000 - 2)).unwrap();
        assert_eq!(keeper_state(&dir, 1000), (Some(true), Some(2)));
        fs::remove_file(run.join("keeper.heartbeat")).unwrap();
        if cfg!(target_os = "android") {
            assert_eq!(keeper_state(&dir, 1000), (None, None), "no /proc/<app pid> probe on Android");
        } else {
            // Desktop/legacy fallback: keeper.pid + /proc, only when no heartbeat file exists.
            fs::write(run.join("keeper.pid"), std::process::id().to_string()).unwrap();
            let proc_live = Path::new(&format!("/proc/{}", std::process::id())).exists();
            assert_eq!(keeper_state(&dir, 1000), (Some(proc_live), None), "keeper.pid fallback: process id alive iff /proc/<pid> exists (no age)");
            fs::write(run.join("keeper.pid"), "999999".to_string()).unwrap();
            assert_eq!(keeper_state(&dir, 1000), (Some(false), None), "keeper.pid=999999 -> not alive");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn c2_voter_uptime_requires_matching_pid_and_fresh_sample() {
        let now = 10_000u64;
        let m = parse_json(r#"{"voter_pid":500,"voter_uptime_s":900,"voter_uptime_at":9990,"z0d_pid":600,"z0d_uptime_s":120,"z0d_uptime_at":9990,"dashboard_pid":700,"dash_uptime_s":50,"dash_uptime_at":9990,"miner_pid":800,"miner_uptime_s":30,"miner_uptime_at":9990}"#).unwrap();
        assert_eq!(mstate_uptime(&m, "voter_pid", "voter_uptime_s", "voter_uptime_at", Some(500), now), Some(900.0));
        assert_eq!(mstate_uptime(&m, "voter_pid", "voter_uptime_s", "voter_uptime_at", Some(501), now), None, "pid mismatch (respawned voter) -> no stale uptime");
        // Freshness boundary: exactly 45 s old is accepted, 46 s is not.
        let at45 = parse_json(r#"{"voter_pid":500,"voter_uptime_s":900,"voter_uptime_at":9955}"#).unwrap();
        assert_eq!(mstate_uptime(&at45, "voter_pid", "voter_uptime_s", "voter_uptime_at", Some(500), now), Some(900.0));
        let at46 = parse_json(r#"{"voter_pid":500,"voter_uptime_s":900,"voter_uptime_at":9954}"#).unwrap();
        assert_eq!(mstate_uptime(&at46, "voter_pid", "voter_uptime_s", "voter_uptime_at", Some(500), now), None);
        // Missing at / at 0 / no live pid -> None.
        let no_at = parse_json(r#"{"voter_pid":500,"voter_uptime_s":900}"#).unwrap();
        assert_eq!(mstate_uptime(&no_at, "voter_pid", "voter_uptime_s", "voter_uptime_at", Some(500), now), None);
        let at0 = parse_json(r#"{"voter_pid":500,"voter_uptime_s":900,"voter_uptime_at":0}"#).unwrap();
        assert_eq!(mstate_uptime(&at0, "voter_pid", "voter_uptime_s", "voter_uptime_at", Some(500), now), None);
        assert_eq!(mstate_uptime(&m, "voter_pid", "voter_uptime_s", "voter_uptime_at", None, now), None);
        let no_pid = parse_json(r#"{"voter_uptime_s":900,"voter_uptime_at":9990}"#).unwrap();
        assert_eq!(mstate_uptime(&no_pid, "voter_pid", "voter_uptime_s", "voter_uptime_at", Some(500), now), None);
        // Same rule for z0d / dashboard / miner (one positive + one mismatch each).
        assert_eq!(mstate_uptime(&m, "z0d_pid", "z0d_uptime_s", "z0d_uptime_at", Some(600), now), Some(120.0));
        assert_eq!(mstate_uptime(&m, "z0d_pid", "z0d_uptime_s", "z0d_uptime_at", Some(601), now), None);
        assert_eq!(mstate_uptime(&m, "dashboard_pid", "dash_uptime_s", "dash_uptime_at", Some(700), now), Some(50.0));
        assert_eq!(mstate_uptime(&m, "dashboard_pid", "dash_uptime_s", "dash_uptime_at", Some(701), now), None);
        assert_eq!(mstate_uptime(&m, "miner_pid", "miner_uptime_s", "miner_uptime_at", Some(800), now), Some(30.0));
        assert_eq!(mstate_uptime(&m, "miner_pid", "miner_uptime_s", "miner_uptime_at", Some(801), now), None);
        assert_eq!(MSTATE_UPTIME_MAX_AGE_SECS, 45);
    }

    #[test]
    fn c2_voter_stopping_rule() {
        // F108: voter.stopping = voter pid alive while z0d is absent (a stopping/orphaned voter).
        assert!(voter_stopping(&[5], &[]), "voter alive while z0d is absent -> stopping");
        assert!(!voter_stopping(&[5], &[9]), "voter + z0d alive -> normal running pair");
        assert!(!voter_stopping(&[5], &[9, 10]), "voter + several z0d -> not stopping");
        assert!(!voter_stopping(&[], &[9]), "no voter -> not stopping");
        assert!(!voter_stopping(&[], &[]), "nothing running -> not stopping");
    }

    #[test]
    fn c2_cpu_source_and_over_100() {
        assert_eq!(KEEPER_HEARTBEAT_MAX_AGE_SECS, 10);
        let (v, s) = cpu_with_source(J::Num(12.5), Some(38.4));
        assert_eq!((s, v), (Some("device"), J::Num(12.5)), "device /proc/stat value wins and is labelled device");
        let (v, s) = cpu_with_source(J::Null, Some(138.4));
        assert_eq!((s, v), (Some("z0d"), J::Num(138.4)), "z0d-only CPU is labelled z0d and never clipped at 100 %");
        let (v, s) = cpu_with_source(J::Null, None);
        assert_eq!((s, v), (None, J::Null), "no CPU source -> null");
        assert!(cpu_with_source(J::Null, Some(138.4)).0.f().unwrap() > 100.0);
    }

    #[test]
    fn c2_miner_guard_view_fields() {
        let m = parse_json(r#"{"miner_state":{"want":true,"paused":true,"reason":"not_charging","detail":"not charging (charging-only mining)","paused_since":123,"rate_limited":false}}"#).unwrap();
        let v = miner_guard_view(&m);
        let get = |k: &str| v.iter().find(|(a, _)| a == k).map(|(_, x)| x.clone());
        assert_eq!(get("want"), Some(J::Bool(true)));
        assert_eq!(get("paused"), Some(J::Bool(true)));
        assert_eq!(get("paused_reason").and_then(|x| x.s().map(|s| s.to_string())), Some("not_charging".to_string()));
        assert_eq!(get("paused_detail").and_then(|x| x.s().map(|s| s.to_string())), Some("not charging (charging-only mining)".to_string()));
        assert_eq!(get("paused_since").and_then(|x| x.f()), Some(123.0));
        assert_eq!(get("rate_limited"), Some(J::Bool(false)));
        let none = parse_json("{}").unwrap();
        let v2 = miner_guard_view(&none);
        let get2 = |k: &str| v2.iter().find(|(a, _)| a == k).map(|(_, x)| x.clone());
        assert_eq!(get2("want"), Some(J::Bool(false)));
        assert_eq!(get2("paused"), Some(J::Bool(false)));
        assert_eq!(get2("paused_reason"), Some(J::Null));
        assert_eq!(get2("paused_detail"), Some(J::Null));
        assert_eq!(get2("paused_since"), Some(J::Null));
        assert_eq!(get2("rate_limited"), Some(J::Bool(false)));
        // rate_limited true and an explicit null paused_since pass through unchanged
        let rl = parse_json(r#"{"miner_state":{"want":true,"paused":true,"reason":"rate_limited","detail":"miner exited 5 times","paused_since":null,"rate_limited":true}}"#).unwrap();
        let v3 = miner_guard_view(&rl);
        let get3 = |k: &str| v3.iter().find(|(a, _)| a == k).map(|(_, x)| x.clone());
        assert_eq!(get3("rate_limited"), Some(J::Bool(true)));
        assert_eq!(get3("paused_since"), Some(J::Null));
        assert_eq!(get3("paused_reason").and_then(|x| x.s().map(|s| s.to_string())), Some("rate_limited".to_string()));
    }

    #[test]
    fn c2_migration_fields_gated_by_freshness_and_z0d() {
        // WP2 C2 review (G6): a fresh pending state without z0d is reported as-is.
        assert_eq!(
            migration_view(true, true, false, "", "waiting for the running services", false),
            (true, false, String::new(), "waiting for the running services".to_string())
        );
        assert_eq!(
            migration_view(true, true, true, "unknown modification of data/genesis.json", "", false),
            (true, true, "unknown modification of data/genesis.json".to_string(), String::new())
        );
        // A non-blocked pending state never carries a reason; a blocked one keeps its note if present.
        assert_eq!(migration_view(true, true, false, "stale reason", "note", false), (true, false, String::new(), "note".to_string()));
        assert_eq!(migration_view(true, true, true, "why", "note", false), (true, true, "why".to_string(), "note".to_string()));
        // Stale manager.state (older than MANAGER_STATE_FRESH_SECS): nothing is reported.
        assert_eq!(migration_view(false, true, true, "why", "note", false), (false, false, String::new(), String::new()));
        // z0d is running again (the service moved on): a leftover payload is ignored.
        assert_eq!(migration_view(true, true, true, "why", "note", true), (false, false, String::new(), String::new()));
        // Not pending: never blocked, no reason/note.
        assert_eq!(migration_view(true, false, true, "why", "note", false), (false, false, String::new(), String::new()));
        assert_eq!(MANAGER_STATE_FRESH_SECS, 90);
    }

    // ---- WP3 F004 / F005 / F033 / F035 / F036 / F087 / F088 ----

    /// A synthetic, well-formed z0 mainnet address (Bech32m, hrp z0, version 1, 1789 fill
    /// bytes): 2873 characters starting z01q. Never a real wallet address.
    fn synth_z0_address(fill: u8) -> String {
        const CS: &[u8; 32] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";
        let mut bytes = vec![1u8];
        bytes.extend(std::iter::repeat(fill).take(1789));
        let mut vals: Vec<u8> = Vec::with_capacity(2864);
        let (mut acc, mut bits) = (0u32, 0u32);
        for b in bytes {
            acc = (acc << 8) | b as u32;
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                vals.push(((acc >> bits) & 31) as u8);
            }
        }
        assert_eq!((vals.len(), bits), (2864, 0));
        let mut input: Vec<u8> = vec![b'z' >> 5, b'0' >> 5, 0, b'z' & 31, b'0' & 31];
        input.extend_from_slice(&vals);
        input.extend_from_slice(&[0u8; 6]);
        let pm = bech32_polymod(&input) ^ 0x2bc8_30a3;
        let mut s = String::from("z01");
        for v in vals {
            s.push(CS[v as usize] as char);
        }
        for i in 0..6 {
            s.push(CS[((pm >> (5 * (5 - i))) & 31) as usize] as char);
        }
        assert_eq!(s.len(), 2873);
        assert!(s.starts_with("z01q"));
        s
    }

    #[test]
    fn wp3_validate_z0_mainnet_address_accepts_only_the_documented_format() {
        let a = synth_z0_address(0x11);
        assert_eq!(validate_z0_mainnet_address(&a), Ok(()));
        // z0-address decoding accepts all-upper case (the Receive QR's alphanumeric mode,
        // qr_text); write_miner_config stores the canonical lower-case form because z0-miner's
        // "z01" prefix check is case-sensitive (checked in the write_miner_config test below).
        assert_eq!(validate_z0_mainnet_address(&a.to_ascii_uppercase()), Ok(()));
        // Mixed case, garbage, test-network and dev-network addresses are refused.
        let mixed = format!("{}{}{}", &a[..100], a[100..101].to_ascii_uppercase(), &a[101..]);
        assert!(validate_z0_mainnet_address(&mixed).unwrap_err().contains("mixes upper and lower case"));
        assert!(validate_z0_mainnet_address("hello").unwrap_err().contains("not a z0 mainnet address"));
        assert!(validate_z0_mainnet_address("").unwrap_err().contains("needs a reward address"));
        let t = validate_z0_mainnet_address("z0t1qqqqqq").unwrap_err();
        assert!(t.contains("test-network"), "{t}");
        let dev = validate_z0_mainnet_address("z0dev1qqqqq").unwrap_err();
        assert!(dev.contains("test-network"), "{dev}");
        // A truncated copy of a valid address is refused (length before checksum).
        let cut = &a[..2860];
        assert!(validate_z0_mainnet_address(cut).unwrap_err().contains("2873"));
        // A single changed checksum character is refused by the Bech32m checksum.
        let mut bad = a.clone().into_bytes();
        let last = *bad.last().unwrap();
        let n = bad.len();
        bad[n - 1] = if last == b'q' { b'p' } else { b'q' };
        let bad = String::from_utf8(bad).unwrap();
        assert!(validate_z0_mainnet_address(&bad).unwrap_err().contains("checksum"));
        // A data character outside the Bech32 charset ('b') of the right length is refused.
        let mut invalid = a.clone().into_bytes();
        invalid[10] = b'b';
        let invalid = String::from_utf8(invalid).unwrap();
        assert!(validate_z0_mainnet_address(&invalid).unwrap_err().contains("invalid character"));
        // A different version byte (first data value != 0) is refused even with a valid checksum.
        let cs = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";
        let mut vals: Vec<u8> = a[3..a.len() - 6].bytes().map(|c| cs.iter().position(|x| *x == c).unwrap() as u8).collect();
        vals[0] = 1;
        let mut input: Vec<u8> = vec![b'z' >> 5, b'0' >> 5, 0, b'z' & 31, b'0' & 31];
        input.extend_from_slice(&vals);
        input.extend_from_slice(&[0u8; 6]);
        let pm = bech32_polymod(&input) ^ 0x2bc8_30a3;
        let mut v2 = String::from("z01");
        for v in vals {
            v2.push(cs[v as usize] as char);
        }
        for i in 0..6 {
            v2.push(cs[((pm >> (5 * (5 - i))) & 31) as usize] as char);
        }
        assert!(validate_z0_mainnet_address(&v2).unwrap_err().contains("documented format"));
    }

    #[test]
    fn wp3_write_miner_config_validates_address_and_https_pool() {
        let dir = std::env::temp_dir().join(format!("z0-wp3-miner-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let good = synth_z0_address(0x22);
        let post = |addr: &str, site: &str, temp: f64| parse_json(&format!(r#"{{"address":"{addr}","pool_site":"{site}","rig":"rig1","cpu_workers":2,"temp_limit_c":{temp},"charging_only":true}}"#)).unwrap();
        // F033: an invalid / test / truncated / mixed-case address is refused and nothing is saved.
        let mixed = format!("{}{}{}", &good[..100], good[100..101].to_ascii_uppercase(), &good[101..]);
        for bad in ["hello".to_string(), "z0t1qqqqqq".to_string(), good[200..].to_string(), mixed.clone()] {
            let e = write_miner_config(&dir, &post(&bad, "https://pool.z0.network", 40.0)).unwrap_err();
            assert!(!e.is_empty());
            assert!(!dir.join("run/miner.json").exists(), "an invalid address must not be saved");
        }
        assert!(write_miner_config(&dir, &post(&mixed, "https://pool.z0.network", 40.0)).unwrap_err().contains("mixes upper and lower case"));
        // Wrong length: one character short and one character too many.
        let short = &good[..good.len() - 1];
        assert!(write_miner_config(&dir, &post(short, "https://pool.z0.network", 40.0)).unwrap_err().contains("2873"));
        assert!(write_miner_config(&dir, &post(&format!("{good}q"), "https://pool.z0.network", 40.0)).unwrap_err().contains("2873"));
        // F087: http:// (clear-text pool config + address registration) is refused.
        let e = write_miner_config(&dir, &post(&good, "http://pool.example", 40.0)).unwrap_err();
        assert!(e.contains("https://"), "{e}");
        let e = write_miner_config(&dir, &post(&good, "https://", 40.0)).unwrap_err();
        assert!(e.contains("https://"), "{e}");
        assert!(!dir.join("run/miner.json").exists());
        // A valid address with https:// is accepted; F035: the temperature limit is clamped to 45.
        let ok = write_miner_config(&dir, &post(&good, "https://pool.example", 60.0)).unwrap();
        assert!(ok.contains("\"ok\":true"), "{ok}");
        let saved = parse_json(&fs::read_to_string(dir.join("run/miner.json")).unwrap()).unwrap();
        assert_eq!(saved.get("temp_limit_c").and_then(|v| v.f()), Some(45.0));
        assert_eq!(saved.get("address").and_then(|v| v.s()), Some(good.as_str()));
        assert_eq!(saved.get("pool_site").and_then(|v| v.s()), Some("https://pool.example"));
        // 20 °C is clamped up to 30 °C; an empty pool site falls back to the https default.
        let ok = write_miner_config(&dir, &post(&good, "", 20.0)).unwrap();
        assert!(ok.contains("https://pool.z0.network"), "{ok}");
        let saved = parse_json(&fs::read_to_string(dir.join("run/miner.json")).unwrap()).unwrap();
        assert_eq!(saved.get("temp_limit_c").and_then(|v| v.f()), Some(30.0));
        // WP3 review fix (F033): an all-upper address (the wallet's Receive QR) is accepted and
        // STORED in the canonical lower case — z0-miner's check_address requires the lower-case
        // "z01" prefix, so saving it verbatim made the miner refuse to start.
        let upper = good.to_ascii_uppercase();
        assert_eq!(validate_z0_mainnet_address(&upper), Ok(()));
        let ok = write_miner_config(&dir, &post(&upper, "https://pool.example", 40.0)).unwrap();
        assert!(ok.contains("\"ok\":true"), "{ok}");
        let raw = fs::read_to_string(dir.join("run/miner.json")).unwrap();
        let saved = parse_json(&raw).unwrap();
        let stored = saved.get("address").and_then(|v| v.s()).unwrap_or("");
        assert_eq!(stored, good.as_str(), "an upper-case address is stored lower-case");
        assert!(stored.starts_with("z01"), "the stored address passes z0-miner's case-sensitive z01 prefix check");
        assert!(!raw.contains(&upper), "the upper-case form never reaches run/miner.json");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wp3_status_reports_missing_telemetry_as_null_not_minus_one() {
        // WP3 review fix (F035): NodeService wrote thermal -1 / battery_temp -1.0 into
        // manager.state at every service start (before the first sample); status() must report
        // null ("—" in the UI) for those, never -1 °C, and pass real readings through.
        let dir = std::env::temp_dir().join(format!("z0-wp3-telemetry-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("logs")).unwrap();
        fs::create_dir_all(dir.join("data")).unwrap();
        fs::write(dir.join("run/manager.state"), r#"{"updated":1700000000,"thermal":-1,"battery_temp":-1.0,"free_mb":-1}"#).unwrap();
        let b = Arc::new(Base {
            root: dir.clone(),
            token: String::new(),
            dash_token: Mutex::new(String::new()),
            csrf: "test".into(),
            sessions: Mutex::new(HashMap::new()),
            sessions_saved: Mutex::new(0),
            login_fails: Mutex::new((0, 0)),
            ui_html: String::new(),
            classic_html: String::new(),
            cpu: Mutex::new(None),
            storage: StorageMon::default(),
            wallet: Arc::new(wallet::WalletMon::new(&dir)),
            saver_lock: Mutex::new(()),
            progress: Mutex::new(HeightProgress::default()),
            first_seen: Mutex::new(FirstSeen::default()),
        });
        let st = parse_json(&status(&b)).unwrap();
        let sys = |st: &J, k: &str| st.get("system").and_then(|s| s.get(k)).cloned();
        assert_eq!(sys(&st, "thermal_status"), Some(J::Null), "thermal -1 must be reported as null, not -1");
        assert_eq!(sys(&st, "battery_temp_c"), Some(J::Null), "battery_temp -1.0 must be reported as null, not -1 °C");
        // A real sample still passes through unchanged.
        fs::write(dir.join("run/manager.state"), r#"{"updated":1700000000,"thermal":2,"battery_temp":37.5}"#).unwrap();
        let st = parse_json(&status(&b)).unwrap();
        assert_eq!(sys(&st, "thermal_status").and_then(|v| v.f()), Some(2.0));
        assert_eq!(sys(&st, "battery_temp_c").and_then(|v| v.f()), Some(37.5));
        let _ = fs::remove_dir_all(&dir);
        // The pure rule: negative and non-finite values are "unknown", 0 is a real reading.
        let m = parse_json(r#"{"thermal":-1,"battery_temp":-1.0,"free_mb":-1,"ok":0}"#).unwrap();
        assert_eq!(mstate_reading(&m, "thermal"), None);
        assert_eq!(mstate_reading(&m, "battery_temp"), None);
        assert_eq!(mstate_reading(&m, "free_mb"), None);
        assert_eq!(mstate_reading(&m, "ok"), Some(0.0));
        assert_eq!(mstate_reading(&parse_json(r#"{"thermal":null}"#).unwrap(), "thermal"), None);
    }

    #[test]
    fn wp3_miner_state_fields_want_file_is_authoritative() {
        let paused = parse_json(r#"{"miner_state":{"want":true,"paused":true,"reason":"not_charging","detail":"not charging (charging-only mining)","paused_since":123,"rate_limited":false}}"#).unwrap();
        let get = |v: &Vec<(String, J)>, k: &str| v.iter().find(|(a, _)| a == k).map(|(_, x)| x.clone());
        // want present (run/miner.want exists): guard pause passes through.
        let v = miner_state_fields(&paused, true);
        assert_eq!(get(&v, "want"), Some(J::Bool(true)));
        assert_eq!(get(&v, "paused"), Some(J::Bool(true)));
        assert_eq!(get(&v, "paused_reason").and_then(|x| x.s().map(|s| s.to_string())), Some("not_charging".to_string()));
        // want removed (Stop miner / stop-all deleted run/miner.want): not paused even while the
        // 30 s manager.state sample still carries the old guard pause.
        let v = miner_state_fields(&paused, false);
        assert_eq!(get(&v, "want"), Some(J::Bool(false)));
        assert_eq!(get(&v, "paused"), Some(J::Bool(false)));
        assert_eq!(get(&v, "paused_reason"), Some(J::Null));
        assert_eq!(get(&v, "paused_detail"), Some(J::Null));
        assert_eq!(get(&v, "paused_since"), Some(J::Null));
        assert_eq!(get(&v, "rate_limited"), Some(J::Bool(false)));
        // A stale manager.state wanting the miner cannot turn want on when the file is gone.
        let v = miner_state_fields(&parse_json(r#"{"miner_state":{"want":true,"paused":false}}"#).unwrap(), false);
        assert_eq!(get(&v, "want"), Some(J::Bool(false)));
    }

    #[test]
    fn wp3_miner_restart_pending_compares_argv_fields_only() {
        let saved = parse_json(r#"{"address":"z01aaa","pool_site":"https://pool.z0.network","rig":"rig1","cpu_workers":2,"temp_limit_c":40,"charging_only":true}"#).unwrap();
        let active = parse_json(r#"{"address":"z01aaa","pool_site":"https://pool.z0.network","rig":"rig1","cpu_workers":2,"effective_workers":2,"perf_cap":null,"perf_profile":null,"pid":99,"at":1700000000}"#).unwrap();
        assert!(!miner_restart_pending(&saved, &active));
        // Live fields never require a restart.
        let live = parse_json(r#"{"address":"z01aaa","pool_site":"https://pool.z0.network","rig":"rig1","cpu_workers":2,"temp_limit_c":60,"charging_only":false}"#).unwrap();
        assert!(!miner_restart_pending(&live, &active));
        // Each argv field change is pending.
        for j in [
            r#"{"address":"z01bbb","pool_site":"https://pool.z0.network","rig":"rig1","cpu_workers":2}"#,
            r#"{"address":"z01aaa","pool_site":"https://other.example","rig":"rig1","cpu_workers":2}"#,
            r#"{"address":"z01aaa","pool_site":"https://pool.z0.network","rig":"rig2","cpu_workers":2}"#,
            r#"{"address":"z01aaa","pool_site":"https://pool.z0.network","rig":"rig1","cpu_workers":4}"#,
        ] {
            assert!(miner_restart_pending(&parse_json(j).unwrap(), &active), "{j}");
        }
        // Defaults are normalized the same way the service spawns: empty site/rig are the defaults.
        let d1 = parse_json(r#"{"address":"z01aaa"}"#).unwrap();
        let d2 = parse_json(r#"{"address":"z01aaa","pool_site":"","rig":"","cpu_workers":1}"#).unwrap();
        assert!(!miner_restart_pending(&d1, &d2));
        // A saved config without an address is never "pending" (the miner cannot be running).
        assert!(!miner_restart_pending(&parse_json(r#"{"address":""}"#).unwrap(), &active));
    }

    #[test]
    fn wp3_perf_cap_and_effective_temp_limit() {
        let cap = |s: &str| perf_miner_cap(&parse_json(s).unwrap());
        assert_eq!(cap(r#"{"profile":"low"}"#), Some((1, "low".to_string())));
        assert_eq!(cap(r#"{"profile":"balanced"}"#), Some((2, "balanced".to_string())));
        assert_eq!(cap(r#"{"profile":"custom","miner_max_workers":3}"#), Some((3, "custom".to_string())));
        assert_eq!(cap(r#"{"profile":"custom","miner_max_workers":null}"#), None);
        assert_eq!(cap(r#"{"profile":"custom","miner_max_workers":100}"#), Some((64, "custom".to_string())));
        assert_eq!(cap(r#"{"profile":"auto"}"#), None);
        assert_eq!(cap(r#"{"profile":"high"}"#), None);
        let tl = |s: &str| miner_temp_limit_effective(Some(&parse_json(s).unwrap()));
        assert_eq!(tl(r#"{"temp_limit_c":60}"#), 45.0);
        assert_eq!(tl(r#"{"temp_limit_c":20}"#), 30.0);
        assert_eq!(tl(r#"{"temp_limit_c":40}"#), 40.0);
        assert_eq!(tl("{}"), 40.0);
        assert_eq!(miner_temp_limit_effective(None), 40.0);
        // WP3 review fix (F088): the active file's cap counts only when it reduced the workers.
        let aw = |s: &str| active_miner_workers(&parse_json(s).unwrap());
        assert_eq!(aw(r#"{"cpu_workers":8,"effective_workers":1,"perf_cap":1,"perf_profile":"low"}"#), (1, Some(1), Some("low".to_string())));
        assert_eq!(aw(r#"{"cpu_workers":8,"effective_workers":2,"perf_cap":2,"perf_profile":"balanced"}"#), (2, Some(2), Some("balanced".to_string())));
        // Configured workers already <= the profile cap: never reported as capped (the old
        // active file recorded perf_cap 1 / "low" with cpu_workers 1, effective 1).
        assert_eq!(aw(r#"{"cpu_workers":1,"effective_workers":1,"perf_cap":1,"perf_profile":"low"}"#), (1, None, None));
        assert_eq!(aw(r#"{"cpu_workers":2,"effective_workers":2,"perf_cap":2,"perf_profile":"balanced"}"#), (2, None, None));
        assert_eq!(aw(r#"{"cpu_workers":4,"effective_workers":4,"perf_cap":null,"perf_profile":null}"#), (4, None, None));
        assert_eq!(aw(r#"{"cpu_workers":4,"effective_workers":4}"#), (4, None, None));
        // A cap recorded without a drop in workers is ignored even if a profile name is present.
        assert_eq!(aw(r#"{"cpu_workers":2,"effective_workers":2,"perf_cap":1,"perf_profile":"low"}"#), (2, None, None));
    }

    #[test]
    fn wp3_miner_log_status_freshness_and_utc_timestamps() {
        assert_eq!(parse_log_utc("[1970-01-01T00:00:00Z INFO x] 1 KH/s"), Some(0));
        assert_eq!(parse_log_utc("[2026-01-01T00:00:00Z INFO x]"), Some(1_767_225_600));
        assert_eq!(parse_log_utc("no timestamp [INFO] 1 KH/s"), None);
        assert_eq!(parse_log_utc("[2026-13-01T00:00:00Z]"), None);
        let line = |ts: &str| format!("[{ts} INFO  z0_miner::miner::cli] 240.50 KH/s (avg 238.75 KH/s, up 600s) | shares sent 12 ok 12 bad 0 | quantus blocks 0 | z0 blocks 0\n");
        let now = 1_767_225_600;
        // Fresh: the last status line is 30 s old.
        let log = format!("{}{}", line("2025-12-31T23:59:30Z"), line("2026-01-01T00:00:00Z"));
        let (h, sent, ok, bad, z, fresh) = parse_miner_log_status(&log, now + 30, None);
        assert_eq!((h, sent, ok, bad, z, fresh), (Some(0.2405), Some(12), Some(12), Some(0), Some(0), true));
        // Stale: the last status line is 61 s old (the caller also requires the miner to run).
        let (h, _, _, _, _, fresh) = parse_miner_log_status(&log, now + 61, None);
        assert_eq!((h, fresh), (Some(0.2405), false));
        // No timestamp on the status line -> the log file mtime decides.
        let old = " 240.50 KH/s | shares sent 12 ok 12 bad 0 | quantus blocks 0 | z0 blocks 0\n";
        assert!(parse_miner_log_status(old, now, Some(now - 30)).5);
        assert!(!parse_miner_log_status(old, now, Some(now - 61)).5);
        assert!(!parse_miner_log_status(old, now, None).5);
        // No status line at all: nothing is reported, never fresh.
        let (h, _, _, _, _, fresh) = parse_miner_log_status("[2026-01-01T00:00:00Z INFO] connecting to pool", now, Some(now));
        assert_eq!((h, fresh), (None, false));
        // A tiny CPU rate survives the parser unchanged (0.004 MH/s = 4 KH/s).
        let tiny = format!("[{} INFO z0_miner] 4.00 KH/s (avg 4.00 KH/s, up 10s) | shares sent 0 ok 0 bad 0 | quantus blocks 0 | z0 blocks 0\n", "2026-01-01T00:00:00Z");
        let (h, _, _, _, _, fresh) = parse_miner_log_status(&tiny, now, None);
        assert!(fresh);
        assert!((h.unwrap() - 0.004).abs() < 1e-12);
    }
}

#[cfg(test)]
mod saver_tests {
    use super::*;

    fn tdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("z0-saver-{}-{}", std::process::id(), name));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("data")).unwrap();
        fs::create_dir_all(d.join("run")).unwrap();
        d
    }

    fn saver_running() -> RunningPruneConfig {
        RunningPruneConfig { known: true, archive: false, depth: Some(SAVER_DEPTH), explicit: true, without_finality: false, checkpoint_only: false, cache_mb: Some(SAVER_CACHE_MB), cache_failed: false }
    }

    /// The z0 3.0.0 stock default running with a current startup banner (any profile mismatch).
    fn stock_one_day_running() -> RunningPruneConfig {
        RunningPruneConfig { known: true, archive: false, depth: Some(DEFAULT_PRUNE_DEPTH), explicit: false, without_finality: true, checkpoint_only: false, cache_mb: None, cache_failed: false }
    }

    fn saver_config() -> PruneConfig {
        PruneConfig { depth: Some(SAVER_DEPTH), archive: false, explicit: true, without_finality: true, checkpoint_only: false, cache_mb: Some(SAVER_CACHE_MB) }
    }

    fn one_day_running() -> RunningPruneConfig {
        RunningPruneConfig { known: true, archive: false, depth: Some(ONE_DAY_DEPTH), explicit: true, without_finality: false, checkpoint_only: false, cache_mb: Some(SAVER_CACHE_MB), cache_failed: false }
    }

    fn one_day_config() -> PruneConfig {
        PruneConfig { depth: Some(ONE_DAY_DEPTH), archive: false, explicit: true, without_finality: true, checkpoint_only: false, cache_mb: Some(SAVER_CACHE_MB) }
    }

    fn legacy_stock_running() -> RunningPruneConfig {
        RunningPruneConfig { known: true, archive: false, depth: Some(LEGACY_STOCK_DEPTH), explicit: true, without_finality: false, checkpoint_only: true, cache_mb: None, cache_failed: false }
    }

    fn obs(now: u64) -> SaverObs {
        SaverObs {
            now,
            install_fresh: Some(true),
            node_running: true,
            rpc_ok: true,
            height: 100,
            peers_out: Some(2),
            tip_age: Some(30.0),
            progress_stalled: false,
            stalled: Some(false),
            wallet_busy: false,
            voter_voting_recent: false,
            node_user_stopped: false,
            low_storage_stop: false,
            running_known: false,
            running: RunningPruneConfig::default(),
            configured: PruneConfig::default(),
            replay_active: false,
        }
    }

    fn tick_and_refresh(root: &Path, o: &mut SaverObs) -> SaverAuto {
        let (a, changed) = saver_tick(root, o);
        if changed {
            o.configured = prune_config(root, &[]);
        }
        a
    }

    fn saver_set_enabled_for_test(root: &Path, enabled: bool) -> SaverAuto {
        let now = now_unix();
        let mut a = saver_auto_load(root).unwrap_or_else(|| SaverAuto { auto: read_install_fresh(root) == Some(true), initialized_at: now, ..Default::default() });
        a.user_on = Some(enabled);
        a.profile_depth = if enabled { SAVER_DEPTH } else { 0 };
        if enabled {
            saver_record_claim(root, &mut a);
        } else {
            a.claim.clear();
        }
        a.attempts = 0;
        a.attempt_last_at = 0;
        a.error.clear();
        a.error_at = 0;
        if !enabled {
            a.verified_at = 0;
            a.verify_since = 0;
            a.verify_height = 0;
        }
        saver_auto_save(root, &a);
        a
    }

    #[test]
    fn saver_profile_writes_seven_day_one_day_and_legacy_stock_preserving_other_keys() {
        let d = tdir("profile");
        // Existing custom keys are preserved; archive is turned off by a Saver profile.
        fs::write(d.join("data/z0d.json"), r#"{"p2p_port":9931,"archive":true,"note":"keep me"}"#).unwrap();
        saver_z0d_set_profile(&d, SAVER_DEPTH).unwrap();
        let j = parse_json(&fs::read_to_string(d.join("data/z0d.json")).unwrap()).unwrap();
        assert_eq!(j.get("p2p_port").and_then(|v| v.f()), Some(9931.0));
        assert_eq!(j.get("note").and_then(|v| v.s()), Some("keep me"));
        assert!(j.get("archive").is_none());
        assert_eq!(j.get("prune_depth").and_then(|v| v.f()), Some(SAVER_DEPTH as f64));
        assert_eq!(j.get("prune_without_finality").and_then(|v| v.b()), Some(true));
        assert_eq!(j.get("statements_cache_mb").and_then(|v| v.f()), Some(SAVER_CACHE_MB as f64));
        // The one-day profile (upstream 3.0.0 default depth 2,880) with the 256 MiB cache.
        saver_z0d_set_profile(&d, ONE_DAY_DEPTH).unwrap();
        let j = parse_json(&fs::read_to_string(d.join("data/z0d.json")).unwrap()).unwrap();
        assert_eq!(j.get("prune_depth").and_then(|v| v.f()), Some(ONE_DAY_DEPTH as f64));
        assert_eq!(j.get("prune_without_finality").and_then(|v| v.b()), Some(true));
        assert_eq!(j.get("statements_cache_mb").and_then(|v| v.f()), Some(SAVER_CACHE_MB as f64));
        // Storage Saver OFF = the 2.2.0 stock profile: two weeks, checkpoint-only, unbounded cache.
        saver_z0d_set_legacy_stock(&d).unwrap();
        let j = parse_json(&fs::read_to_string(d.join("data/z0d.json")).unwrap()).unwrap();
        assert_eq!(j.get("p2p_port").and_then(|v| v.f()), Some(9931.0));
        assert_eq!(j.get("note").and_then(|v| v.s()), Some("keep me"));
        assert_eq!(j.get("prune_depth").and_then(|v| v.f()), Some(LEGACY_STOCK_DEPTH as f64));
        assert_eq!(j.get("prune_without_finality").and_then(|v| v.b()), Some(false));
        assert!(j.get("statements_cache_mb").is_none());
        // Legacy stock never touches archive mode.
        fs::write(d.join("data/z0d.json"), r#"{"archive":true,"prune_depth":20160}"#).unwrap();
        saver_z0d_set_legacy_stock(&d).unwrap();
        let j = parse_json(&fs::read_to_string(d.join("data/z0d.json")).unwrap()).unwrap();
        assert_eq!(j.get("archive").and_then(|v| v.b()), Some(true));
        assert_eq!(j.get("prune_depth").and_then(|v| v.f()), Some(20160.0));
        // Invalid JSON is never overwritten.
        fs::write(d.join("data/z0d.json"), "{not json").unwrap();
        assert!(saver_z0d_set_profile(&d, SAVER_DEPTH).is_err());
        assert!(saver_z0d_set_legacy_stock(&d).is_err());
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), "{not json");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn fresh_auto_arms_the_one_day_profile_and_existing_installs_keep_seven_days() {
        // Fresh installation: automatic mode verifies caught-up sync then applies the one-day
        // profile (2,880 blocks + 256 MiB cache) with one graceful restart.
        let d = tdir("auto-one-day");
        fs::write(d.join("run/install.json"), r#"{"fresh":true,"at":1,"version":"test"}"#).unwrap();
        let mut o = obs(10_000);
        o.running_known = true;
        o.running = stock_one_day_running();
        let mut a = SaverAuto::default();
        for i in 0..=6u64 {
            o.now = 10_000 + i * 100;
            o.height = 100 + i;
            a = tick_and_refresh(&d, &mut o);
        }
        assert!(a.verified_at > 0, "verified after 600 s of caught-up observations");
        assert_eq!(a.profile_depth, ONE_DAY_DEPTH);
        assert_eq!(a.attempts, 1, "one graceful restart requested");
        assert_eq!(fs::read_to_string(d.join("run/ctl")).unwrap(), "restart");
        assert!(one_day_config() == o.configured, "one-day profile saved to data/z0d.json: {:?}", o.configured);
        let j1 = parse_json(&fs::read_to_string(d.join("data/z0d.json")).unwrap()).unwrap();
        assert_eq!(j1.get("prune_depth").and_then(|v| v.f()), Some(2_880.0));
        assert_eq!(j1.get("statements_cache_mb").and_then(|v| v.f()), Some(256.0));
        // Before the running node reports the new profile, no second restart within the window.
        let _ = fs::remove_file(d.join("run/ctl"));
        o.now += 60;
        o.height += 1;
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.attempts, 1);
        assert!(!d.join("run/ctl").exists());
        // New z0d start reports the one-day profile: Active, attempts cleared.
        o.now += 30;
        o.running_known = true;
        o.running = one_day_running();
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.attempts, 0);
        assert!(a.error.is_empty());
        assert!(a.activated_at > 0);
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("active"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("active"));
        let _ = fs::remove_dir_all(&d);

        // Existing installation already activated with the seven-day profile under 2.2.0: it
        // stays on 20,160 blocks; the one-day profile is never applied silently.
        let d2 = tdir("keep-seven-day");
        fs::write(d2.join("run/install.json"), r#"{"fresh":true,"at":1,"version":"2.2.0 (29)"}"#).unwrap();
        fs::write(d2.join("data/z0d.json"), r#"{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}"#).unwrap();
        let now = now_unix();
        let a0 = SaverAuto { auto: true, user_on: None, verified_at: now - 1000, activated_at: now - 900, initialized_at: now - 2000, profile_depth: 0, ..Default::default() };
        assert!(saver_auto_save(&d2, &a0));
        let mut o2 = obs(now);
        o2.install_fresh = Some(true);
        o2.running_known = true;
        o2.running = saver_running();
        o2.configured = prune_config(&d2, &[]);
        assert!(prune_is_saver(&o2.configured));
        let a2 = tick_and_refresh(&d2, &mut o2);
        assert_eq!(a2.profile_depth, SAVER_DEPTH, "an already activated installation keeps 20,160 blocks");
        assert_eq!(fs::read_to_string(d2.join("data/z0d.json")).unwrap(), r#"{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}"#);
        let v = saver_view(&a2, &o2, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("active"));
        assert_eq!(v.get("profile").and_then(|p| p.get("prune_depth")).and_then(|x| x.f()), Some(20_160.0));
        let _ = fs::remove_dir_all(&d2);
    }

    #[test]
    fn saver_view_maps_all_five_display_states_and_v3_stock_profiles() {
        let d = tdir("view");
        let mut o = obs(1_000);
        // Fresh install, node not running yet: Waiting for initial sync.
        o.node_running = false;
        o.rpc_ok = false;
        let a = SaverAuto { auto: true, verified_at: 0, initialized_at: 1, ..Default::default() };
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("waiting"));
        assert_eq!(v.get("label").and_then(|x| x.s()), Some("Waiting for initial sync"));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(true));
        // Verified, config saved but the running node still has the stock policy: Activation pending.
        o.node_running = true;
        o.rpc_ok = true;
        o.configured = saver_config();
        o.running_known = true;
        let mut a2 = SaverAuto { auto: true, verified_at: 900, initialized_at: 1, ..Default::default() };
        a2.profile_depth = SAVER_DEPTH;
        let v = saver_view(&a2, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("pending"));
        assert_eq!(v.get("label").and_then(|x| x.s()), Some("Activation pending"));
        // Running node loaded the profile: Active.
        o.running = saver_running();
        let v = saver_view(&a2, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("active"));
        assert_eq!(v.get("label").and_then(|x| x.s()), Some("Active"));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(true));
        // Prune error or an unsupported filesystem: Error.
        let v = saver_view(&a2, &o, "z0d: proof pruning failed: disk error", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("error"));
        assert_eq!(v.get("label").and_then(|x| x.s()), Some("Error"));
        let v = saver_view(&a2, &o, "", Some(false));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("error"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("unsupported"));
        // Existing installation with the preserved 2.2.0 stock profile: Disabled, switch off.
        let mut e = obs(1_000);
        e.install_fresh = Some(false);
        e.running_known = true;
        e.running = legacy_stock_running();
        let a3 = SaverAuto { auto: false, initialized_at: 1, ..Default::default() };
        let v = saver_view(&a3, &e, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("stock-legacy"));
        assert_eq!(v.get("label").and_then(|x| x.s()), Some("Disabled"));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(false));
        // Stock default of z0 3.0.0 (no keys, one day of proofs, unbounded cache): Disabled.
        let mut s = e.clone();
        s.running = RunningPruneConfig { known: true, archive: false, depth: Some(2_880), explicit: false, without_finality: false, checkpoint_only: false, cache_mb: None, cache_failed: false };
        let v = saver_view(&a3, &s, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("stock-one-day"));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(false));
        // Archive mode: Disabled, never reported as the Saver being active.
        let mut ar = e.clone();
        ar.running = RunningPruneConfig { known: true, archive: true, depth: None, explicit: false, without_finality: false, checkpoint_only: false, cache_mb: None, cache_failed: false };
        let v = saver_view(&a3, &ar, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("archive"));
        // Existing installation with a custom pruning config stays intact and reads Active.
        let mut c = e.clone();
        c.running = RunningPruneConfig { known: true, archive: false, depth: Some(40_320), explicit: true, without_finality: false, checkpoint_only: false, cache_mb: Some(512), cache_failed: false };
        c.configured = PruneConfig { depth: Some(40_320), archive: false, explicit: true, without_finality: false, checkpoint_only: false, cache_mb: Some(512) };
        let v = saver_view(&a3, &c, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("active"));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(true));
        // User switched OFF while the node still runs the Saver profile: restart required first.
        let mut off = c.clone();
        off.configured = saver_config();
        let a4 = SaverAuto { auto: true, user_on: Some(false), initialized_at: 1, ..Default::default() };
        let v = saver_view(&a4, &off, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("pending"));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(false));
        // After the restart the node runs the 2.2.0 stock profile: Disabled.
        off.running = legacy_stock_running();
        off.configured = PruneConfig { depth: Some(LEGACY_STOCK_DEPTH), archive: false, explicit: true, without_finality: false, checkpoint_only: true, cache_mb: None };
        let v = saver_view(&a4, &off, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("stock-legacy"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_waits_for_sustained_caught_up_sync_then_requests_one_restart() {
        let d = tdir("verify");
        fs::write(d.join("run/install.json"), r#"{"fresh":true,"at":1,"version":"test"}"#).unwrap();
        let mut o = obs(10_000);
        // Not caught up yet: peers 0, old tip, stalled, missing RPC or height 0 never verify.
        for case in 0..5 {
            let mut x = o.clone();
            match case {
                0 => x.peers_out = Some(0),
                1 => x.tip_age = Some(2_000.0),
                2 => x.stalled = Some(true),
                3 => x.rpc_ok = false,
                _ => x.height = 0,
            }
            for i in 0..8 {
                x.now = 10_000 + i * 100;
                x.height = match case { 2 => x.height, 4 => 0, _ => x.height.max(1) + i };
                let a = tick_and_refresh(&d, &mut x);
                assert_eq!(a.verified_at, 0, "case {case} must not verify");
            }
        }
        assert!(!d.join("data/z0d.json").exists() && !d.join("run/ctl").exists());
        // Stalled height (no block during the window) never verifies.
        let mut st = o.clone();
        for i in 0..10 {
            st.now = 20_000 + i * 100;
            let a = tick_and_refresh(&d, &mut st);
            assert_eq!(a.verified_at, 0);
        }
        // Reset the state for the real verification run.
        let _ = fs::remove_file(d.join("run/saver.auto.json"));
        let mut t = obs(30_000);
        t.running_known = true;
        t.running = stock_one_day_running();
        let mut a = SaverAuto::default();
        for i in 0..=6u64 {
            t.now = 30_000 + i * 100;
            t.height = 100 + i;
            a = tick_and_refresh(&d, &mut t);
            if i < 6 {
                assert_eq!(a.verified_at, 0, "verified too early at step {i}");
            }
        }
        assert!(a.verified_at > 0, "verified after 600 s of caught-up observations");
        assert_eq!(a.attempts, 1, "one graceful restart requested");
        assert_eq!(fs::read_to_string(d.join("run/ctl")).unwrap(), "restart");
        assert!(one_day_config() == t.configured, "one-day profile saved to data/z0d.json");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_defers_restart_during_wallet_ops_and_voting_duties() {
        let d = tdir("defer");
        fs::write(d.join("run/install.json"), r#"{"fresh":true,"at":1,"version":"test"}"#).unwrap();
        let mut o = obs(40_000);
        o.wallet_busy = true;
        o.running_known = true;
        o.running = stock_one_day_running();
        let mut a = SaverAuto::default();
        for i in 0..=6u64 {
            o.now = 40_000 + i * 100;
            o.height = 100 + i;
            a = tick_and_refresh(&d, &mut o);
        }
        assert!(a.verified_at > 0);
        assert!(one_day_config() == o.configured, "profile saved while deferring the restart");
        assert_eq!(a.attempts, 0);
        assert!(!d.join("run/ctl").exists(), "no restart during a wallet operation");
        o.wallet_busy = false;
        o.voter_voting_recent = true;
        o.now += 60;
        o.height += 1;
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.attempts, 0);
        assert!(!d.join("run/ctl").exists(), "no restart during voting duties");
        o.voter_voting_recent = false;
        o.now += 60;
        o.height += 1;
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.attempts, 1);
        assert_eq!(fs::read_to_string(d.join("run/ctl")).unwrap(), "restart");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_restart_loop_guard_stops_after_two_attempts() {
        let d = tdir("loop");
        fs::write(d.join("run/install.json"), r#"{"fresh":true,"at":1,"version":"test"}"#).unwrap();
        let mut o = obs(50_000);
        o.running_known = true;
        o.running = stock_one_day_running();
        // Explicit ON on a caught-up node verifies immediately and requests the first restart.
        let mut a = saver_set_enabled_for_test(&d, true);
        a = tick_and_refresh(&d, &mut o);
        assert!(a.verified_at > 0);
        assert_eq!(a.attempts, 1);
        assert!(saver_config() == o.configured, "explicit ON = the seven-day Storage Saver profile");
        // The node runs with the stock policy forever (startup banner known).
        o.running_known = true;
        o.running = RunningPruneConfig { known: true, archive: false, depth: Some(2_880), explicit: false, without_finality: false, checkpoint_only: false, cache_mb: None, cache_failed: false };
        let _ = fs::remove_file(d.join("run/ctl"));
        // Inside the confirmation window: no new request, no error.
        o.now += 120;
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.attempts, 1);
        assert!(a.error.is_empty());
        assert!(!d.join("run/ctl").exists());
        // After the confirmation window the second (and last) restart is requested.
        o.now += 200;
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.attempts, 2);
        assert_eq!(fs::read_to_string(d.join("run/ctl")).unwrap(), "restart");
        let _ = fs::remove_file(d.join("run/ctl"));
        // Still not applied after the second window: Error, and no further restart loops.
        o.now += 400;
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.attempts, 2);
        assert!(!a.error.is_empty());
        assert!(!d.join("run/ctl").exists(), "no restart loop after the second attempt");
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("error"));
        assert_eq!(v.get("label").and_then(|x| x.s()), Some("Error"));
        // The switch resets the attempt budget so the user can retry deliberately.
        saver_set_enabled_for_test(&d, true);
        o.now += 10;
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.attempts, 1);
        assert!(a.error.is_empty());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_never_overrides_disable_or_existing_custom_config() {
        // User disabled: the auto default never re-enables it and no profile is written.
        let d = tdir("off");
        fs::write(d.join("run/install.json"), r#"{"fresh":true,"at":1,"version":"test"}"#).unwrap();
        let mut o = obs(60_000);
        let mut a = saver_set_enabled_for_test(&d, false);
        for i in 0..20u64 {
            o.now = 60_000 + i * 100;
            o.height = 100 + i;
            a = tick_and_refresh(&d, &mut o);
        }
        assert_eq!(a.verified_at, 0);
        assert!(!d.join("data/z0d.json").exists());
        assert!(!d.join("run/ctl").exists());
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(false));
        let _ = fs::remove_dir_all(&d);
        // Existing custom storage config: auto stands down once and never overwrites it.
        let d2 = tdir("custom");
        fs::write(d2.join("run/install.json"), r#"{"fresh":true,"at":1,"version":"test"}"#).unwrap();
        let custom = r#"{"prune_depth":40320,"prune_without_finality":true,"statements_cache_mb":512}"#;
        fs::write(d2.join("data/z0d.json"), custom).unwrap();
        let mut c = obs(70_000);
        c.configured = prune_config(&d2, &[]);
        c.running_known = true;
        c.running = RunningPruneConfig { known: true, archive: false, depth: Some(40_320), explicit: true, without_finality: false, checkpoint_only: false, cache_mb: Some(512), cache_failed: false };
        let a = tick_and_refresh(&d2, &mut c);
        assert!(!a.auto, "auto stood down for the custom configuration");
        assert_eq!(fs::read_to_string(d2.join("data/z0d.json")).unwrap(), custom);
        assert!(!d2.join("run/ctl").exists());
        let v = saver_view(&a, &c, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("active"));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(true));
        let _ = fs::remove_dir_all(&d2);
    }

    #[test]
    fn saver_off_switch_turns_a_saver_profile_into_the_legacy_stock_profile() {
        let d = tdir("off-switch");
        fs::write(d.join("run/install.json"), r#"{"fresh":false,"at":1,"version":"2.2.0 (29)"}"#).unwrap();
        fs::write(d.join("data/z0d.json"), r#"{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256,"proxy":"127.0.0.1:9050"}"#).unwrap();
        let mut o = obs(80_000);
        o.install_fresh = Some(false);
        o.configured = prune_config(&d, &[]);
        o.running_known = true;
        o.running = saver_running();
        saver_set_enabled_for_test(&d, false);
        // First tick writes the stock profile (never the more aggressive one-day default).
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.attempts, 0, "no restart requested in the tick that changed the config");
        let j = parse_json(&fs::read_to_string(d.join("data/z0d.json")).unwrap()).unwrap();
        assert_eq!(j.get("prune_depth").and_then(|v| v.f()), Some(LEGACY_STOCK_DEPTH as f64));
        assert_eq!(j.get("prune_without_finality").and_then(|v| v.b()), Some(false));
        assert!(j.get("statements_cache_mb").is_none());
        assert_eq!(j.get("proxy").and_then(|v| v.s()), Some("127.0.0.1:9050"), "unrelated settings are kept");
        // Next tick: the running node still has the Saver profile -> one restart is requested.
        o.now += 10;
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.attempts, 1);
        assert_eq!(fs::read_to_string(d.join("run/ctl")).unwrap(), "restart");
        // After the restart the node reports the checkpoint-only stock banner -> Disabled.
        o.now += 30;
        o.running = legacy_stock_running();
        o.running_known = true;
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.attempts, 0);
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("stock-legacy"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn existing_legacy_stock_install_choosing_one_day_profile_gets_2880_with_cache() {
        // State the /api/storage/profile "one-day" choice persists: explicit user ON, profile
        // depth 2,880, already verified. The tick writes the one-day profile and requests one
        // restart; the audit trail is in the persisted SaverAuto (profile_depth = 2,880).
        let d = tdir("one-day-endpoint");
        fs::write(d.join("run/install.json"), r#"{"fresh":false,"at":1,"version":"2.2.0 (29)"}"#).unwrap();
        fs::write(d.join("data/z0d.json"), r#"{"prune_depth":40320,"prune_without_finality":false}"#).unwrap();
        let now = now_unix();
        let a0 = SaverAuto { auto: false, user_on: Some(true), profile_depth: ONE_DAY_DEPTH, verified_at: now, initialized_at: now, ..Default::default() };
        assert!(saver_auto_save(&d, &a0));
        let mut o = obs(now);
        o.install_fresh = Some(false);
        o.configured = prune_config(&d, &[]);
        o.running_known = true;
        o.running = legacy_stock_running();
        let a2 = tick_and_refresh(&d, &mut o);
        assert_eq!(a2.profile_depth, ONE_DAY_DEPTH);
        assert_eq!(a2.attempts, 1, "one restart to apply the one-day profile");
        assert!(one_day_config() == o.configured, "one-day profile written: {:?}", o.configured);
        let j = parse_json(&fs::read_to_string(d.join("data/z0d.json")).unwrap()).unwrap();
        assert_eq!(j.get("prune_depth").and_then(|v| v.f()), Some(2_880.0));
        assert_eq!(j.get("prune_without_finality").and_then(|v| v.b()), Some(true));
        assert_eq!(j.get("statements_cache_mb").and_then(|v| v.f()), Some(256.0));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn f024_hit_install_v1_saver_state_keeps_legacy_stock_until_owner_chooses_profile() {
        // F024 re-assessment (2027-01-01): exact on-disk state of a fresh 3.0.x install that was
        // updated to a later 3.0.x before Storage Saver first wrote data/z0d.json, as first seen
        // by 3.1.0: run/install.json is still fresh:true "3.0.0 (30)", run/saver.auto.json is the
        // 3.0.x v1 record (14 fields; auto:false, user:"auto", profile_depth:0, no fingerprint or
        // claim) and data/z0d.json holds the legacy stock keys written by the 3.0.x migration.
        // 3.1.0 keeps the configuration byte-identical and requests no restart; only the owner's
        // explicit profile choice re-targets it (no automatic override of the existing setting).
        let d = tdir("f024-hit");
        let now = now_unix();
        let t1 = now - 3600;
        let install = r#"{"fresh":true,"at":100,"version":"3.0.0 (30)"}"#;
        let stock = r#"{"prune_depth":40320,"prune_without_finality":false}"#;
        let v1 = format!(r#"{{"v":1,"auto":false,"user":"auto","verify_since":0,"verify_height":0,"verify_last_at":{t1},"verified_at":0,"attempts":0,"attempt_last_at":0,"activated_at":0,"profile_depth":0,"error":null,"error_at":0,"initialized_at":{t1}}}"#);
        fs::write(d.join("run/install.json"), install).unwrap();
        fs::write(d.join("data/z0d.json"), stock).unwrap();
        fs::write(d.join("run/saver.auto.json"), &v1).unwrap();
        let mut o = obs(now);
        o.install_fresh = Some(true);
        o.configured = prune_config(&d, &[]);
        o.running_known = true;
        o.running = legacy_stock_running();
        // Tick 1: nothing changes - same z0d.json bytes, no ctl restart, the v1 saver record is
        // not rewritten, and the view reports Disabled (stock-legacy), not a Saver profile.
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), stock, "the hit install keeps its legacy-stock config");
        assert!(!d.join("run/ctl").exists(), "no restart is requested for an existing legacy-stock config");
        assert_eq!(fs::read_to_string(d.join("run/saver.auto.json")).unwrap(), v1, "the 3.0.x v1 saver record is not rewritten");
        assert!(a.fingerprint.is_empty());
        assert_eq!(a.attempts, 0);
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("stock-legacy"));
        assert_eq!(v.get("custom_policy").and_then(|x| x.b()), Some(true));
        assert_eq!(v.get("saver_managed").and_then(|x| x.b()), Some(true));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(false));
        // A later caught-up tick still leaves it untouched: automatic activation never resumes
        // on its own for a hit install.
        o.now += 1000;
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), stock);
        assert!(!d.join("run/ctl").exists());
        assert_eq!(a.attempts, 0);
        // The owner's explicit one-day choice (what the Storage retention profiles card /
        // POST /api/storage/profile persists: explicit user ON, depth 2,880, verified) is applied
        // on the next tick: one-day profile with the 256 MiB cache, one restart requested.
        let a_on = SaverAuto { auto: a.auto, user_on: Some(true), profile_depth: ONE_DAY_DEPTH, verified_at: o.now, initialized_at: t1, ..Default::default() };
        assert!(saver_auto_save(&d, &a_on));
        let a2 = tick_and_refresh(&d, &mut o);
        assert_eq!(a2.profile_depth, ONE_DAY_DEPTH);
        assert_eq!(a2.attempts, 1, "one restart to apply the chosen one-day profile");
        assert!(one_day_config() == o.configured, "one-day profile written: {:?}", o.configured);
        let j = parse_json(&fs::read_to_string(d.join("data/z0d.json")).unwrap()).unwrap();
        assert_eq!(j.get("prune_depth").and_then(|v| v.f()), Some(2_880.0));
        assert_eq!(j.get("prune_without_finality").and_then(|v| v.b()), Some(true));
        assert_eq!(j.get("statements_cache_mb").and_then(|v| v.f()), Some(256.0));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_stands_down_when_owner_edits_to_archive_after_auto_activation() {
        let d = tdir("standdown-archive-auto");
        let now = now_unix();
        fs::write(d.join("run/install.json"), r#"{"fresh":true,"at":1,"version":"3.0.3 (33)"}"#).unwrap();
        fs::write(d.join("data/z0d.json"), r#"{"archive":true,"p2p_port":9931}"#).unwrap();
        fs::write(
            d.join("run/saver.auto.json"),
            format!(r#"{{"v":2,"auto":true,"user":"auto","verified_at":{},"initialized_at":{},"profile_depth":2880,"fingerprint":"d2880:finality:cache256","claim":null}}"#, now - 100, now - 200),
        )
        .unwrap();
        let before = fs::read_to_string(d.join("data/z0d.json")).unwrap();
        let mut o = obs(now);
        o.configured = prune_config(&d, &[]);
        o.running_known = true;
        // The running node differs from the target profile, so a restart request would be visible.
        o.running = legacy_stock_running();
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), before, "archive config is never rewritten by Storage Saver");
        assert!(!d.join("run/ctl").exists(), "no restart for an owner-managed config");
        assert_eq!(a.attempts, 0);
        assert!(a.error.is_empty());
        assert_eq!(a.fingerprint, "d2880:finality:cache256");
        assert!(a.claim.is_empty());
        let persisted = fs::read_to_string(d.join("run/saver.auto.json")).unwrap();
        assert!(persisted.contains("\"fingerprint\":\"d2880:finality:cache256\"") && persisted.contains("\"claim\":null"), "persisted state keeps the fingerprint and no claim: {persisted}");
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("archive"));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(false));
        assert_eq!(v.get("custom_policy").and_then(|x| x.b()), Some(true));
        let detail = v.get("detail").and_then(|x| x.s()).unwrap_or("");
        assert!(detail.contains("stood down") && detail.contains("archive"), "detail: {detail}");
        // A second tick 600 s later still stands down without writing anything.
        o.now += 600;
        o.height += 20;
        let a2 = tick_and_refresh(&d, &mut o);
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), before);
        assert!(!d.join("run/ctl").exists());
        assert_eq!(a2.attempts, 0);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_stands_down_when_owner_edits_to_custom_depth_after_explicit_on() {
        let d = tdir("standdown-custom-on");
        let now = now_unix();
        fs::write(d.join("data/z0d.json"), r#"{"prune_depth":10080,"prune_without_finality":true,"statements_cache_mb":256,"proxy":"127.0.0.1:9050"}"#).unwrap();
        fs::write(
            d.join("run/saver.auto.json"),
            format!(r#"{{"v":2,"auto":false,"user":"on","verified_at":{},"initialized_at":{},"profile_depth":20160,"fingerprint":"d20160:finality:cache256"}}"#, now - 50, now - 100),
        )
        .unwrap();
        let before = fs::read_to_string(d.join("data/z0d.json")).unwrap();
        let mut o = obs(now);
        o.install_fresh = Some(false);
        o.configured = prune_config(&d, &[]);
        o.running_known = true;
        // The running node differs from the target profile (legacy stock), so a restart request would be visible.
        o.running = legacy_stock_running();
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), before, "hand-edited custom depth is kept");
        assert!(!d.join("run/ctl").exists());
        assert_eq!(a.attempts, 0);
        assert!(a.error.is_empty());
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("custom"));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(false));
        let detail = v.get("detail").and_then(|x| x.s()).unwrap_or("");
        assert!(detail.contains("not overwritten") && detail.contains("no restart is requested"), "detail: {detail}");
        // Variant: the node was restarted by hand and now runs the custom policy.
        o.running = RunningPruneConfig { known: true, archive: false, depth: Some(10_080), explicit: true, without_finality: true, checkpoint_only: false, cache_mb: Some(SAVER_CACHE_MB), cache_failed: false };
        let a2 = tick_and_refresh(&d, &mut o);
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), before);
        assert!(!d.join("run/ctl").exists());
        assert!(a2.error.is_empty());
        let v2 = saver_view(&a2, &o, "", Some(true));
        assert_eq!(v2.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v2.get("sub").and_then(|x| x.s()), Some("custom"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_stands_down_without_restarting_when_off_and_owner_edits_config() {
        let now = now_unix();
        // (A) OFF state, legacy-stock fingerprint, owner sets archive:true; node runs legacy stock.
        let d = tdir("standdown-off-archive");
        fs::write(d.join("data/z0d.json"), r#"{"archive":true}"#).unwrap();
        fs::write(
            d.join("run/saver.auto.json"),
            format!(r#"{{"v":2,"auto":false,"user":"off","initialized_at":{},"fingerprint":"d40320:checkpoint:nocache","error":"stale error","error_at":{},"claim":"archive"}}"#, now - 100, now - 90),
        )
        .unwrap();
        let before = fs::read_to_string(d.join("data/z0d.json")).unwrap();
        let mut o = obs(now);
        o.install_fresh = Some(false);
        o.configured = prune_config(&d, &[]);
        o.running_known = true;
        o.running = legacy_stock_running();
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), before);
        assert!(!d.join("run/ctl").exists());
        assert_eq!(a.attempts, 0);
        assert!(a.error.is_empty(), "stale error cleared on stand-down");
        assert!(a.claim.is_empty(), "a stale mismatched claim is cleared on stand-down");
        let persisted = fs::read_to_string(d.join("run/saver.auto.json")).unwrap();
        assert!(persisted.contains("\"claim\":null"), "persisted state has no claim: {persisted}");
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("archive"));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(false));
        let _ = fs::remove_dir_all(&d);
        // (B) OFF state, seven-day fingerprint, owner edits to custom 10080; node still runs seven-day.
        let d2 = tdir("standdown-off-custom");
        fs::write(d2.join("data/z0d.json"), r#"{"prune_depth":10080,"prune_without_finality":true,"statements_cache_mb":256}"#).unwrap();
        fs::write(d2.join("run/saver.auto.json"), format!(r#"{{"v":2,"auto":false,"user":"off","initialized_at":{},"fingerprint":"d20160:finality:cache256"}}"#, now - 100)).unwrap();
        let before2 = fs::read_to_string(d2.join("data/z0d.json")).unwrap();
        let mut o2 = obs(now);
        o2.install_fresh = Some(false);
        o2.configured = prune_config(&d2, &[]);
        o2.running_known = true;
        o2.running = saver_running();
        let a2 = tick_and_refresh(&d2, &mut o2);
        assert_eq!(fs::read_to_string(d2.join("data/z0d.json")).unwrap(), before2);
        assert!(!d2.join("run/ctl").exists());
        assert_eq!(a2.attempts, 0);
        let v2 = saver_view(&a2, &o2, "", Some(true));
        assert_eq!(v2.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v2.get("sub").and_then(|x| x.s()), Some("custom"));
        assert_eq!(v2.get("switch_on").and_then(|x| x.b()), Some(false));
        let _ = fs::remove_dir_all(&d2);
    }

    #[test]
    fn saver_view_reports_disabled_custom_for_off_on_custom_policy() {
        let now = now_unix();
        let a = SaverAuto { user_on: Some(false), initialized_at: 1, ..Default::default() };
        let custom_running = RunningPruneConfig { known: true, archive: false, depth: Some(40_320), explicit: true, without_finality: false, checkpoint_only: false, cache_mb: Some(512), cache_failed: false };
        let mut o = obs(now);
        o.install_fresh = Some(false);
        o.running_known = true;
        o.running = custom_running.clone();
        o.configured = PruneConfig { depth: Some(40_320), archive: false, explicit: true, without_finality: false, checkpoint_only: false, cache_mb: Some(512) };
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("custom"));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(false));
        let d = v.get("detail").and_then(|x| x.s()).unwrap_or("");
        assert!(d.contains("kept unchanged") && d.contains("no restart is requested"), "detail: {d}");
        // Second custom variant: 10,080 no cache, running and configured.
        o.running = RunningPruneConfig { known: true, archive: false, depth: Some(10_080), explicit: true, without_finality: true, checkpoint_only: false, cache_mb: None, cache_failed: false };
        o.configured = PruneConfig { depth: Some(10_080), archive: false, explicit: true, without_finality: true, checkpoint_only: false, cache_mb: None };
        let v2 = saver_view(&a, &o, "", Some(true));
        assert_eq!(v2.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v2.get("sub").and_then(|x| x.s()), Some("custom"));
        // The existing off-on-saver-profile case still reports pending (restart needed).
        let mut o3 = obs(now);
        o3.configured = saver_config();
        o3.running_known = true;
        o3.running = custom_running;
        let v3 = saver_view(&a, &o3, "", Some(true));
        assert_eq!(v3.get("state").and_then(|x| x.s()), Some("pending"));
        // Tick coverage (TEST 4 POST): OFF on a custom configuration never writes or restarts.
        let d = tdir("off-custom-tick");
        let now2 = now_unix();
        fs::write(d.join("data/z0d.json"), r#"{"prune_depth":40320,"prune_without_finality":true,"statements_cache_mb":512,"note":"keep"}"#).unwrap();
        fs::write(d.join("run/saver.auto.json"), format!(r#"{{"v":2,"auto":false,"user":"off","initialized_at":{},"fingerprint":"d40320:checkpoint:nocache"}}"#, now2 - 50)).unwrap();
        let before = fs::read_to_string(d.join("data/z0d.json")).unwrap();
        let mut t = obs(now2);
        t.install_fresh = Some(false);
        t.configured = prune_config(&d, &[]);
        t.running_known = true;
        t.running = RunningPruneConfig { known: true, archive: false, depth: Some(40_320), explicit: true, without_finality: true, checkpoint_only: false, cache_mb: Some(512), cache_failed: false };
        for _ in 0..2 {
            let ta = tick_and_refresh(&d, &mut t);
            assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), before, "OFF on a custom policy never rewrites data/z0d.json");
            assert!(!d.join("run/ctl").exists(), "OFF on a custom policy never requests a restart");
            assert_eq!(ta.attempts, 0);
            assert!(ta.error.is_empty());
            let tv = saver_view(&ta, &t, "", Some(true));
            assert_eq!(tv.get("state").and_then(|x| x.s()), Some("disabled"));
            assert_eq!(tv.get("sub").and_then(|x| x.s()), Some("custom"));
            assert_eq!(tv.get("custom_policy").and_then(|x| x.b()), Some(true));
            t.now += 300;
            t.height += 10;
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_adopts_legacy_state_without_fingerprint_for_its_own_profile_and_stands_down_otherwise() {
        let now = now_unix();
        // (A) Legacy v1 state with the seven-day profile configured and running: adopted, not rewritten.
        let d = tdir("adopt-legacy");
        // Non-canonical formatting and an unrelated key: adoption must not rewrite the file.
        let seven = r#"{ "note": "keep me", "statements_cache_mb": 256, "prune_without_finality": true, "prune_depth": 20160, "p2p_port": 9931 }"#;
        fs::write(d.join("data/z0d.json"), seven).unwrap();
        fs::write(d.join("run/saver.auto.json"), format!(r#"{{"v":1,"auto":true,"user":"auto","verified_at":{},"activated_at":{},"initialized_at":{},"profile_depth":0}}"#, now - 500, now - 400, now - 600)).unwrap();
        let mut o = obs(now);
        o.configured = prune_config(&d, &[]);
        o.running_known = true;
        o.running = saver_running();
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), seven, "adopted without rewriting");
        assert!(!d.join("run/ctl").exists());
        assert_eq!(a.attempts, 0);
        assert_eq!(a.fingerprint, "d20160:finality:cache256");
        let persisted = fs::read_to_string(d.join("run/saver.auto.json")).unwrap();
        assert!(persisted.contains("\"fingerprint\":\"d20160:finality:cache256\""), "persisted: {persisted}");
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("active"));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(true));
        let _ = fs::remove_dir_all(&d);
        // (B1) Legacy verified state, configured archive:true: stands down, nothing written.
        let d2 = tdir("legacy-archive");
        fs::write(d2.join("data/z0d.json"), r#"{"archive":true}"#).unwrap();
        fs::write(d2.join("run/saver.auto.json"), format!(r#"{{"v":1,"auto":true,"user":"on","verified_at":{},"initialized_at":{},"profile_depth":20160}}"#, now - 500, now - 600)).unwrap();
        let mut o2 = obs(now);
        o2.configured = prune_config(&d2, &[]);
        o2.running_known = true;
        o2.running = RunningPruneConfig { known: true, archive: true, depth: None, explicit: false, without_finality: false, checkpoint_only: false, cache_mb: None, cache_failed: false };
        let a2 = tick_and_refresh(&d2, &mut o2);
        assert_eq!(fs::read_to_string(d2.join("data/z0d.json")).unwrap(), r#"{"archive":true}"#);
        assert!(!d2.join("run/ctl").exists());
        assert_eq!(a2.attempts, 0);
        assert!(a2.fingerprint.is_empty());
        assert!(a2.claim.is_empty());
        let v2 = saver_view(&a2, &o2, "", Some(true));
        assert_eq!(v2.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v2.get("sub").and_then(|x| x.s()), Some("archive"));
        assert_eq!(v2.get("custom_policy").and_then(|x| x.b()), Some(true));
        let _ = fs::remove_dir_all(&d2);
        // (B2) Legacy verified state with custom 10080: stands down as custom.
        let d3 = tdir("legacy-custom");
        fs::write(d3.join("data/z0d.json"), r#"{"prune_depth":10080,"prune_without_finality":true}"#).unwrap();
        fs::write(d3.join("run/saver.auto.json"), format!(r#"{{"v":1,"auto":true,"user":"auto","verified_at":{},"initialized_at":{},"profile_depth":20160}}"#, now - 500, now - 600)).unwrap();
        let mut o3 = obs(now);
        o3.configured = prune_config(&d3, &[]);
        o3.running_known = true;
        o3.running = RunningPruneConfig { known: true, archive: false, depth: Some(10_080), explicit: true, without_finality: true, checkpoint_only: false, cache_mb: None, cache_failed: false };
        let a3 = tick_and_refresh(&d3, &mut o3);
        assert_eq!(fs::read_to_string(d3.join("data/z0d.json")).unwrap(), r#"{"prune_depth":10080,"prune_without_finality":true}"#);
        assert!(!d3.join("run/ctl").exists());
        assert!(a3.fingerprint.is_empty());
        let v3 = saver_view(&a3, &o3, "", Some(true));
        assert_eq!(v3.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v3.get("sub").and_then(|x| x.s()), Some("custom"));
        let _ = fs::remove_dir_all(&d3);
        // (C) Legacy state with configured 2.2.0 stock: stands down under user auto (two-week
        // retention preserved), is adopted and re-targeted only on explicit ON.
        let d4 = tdir("legacy-stock-auto");
        let stock = r#"{"prune_depth":40320,"prune_without_finality":false}"#;
        fs::write(d4.join("data/z0d.json"), stock).unwrap();
        fs::write(d4.join("run/saver.auto.json"), format!(r#"{{"v":1,"auto":true,"user":"auto","verified_at":{},"initialized_at":{},"profile_depth":0}}"#, now - 500, now - 600)).unwrap();
        let mut o4 = obs(now);
        o4.configured = prune_config(&d4, &[]);
        o4.running_known = true;
        o4.running = legacy_stock_running();
        let a4 = tick_and_refresh(&d4, &mut o4);
        assert_eq!(fs::read_to_string(d4.join("data/z0d.json")).unwrap(), stock, "2.2.0 stock retention preserved");
        assert!(!d4.join("run/ctl").exists());
        let v4 = saver_view(&a4, &o4, "", Some(true));
        assert_eq!(v4.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v4.get("sub").and_then(|x| x.s()), Some("custom"));
        assert_eq!(v4.get("custom_policy").and_then(|x| x.b()), Some(true), "legacy stock under auto is an owner-managed stand-down");
        assert_eq!(v4.get("saver_managed").and_then(|x| x.b()), Some(true), "the configuration is still a Storage Saver profile shape");
        let d4txt = v4.get("detail").and_then(|x| x.s()).unwrap_or("");
        assert!(d4txt.contains("stock retention") && d4txt.contains("not overwritten") && d4txt.contains("no restart is requested"), "detail: {d4txt}");
        let _ = fs::remove_dir_all(&d4);
        // Explicit ON on the same legacy stock: becomes adoptable and is re-targeted.
        let d5 = tdir("legacy-stock-on");
        fs::write(d5.join("data/z0d.json"), stock).unwrap();
        fs::write(d5.join("run/saver.auto.json"), format!(r#"{{"v":1,"auto":false,"user":"on","verified_at":{},"initialized_at":{},"profile_depth":20160}}"#, now - 500, now - 600)).unwrap();
        let mut o5 = obs(now);
        o5.install_fresh = Some(false);
        o5.configured = prune_config(&d5, &[]);
        o5.running_known = true;
        o5.running = legacy_stock_running();
        let a5 = tick_and_refresh(&d5, &mut o5);
        assert_eq!(a5.fingerprint, "d20160:finality:cache256");
        let j5 = parse_json(&fs::read_to_string(d5.join("data/z0d.json")).unwrap()).unwrap();
        assert_eq!(j5.get("prune_depth").and_then(|v| v.f()), Some(SAVER_DEPTH as f64));
        assert_eq!(j5.get("statements_cache_mb").and_then(|v| v.f()), Some(SAVER_CACHE_MB as f64));
        assert_eq!(a5.attempts, 1, "one graceful restart applies the profile");
        let _ = fs::remove_dir_all(&d5);
    }

    #[test]
    fn saver_tick_pauses_restarts_during_first_replay_and_resumes_after() {
        let d = tdir("replay-pause");
        let now = now_unix();
        let seven = r#"{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}"#;
        fs::write(d.join("data/z0d.json"), seven).unwrap();
        fs::write(d.join("run/saver.auto.json"), format!(r#"{{"v":2,"auto":false,"user":"on","verified_at":{},"activated_at":{},"initialized_at":{},"profile_depth":20160,"fingerprint":"d20160:finality:cache256"}}"#, now - 500, now - 400, now - 600)).unwrap();
        let mut o = obs(now);
        o.configured = prune_config(&d, &[]);
        o.running_known = false; // z0d replaying after the update: no startup banner yet
        o.running = RunningPruneConfig::default();
        o.replay_active = true;
        for i in 0..4u64 {
            o.now = now + i * 200; // beyond the 300 s confirmation window too
            o.height += 1;
            let a = tick_and_refresh(&d, &mut o);
            assert_eq!(a.attempts, 0, "no restart while the node replays");
            assert!(a.error.is_empty());
            assert!(!d.join("run/ctl").exists(), "no ctl during replay");
        }
        let a_now = tick_and_refresh(&d, &mut o);
        let v = saver_view(&a_now, &o, "", Some(true));
        let detail = v.get("detail").and_then(|x| x.s()).unwrap_or("");
        assert!(detail.contains("replay"), "pending detail mentions the replay: {detail}");
        // Replay finished and the startup banner is current: the next tick requests one
        // graceful restart as before.
        o.replay_active = false;
        o.running_known = true;
        o.running = stock_one_day_running();
        o.now += 60;
        let a2 = tick_and_refresh(&d, &mut o);
        assert_eq!(a2.attempts, 1);
        assert_eq!(fs::read_to_string(d.join("run/ctl")).unwrap(), "restart");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_explicit_choice_claims_owner_edited_config_once_and_then_protects_later_edits() {
        let d = tdir("claim-once");
        let now = now_unix();
        fs::write(d.join("data/z0d.json"), r#"{"archive":true,"p2p_port":9931}"#).unwrap();
        let mut a = SaverAuto { auto: false, user_on: None, initialized_at: now - 10, fingerprint: "d2880:finality:cache256".into(), ..Default::default() };
        saver_record_claim(&d, &mut a);
        assert_eq!(a.claim, "archive", "owner archive config is claimable");
        // With a recorded fingerprint, any other storage config is an owner edit and claimable.
        fs::write(d.join("data/z0d.json"), r#"{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}"#).unwrap();
        saver_record_claim(&d, &mut a);
        assert_eq!(a.claim, "d20160:finality:cache256", "hand-written seven-day profile differs from the recorded fingerprint");
        fs::write(d.join("data/z0d.json"), r#"{"prune_depth":40320,"prune_without_finality":false}"#).unwrap();
        saver_record_claim(&d, &mut a);
        assert_eq!(a.claim, "d40320:checkpoint:nocache", "legacy stock differs from the recorded fingerprint");
        // A custom-depth configuration is claimable as an owner edit, with or without a fingerprint.
        fs::write(d.join("data/z0d.json"), r#"{"prune_depth":10080,"prune_without_finality":true}"#).unwrap();
        saver_record_claim(&d, &mut a);
        assert_eq!(a.claim, "d10080:finality:nocache", "custom depth 10,080 differs from the recorded fingerprint");
        let mut a_nofp = SaverAuto::default();
        saver_record_claim(&d, &mut a_nofp);
        assert_eq!(a_nofp.claim, "d10080:finality:nocache", "custom depth 10,080 without a fingerprint is the owner's");
        fs::write(d.join("data/z0d.json"), r#"{"prune_depth":10080,"prune_without_finality":true,"statements_cache_mb":256}"#).unwrap();
        saver_record_claim(&d, &mut a_nofp);
        assert_eq!(a_nofp.claim, "d10080:finality:cache256", "custom depth 10,080 with the 256 MiB cache");
        a.claim.clear();
        // No recorded fingerprint: saver profiles and stock default need no claim; legacy stock is
        // re-targetable only on explicit ON (user_on Some(true)).
        a.fingerprint.clear();
        fs::write(d.join("data/z0d.json"), r#"{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}"#).unwrap();
        saver_record_claim(&d, &mut a);
        assert_eq!(a.claim, "", "saver-owned profile needs no claim");
        fs::write(d.join("data/z0d.json"), r#"{ "p2p_port": 9931 }"#).unwrap();
        saver_record_claim(&d, &mut a);
        assert_eq!(a.claim, "", "stock default needs no claim");
        fs::write(d.join("data/z0d.json"), r#"{"prune_depth":40320,"prune_without_finality":false}"#).unwrap();
        saver_record_claim(&d, &mut a);
        assert_eq!(a.claim, "d40320:checkpoint:nocache", "legacy stock under auto is owner-managed");
        a.user_on = Some(true);
        saver_record_claim(&d, &mut a);
        assert_eq!(a.claim, "", "legacy stock on explicit ON is re-targetable");
        a.fingerprint = "d2880:finality:cache256".into();
        a.user_on = None;
        // Explicit ON over an owner-edited archive config replaces it once and consumes the claim.
        fs::write(d.join("data/z0d.json"), r#"{"archive":true,"p2p_port":9931}"#).unwrap();
        fs::write(d.join("run/saver.auto.json"), format!(r#"{{"v":2,"auto":false,"user":"on","verified_at":{},"initialized_at":{},"profile_depth":20160,"fingerprint":"d2880:finality:cache256"}}"#, now - 50, now - 100)).unwrap();
        let mut all = saver_auto_load(&d).unwrap();
        saver_record_claim(&d, &mut all);
        all.user_on = Some(true);
        all.profile_depth = SAVER_DEPTH;
        all.verified_at = now - 50;
        saver_auto_save(&d, &all);
        let mut o = obs(now);
        o.install_fresh = Some(false);
        o.configured = prune_config(&d, &[]);
        o.running_known = true;
        o.running = one_day_running();
        let a2 = tick_and_refresh(&d, &mut o);
        assert_eq!(a2.fingerprint, "d20160:finality:cache256");
        assert!(a2.claim.is_empty(), "claim consumed by the write");
        let j = parse_json(&fs::read_to_string(d.join("data/z0d.json")).unwrap()).unwrap();
        assert!(j.get("archive").is_none(), "explicit ON replaced the claimed archive config");
        assert_eq!(j.get("prune_depth").and_then(|v| v.f()), Some(SAVER_DEPTH as f64));
        assert_eq!(j.get("p2p_port").and_then(|v| v.f()), Some(9931.0), "unrelated keys kept");
        // A later hand edit back to archive is protected: stand down, no second rewrite, no restart.
        let _ = fs::remove_file(d.join("run/ctl"));
        fs::write(d.join("data/z0d.json"), r#"{"archive":true,"p2p_port":9931}"#).unwrap();
        o.configured = prune_config(&d, &[]);
        o.now += 10;
        let a3 = tick_and_refresh(&d, &mut o);
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), r#"{"archive":true,"p2p_port":9931}"#);
        assert!(!d.join("run/ctl").exists());
        assert_eq!(a3.attempts, 0);
        let v = saver_view(&a3, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("archive"));
        let _ = fs::remove_dir_all(&d);
        // Explicit ON over a claimed custom 10,080 configuration replaces it once and keeps
        // unrelated keys; a later hand edit back to the custom depth is protected again.
        let d3 = tdir("claim-custom");
        let now3 = now_unix();
        let custom3 = r#"{"prune_depth":10080,"prune_without_finality":true,"statements_cache_mb":256,"note":"keep"}"#;
        fs::write(d3.join("data/z0d.json"), custom3).unwrap();
        fs::write(
            d3.join("run/saver.auto.json"),
            format!(r#"{{"v":2,"auto":false,"user":"on","verified_at":{},"initialized_at":{},"profile_depth":20160,"fingerprint":"d2880:finality:cache256","claim":"d10080:finality:cache256"}}"#, now3 - 10, now3 - 20),
        )
        .unwrap();
        let mut t = obs(now3);
        t.install_fresh = Some(false);
        t.configured = prune_config(&d3, &[]);
        t.running_known = true;
        t.running = legacy_stock_running();
        let ta = tick_and_refresh(&d3, &mut t);
        assert_eq!(ta.fingerprint, "d20160:finality:cache256");
        assert!(ta.claim.is_empty(), "the claim is consumed by the confirmed replacement");
        let j3 = parse_json(&fs::read_to_string(d3.join("data/z0d.json")).unwrap()).unwrap();
        assert_eq!(j3.get("prune_depth").and_then(|v| v.f()), Some(SAVER_DEPTH as f64));
        assert_eq!(j3.get("statements_cache_mb").and_then(|v| v.f()), Some(SAVER_CACHE_MB as f64));
        assert_eq!(j3.get("note").and_then(|v| v.s()), Some("keep"), "unrelated keys kept");
        assert_eq!(ta.attempts, 1, "one graceful restart applies the replaced profile");
        let _ = fs::remove_file(d3.join("run/ctl"));
        fs::write(d3.join("data/z0d.json"), custom3).unwrap();
        t.configured = prune_config(&d3, &[]);
        t.now += 30;
        let tb = tick_and_refresh(&d3, &mut t);
        assert_eq!(fs::read_to_string(d3.join("data/z0d.json")).unwrap(), custom3, "the later hand edit is protected again");
        assert!(!d3.join("run/ctl").exists());
        assert_eq!(tb.attempts, 0);
        let _ = fs::remove_dir_all(&d3);
    }

    #[test]
    fn saver_fingerprint_and_owner_classification_cover_profiles_stock_custom_archive() {
        let a_empty = SaverAuto::default();
        assert_eq!(storage_fingerprint(&PruneConfig::default()), "d2880:finality:nocache");
        assert_eq!(storage_fingerprint(&one_day_config()), "d2880:finality:cache256");
        assert_eq!(storage_fingerprint(&saver_config()), "d20160:finality:cache256");
        let legacy = PruneConfig { depth: Some(LEGACY_STOCK_DEPTH), archive: false, explicit: true, without_finality: false, checkpoint_only: true, cache_mb: None };
        assert_eq!(storage_fingerprint(&legacy), "d40320:checkpoint:nocache");
        let archive = PruneConfig { archive: true, ..Default::default() };
        assert_eq!(storage_fingerprint(&archive), "archive");
        let archive_cache = PruneConfig { archive: true, cache_mb: Some(SAVER_CACHE_MB), ..Default::default() };
        assert_eq!(storage_fingerprint(&archive_cache), "archive:cache256");
        let custom = PruneConfig { depth: Some(10_080), archive: false, explicit: true, without_finality: true, checkpoint_only: false, cache_mb: None };
        assert_eq!(storage_fingerprint(&custom), "d10080:finality:nocache");
        assert_eq!(saver_config_owner(&a_empty, &PruneConfig::default()), SaverConfigOwner::StockDefault);
        assert_eq!(saver_config_owner(&a_empty, &one_day_config()), SaverConfigOwner::Saver);
        assert_eq!(saver_config_owner(&a_empty, &saver_config()), SaverConfigOwner::Saver);
        assert_eq!(saver_config_owner(&a_empty, &archive), SaverConfigOwner::Owner);
        assert_eq!(saver_config_owner(&a_empty, &custom), SaverConfigOwner::Owner);
        assert_eq!(saver_config_owner(&a_empty, &legacy), SaverConfigOwner::Owner, "legacy stock under auto is the owner's");
        let a_on = SaverAuto { user_on: Some(true), ..Default::default() };
        assert_eq!(saver_config_owner(&a_on, &legacy), SaverConfigOwner::Saver, "explicit ON may re-target legacy stock");
        let a_fp = SaverAuto { fingerprint: "d2880:finality:cache256".into(), ..Default::default() };
        assert_eq!(saver_config_owner(&a_fp, &saver_config()), SaverConfigOwner::Owner, "another saver profile than the recorded one is an owner edit");
        assert_eq!(saver_config_owner(&a_fp, &PruneConfig::default()), SaverConfigOwner::Owner, "fingerprint set + stock default is an owner edit");
        assert_eq!(saver_config_owner(&a_fp, &one_day_config()), SaverConfigOwner::Saver);
        // A 2.2.0-style file without an explicit prune_depth resolves to the legacy stock rule.
        let depthless = PruneConfig { depth: None, archive: false, explicit: false, without_finality: false, checkpoint_only: true, cache_mb: None };
        assert_eq!(storage_fingerprint(&depthless), "d40320:checkpoint:nocache");
        assert!(config_is_legacy_stock(&depthless), "prune_without_finality:false without a depth is legacy stock");
        // OFF management classification (saver_off_managed / saver_off_custom).
        let a_off = SaverAuto { user_on: Some(false), ..Default::default() };
        assert!(saver_off_managed(&a_off, &saver_config()));
        assert!(saver_off_managed(&a_off, &one_day_config()));
        assert!(saver_off_managed(&a_off, &legacy));
        assert!(!saver_off_managed(&a_off, &PruneConfig::default()), "the keyless stock default is not written by OFF");
        assert!(!saver_off_managed(&a_off, &archive));
        assert!(!saver_off_managed(&a_off, &custom));
        assert!(!saver_off_custom(&a_off, &PruneConfig::default()), "the keyless stock default is not a custom policy");
        assert!(saver_off_custom(&a_off, &custom));
        assert!(saver_off_custom(&a_off, &archive));
        let a_fp40320 = SaverAuto { user_on: Some(false), fingerprint: "d40320:checkpoint:nocache".into(), ..Default::default() };
        assert!(saver_off_managed(&a_fp40320, &legacy));
        assert!(!saver_off_managed(&a_fp40320, &saver_config()), "a hand edit away from the recorded fingerprint is the owner's under OFF");
        assert!(saver_off_custom(&a_fp40320, &saver_config()));
        let a_fp20160 = SaverAuto { user_on: Some(true), fingerprint: "d20160:finality:cache256".into(), ..Default::default() };
        assert!(saver_off_managed(&a_fp20160, &saver_config()), "a matching fingerprint is managed");
        // View ownership fields: a fingerprint-mismatched saver profile and legacy stock under an
        // automatic state are stand-downs with custom_policy true and saver_managed true.
        let mut o9 = obs(1_000);
        o9.configured = one_day_config();
        o9.running_known = true;
        o9.running = saver_running();
        let a_hs = SaverAuto { auto: false, user_on: Some(true), verified_at: 900, profile_depth: SAVER_DEPTH, fingerprint: "d20160:finality:cache256".into(), ..Default::default() };
        let v9 = saver_view(&a_hs, &o9, "", Some(true));
        assert_eq!(v9.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v9.get("sub").and_then(|x| x.s()), Some("custom"));
        assert_eq!(v9.get("custom_policy").and_then(|x| x.b()), Some(true));
        assert_eq!(v9.get("saver_managed").and_then(|x| x.b()), Some(true));
        let d9 = v9.get("detail").and_then(|x| x.s()).unwrap_or("");
        assert!(d9.contains("not the profile Storage Saver last wrote") && d9.contains("no restart is requested"), "detail: {d9}");
        let mut o10 = obs(1_000);
        o10.install_fresh = Some(false);
        o10.configured = legacy.clone();
        o10.running_known = true;
        o10.running = legacy_stock_running();
        let a_auto = SaverAuto { auto: true, verified_at: 900, initialized_at: 1, ..Default::default() };
        let v10 = saver_view(&a_auto, &o10, "", Some(true));
        assert_eq!(v10.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v10.get("sub").and_then(|x| x.s()), Some("custom"));
        assert_eq!(v10.get("custom_policy").and_then(|x| x.b()), Some(true));
        assert_eq!(v10.get("saver_managed").and_then(|x| x.b()), Some(true));
        let d10 = v10.get("detail").and_then(|x| x.s()).unwrap_or("");
        assert!(d10.contains("stock retention") && d10.contains("not overwritten"), "detail: {d10}");
        // Unrelated keys/formatting do not change the fingerprint.
        let d = tdir("fp-format");
        fs::write(d.join("data/z0d.json"), r#"{ "note": "x", "prune_depth": 2880, "prune_without_finality": true, "statements_cache_mb": 256, "p2p_port": 9931 }"#).unwrap();
        assert_eq!(storage_fingerprint(&prune_config(&d, &[])), storage_fingerprint(&one_day_config()));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_reports_corrupt_z0d_json_as_error_without_rewriting() {
        let d = tdir("corrupt-z0d");
        let now = now_unix();
        fs::write(d.join("data/z0d.json"), "{not json").unwrap();
        fs::write(d.join("run/saver.auto.json"), format!(r#"{{"v":2,"auto":false,"user":"on","verified_at":{},"initialized_at":{},"profile_depth":20160,"fingerprint":"d20160:finality:cache256"}}"#, now - 50, now - 100)).unwrap();
        let mut o = obs(now);
        o.install_fresh = Some(false);
        o.configured = prune_config(&d, &[]);
        o.running_known = true;
        o.running = legacy_stock_running();
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), "{not json", "a corrupt file is never rewritten");
        assert!(!d.join("run/ctl").exists(), "no restart for a corrupt file");
        assert_eq!(a.attempts, 0);
        assert_eq!(a.error, "data/z0d.json is not valid JSON");
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("error"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("error"));
        assert_eq!(v.get("detail").and_then(|x| x.s()), Some("data/z0d.json is not valid JSON"));
        // A second tick keeps reporting the error (the stand-down never clears it).
        o.now += 200;
        let a2 = tick_and_refresh(&d, &mut o);
        assert_eq!(a2.error, "data/z0d.json is not valid JSON");
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), "{not json");
        assert!(!d.join("run/ctl").exists());
        // OFF behaves the same way.
        let d2 = tdir("corrupt-z0d-off");
        fs::write(d2.join("data/z0d.json"), "{not json").unwrap();
        fs::write(d2.join("run/saver.auto.json"), format!(r#"{{"v":2,"auto":false,"user":"off","initialized_at":{},"fingerprint":"d40320:checkpoint:nocache"}}"#, now - 100)).unwrap();
        let mut o2 = obs(now);
        o2.install_fresh = Some(false);
        o2.configured = prune_config(&d2, &[]);
        o2.running_known = true;
        o2.running = legacy_stock_running();
        let b = tick_and_refresh(&d2, &mut o2);
        assert_eq!(fs::read_to_string(d2.join("data/z0d.json")).unwrap(), "{not json");
        assert!(!d2.join("run/ctl").exists());
        let v2 = saver_view(&b, &o2, "", Some(true));
        assert_eq!(v2.get("state").and_then(|x| x.s()), Some("error"));
        assert_eq!(v2.get("detail").and_then(|x| x.s()), Some("data/z0d.json is not valid JSON"));
        let _ = fs::remove_dir_all(&d2);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_claim_recorded_from_file_still_applies_once_when_cli_flags_override_the_policy() {
        let d = tdir("claim-cli");
        let now = now_unix();
        // File: archive:true (the claimed content). The configured policy as merged from
        // command-line prune flags is the 2.2.0 legacy stock — it differs from the file.
        fs::write(d.join("data/z0d.json"), r#"{"archive":true,"p2p_port":9931}"#).unwrap();
        fs::write(
            d.join("run/saver.auto.json"),
            format!(r#"{{"v":2,"auto":false,"user":"on","verified_at":{},"initialized_at":{},"profile_depth":20160,"fingerprint":"d2880:finality:cache256","claim":"archive"}}"#, now - 10, now - 20),
        )
        .unwrap();
        let cli_legacy = PruneConfig { depth: Some(LEGACY_STOCK_DEPTH), archive: false, explicit: true, without_finality: false, checkpoint_only: true, cache_mb: None };
        let mut o = obs(now);
        o.install_fresh = Some(false);
        o.configured = cli_legacy.clone();
        o.running_known = true;
        o.running = legacy_stock_running();
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.fingerprint, "d20160:finality:cache256", "the claimed file was replaced with the confirmed target profile");
        assert!(a.claim.is_empty(), "the one-shot claim is consumed");
        let j = parse_json(&fs::read_to_string(d.join("data/z0d.json")).unwrap()).unwrap();
        assert!(j.get("archive").is_none(), "the explicitly confirmed choice replaced archive mode");
        assert_eq!(j.get("prune_depth").and_then(|v| v.f()), Some(SAVER_DEPTH as f64));
        assert_eq!(j.get("p2p_port").and_then(|v| v.f()), Some(9931.0));
        assert_eq!(a.attempts, 1, "one graceful restart applies the replaced profile");
        // The command-line flags still override the policy of the running node: the next tick
        // stands down (no second write, no second restart) because the effective policy is not
        // what Storage Saver wrote.
        let _ = fs::remove_file(d.join("run/ctl"));
        let before = fs::read_to_string(d.join("data/z0d.json")).unwrap();
        o.configured = cli_legacy;
        o.now += 60;
        let _ = tick_and_refresh(&d, &mut o);
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), before, "no second rewrite under the CLI override");
        assert!(!d.join("run/ctl").exists(), "no second restart under the CLI override");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_off_keeps_a_hand_edited_saver_profile_that_differs_from_the_fingerprint() {
        let d = tdir("off-mismatch");
        let now = now_unix();
        // OFF recorded fingerprint d40320 (legacy stock written by OFF); the owner hand-edits
        // data/z0d.json to the one-day Storage Saver profile and restarts the node with it.
        let edited = r#"{"prune_depth":2880,"prune_without_finality":true,"statements_cache_mb":256}"#;
        fs::write(d.join("data/z0d.json"), edited).unwrap();
        fs::write(d.join("run/saver.auto.json"), format!(r#"{{"v":2,"auto":false,"user":"off","initialized_at":{},"fingerprint":"d40320:checkpoint:nocache"}}"#, now - 100)).unwrap();
        let mut o = obs(now);
        o.install_fresh = Some(false);
        o.configured = prune_config(&d, &[]);
        o.running_known = true;
        o.running = one_day_running();
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), edited, "a fingerprint-mismatched hand edit is never rewritten under OFF");
        assert!(!d.join("run/ctl").exists(), "no restart to revert a hand edit under OFF");
        assert_eq!(a.attempts, 0);
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("custom"));
        assert_eq!(v.get("custom_policy").and_then(|x| x.b()), Some(true));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_off_accepts_a_depthless_legacy_stock_file_matching_the_fingerprint() {
        let d = tdir("off-depthless-legacy");
        let now = now_unix();
        let file = r#"{"prune_without_finality":false,"p2p_port":9931}"#;
        fs::write(d.join("data/z0d.json"), file).unwrap();
        fs::write(d.join("run/saver.auto.json"), format!(r#"{{"v":2,"auto":false,"user":"off","initialized_at":{},"fingerprint":"d40320:checkpoint:nocache"}}"#, now - 100)).unwrap();
        let mut o = obs(now);
        o.install_fresh = Some(false);
        o.configured = prune_config(&d, &[]);
        o.running_known = true;
        o.running = legacy_stock_running();
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(fs::read_to_string(d.join("data/z0d.json")).unwrap(), file, "already the stock retention policy: nothing to write");
        assert!(!d.join("run/ctl").exists());
        assert_eq!(a.attempts, 0);
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("stock-legacy"));
        assert_eq!(v.get("custom_policy").and_then(|x| x.b()), Some(false));
        assert_eq!(v.get("switch_on").and_then(|x| x.b()), Some(false));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_off_requests_one_restart_for_the_keyless_default_and_leaves_the_file_absent() {
        let d = tdir("off-stock-default");
        let now = now_unix();
        fs::write(d.join("run/saver.auto.json"), format!(r#"{{"v":2,"auto":false,"user":"off","initialized_at":{}}}"#, now - 100)).unwrap();
        let mut o = obs(now);
        o.install_fresh = Some(false);
        o.configured = prune_config(&d, &[]);
        o.running_known = true;
        o.running = legacy_stock_running(); // the node still runs another known policy
        let a = tick_and_refresh(&d, &mut o);
        assert!(!d.join("data/z0d.json").exists(), "the keyless default is not written by OFF");
        assert_eq!(a.attempts, 1, "one graceful restart drops the running node to the default");
        assert_eq!(fs::read_to_string(d.join("run/ctl")).unwrap(), "restart");
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("pending"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("pending-restart"));
        assert_eq!(v.get("custom_policy").and_then(|x| x.b()), Some(false));
        // After the restart the node runs the z0 3.0.0 default: Disabled (stock default), no loop.
        let _ = fs::remove_file(d.join("run/ctl"));
        o.now += 400;
        o.running = RunningPruneConfig { known: true, archive: false, depth: Some(DEFAULT_PRUNE_DEPTH), explicit: false, without_finality: true, checkpoint_only: false, cache_mb: None, cache_failed: false };
        let a2 = tick_and_refresh(&d, &mut o);
        assert_eq!(a2.attempts, 0);
        assert!(!d.join("run/ctl").exists());
        let v2 = saver_view(&a2, &o, "", Some(true));
        assert_eq!(v2.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v2.get("sub").and_then(|x| x.s()), Some("stock-one-day"));
        let _ = fs::remove_dir_all(&d);
    }

    /// F091/F8/F9/G8: the wallet summary embedded in /api/status has its log-derived string
    /// fields redacted: `busy_progress` (job output tail) and `last_error` (wallet-rpc/daemon log
    /// or z0-voter stderr excerpt); other fields stay untouched.
    #[test]
    fn redact_wallet_status_fields_masks_log_derived_strings() {
        let token = "d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5";
        let bearer = "AbCdEf0123456789AbCdEf0123456789AbCdEf0123456789AbCdEf0123456789";
        let secret = "Q".repeat(80);
        let mut j = parse_json(&format!(
            r#"{{"mode":"full","busy_progress":"progress: Bearer {bearer} token={token} z0v1:[::1]:39771:00112233445566778899aabbccddeeff:{secret}","last_error":"z0-wallet-rpc exited (exit status: 1): Authorization: Bearer {bearer}","last_balance":"balance 1.0 Z0","busy_job":7}}"#
        ))
        .unwrap();
        redact_wallet_status_fields(&mut j, &[token.to_string()]);
        let out = j.to_json();
        for s in [token, bearer, secret.as_str()] {
            assert!(!out.contains(s), "secret leaked: {s}: {out}");
        }
        assert_eq!(j.get("busy_progress").and_then(|v| v.s()), Some("progress: Bearer [redacted] token=[redacted] z0v1:[redacted]"), "{out}");
        assert_eq!(j.get("last_error").and_then(|v| v.s()), Some("z0-wallet-rpc exited (exit status: 1): Authorization: Bearer [redacted]"), "{out}");
        assert_eq!(j.get("last_balance").and_then(|v| v.s()), Some("balance 1.0 Z0"), "non-log fields are untouched");
        assert_eq!(j.get("busy_job").and_then(|v| v.f()), Some(7.0), "non-string fields are untouched");
        // Null log fields and a non-object value are left alone.
        let mut nulls = parse_json(r#"{"busy_progress":null,"last_error":null}"#).unwrap();
        redact_wallet_status_fields(&mut nulls, &[]);
        assert_eq!(nulls.to_json(), r#"{"busy_progress":null,"last_error":null}"#);
        let mut n = J::Null;
        redact_wallet_status_fields(&mut n, &[]);
        assert_eq!(n, J::Null);
    }

    /// F091/F8/F11/F18/G8: /api/status derives last_prune_event / last_prune_error (and through
    /// it storage_saver.detail) from the REDACTED z0d.log tail, so a prune-keyword line carrying
    /// a credential is masked; the raw on-disk text is untouched.
    #[test]
    fn prune_status_lines_are_selected_from_the_redacted_log() {
        let token = "tok0123456789abcdef0123456789abcdef0123456789abcdef0123456789ab";
        let bearer = "AbCdEf0123456789AbCdEf0123456789AbCdEf0123456789AbCdEf0123456789";
        let cookie = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let fp = "00112233445566778899aabbccddeeff";
        let secret = "Q".repeat(80);
        let raw = format!(
            "z0d: boot\n\
             z0d: proof pruning skipped: rpc error: Authorization: Bearer {bearer} (token={token}) end\n\
             z0d: dropped the proofs of 2880 stored blocks: z0v1:[fd00::1%wlan0]:39771:{fp}:{secret} end\n\
             z0d: released no space: z0dash={cookie}\n"
        );
        let secrets = vec![token.to_string()];
        let redacted = insights::redact_log(&raw, &secrets);
        let (ev, err, count) = prune_log_summary(&redacted);
        assert_eq!(count, 2, "proof-pruning lines: {ev} | {err}");
        assert_eq!(ev, "z0d: dropped the proofs of 2880 stored blocks: z0v1:[redacted] end", "{ev}");
        // F026: the latest prune-related line is classified. The synthetic "dropped ...: ..." line
        // is not the success form ("(M MiB reclaimed)") and "released no space:" is not the error
        // form, so the skipped-prune line remains the selected error (masked).
        assert_eq!(err, "z0d: proof pruning skipped: rpc error: Authorization: Bearer [redacted] (token=[redacted]) end", "{err}");
        // The storage_saver view of a running Storage Saver profile copies last_prune_error into
        // its `detail` (state error / sub failing): the detail must carry the masked line only.
        let nowu = now_unix();
        let saver_a = SaverAuto {
            user_on: Some(true),
            profile_depth: SAVER_DEPTH,
            fingerprint: "d20160:finality:cache256".into(),
            verified_at: nowu - 50,
            initialized_at: nowu - 100,
            ..Default::default()
        };
        let saver_o = SaverObs {
            now: nowu,
            install_fresh: Some(false),
            node_running: true,
            rpc_ok: true,
            height: 100,
            peers_out: Some(2),
            tip_age: Some(30.0),
            stalled: Some(false),
            wallet_busy: false,
            voter_voting_recent: false,
            node_user_stopped: false,
            low_storage_stop: false,
            running_known: true,
            running: RunningPruneConfig { known: true, archive: false, depth: Some(SAVER_DEPTH), explicit: true, without_finality: false, checkpoint_only: false, cache_mb: Some(SAVER_CACHE_MB), cache_failed: false },
            configured: PruneConfig { depth: Some(SAVER_DEPTH), archive: false, explicit: true, without_finality: true, checkpoint_only: false, cache_mb: Some(SAVER_CACHE_MB) },
            replay_active: false,
            progress_stalled: false,
        };
        let sv = saver_view(&saver_a, &saver_o, &err, Some(true));
        assert_eq!(sv.get("state").and_then(|v| v.s()), Some("error"), "{}", sv.to_json());
        assert_eq!(sv.get("sub").and_then(|v| v.s()), Some("failing"), "{}", sv.to_json());
        let detail = sv.get("detail").and_then(|v| v.s()).unwrap_or("").to_string();
        assert_eq!(detail, err, "storage_saver.detail carries the redacted last_prune_error: {detail}");
        assert_eq!(detail, "z0d: proof pruning skipped: rpc error: Authorization: Bearer [redacted] (token=[redacted]) end");
        let blob = format!("{ev}\n{err}\n{}", sv.to_json());
        for s in [token, bearer, cookie, fp, secret.as_str()] {
            assert!(!blob.contains(s), "raw credential reached status/saver text: {s}: {blob}");
            assert!(!redacted.contains(s), "raw credential in the redacted tail: {s}: {redacted}");
        }
        assert!(redacted.contains("z0d: proof pruning skipped: rpc error: Authorization: Bearer [redacted] (token=[redacted]) end"), "the skipped-prune line is masked, not dropped: {redacted}");
        assert!(blob.contains("z0v1:[redacted]"), "{blob}");
        // A prune error survives as the selected error line only in masked form.
        let (ev2, err2, _) = prune_log_summary(&insights::redact_log("z0d: proof pruning skipped: test Bearer AbCdEf0123456789AbCdEf0123456789 end\n", &[]));
        assert_eq!(err2, "z0d: proof pruning skipped: test Bearer [redacted] end");
        assert_eq!(ev2, err2, "the skipped-prune line is both the last event and the last error");
        // Without any prune line the summary is empty and the count is 0.
        assert_eq!(prune_log_summary("z0d: boot\nz0d: peer connected\n"), (String::new(), String::new(), 0));
        // The raw log file content itself is never passed here: status() redacts before summary.
        assert!(raw.contains(bearer) && !redacted.contains(bearer));
    }

    #[test]
    fn log_shows_replay_tracks_the_last_startup_state() {
        assert!(!log_shows_replay(""));
        assert!(!log_shows_replay("z0d: loading blocks 50%\nz0d: height 100 (replayed 100 blocks)\nz0d: P2P identity aa (p)\n"));
        assert!(log_shows_replay("z0d: height 100 (replayed 100 blocks)\nz0d: loading blocks 12%\n"));
        assert!(!log_shows_replay("z0d: loading blocks 12%\nz0d: RPC on http://127.0.0.1:9930 (token in x)\n"));
        assert!(!log_shows_replay("z0d: loading blocks 12%\nz0d: P2P identity aa (p)\n"));
        assert!(log_shows_replay("z0d: P2P identity aa (p)\r\nz0d: loading blocks 3%\r\n"));
        assert!(log_shows_replay("z0d: RPC on http://x\nz0d: loading blocks 99%\n"));
        assert!(log_shows_replay("z0d: loading blocks 1%\nz0d: loading blocks 2%\n"));
    }

    #[test]
    fn banner_is_current_requires_a_banner_after_the_process_start() {
        let now = 10_000u64;
        assert!(banner_is_current(Some(30.0), Some(now - 10), now, None), "banner written after the process started");
        assert!(!banner_is_current(Some(300.0), Some(now - 400), now, None), "banner older than the process start");
        assert!(banner_is_current(Some(30.0), Some(now - 32), now, None), "2 s tolerance");
        assert!(!banner_is_current(Some(30.0), Some(now - 33), now, None));
        assert!(!banner_is_current(Some(1.0), None, now, Some(now)), "unreadable log mtime is never current");
        assert!(!banner_is_current(None, None, now, None));
        assert!(!banner_is_current(Some(f64::NAN), Some(now), now, None));
        // WP2 C3 review: with the process start time unreadable (Android without an app uptime
        // sample), a banner left by the PREVIOUS process (written before this pid was first
        // seen) is not current; a banner written at/after first-seen is (2 s tolerance).
        assert!(!banner_is_current(None, Some(now - 9_999), now, Some(now)), "pre-existing banner is never current");
        assert!(banner_is_current(None, Some(now - 1), now, Some(now)), "banner after first-seen");
        assert!(banner_is_current(None, Some(now - 2), now, Some(now)), "2 s tolerance");
        assert!(!banner_is_current(None, Some(now - 3), now, Some(now)));
        assert!(!banner_is_current(None, Some(now), now, None), "no start time and no first-seen: unconfirmed");
        // The app's pid-matched uptime sample (Android) feeds `age` like /proc does.
        assert!(!banner_is_current(Some(5.0), Some(now - 60), now, Some(now - 4)), "old banner vs app uptime");
        assert!(banner_is_current(Some(600.0), Some(now - 500), now, Some(now)), "app uptime: banner after start");
    }

    #[test]
    fn log_shows_replay_treats_a_checkpoint_not_used_line_as_the_start_of_a_replay() {
        // z0d prints the checkpoint refusal at the start of a full replay, before any percent:
        // it must count as a replay until this process's own height/P2P/RPC line follows.
        let old = "z0d: P2P identity aa (p)\nz0d: proofs of blocks 2880 kept\n";
        assert!(log_shows_replay(&format!("{old}z0d: checkpoint not used (stale); replaying the block store\n")));
        assert!(!log_shows_replay(&format!("{old}z0d: checkpoint not used (stale); replaying the block store\nz0d: loading blocks 1%\nz0d: height 52000 (replayed 52000 blocks)\n")));
        assert!(!log_shows_replay(&format!("{old}z0d: checkpoint not used (stale); replaying the block store\nz0d: P2P identity bb (p)\n")));
        assert!(!log_shows_replay(&format!("{old}something else about checkpoint not used\n")), "only z0d's own line counts");
    }

    #[test]
    fn first_seen_tracks_each_z0d_pid_once() {
        let mut f = FirstSeen::default();
        let t0 = Instant::now();
        assert_eq!(f.observe(None, t0, 1_000), None);
        assert_eq!(f.observe(Some(7), t0, 1_000), Some(1_000));
        assert_eq!(f.observe(Some(7), t0 + Duration::from_secs(30), 1_030), Some(1_000), "same pid keeps its first-seen time");
        assert_eq!(f.observe(Some(8), t0 + Duration::from_secs(40), 1_040), Some(1_040), "a new pid restarts the clock");
        assert_eq!(f.observe(None, t0 + Duration::from_secs(50), 1_050), None);
        assert_eq!(f.observe(Some(8), t0 + Duration::from_secs(60), 1_060), Some(1_060), "absent then seen again is a new observation");
    }

    #[test]
    fn saver_tick_never_restarts_while_running_policy_is_unconfirmed() {
        let d = tdir("unconfirmed");
        let now = now_unix();
        let seven = r#"{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}"#;
        fs::write(d.join("data/z0d.json"), seven).unwrap();
        fs::write(d.join("run/saver.auto.json"), format!(r#"{{"v":2,"auto":true,"user":null,"verified_at":{},"initialized_at":{},"profile_depth":20160,"fingerprint":"d20160:finality:cache256"}}"#, now - 500, now - 600)).unwrap();
        let mut o = obs(now);
        o.configured = prune_config(&d, &[]);
        o.running_known = false; // no current startup banner (stale log / replayed log / no banner)
        o.running = RunningPruneConfig::default();
        for i in 0..4u64 {
            o.now = now + i * 200; // beyond the confirmation window too
            o.height += 1;
            let a = tick_and_refresh(&d, &mut o);
            assert_eq!(a.attempts, 0, "no restart while the running policy is unconfirmed");
            assert!(a.error.is_empty());
            assert!(!d.join("run/ctl").exists(), "no ctl while the running policy is unconfirmed");
        }
        // The running policy is confirmed and differs: one graceful restart is requested.
        o.running_known = true;
        o.running = one_day_running();
        o.now += 60;
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.attempts, 1);
        assert_eq!(fs::read_to_string(d.join("run/ctl")).unwrap(), "restart");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_does_not_restart_a_known_node_while_a_replay_is_active() {
        // A8: the replay gate is tested independently of the banner gate: the running policy is
        // known (current banner) and differs, but the node is replaying its stored blocks.
        let d = tdir("replay-known");
        let now = now_unix();
        let seven = r#"{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}"#;
        fs::write(d.join("data/z0d.json"), seven).unwrap();
        fs::write(d.join("run/saver.auto.json"), format!(r#"{{"v":2,"auto":false,"user":"on","verified_at":{},"activated_at":{},"initialized_at":{},"profile_depth":20160,"fingerprint":"d20160:finality:cache256"}}"#, now - 500, now - 400, now - 600)).unwrap();
        let mut o = obs(now);
        o.configured = prune_config(&d, &[]);
        o.running_known = true;
        o.running = legacy_stock_running(); // differs from the saved profile
        o.replay_active = true; // e.g. logs/z0d.log shows "z0d: loading blocks "
        for i in 0..4u64 {
            o.now = now + i * 200;
            o.height += 1;
            let a = tick_and_refresh(&d, &mut o);
            assert_eq!(a.attempts, 0, "no restart while the node replays (running policy known)");
            assert!(a.error.is_empty());
            assert!(!d.join("run/ctl").exists(), "no ctl during the replay");
        }
        o.replay_active = false;
        o.now += 60;
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.attempts, 1);
        assert_eq!(fs::read_to_string(d.join("run/ctl")).unwrap(), "restart");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_tick_does_not_adopt_a_stale_banner_as_the_running_profile() {
        let d = tdir("stale-banner");
        let now = now_unix();
        let seven = r#"{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}"#;
        fs::write(d.join("data/z0d.json"), seven).unwrap();
        fs::write(d.join("run/saver.auto.json"), format!(r#"{{"v":2,"auto":true,"user":null,"verified_at":{},"initialized_at":{},"profile_depth":20160}}"#, now - 500, now - 600)).unwrap();
        let mut o = obs(now);
        o.install_fresh = Some(true);
        o.configured = prune_config(&d, &[]);
        o.running_known = false; // the banner in the log belongs to an older z0d
        o.running = saver_running(); // would confirm the target profile if trusted
        let a = tick_and_refresh(&d, &mut o);
        assert_eq!(a.activated_at, 0, "a stale banner does not confirm the running profile");
        assert_eq!(a.attempts, 0, "and never triggers a restart");
        assert!(!d.join("run/ctl").exists());
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("pending"), "{}", v.to_json());
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("pending-unconfirmed"), "{}", v.to_json());
        // With the startup banner current the running profile is adopted as active.
        o.running_known = true;
        let a = tick_and_refresh(&d, &mut o);
        assert!(a.activated_at > 0);
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("active"), "{}", v.to_json());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn saver_view_reports_unconfirmed_running_policy_instead_of_pending_or_active() {
        let mut o = obs(1_000);
        o.configured = saver_config();
        o.running_known = false;
        o.running = saver_running(); // would be "active" if the stale banner were trusted
        let a = SaverAuto { auto: true, verified_at: 900, initialized_at: 1, profile_depth: SAVER_DEPTH, ..Default::default() };
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("pending"), "{}", v.to_json());
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("pending-unconfirmed"), "{}", v.to_json());
        let d = v.get("detail").and_then(|x| x.s()).unwrap_or("").to_string();
        assert!(d.contains("No restart is requested until it is") && !d.contains("replay"), "detail: {d}");
        assert!(!d.contains("one graceful node restart"), "detail: {d}");
        assert_ne!(v.get("label").and_then(|x| x.s()), Some("Active"));
        // While replaying the detail says so.
        o.replay_active = true;
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("pending"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("pending-unconfirmed"));
        let d = v.get("detail").and_then(|x| x.s()).unwrap_or("").to_string();
        assert!(d.contains("replaying its saved blocks") && d.contains("No restart is requested"), "detail: {d}");
        // desired None (automatic off): an unconfirmed running node with configured pruning.
        let mut o2 = obs(1_000);
        o2.install_fresh = Some(false);
        o2.node_running = true;
        o2.running_known = false;
        o2.running = legacy_stock_running();
        o2.configured = PruneConfig { depth: Some(LEGACY_STOCK_DEPTH), archive: false, explicit: true, without_finality: false, checkpoint_only: true, cache_mb: None };
        let a2 = SaverAuto { auto: false, initialized_at: 1, ..Default::default() };
        let v = saver_view(&a2, &o2, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("pending"), "{}", v.to_json());
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("pending-unconfirmed"), "{}", v.to_json());
        // running_known with the same running policy reads Disabled (stock-legacy) as before.
        o2.running_known = true;
        let v = saver_view(&a2, &o2, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("disabled"));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("stock-legacy"));
        // The node stopped: the saved profile applies when it starts (pending-activate as before).
        let mut o3 = obs(1_000);
        o3.node_running = false;
        o3.rpc_ok = false;
        o3.configured = saver_config();
        o3.running_known = false;
        o3.running = saver_running();
        let v = saver_view(&a, &o3, "", Some(true));
        assert_eq!(v.get("sub").and_then(|x| x.s()), Some("pending-activate"), "{}", v.to_json());
    }

    #[test]
    fn prune_log_summary_latest_event_decides_error() {
        let err = "z0d: proof pruning: disk error";
        let ok = "z0d: dropped the proofs of 10 stored blocks (5 MiB reclaimed)";
        let (ev, e, n) = prune_log_summary(&format!("{err}\n{ok}\n"));
        assert_eq!((ev.as_str(), e.as_str(), n), (ok, "", 2));
        let (ev, e, n) = prune_log_summary(&format!("{ok}\n{err}\n"));
        assert_eq!((ev.as_str(), e.as_str(), n), (err, err, 2));
        // Success lines clear an earlier error; last_prune_event stays the last event line.
        for line in ["z0d: gave back 4 MiB left by dropped proofs"] {
            let (ev, e, _) = prune_log_summary(&format!("z0d: proof pruning skipped: rpc error\n{line}\n"));
            assert_eq!(e, "", "success line clears the error: {line}");
            assert_eq!(ev, "z0d: proof pruning skipped: rpc error", "last_prune_event unchanged: {line}");
        }
        // WP2 C3 review: the startup statements fill line is NOT a prune success and must not
        // clear a standing prune error after a restart.
        let fill = "z0d: statements index: 3 blocks added";
        assert!(!prune_line_is_success(fill), "the startup statements fill line is not a prune success");
        let (ev, e, _) = prune_log_summary(&format!("z0d: proof pruning skipped: rpc error\n{fill}\n"));
        assert_eq!(e, "z0d: proof pruning skipped: rpc error", "the statements fill line leaves the prune error standing");
        assert_eq!(ev, "z0d: proof pruning skipped: rpc error");
        let (ev, e, _) = prune_log_summary(&format!("z0d: proof pruning skipped: rpc error\n{ok}\n"));
        assert_eq!((ev.as_str(), e.as_str()), (ok, ""), "a reclaimed-proofs success line clears the error and is the last event");
        // A "released no space" error is the latest event until a success line follows.
        let nospace = "z0d: dropped the proofs of 5 stored blocks but the file system released no space";
        let (ev, e, n) = prune_log_summary(&format!("z0d: proof pruning: disk error\n{nospace}\n"));
        assert_eq!((ev.as_str(), e.as_str(), n), (nospace, nospace, 2));
        let (_, e, n) = prune_log_summary(&format!("{nospace}\n{ok}\n"));
        assert_eq!((e.as_str(), n), ("", 2));
        // A "statements index" line that is not a "blocks added" success does not clear.
        let boom = "z0d: statements index: boom";
        let (ev, e, n) = prune_log_summary(&format!("{err}\n{boom}\n"));
        assert_eq!((ev.as_str(), e.as_str(), n), (err, err, 1));
        // A "skipped this pass" probe failure is an error until a success line.
        let skip = "z0d: proof pruning skipped this pass: hole punching could not be probed in /x: EIO";
        let (_, e, n) = prune_log_summary(&format!("{skip}\n"));
        assert_eq!((e.as_str(), n), (skip, 1));
        let (_, e, _) = prune_log_summary(&format!("{skip}\n{ok}\n"));
        assert_eq!(e, "");
    }

    #[test]
    fn classify_punch_definite_unsupported_is_only_eopnotsupp_enosys_einval() {
        assert_eq!(classify_punch(-1, 95, 100, 100), Some(false));
        assert_eq!(classify_punch(-1, 38, 100, 100), Some(false));
        assert_eq!(classify_punch(-1, 22, 100, 100), Some(false));
        assert_eq!(classify_punch(-1, 5, 100, 100), None, "EIO says nothing about punching");
        assert_eq!(classify_punch(-1, 0, 100, 100), None);
        assert_eq!(classify_punch(0, 0, 100, 50), Some(true));
        assert_eq!(classify_punch(0, 0, 100, 100), Some(false), "no blocks released: a definite no");
        assert_eq!(classify_punch(0, 0, 100, 120), Some(false));
    }

    #[test]
    fn punch_cache_never_stores_unknown_and_keeps_last_known() {
        let mut c = PunchProbe::default();
        assert_eq!(punch_cached(&mut c, 1_000, || None), None, "unknown is not an answer");
        assert_eq!(c.known, None);
        assert_eq!(c.next_try, 1_030);
        assert_eq!(punch_cached(&mut c, 1_010, || panic!("no probe within the retry window")), None);
        assert_eq!(punch_cached(&mut c, 1_030, || Some(true)), Some(true));
        assert_eq!(c.known.map(|(_, v)| v), Some(true));
        // A definite answer is kept PUNCH_ANSWER_TTL_SECS (recorded at 1_030).
        assert_eq!(punch_cached(&mut c, 1_630, || panic!("cached answer used")), Some(true));
        // After the TTL a failed probe keeps the last known value and schedules a retry.
        assert_eq!(punch_cached(&mut c, 1_631, || None), Some(true));
        assert_eq!(c.known.map(|(_, v)| v), Some(true), "last known kept");
        assert_eq!(c.next_try, 1_661);
        assert_eq!(punch_cached(&mut c, 1_650, || panic!("retry window")), Some(true));
        // After the retry window a definite answer replaces the cached one.
        assert_eq!(punch_cached(&mut c, 1_661, || Some(false)), Some(false));
        assert_eq!(c.known.map(|(_, v)| v), Some(false));
        // A fresh cache with an unknown probe stays unknown.
        let mut fresh = PunchProbe { known: None, next_try: 50 };
        assert_eq!(punch_cached(&mut fresh, 10, || panic!("not yet")), None);
        assert_eq!(punch_cached(&mut fresh, 50, || None), None);
        assert_eq!(fresh.known, None);
    }

    #[test]
    fn measured_physical_growth_and_lifespan_only_for_estimate() {
        assert_eq!(measured_physical_growth("estimate", Some(0.001)), Some(0.001));
        assert_eq!(measured_physical_growth("estimate", Some(0.0)), None);
        assert_eq!(measured_physical_growth("estimate", Some(-1.0)), None);
        assert_eq!(measured_physical_growth("estimate", None), None);
        assert_eq!(measured_physical_growth("flat or shrinking", Some(0.5)), None);
        assert_eq!(measured_physical_growth("flat or shrinking", Some(-1.0)), None);
        assert_eq!(measured_physical_growth("variable", Some(12.0)), None);
        assert_eq!(measured_physical_lifespan("estimate", Some(0.0)), Some(0.0));
        assert_eq!(measured_physical_lifespan("estimate", Some(0.4)), Some(0.4));
        assert_eq!(measured_physical_lifespan("estimate", Some(-1.0)), None);
        assert_eq!(measured_physical_lifespan("estimate", None), None);
        assert_eq!(measured_physical_lifespan("flat or shrinking", Some(400.0)), None);
        assert_eq!(measured_physical_lifespan("variable", Some(5.0)), None);
        assert_eq!(measured_physical_growth("estimate", Some(f64::NAN)), None);
        assert_eq!(measured_physical_lifespan("estimate", Some(f64::INFINITY)), None);
    }

    #[test]
    fn compiled_checkpoint_matches_the_bundled_core_checkpoint_file() {
        let bin = include_bytes!("../../native/z0/crates/z0-node/checkpoints/main.bin");
        assert_eq!(bin.len() % 32, 0, "compiled assume-valid checkpoint ids are 32 bytes each");
        assert_eq!(MAIN_COMPILED_CHECKPOINT as usize, bin.len() / 32, "MAIN_COMPILED_CHECKPOINT must match the bundled z0 core's checkpoint file");
        assert_eq!(MAIN_COMPILED_CHECKPOINT, 56_400);
    }

    #[test]
    fn eligible_height_uses_the_compiled_checkpoint_for_checkpoint_only_profiles() {
        assert_eq!(eligible_height_for(54_600, false, true, Some(2_880)), Some(51_720));
        assert_eq!(eligible_height_for(100_000, false, true, Some(40_320)), Some(56_400), "capped at the compiled checkpoint");
        assert_eq!(eligible_height_for(54_600, false, false, Some(2_880)), Some(51_720));
        assert_eq!(eligible_height_for(54_600, false, false, None), Some(51_720));
        assert_eq!(eligible_height_for(100_000, false, false, Some(40_320)), Some(59_680));
        assert_eq!(eligible_height_for(1_000, false, true, Some(2_880)), Some(0));
        assert_eq!(eligible_height_for(54_600, true, false, Some(2_880)), None);
        assert_eq!(eligible_height_for(0, false, false, Some(2_880)), None);
    }

    #[test]
    fn parse_running_prune_block_reads_the_cache_failure_and_prune_policy_matches_ignores_only_that() {
        let banner = "z0d: P2P identity aa (p)\n\
                      z0d: proofs of blocks 2880 below the tip are dropped (--archive keeps them)\n\
                      z0d: statements cache compaction failed (No space left on device (os error 28)); continuing with the unbounded index\n";
        let r = parse_running_prune_block(banner);
        assert!(r.known && r.cache_failed && r.cache_mb.is_none(), "{r:?}");
        let c = PruneConfig { depth: Some(2_880), archive: false, explicit: false, without_finality: true, checkpoint_only: false, cache_mb: Some(256) };
        assert!(prune_policy_matches(&c, &r), "a confirmed startup fallback to the unbounded index matches the configured cache");
        // The background retry line is not the startup fallback; a vanished "bounded" line mismatches.
        let retry = "z0d: proofs of blocks 2880 below the tip are dropped (--archive keeps them)\nz0d: statements cache compaction failed (busy); will retry\n";
        let r2 = parse_running_prune_block(retry);
        assert!(r2.known && !r2.cache_failed && r2.cache_mb.is_none(), "{r2:?}");
        assert!(!prune_policy_matches(&c, &r2), "a plain missing cache line still mismatches");
        // A bounded node matches the configured cache as before.
        let bounded = "z0d: proofs of blocks 2880 below the tip are dropped (--archive keeps them)\nz0d: statements cache bounded to 256 MiB (oldest entries dropped first; misses are rebuilt from the block store)\n";
        let r3 = parse_running_prune_block(bounded);
        assert!(!r3.cache_failed && prune_policy_matches(&c, &r3));
        // The fallback never lets a different depth or archive mode match.
        let c_wrong = PruneConfig { depth: Some(20_160), ..c.clone() };
        assert!(!prune_policy_matches(&c_wrong, &r));
        let mut r_arch = r.clone();
        r_arch.archive = true;
        r_arch.depth = None;
        assert!(!prune_policy_matches(&c, &r_arch));
        // No restart loop: the tick adopts the profile (activated_at set, no ctl), and the view
        // is Active with the unbounded-cache note (not Error, not activation pending).
        let d = tdir("cache-failed");
        let now = now_unix();
        let one = r#"{"prune_depth":2880,"prune_without_finality":true,"statements_cache_mb":256}"#;
        fs::write(d.join("data/z0d.json"), one).unwrap();
        fs::write(d.join("run/saver.auto.json"), format!(r#"{{"v":2,"auto":true,"user":null,"verified_at":{},"initialized_at":{},"profile_depth":2880}}"#, now - 500, now - 600)).unwrap();
        let mut o = obs(now);
        o.configured = prune_config(&d, &[]);
        o.running_known = true;
        o.running = r.clone();
        let a = tick_and_refresh(&d, &mut o);
        assert!(a.activated_at > 0, "the confirmed fallback does not look like an unapplied profile");
        assert_eq!(a.attempts, 0);
        assert!(!d.join("run/ctl").exists(), "no restart loop for the cache fallback");
        assert!(a.error.is_empty());
        let v = saver_view(&a, &o, "", Some(true));
        assert_eq!(v.get("state").and_then(|x| x.s()), Some("active"), "{}", v.to_json());
        let detail = v.get("detail").and_then(|x| x.s()).unwrap_or("").to_string();
        assert!(detail.contains("Statements cache is unbounded: compaction failed at startup and the node continues with the stock index (it retries at the next node start)."), "detail: {detail}");
        assert!(!detail.contains("Statements cache bounded to 256 MiB"), "the one-day detail must not claim a bounded cache while the fallback is active: {detail}");
        assert!(!detail.contains("it retries later"), "no background retry runs after the reset: {detail}");
        assert!(detail.starts_with("One-day profile (upstream z0 3.0.0 default)"), "detail: {detail}");
        let _ = fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod sync_tests {
    use super::*;

    /// The D1 truth table (31 rows). The same rows (same order) are shared by the Rust and Java
    /// tests (SyncPolicyTest) and are now also exercised on the JS mirror (`syncEvaluate`) by the
    /// UI selftest. (running, rpc_ok, height, replay, low_storage, peers_out, tip_age,
    /// tip_stalled, progress_stalled) -> state. Rule order: low_storage_stop -> "paused" BEFORE
    /// !running -> "offline", so "offline" is only returned when low_storage_stop is false.
    fn truth_table() -> Vec<(bool, bool, u64, bool, bool, Option<u64>, Option<f64>, Option<bool>, bool, &'static str)> {
        use self::B::*;
        vec![
            (F, F, 0, F, F, None, None, None, F, "offline"),
            (F, T, 100, F, F, Some(2), Some(5.0), Some(F), F, "offline"),
            (T, F, 0, T, F, None, None, None, F, "replaying"),
            (T, F, 0, F, F, None, None, None, F, "starting"),
            (T, T, 0, F, F, Some(2), Some(5.0), Some(F), F, "starting"),
            (T, F, 0, F, T, None, None, None, F, "paused"),
            (T, T, 100, F, T, Some(2), Some(5.0), Some(F), F, "paused"),
            (T, T, 100, F, F, Some(0), Some(5.0), Some(F), F, "no_peers"),
            (T, T, 100, F, F, Some(0), None, None, F, "no_peers"),
            (T, T, 100, F, F, Some(2), Some(5.0), Some(F), T, "stalled"),
            (T, T, 100, F, F, Some(2), Some(300.0), Some(T), F, "stalled"),
            (T, T, 100, F, F, Some(2), Some(600.0), Some(T), F, "stalled"),
            (T, T, 100, F, F, Some(2), Some(601.0), Some(T), F, "catching_up"),
            (T, T, 100, F, F, Some(2), Some(3600.0), Some(T), F, "catching_up"),
            (T, T, 100, F, F, Some(2), Some(900.0), Some(T), F, "catching_up"),
            (T, T, 100, F, F, Some(2), None, None, F, "unknown"),
            (T, T, 100, F, F, None, Some(5.0), Some(F), F, "unknown"),
            (T, T, 100, F, F, Some(2), Some(5.0), None, F, "unknown"),
            (T, T, 100, F, F, Some(2), Some(-1.0), Some(F), F, "unknown"),
            (T, T, 100, F, F, Some(2), Some(-1.0), Some(T), F, "unknown"),
            (T, T, 100, F, F, Some(2), Some(5.0), Some(F), F, "synced"),
            (T, T, 100, F, F, Some(1), Some(600.0), Some(F), F, "synced"),
            (T, T, 100, F, F, Some(1), Some(601.0), Some(F), F, "catching_up"),
            (T, T, 100, F, F, Some(2), Some(120.0), Some(F), F, "synced"),
            (T, T, 100, F, F, Some(2), Some(180.0), Some(F), F, "synced"),
            (T, T, 100, F, F, Some(1), Some(0.0), Some(F), F, "synced"),
            (T, T, 100, F, F, Some(2), Some(5.0), Some(T), F, "stalled"),
            (T, T, 100, F, T, Some(2), Some(5.0), Some(F), T, "paused"),
            (T, T, 100, F, F, Some(0), Some(5.0), Some(F), T, "no_peers"),
            (T, T, 100, T, F, Some(2), Some(5.0), Some(F), T, "replaying"),
            (F, F, 0, F, T, None, None, None, F, "paused"),
        ]
    }

    mod B {
        pub const T: bool = true;
        pub const F: bool = false;
    }

    fn inputs_from(r: &(bool, bool, u64, bool, bool, Option<u64>, Option<f64>, Option<bool>, bool, &'static str)) -> SyncInputs {
        SyncInputs {
            running: r.0,
            rpc_ok: r.1,
            height: r.2,
            replay_active: r.3,
            low_storage_stop: r.4,
            peers_out: r.5,
            tip_age: r.6,
            tip_stalled: r.7,
            progress_stalled: r.8,
        }
    }

    #[test]
    fn sync_state_truth_table_matches_sync_policy() {
        let table = truth_table();
        assert_eq!(table.len(), 31, "the D1 truth table has 31 rows (shared with SyncPolicyTest and the JS selftest)");
        for (idx, row) in table.iter().enumerate() {
            let got = sync_state(&inputs_from(row));
            assert_eq!(got, row.9, "row {idx}: {:?} => {got}, want {}", inputs_from(row), row.9);
        }
        // The low-storage hold wins over offline: stopped z0d with the flag is "paused", offline
        // is only returned without the flag.
        let mut off = inputs_from(&table[0]);
        assert_eq!(sync_state(&off), "offline");
        off.low_storage_stop = true;
        assert_eq!(sync_state(&off), "paused");
        // A non-finite tip age behaves like missing stall data: unknown, never synced/catching_up
        // or stalled (the JS mirror checks Number.isFinite for the same reason).
        let base = inputs_from(&table[20]);
        assert_eq!(table[20].9, "synced");
        assert_eq!(sync_state(&SyncInputs { tip_age: Some(f64::NAN), ..base }), "unknown");
        assert_eq!(sync_state(&SyncInputs { tip_age: Some(f64::INFINITY), ..base }), "unknown");
        assert_eq!(sync_state(&SyncInputs { tip_age: Some(f64::NEG_INFINITY), ..base }), "unknown");
        assert_eq!(sync_state(&SyncInputs { tip_stalled: Some(true), tip_age: Some(f64::NAN), ..base }), "unknown");
        // The thresholds are the D1 constants.
        assert_eq!(SAVER_SYNC_TIP_MAX_AGE_SECS, 600.0);
        assert_eq!(SYNC_PROGRESS_STALL_SECS, 900);
        assert_eq!(MANAGER_STATE_FRESH_SECS, 90);
    }

    fn saver_obs_from(r: &(bool, bool, u64, bool, bool, Option<u64>, Option<f64>, Option<bool>, bool, &'static str)) -> SaverObs {
        SaverObs {
            now: 1000,
            install_fresh: Some(false),
            node_running: r.0,
            rpc_ok: r.1,
            height: r.2,
            peers_out: r.5,
            tip_age: r.6,
            stalled: r.7,
            wallet_busy: false,
            voter_voting_recent: false,
            node_user_stopped: false,
            low_storage_stop: r.4,
            running_known: false,
            running: RunningPruneConfig::default(),
            configured: PruneConfig::default(),
            replay_active: r.3,
            progress_stalled: r.8,
        }
    }

    #[test]
    fn saver_caught_up_follows_the_d1_state() {
        for (idx, row) in truth_table().iter().enumerate() {
            let o = saver_obs_from(row);
            assert_eq!(saver_caught_up(&o), row.9 == "synced", "row {idx}: caught_up must equal (state == synced) for {}", row.9);
        }
        // Explicit cases called out by the D1 rule.
        let base = |f: &dyn Fn(&mut SaverObs)| {
            let mut o = saver_obs_from(&truth_table()[20]);
            f(&mut o);
            o
        };
        assert!(saver_caught_up(&base(&|_| {})));
        assert!(!saver_caught_up(&base(&|o| o.peers_out = None)), "missing peers.outbound must never be caught up");
        assert!(!saver_caught_up(&base(&|o| {
            o.stalled = Some(true);
            o.tip_age = Some(3600.0);
        })), "stalled tip older than 600 s is catching up, not synced");
        assert!(!saver_caught_up(&base(&|o| o.progress_stalled = true)), "progress stall is not caught up");
        assert!(!saver_caught_up(&base(&|o| o.replay_active = true)), "a replay is not caught up");
        assert!(saver_caught_up(&base(&|o| {
            o.tip_age = Some(180.0);
            o.peers_out = Some(1);
        })), "tip 180 s old with 1 outbound peer is synced");
        assert!(!saver_caught_up(&base(&|o| o.low_storage_stop = true)), "paused (low storage) is not caught up");
        assert!(!saver_caught_up(&base(&|o| o.stalled = None)), "missing stall data is unknown, not synced");
    }

    #[test]
    fn progress_tracker_900s_resets_on_height_or_pid_change() {
        let t0 = Instant::now();
        let s = |n: u64| t0 + Duration::from_secs(n);
        let mut p = HeightProgress::default();
        assert_eq!(p.observe(Some(10), Some(100), s(0)), Some(0));
        assert_eq!(p.observe(Some(10), Some(100), s(899)), Some(899));
        assert!(p.observe(Some(10), Some(100), s(899)).unwrap() < SYNC_PROGRESS_STALL_SECS);
        assert_eq!(p.observe(Some(10), Some(100), s(900)), Some(900));
        assert!(p.observe(Some(10), Some(100), s(900)).unwrap() >= SYNC_PROGRESS_STALL_SECS);
        // A new height restarts the clock.
        assert_eq!(p.observe(Some(10), Some(101), s(901)), Some(0));
        assert_eq!(p.observe(Some(10), Some(101), s(950)), Some(49));
        // The clock is kept across RPC hiccups (same pid, no answer, then the same height).
        assert_eq!(p.observe(Some(10), None, s(970)), None);
        assert_eq!(p.observe(Some(10), Some(101), s(1000)), Some(99));
        // A pid change (restart) resets the clock.
        assert_eq!(p.observe(Some(11), Some(101), s(1001)), Some(0));
        // z0d gone: no clock and the state is cleared; a re-appearing pid starts fresh.
        assert_eq!(p.observe(None, Some(101), s(1002)), None);
        assert!(p.pid.is_none() && p.since.is_none() && p.height == 0);
        assert_eq!(p.observe(Some(11), Some(101), s(2000)), Some(0));
        // Height 0 / unknown with a running pid: no clock, never stalls.
        assert_eq!(p.observe(Some(12), Some(0), s(3000)), None);
        assert_eq!(p.observe(Some(12), Some(0), s(5000)), None);
        assert_eq!(p.observe(Some(12), Some(5), s(5001)), Some(0));
        assert_eq!(p.observe(Some(12), Some(5), s(5901)), Some(900));
    }

    #[test]
    fn manager_progress_evidence_requires_fresh_matching_state() {
        // Same freshness rule as status(): updated within MANAGER_STATE_FRESH_SECS of now.
        let fresh_of = |m: &J, now: f64| {
            let u = m.get("updated").and_then(|v| v.f()).unwrap_or(0.0);
            u > 0.0 && now >= u && now - u <= MANAGER_STATE_FRESH_SECS as f64
        };
        let ev = |json: &str, now: f64, running: bool, rpc_ok: bool, tip: u64| {
            let m = parse_json(json).unwrap();
            manager_progress_evidence(&m, fresh_of(&m, now), running, rpc_ok, tip)
        };
        let ok950 = r#"{"updated":1000,"stopped":false,"rpc_ok":true,"height":100,"height_unchanged_secs":950}"#;
        assert_eq!(ev(ok950, 1010.0, true, true, 100), Some((true, 950)));
        let ok899 = r#"{"updated":1000,"stopped":false,"rpc_ok":true,"height":100,"height_unchanged_secs":899}"#;
        assert_eq!(ev(ok899, 1010.0, true, true, 100), Some((false, 899)));
        assert_eq!(ev(ok950, 1120.0, true, true, 100), None, "state older than 90 s is ignored");
        assert_eq!(ev(ok950, 1000.0 - 5.0, true, true, 100), None, "future updated is ignored");
        assert_eq!(ev(ok950, 1010.0, true, false, 100), None, "no live getinfo answer");
        assert_eq!(ev(ok950, 1010.0, false, true, 100), None, "no running z0d");
        assert_eq!(ev(ok950, 1010.0, true, true, 99), None, "state describes another height");
        assert_eq!(ev(ok950, 1010.0, true, true, 0), None, "height 0 is not evidence");
        let stopped = r#"{"updated":1000,"stopped":true,"rpc_ok":true,"height":100,"height_unchanged_secs":950}"#;
        assert_eq!(ev(stopped, 1010.0, true, true, 100), None, "a terminal stopped state is not evidence");
        let rpc_false = r#"{"updated":1000,"stopped":false,"rpc_ok":false,"height":100,"height_unchanged_secs":950}"#;
        assert_eq!(ev(rpc_false, 1010.0, true, true, 100), None, "manager.state has no RPC answer");
        let missing = r#"{"updated":1000,"rpc_ok":true,"height":100}"#;
        assert_eq!(ev(missing, 1010.0, true, true, 100), None, "missing height_unchanged_secs");
        let null_hu = r#"{"updated":1000,"stopped":false,"rpc_ok":true,"height":100,"height_unchanged_secs":null}"#;
        assert_eq!(ev(null_hu, 1010.0, true, true, 100), None, "null height_unchanged_secs");
        let neg = r#"{"updated":1000,"stopped":false,"rpc_ok":true,"height":100,"height_unchanged_secs":-1}"#;
        assert_eq!(ev(neg, 1010.0, true, true, 100), None, "negative height_unchanged_secs");
        let no_updated = r#"{"stopped":false,"rpc_ok":true,"height":100,"height_unchanged_secs":950}"#;
        assert_eq!(ev(no_updated, 1010.0, true, true, 100), None, "no updated timestamp => not fresh");
    }

    #[test]
    fn combine_progress_prefers_the_longer_clock() {
        assert_eq!(combine_progress(None, Some((true, 1200))), (true, Some(1200)));
        assert_eq!(combine_progress(Some(10), Some((true, 1200))), (true, Some(1200)));
        assert_eq!(combine_progress(Some(900), None), (true, Some(900)));
        assert_eq!(combine_progress(Some(60), None), (false, Some(60)));
        assert_eq!(combine_progress(None, None), (false, None));
        assert_eq!(combine_progress(Some(60), Some((false, 30))), (false, Some(60)));
        assert_eq!(combine_progress(Some(950), Some((false, 899))), (true, Some(950)), "either clock at/after 900 s stalls, longer clock reported");
        assert_eq!(combine_progress(Some(899), Some((true, 950))), (true, Some(950)));
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;

    fn jset(j: &mut J, key: &str, val: J) {
        if let J::Obj(v) = j {
            if let Some(slot) = v.iter_mut().find(|(k, _)| k == key) {
                slot.1 = val;
            } else {
                v.push((key.to_string(), val));
            }
        }
    }

    fn jsub<'a>(j: &'a mut J, key: &str) -> &'a mut J {
        match j {
            J::Obj(v) => {
                if let Some(i) = v.iter().position(|(k, _)| k == key) {
                    &mut v[i].1
                } else {
                    v.push((key.to_string(), J::Obj(vec![])));
                    &mut v.last_mut().unwrap().1
                }
            }
            _ => panic!("jsub on a non-object"),
        }
    }

    #[test]
    fn finality_params_come_from_getfinality_params_or_are_null() {
        assert_eq!(finality_params_json(None), J::Null);
        assert_eq!(finality_params_json(Some(&parse_json(r#"{"enabled":true}"#).unwrap())), J::Null, "no params object -> null");
        assert_eq!(finality_params_json(Some(&parse_json(r#"{"params":{}}"#).unwrap())), J::Null, "no key_period_blocks -> null");
        assert_eq!(finality_params_json(Some(&parse_json(r#"{"params":{"key_period_blocks":0}}"#).unwrap())), J::Null);
        let j = parse_json(r#"{"enabled":true,"params":{"key_period_blocks":60,"weekly_from":86400,"vote_delay":5}}"#).unwrap();
        let p = finality_params_json(Some(&j));
        assert_eq!(p.get("key_period_blocks").and_then(|v| v.f()), Some(60.0));
        assert_eq!(p.get("weekly_from").and_then(|v| v.f()), Some(86400.0));
        assert!(!p.to_json().contains("vote_delay"), "only the two contract fields are exposed");
        let j = parse_json(r#"{"params":{"key_period_blocks":30}}"#).unwrap();
        let p = finality_params_json(Some(&j));
        assert_eq!(p.get("key_period_blocks").and_then(|v| v.f()), Some(30.0));
        assert_eq!(p.get("weekly_from"), Some(&J::Null));
    }

    fn elig_base() -> (J, J, J, J) {
        let wallet = parse_json(
            r#"{"unlocked":true,"mode":"full","restore_pending":false,"update_pending":false,"busy_job":null,"daemon_starting":false,"daemon_running":false,"recovering":false,"sync":{"balance_stale":false,"error_active":false},"vote_journal":{"status":"ok","confirmed":false,"recoverable":false,"aside":{"present":false,"identical_to_live":null}}}"#,
        )
        .unwrap();
        let voter = parse_json(r#"{"vote_journal":{"status":"ok","confirmed":false,"recoverable":false,"aside":{"present":false,"identical_to_live":null}}}"#).unwrap();
        let node = parse_json(r#"{"running":true,"rpc_ok":true,"sync_state":"synced"}"#).unwrap();
        let backup = parse_json(r#"{"last":{"at":1,"files":2,"bytes":3,"manifest_journal_match":{"wallet":true,"voter":true}}}"#).unwrap();
        (wallet, voter, node, backup)
    }

    const ELIG_REASONS: &[&str] = &[
        "wallet_locked",
        "wallet_not_full",
        "restore_pending",
        "update_pending",
        "busy_job",
        "daemon_starting",
        "daemon_running",
        "journal_host_mismatch_wallet",
        "journal_host_mismatch_voter",
        "journal_not_verified",
        "node_not_synced",
        "node_offline",
        "wallet_sync_stale",
        "keystore_missing",
        "archive_pre_existing",
        "backup_not_current",
        "recovery_running",
    ];

    fn elig(w: &J, v: &J, n: &J, b: &J) -> (bool, Vec<String>) {
        let e = signing_eligibility_json(w, v, n, b, 123);
        let eligible = e.get("eligible").and_then(|x| x.b()).expect("eligible bool");
        let reasons: Vec<String> = match e.get("reasons") {
            Some(J::Arr(a)) => a.iter().map(|r| r.s().expect("reason string").to_string()).collect(),
            other => panic!("reasons must be an array: {other:?}"),
        };
        assert_eq!(e.get("computed_at").and_then(|x| x.f()), Some(123.0));
        assert_eq!(eligible, reasons.is_empty(), "eligible iff reasons is empty");
        for r in &reasons {
            assert!(ELIG_REASONS.contains(&r.as_str()), "reason {r} is not in the contract subset");
        }
        (eligible, reasons)
    }

    #[test]
    fn signing_eligibility_is_eligible_only_when_no_reason_applies() {
        let (w, v, n, b) = elig_base();
        assert_eq!(elig(&w, &v, &n, &b), (true, vec![]));
        let s = |x: &str| J::Str(x.to_string());
        // Wallet state reasons.
        let mut w1 = w.clone();
        jset(&mut w1, "unlocked", J::Bool(false));
        assert_eq!(elig(&w1, &v, &n, &b), (false, vec!["wallet_locked".into()]));
        let mut w1 = w.clone();
        jset(&mut w1, "mode", s("voting-only"));
        assert_eq!(elig(&w1, &v, &n, &b), (false, vec!["wallet_not_full".into()]));
        for (key, reason) in [
            ("restore_pending", "restore_pending"),
            ("update_pending", "update_pending"),
            ("daemon_starting", "daemon_starting"),
            ("daemon_running", "daemon_running"),
            ("recovering", "recovery_running"),
        ] {
            let mut w1 = w.clone();
            jset(&mut w1, key, J::Bool(true));
            assert_eq!(elig(&w1, &v, &n, &b), (false, vec![reason.to_string()]), "{key}");
        }
        let mut w1 = w.clone();
        jset(&mut w1, "busy_job", J::Num(3.0));
        assert_eq!(elig(&w1, &v, &n, &b), (false, vec!["busy_job".into()]));
        let mut w1 = w.clone();
        jset(&mut w1, "keystore_missing", J::Bool(true));
        assert_eq!(elig(&w1, &v, &n, &b), (false, vec!["keystore_missing".into()]));
        // Vote journal reasons: recoverable mismatches (wallet / voter), not verified, archive.
        let mut w1 = w.clone();
        jset(jsub(&mut w1, "vote_journal"), "status", s("host_mismatch"));
        jset(jsub(&mut w1, "vote_journal"), "recoverable", J::Bool(true));
        assert_eq!(elig(&w1, &v, &n, &b), (false, vec!["journal_host_mismatch_wallet".into()]));
        let mut v1 = v.clone();
        jset(jsub(&mut v1, "vote_journal"), "status", s("host_mismatch"));
        jset(jsub(&mut v1, "vote_journal"), "recoverable", J::Bool(true));
        assert_eq!(elig(&w, &v1, &n, &b), (false, vec!["journal_host_mismatch_voter".into()]));
        // Both journals mismatched: both reasons, in wallet-then-voter order.
        assert_eq!(elig(&w1, &v1, &n, &b), (false, vec!["journal_host_mismatch_wallet".into(), "journal_host_mismatch_voter".into()]));
        // A host mismatch with a preserved archive that is not an identical copy.
        let mut w1 = w.clone();
        jset(jsub(&mut w1, "vote_journal"), "status", s("host_mismatch"));
        jset(jsub(&mut w1, "vote_journal"), "recoverable", J::Bool(true));
        jset(jsub(jsub(&mut w1, "vote_journal"), "aside"), "present", J::Bool(true));
        jset(jsub(jsub(&mut w1, "vote_journal"), "aside"), "identical_to_live", J::Bool(false));
        assert_eq!(elig(&w1, &v, &n, &b), (false, vec!["journal_host_mismatch_wallet".into(), "archive_pre_existing".into()]));
        // An identical copy is a resumable archive, not a pre-existing different one.
        jset(jsub(jsub(&mut w1, "vote_journal"), "aside"), "identical_to_live", J::Bool(true));
        assert_eq!(elig(&w1, &v, &n, &b), (false, vec!["journal_host_mismatch_wallet".into()]));
        // Unconfirmed mismatch / unavailable / damaged / wrong chain: journal not verified.
        for st in ["host_mismatch", "unavailable", "damaged", "wrong_chain", "wrong_format", "too_large", "unreadable", "unbound", "host_unverifiable"] {
            let mut w1 = w.clone();
            jset(jsub(&mut w1, "vote_journal"), "status", s(st));
            jset(jsub(&mut w1, "vote_journal"), "recoverable", J::Bool(false));
            assert_eq!(elig(&w1, &v, &n, &b), (false, vec!["journal_not_verified".into()]), "{st}");
        }
        let mut v1 = v.clone();
        jset(jsub(&mut v1, "vote_journal"), "status", s("damaged"));
        assert_eq!(elig(&w, &v1, &n, &b), (false, vec!["journal_not_verified".into()]));
        // Both journals not verified: the reason appears once.
        let mut w1 = w.clone();
        jset(jsub(&mut w1, "vote_journal"), "status", s("unavailable"));
        let mut v1 = v.clone();
        jset(jsub(&mut v1, "vote_journal"), "status", s("unavailable"));
        assert_eq!(elig(&w1, &v1, &n, &b), (false, vec!["journal_not_verified".into()]));
        // A missing journal is not "not verified" (fresh install / no voter).
        let mut w1 = w.clone();
        jset(jsub(&mut w1, "vote_journal"), "status", s("missing"));
        let mut v1 = v.clone();
        jset(jsub(&mut v1, "vote_journal"), "status", s("missing"));
        assert_eq!(elig(&w1, &v1, &n, &b), (true, vec![]));
        // Node reasons.
        let mut n1 = n.clone();
        jset(&mut n1, "running", J::Bool(false));
        jset(&mut n1, "rpc_ok", J::Bool(false));
        jset(&mut n1, "sync_state", s("offline"));
        assert_eq!(elig(&w, &v, &n1, &b), (false, vec!["node_offline".into(), "node_not_synced".into()]));
        let mut n1 = n.clone();
        jset(&mut n1, "sync_state", s("catching_up"));
        assert_eq!(elig(&w, &v, &n1, &b), (false, vec!["node_not_synced".into()]));
        let mut n1 = n.clone();
        jset(&mut n1, "rpc_ok", J::Bool(false));
        assert_eq!(elig(&w, &v, &n1, &b), (false, vec!["node_offline".into()]));
        // Wallet sync stale / errored.
        let mut w1 = w.clone();
        jset(jsub(&mut w1, "sync"), "balance_stale", J::Bool(true));
        assert_eq!(elig(&w1, &v, &n, &b), (false, vec!["wallet_sync_stale".into()]));
        let mut w1 = w.clone();
        jset(jsub(&mut w1, "sync"), "error_active", J::Bool(true));
        assert_eq!(elig(&w1, &v, &n, &b), (false, vec!["wallet_sync_stale".into()]));
        // Backup currency: a journal exists but the manifest is absent or does not match it.
        let mut b1 = b.clone();
        jset(&mut b1, "last", J::Null);
        assert_eq!(elig(&w, &v, &n, &b1), (false, vec!["backup_not_current".into()]));
        let mut b1 = b.clone();
        jset(jsub(jsub(&mut b1, "last"), "manifest_journal_match"), "wallet", J::Bool(false));
        assert_eq!(elig(&w, &v, &n, &b1), (false, vec!["backup_not_current".into()]));
        let mut b1 = b.clone();
        jset(jsub(jsub(&mut b1, "last"), "manifest_journal_match"), "voter", J::Null);
        assert_eq!(elig(&w, &v, &n, &b1), (false, vec!["backup_not_current".into()]), "a present voter journal needs a matching manifest entry");
        // No journal at all (fresh wallet, no voter): no backup requirement.
        let mut w1 = w.clone();
        jset(jsub(&mut w1, "vote_journal"), "status", s("missing"));
        let mut v1 = v.clone();
        jset(jsub(&mut v1, "vote_journal"), "status", s("missing"));
        let mut b1 = b.clone();
        jset(&mut b1, "last", J::Null);
        assert_eq!(elig(&w1, &v1, &n, &b1), (true, vec![]));
        // Several reasons at once are all listed.
        let mut w1 = w.clone();
        jset(&mut w1, "unlocked", J::Bool(false));
        jset(&mut w1, "restore_pending", J::Bool(true));
        let mut b1 = b.clone();
        jset(&mut b1, "last", J::Null);
        assert_eq!(elig(&w1, &v, &n, &b1), (false, vec!["wallet_locked".into(), "restore_pending".into(), "backup_not_current".into()]));
    }

    fn recovery_base(tag: &str) -> (Arc<Base>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("z0-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("logs")).unwrap();
        fs::create_dir_all(dir.join("data/wallet")).unwrap();
        fs::create_dir_all(dir.join("data/voter")).unwrap();
        let b = Arc::new(Base {
            root: dir.clone(),
            token: String::new(),
            dash_token: Mutex::new(String::new()),
            csrf: "test".into(),
            sessions: Mutex::new(HashMap::new()),
            sessions_saved: Mutex::new(0),
            login_fails: Mutex::new((0, 0)),
            ui_html: String::new(),
            classic_html: String::new(),
            cpu: Mutex::new(None),
            storage: StorageMon::default(),
            wallet: Arc::new(wallet::WalletMon::new(&dir)),
            saver_lock: Mutex::new(()),
            progress: Mutex::new(HeightProgress::default()),
            first_seen: Mutex::new(FirstSeen::default()),
        });
        (b, dir)
    }

    /// End-to-end `/api/status` additions on a synthetic base with no binaries/node: the
    /// typed probe falls back to `unavailable`, the manifest comparison uses the live journal
    /// SHA-256, recovery_at/balance freshness follow the state file, and signing eligibility is
    /// derived from the status fields only.
    #[test]
    fn status_includes_vote_journal_backup_eligibility_and_recovery_fields() {
        let (b, dir) = recovery_base("v3-recovery-status");
        let wbytes = b"wallet-journal-synthetic\n";
        let vbytes = b"voter-journal-synthetic\n";
        fs::write(dir.join("data/wallet/z0-wallet.votes"), wbytes).unwrap();
        fs::write(dir.join("data/voter/votes"), vbytes).unwrap();
        let wsha = sha256::sha256_hex(wbytes);
        let vsha = sha256::sha256_hex(vbytes);
        fs::write(
            dir.join("run/backup.last.json"),
            format!(r#"{{"v":1,"at":1767225600,"files":8,"bytes":999,"manifest":{{"data/wallet/z0-wallet.votes":"{wsha}","data/voter/votes":"{vsha}"}}}}"#),
        )
        .unwrap();
        fs::create_dir_all(dir.join("run/vote-journal-recovery")).unwrap();
        fs::write(dir.join("run/vote-journal-recovery/state-wallet.json"), r#"{"v":1,"kind":"wallet","phase":"completed","completed_at":1700000000}"#).unwrap();
        let st = parse_json(&status(&b)).unwrap();
        // Probe objects (unavailable: no z0-wallet binary on this fixture), with dashboard fields.
        let wj = st.get("wallet").and_then(|w| w.get("vote_journal")).expect("wallet.vote_journal");
        assert_eq!(wj.get("status").and_then(|v| v.s()), Some("unavailable"));
        assert_eq!(wj.get("confirmed").and_then(|v| v.b()), Some(false));
        assert_eq!(wj.get("recoverable").and_then(|v| v.b()), Some(false));
        assert_eq!(wj.get("recovery_phase").and_then(|v| v.s()), Some("done"));
        assert_eq!(wj.get("recovery_at").and_then(|v| v.f()), Some(1700000000.0));
        assert_eq!(wj.get("digest"), Some(&J::Null));
        let vj = st.get("voter").and_then(|w| w.get("vote_journal")).expect("voter.vote_journal");
        assert_eq!(vj.get("status").and_then(|v| v.s()), Some("unavailable"));
        assert_eq!(vj.get("recoverable").and_then(|v| v.b()), Some(false));
        assert_eq!(vj.get("recovery_phase"), Some(&J::Null));
        assert_eq!(vj.get("recovery_at"), Some(&J::Null));
        // Wallet additions.
        let wallet = st.get("wallet").unwrap();
        assert_eq!(wallet.get("update_pending").and_then(|v| v.b()), Some(false));
        assert_eq!(wallet.get("recovering").and_then(|v| v.b()), Some(false));
        assert_eq!(wallet.get("recovery_at").and_then(|v| v.f()), Some(1700000000.0));
        assert_eq!(wallet.get("balance_fresh_after_recovery").and_then(|v| v.b()), Some(false), "no get_balance at/after recovery yet");
        let dp = wallet.get("daemon_progress").expect("wallet.daemon_progress");
        assert_eq!(dp.get("last_attested_epoch"), Some(&J::Null));
        assert_eq!(dp.get("last_attested_at"), Some(&J::Null));
        assert_eq!(dp.get("registration_pending").and_then(|v| v.b()), Some(false));
        assert_eq!(dp.get("last_message"), Some(&J::Null));
        // finality.params: no node answer -> null.
        assert_eq!(st.get("finality").and_then(|f| f.get("params")), Some(&J::Null));
        // backup: both manifest entries match the live files.
        let last = st.get("backup").and_then(|x| x.get("last")).expect("backup.last");
        assert_eq!(last.get("at").and_then(|v| v.f()), Some(1767225600.0));
        assert_eq!(last.get("files").and_then(|v| v.f()), Some(8.0));
        assert_eq!(last.get("bytes").and_then(|v| v.f()), Some(999.0));
        let m = last.get("manifest_journal_match").unwrap();
        assert_eq!(m.get("wallet").and_then(|v| v.b()), Some(true));
        assert_eq!(m.get("voter").and_then(|v| v.b()), Some(true));
        // signing eligibility: derived from the status fields only.
        let se = st.get("signing_eligibility").expect("signing_eligibility");
        assert_eq!(se.get("eligible").and_then(|v| v.b()), Some(false));
        let reasons: Vec<String> = match se.get("reasons") {
            Some(J::Arr(a)) => a.iter().map(|r| r.s().unwrap().to_string()).collect(),
            _ => panic!("reasons"),
        };
        assert_eq!(
            reasons,
            vec!["wallet_locked", "wallet_not_full", "journal_not_verified", "node_offline", "node_not_synced"],
            "no backup_not_current (manifest matches) and no wallet_sync_stale while locked"
        );
        assert!(se.get("computed_at").and_then(|v| v.f()).is_some());
        // Voter journal bytes change -> the manifest no longer matches it; update.pending is
        // reported in the wallet block and as an eligibility reason.
        fs::write(dir.join("data/voter/votes"), b"changed voter journal\n").unwrap();
        fs::write(dir.join("run/update.pending"), "nonce\n").unwrap();
        let st2 = parse_json(&status(&b)).unwrap();
        let last2 = st2.get("backup").and_then(|x| x.get("last")).unwrap();
        assert_eq!(last2.get("manifest_journal_match").and_then(|x| x.get("wallet")).and_then(|v| v.b()), Some(true));
        assert_eq!(last2.get("manifest_journal_match").and_then(|x| x.get("voter")).and_then(|v| v.b()), Some(false));
        assert_eq!(st2.get("wallet").and_then(|w| w.get("update_pending")).and_then(|v| v.b()), Some(true));
        let reasons2: Vec<String> = match st2.get("signing_eligibility").and_then(|s| s.get("reasons")) {
            Some(J::Arr(a)) => a.iter().map(|r| r.s().unwrap().to_string()).collect(),
            _ => panic!("reasons"),
        };
        assert!(reasons2.contains(&"backup_not_current".to_string()), "{reasons2:?}");
        assert!(reasons2.contains(&"update_pending".to_string()), "{reasons2:?}");
        // The existing status fields are unchanged by the additive fields.
        assert!(st2.get("node").is_some() && st2.get("storage").is_some() && st2.get("system").is_some() && st2.get("staking").is_some());
        // No wallet status string leaks paths or credentials from the new fields.
        let new_fields = format!(
            "{}{}{}",
            st.get("wallet").and_then(|w| w.get("vote_journal")).unwrap().to_json(),
            st.get("voter").and_then(|w| w.get("vote_journal")).unwrap().to_json(),
            st.get("signing_eligibility").unwrap().to_json()
        );
        assert!(!new_fields.contains("z0-wallet.votes") && !new_fields.contains("/data/") && !new_fields.contains("last_error"), "{new_fields}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn redact_wallet_status_fields_also_masks_daemon_progress_last_message() {
        let token = "tok0123456789abcdef0123456789abcdef01234567";
        let mut j = parse_json(&format!(
            r#"{{"daemon_progress":{{"last_attested_epoch":3,"last_attested_at":10,"registration_pending":false,"last_message":"height 5: bond #1 vote: Bearer {token}"}},"last_error":null}}"#
        ))
        .unwrap();
        redact_wallet_status_fields(&mut j, &[token.to_string()]);
        let out = j.to_json();
        assert!(!out.contains(token), "{out}");
        assert_eq!(
            j.get("daemon_progress").and_then(|d| d.get("last_message")).and_then(|v| v.s()),
            Some("height 5: bond #1 vote: Bearer [redacted]")
        );
        assert_eq!(j.get("daemon_progress").and_then(|d| d.get("last_attested_epoch")).and_then(|v| v.f()), Some(3.0));
    }
}

#[cfg(test)]
mod acc_routes_tests {
    use super::*;

    fn acc_test_base(tag: &str) -> (Arc<Base>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("z0-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("logs")).unwrap();
        fs::create_dir_all(dir.join("data")).unwrap();
        let b = Arc::new(Base {
            root: dir.clone(),
            token: String::new(),
            dash_token: Mutex::new(String::new()),
            csrf: "test".into(),
            sessions: Mutex::new(HashMap::new()),
            sessions_saved: Mutex::new(0),
            login_fails: Mutex::new((0, 0)),
            ui_html: String::new(),
            classic_html: String::new(),
            cpu: Mutex::new(None),
            storage: StorageMon::default(),
            wallet: Arc::new(wallet::WalletMon::new(&dir)),
            saver_lock: Mutex::new(()),
            progress: Mutex::new(HeightProgress::default()),
            first_seen: Mutex::new(FirstSeen::default()),
        });
        (b, dir)
    }

    /// Synthetic public v2 wallet header (no keys, empty ciphertext) carrying a header salt.
    fn acc_write_wallet_header(dir: &Path, salt: &str) {
        fs::create_dir_all(dir.join("data/wallet")).unwrap();
        fs::write(
            dir.join("data/wallet/z0-wallet.json"),
            format!(
                r#"{{"format":"z0-wallet","version":2,"network":"z0-main","kdf":"argon2id-v19","m_cost_kib":65536,"t_cost":3,"p_cost":1,"salt":"{salt}","nonce":"000102030405060708090a0b","ciphertext":""}}"#
            ),
        )
        .unwrap();
    }

    fn acc_json(s: &str) -> J {
        parse_json(s).unwrap_or_else(|e| panic!("invalid JSON: {e}: {s}"))
    }

    /// Minimal blocks.z0 image (magic + records of (kind, height, payload len)), same layout
    /// as the `tests::min_store` helper.
    fn acc_min_store(recs: &[(u8, u64, u64)]) -> Vec<u8> {
        let mut v = BLOCKS_MAGIC.to_vec();
        for &(kind, height, len) in recs {
            let mut payload = vec![0u8; len as usize];
            payload[0] = kind;
            payload[70..78].copy_from_slice(&height.to_le_bytes());
            v.extend_from_slice(&len.to_be_bytes());
            v.extend_from_slice(&payload);
            v.extend_from_slice(&[0u8; 64]);
        }
        v
    }

    #[test]
    fn wallet_identity_derivation_and_fail_closed_binding() {
        let (b, dir) = acc_test_base("acc-identity");
        // No wallet file yet -> no identity.
        assert_eq!(b.wallet.identity_basis(), "");
        acc_write_wallet_header(&dir, "0011223344556677");
        let id1 = b.wallet.identity_basis();
        assert!(id1.starts_with("z0w1:"), "{id1}");
        assert_eq!(id1.len(), 37);
        assert_eq!(id1, b.wallet.identity_basis(), "deterministic");
        assert!(!id1.contains("0011223344556677"), "raw salt is never exposed");
        // A persisted identity written on first unlock (same value) keeps matching.
        fs::write(dir.join("run/wallet.identity"), format!("{id1}\n")).unwrap();
        assert_eq!(b.wallet.identity_basis(), id1);
        // A corrupt identity file fails closed.
        fs::write(dir.join("run/wallet.identity"), "not valid identity!!\n").unwrap();
        assert_eq!(b.wallet.identity_basis(), "");
        // A persisted identity from another wallet (different salt) fails closed.
        fs::write(dir.join("run/wallet.identity"), "z0w1:0123456789abcdef0123456789abcdef\n").unwrap();
        assert_eq!(b.wallet.identity_basis(), "");
        fs::remove_file(dir.join("run/wallet.identity")).unwrap();
        // A different wallet file derives a different identity.
        acc_write_wallet_header(&dir, "8899aabbccddeeff");
        let id2 = b.wallet.identity_basis();
        assert!(id2.starts_with("z0w1:") && id2 != id1);
        // Restore pending fails closed regardless of the wallet file.
        fs::write(dir.join("run/restore.pending.json"), "{}").unwrap();
        assert_eq!(b.wallet.identity_basis(), "");
        fs::remove_file(dir.join("run/restore.pending.json")).unwrap();
        // No wallet -> no identity.
        fs::remove_file(dir.join("data/wallet/z0-wallet.json")).unwrap();
        assert_eq!(b.wallet.identity_basis(), "");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn autostake_status_defaults_and_fresh_auth_gates() {
        let (b, dir) = acc_test_base("acc-auto-defaults");
        // Without any wallet the engine still reports a fail-closed "off" status.
        let st = acc_json(&acc_autostake_status_json(&b, 1000));
        assert_eq!(st.get("auto").and_then(|v| v.b()), Some(false));
        assert_eq!(st.get("auto_state").and_then(|v| v.s()), Some("off"));
        assert_eq!(st.get("authorised").and_then(|v| v.b()), Some(false));
        assert_eq!(st.get("spending_locked").and_then(|v| v.b()), Some(true));
        assert_eq!(st.get("fee_limit_z0").and_then(|v| v.s()), Some("0"));
        let raw = acc_autostake_status_json(&b, 1000);
        assert!(raw.contains("\"threshold_atoms\":11000000000"), "{raw}");
        assert!(raw.contains("\"bond_atoms\":10000000000"), "{raw}");
        assert!(raw.contains("\"background_permission\":false"), "{raw}");
        assert!(raw.contains("\"locked_capability\":false"), "{raw}");

        acc_write_wallet_header(&dir, "0011223344556677");
        // Enable without the fresh-auth window is refused and persists nothing.
        let e = acc_route_autostake_enable(&b, r#"{"term":"open"}"#, false, 2000).unwrap_err();
        assert!(e.contains("reauth required"), "{e}");
        assert!(!dir.join("run/autostake.json").exists());
        // Invalid term / fee limits are rejected.
        let e = acc_route_autostake_enable(&b, r#"{"term":"30"}"#, true, 2000).unwrap_err();
        assert!(e.contains("open-ended term"), "{e}");
        let e = acc_route_autostake_enable(&b, r#"{"max_fee_atoms":1000000,"max_fee_z0":"0.02"}"#, true, 2000).unwrap_err();
        assert!(e.contains("disagree"), "{e}");
        let e = acc_route_autostake_enable(&b, r#"{"max_fee_atoms":1000000001}"#, true, 2000).unwrap_err();
        assert!(e.contains("cap"), "{e}");
        let e = acc_route_autostake_enable(&b, r#"{"max_fee_z0":"1.234567890"}"#, true, 2000).unwrap_err();
        assert!(!e.is_empty());
        // Enable with fresh auth succeeds, binds to the wallet identity, persists 0600.
        let out = acc_route_autostake_enable(&b, r#"{"term":"open","max_fee_atoms":1000000,"max_fee_z0":"0.01"}"#, true, 2000).unwrap();
        let st = acc_json(&out);
        assert_eq!(st.get("auto").and_then(|v| v.b()), Some(true));
        assert_eq!(st.get("authorised").and_then(|v| v.b()), Some(true));
        assert_eq!(st.get("term").and_then(|v| v.s()), Some("open"));
        assert_eq!(st.get("fee_limit_z0").and_then(|v| v.s()), Some("0.01"));
        let id = b.wallet.identity_basis();
        let short = st.get("wallet_identity").and_then(|v| v.s()).unwrap_or("");
        assert!(short.starts_with("z0w1:") && short.contains('…'), "{short}");
        let persisted = fs::read_to_string(dir.join("run/autostake.json")).unwrap();
        let pj = acc_json(&persisted);
        assert_eq!(pj.get("settings").and_then(|s| s.get("identity")).and_then(|v| v.s()), Some(id.as_str()));
        assert_eq!(pj.get("settings").and_then(|s| s.get("background_permission")).and_then(|v| v.b()), Some(false));
        assert_eq!(pj.get("settings").and_then(|s| s.get("max_fee_atoms")).and_then(|v| v.f()), Some(1_000_000.0));
        // Missing/corrupt engine file fails closed to a fresh engine (never a panic).
        fs::write(dir.join("run/autostake.json"), "{not json").unwrap();
        let st = acc_json(&acc_autostake_status_json(&b, 2010));
        assert_eq!(st.get("auto").and_then(|v| v.b()), Some(false));
        assert!(dir.join("run/autostake.json.corrupt").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn autostake_fee_disable_and_identity_fail_closed() {
        let (b, dir) = acc_test_base("acc-auto-fee");
        acc_write_wallet_header(&dir, "0011223344556677");
        acc_route_autostake_enable(&b, r#"{"term":"open","max_fee_atoms":0}"#, true, 3000).unwrap();
        // Fee update requires the fresh-auth window.
        let e = acc_route_autostake_fee(&b, r#"{"max_fee_atoms":500}"#, false, 3010).unwrap_err();
        assert!(e.contains("reauth required"), "{e}");
        let e = acc_route_autostake_fee(&b, r#"{}"#, true, 3010).unwrap_err();
        assert!(e.contains("required"), "{e}");
        let st = acc_json(&acc_route_autostake_fee(&b, r#"{"max_fee_z0":"0.005"}"#, true, 3010).unwrap());
        assert_eq!(st.get("auto").and_then(|v| v.b()), Some(true));
        assert_eq!(st.get("authorised").and_then(|v| v.b()), Some(true));
        assert_eq!(st.get("max_fee_atoms").and_then(|v| v.f()), Some(500_000.0));
        assert_eq!(st.get("fee_limit_z0").and_then(|v| v.s()), Some("0.005"));
        // Max cap is 10 Z0.
        let st = acc_json(&acc_route_autostake_fee(&b, r#"{"max_fee_z0":"10"}"#, true, 3011).unwrap());
        assert_eq!(st.get("fee_limit_z0").and_then(|v| v.s()), Some("10"));
        // Identity change fails closed: a different wallet salt disables the authorisation.
        acc_write_wallet_header(&dir, "ffeeddccbbaa9988");
        let e = acc_route_autostake_fee(&b, r#"{"max_fee_atoms":0}"#, true, 3020).unwrap_err();
        assert!(e.contains("identity changed"), "{e}");
        let raw = fs::read_to_string(dir.join("run/autostake.json")).unwrap();
        assert!(raw.contains("\"enabled\":false"), "{raw}");
        assert!(acc_autostake_status_json(&b, 3021).contains("\"auto\":false"));
        // Restore the original wallet: the authorisation stays revoked until re-enabled.
        acc_write_wallet_header(&dir, "0011223344556677");
        let st = acc_json(&acc_autostake_status_json(&b, 3030));
        assert_eq!(st.get("auto").and_then(|v| v.b()), Some(false));
        assert_eq!(st.get("authorised").and_then(|v| v.b()), Some(false));
        // Re-enable, then disable: always allowed (no fresh auth needed), no signature.
        acc_route_autostake_enable(&b, r#"{"term":"open"}"#, true, 3040).unwrap();
        let st = acc_json(&acc_route_autostake_disable(&b, 3050).unwrap());
        assert_eq!(st.get("auto").and_then(|v| v.b()), Some(false));
        assert_eq!(st.get("authorised").and_then(|v| v.b()), Some(false));
        // Prepare/commit guards: missing fresh auth, locked wallet.
        let e = acc_route_autostake_prepare(&b, "{}", false, true, 3060).unwrap_err();
        assert!(e.contains("reauth required"), "{e}");
        let e = acc_route_autostake_prepare(&b, "{}", true, false, 3060).unwrap_err();
        assert!(e.contains("unlock the wallet"), "{e}");
        let e = acc_route_autostake_commit(&b, "{}", false, true, 3060).unwrap_err();
        assert!(e.contains("reauth required"), "{e}");
        let e = acc_route_autostake_commit(&b, "{}", true, false, 3060).unwrap_err();
        assert!(e.contains("unlock the wallet"), "{e}");
        // Cancel is always allowed (no proposal -> cancelled false).
        let st = acc_json(&acc_route_autostake_cancel(&b, 3070));
        assert_eq!(st.get("ok").and_then(|v| v.b()), Some(true));
        assert_eq!(st.get("cancelled").and_then(|v| v.b()), Some(false));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn watch_status_snapshot_states_settings_and_identity_fail_closed() {
        let (b, dir) = acc_test_base("acc-watch");
        acc_write_wallet_header(&dir, "0011223344556677");
        let id1 = b.wallet.identity_basis();
        let now = 1_800_000_000u64;
        // Defaults: disabled -> Cached / Yellow, no numbers, spending locked.
        let w = acc_json(&acc_watch_view(&b, now, None).json);
        assert_eq!(w.get("ok").and_then(|v| v.b()), Some(true));
        assert_eq!(w.get("watch").and_then(|v| v.b()), Some(false));
        assert_eq!(w.get("auto").and_then(|v| v.b()), Some(false));
        assert_eq!(w.get("fallback_seconds").and_then(|v| v.f()), Some(60.0));
        assert_eq!(w.get("alerts").and_then(|v| v.b()), Some(false));
        assert_eq!(w.get("spending_locked").and_then(|v| v.b()), Some(true));
        assert_eq!(w.get("balance_state").and_then(|v| v.s()), Some("cached"));
        assert_eq!(w.get("indicator").and_then(|v| v.s()), Some("yellow"));
        assert_eq!(w.get("eye_open").and_then(|v| v.b()), Some(false));
        assert_eq!(w.get("spendable_atoms"), Some(&J::Null));
        assert_eq!(w.get("permission").and_then(|v| v.s()), Some("unknown"), "permission is never fabricated as granted");
        assert_eq!(w.get("fields").and_then(|v| v.idx(0)).and_then(|f| f.get("source")).and_then(|v| v.s()), Some("unavailable"));
        // Enable requires fresh auth and persists nothing when refused.
        let e = acc_route_watch_enable(&b, r#"{"fallback_seconds":45}"#, false, now).unwrap_err();
        assert!(e.contains("reauth required"), "{e}");
        assert!(!dir.join("run/watch.json").exists());
        // Enable succeeds: saved settings, no scanner material -> Unavailable/Red + notice.
        let out = acc_route_watch_enable(&b, r#"{"fallback_seconds":45}"#, true, now).unwrap();
        let w = acc_json(&out);
        assert_eq!(w.get("watch").and_then(|v| v.b()), Some(true));
        assert_eq!(w.get("fallback_seconds").and_then(|v| v.f()), Some(45.0));
        assert_eq!(w.get("balance_state").and_then(|v| v.s()), Some("unavailable"));
        assert_eq!(w.get("indicator").and_then(|v| v.s()), Some("red"));
        assert_eq!(w.get("scanner_ready").and_then(|v| v.b()), Some(false));
        assert!(w.get("notice").and_then(|v| v.s()).unwrap_or("").contains("scanner"));
        assert!(w.get("status_text").and_then(|v| v.s()).unwrap_or("").contains("scanner is not running"));
        assert!(fs::read_to_string(dir.join("run/watch.json")).unwrap().contains(&b.wallet.identity_basis()));
        // fallback route requires fresh auth; clamps to 30..600 and re-arms the window.
        assert!(acc_route_watch_fallback(&b, r#"{"fallback_seconds":10}"#, false, now).unwrap_err().contains("reauth required"));
        let w = acc_json(&acc_route_watch_fallback(&b, r#"{"fallback_seconds":10}"#, true, now).unwrap());
        assert_eq!(w.get("fallback_seconds").and_then(|v| v.f()), Some(30.0));
        let w = acc_json(&acc_route_watch_fallback(&b, r#"{"fallback_seconds":9999}"#, true, now).unwrap());
        assert_eq!(w.get("fallback_seconds").and_then(|v| v.f()), Some(600.0));
        let w = acc_json(&acc_route_watch_fallback(&b, r#"{"fallback_seconds":60}"#, true, now).unwrap());
        assert_eq!(w.get("fallback_seconds").and_then(|v| v.f()), Some(60.0));
        // A canonical fresh full-view snapshot -> Live / Green with exact integer atoms, but the
        // eye stays closed while spending is locked.
        let snap = format!(
            r#"{{"version":1,"watch":false,"view_level":"full","connected":true,"canonical":true,"node_height":1234,"scan_height":1234,"node_tip_hash":"aa","scan_tip_hash":"aa","last_good_height":1234,"last_good_hash":"aa","snapshot_at":{now},"ledger":{{"spendable_atoms":11000000000,"immature_atoms":500000000,"bonded_atoms":130000000000,"bond_count":13,"pending_change_atoms":7,"pending_out_atoms":3,"deposits_atoms":1,"mining_rewards_atoms":2,"staking_rewards_atoms":4,"note_count":5}}}}"#
        );
        // alerts permission is reflected in the watch status contract.
        fs::write(dir.join("run/alerts.json"), r#"{"version":1,"notifications":false,"permission":"denied"}"#).unwrap();
        fs::write(dir.join("run/watch.snapshot.json"), &snap).unwrap();
        let view = acc_watch_view(&b, now + 5, None);
        let w = acc_json(&view.json);
        assert_eq!(w.get("watch").and_then(|v| v.b()), Some(true), "settings decide watch, not the snapshot");
        assert_eq!(w.get("balance_state").and_then(|v| v.s()), Some("live"));
        assert_eq!(w.get("indicator").and_then(|v| v.s()), Some("green"));
        assert_eq!(w.get("balance_eligible").and_then(|v| v.b()), Some(true));
        assert_eq!(w.get("eye_open").and_then(|v| v.b()), Some(false));
        assert_eq!(w.get("spendable_atoms").and_then(|v| v.f()), Some(11_000_000_000.0));
        assert_eq!(w.get("bonded_atoms").and_then(|v| v.f()), Some(130_000_000_000.0));
        assert_eq!(w.get("total_atoms").and_then(|v| v.f()), Some(141_500_000_000.0), "total = spendable + immature + bonded only");
        assert_eq!(w.get("bond_count").and_then(|v| v.f()), Some(13.0));
        assert_eq!(w.get("pending_change_atoms").and_then(|v| v.f()), Some(7.0));
        assert_eq!(w.get("pending_out_atoms").and_then(|v| v.f()), Some(3.0));
        assert_eq!(w.get("permission").and_then(|v| v.s()), Some("denied"));
        assert_eq!(w.get("view_level").and_then(|v| v.s()), Some("full"));
        assert_eq!(w.get("fields").and_then(|v| v.idx(0)).and_then(|f| f.get("source")).and_then(|v| v.s()), Some("full_view"));
        assert!(view.json.contains("\"spendable_atoms\":11000000000"), "exact integer emitted");
        assert_eq!(view.spendable_atoms, Some(11_000_000_000));
        // Unlocked wallet + unlocked screen would open the eye (eye rule stays in viewwatch).
        let w_open = acc_json(&acc_watch_view(&b, now + 5, Some(true)).json);
        assert_eq!(w_open.get("spending_locked").and_then(|v| v.b()), Some(false));
        // Expired snapshot -> Stale / Yellow with no fresh numbers.
        let w = acc_json(&acc_watch_view(&b, now + 1000, None).json);
        assert_eq!(w.get("balance_state").and_then(|v| v.s()), Some("stale"));
        assert_eq!(w.get("indicator").and_then(|v| v.s()), Some("yellow"));
        assert_eq!(w.get("spendable_atoms"), Some(&J::Null));
        // Incoming-only view -> Unavailable / Red (upper bound only).
        fs::write(dir.join("run/watch.snapshot.json"), snap.replace("\"full\"", "\"incoming\"")).unwrap();
        let w = acc_json(&acc_watch_view(&b, now + 5, None).json);
        assert_eq!(w.get("balance_state").and_then(|v| v.s()), Some("unavailable"));
        assert_eq!(w.get("indicator").and_then(|v| v.s()), Some("red"));
        // Corrupt snapshot -> absent -> Unavailable / Red with the scanner notice.
        fs::write(dir.join("run/watch.snapshot.json"), "{broken").unwrap();
        let w = acc_json(&acc_watch_view(&b, now + 5, None).json);
        assert_eq!(w.get("balance_state").and_then(|v| v.s()), Some("unavailable"));
        assert!(w.get("status_text").and_then(|v| v.s()).unwrap_or("").contains("scanner is not running"));
        // Identity mismatch fails closed: monitoring is disabled on the evaluated copy.
        fs::write(dir.join("run/watch.snapshot.json"), &snap).unwrap();
        acc_write_wallet_header(&dir, "ffeeddccbbaa9988");
        let view2 = acc_watch_view(&b, now + 5, None);
        let w = acc_json(&view2.json);
        assert_eq!(w.get("watch").and_then(|v| v.b()), Some(false));
        assert_eq!(w.get("balance_state").and_then(|v| v.s()), Some("cached"));
        assert_eq!(view2.live, false);
        assert_eq!(view2.spendable_atoms, None);
        // An enrolment bound to another identity is never silently re-bound by enable/fallback.
        let e = acc_route_watch_enable(&b, r#"{"fallback_seconds":60}"#, true, now + 6).unwrap_err();
        assert!(e.contains("identity changed"), "{e}");
        let stored = acc_json(&fs::read_to_string(dir.join("run/watch.json")).unwrap());
        assert_eq!(stored.get("bound_identity").and_then(|v| v.s()), Some(id1.as_str()), "stored binding untouched");
        acc_write_wallet_header(&dir, "0011223344556677");
        // Disable: always allowed, wipes the dashboard snapshot, records secret_accessible false,
        // and leaves a Java-owned sealed file untouched.
        fs::write(dir.join("run/watch.sealed"), b"sealed-view-material").unwrap();
        let w = acc_json(&acc_route_watch_disable(&b, now + 10).unwrap());
        assert_eq!(w.get("watch").and_then(|v| v.b()), Some(false));
        assert_eq!(w.get("secret_accessible").and_then(|v| v.b()), Some(false));
        assert_eq!(w.get("balance_state").and_then(|v| v.s()), Some("cached"));
        assert!(!dir.join("run/watch.snapshot.json").exists());
        assert!(dir.join("run/watch.sealed").exists(), "the sealed file belongs to ViewVault");
        // Fallback while disabled is stored (clamped) without enabling monitoring.
        let w = acc_json(&acc_route_watch_fallback(&b, r#"{"fallback_seconds":5}"#, true, now + 11).unwrap());
        assert_eq!(w.get("watch").and_then(|v| v.b()), Some(false));
        assert_eq!(w.get("fallback_seconds").and_then(|v| v.f()), Some(30.0));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn alerts_status_redaction_and_settings_persistence() {
        let (b, dir) = acc_test_base("acc-alerts");
        let a = acc_json(&acc_alerts_status_json(&dir));
        assert_eq!(a.get("ok").and_then(|v| v.b()), Some(true));
        assert_eq!(a.get("notifications").and_then(|v| v.b()), Some(false));
        assert_eq!(a.get("permission").and_then(|v| v.s()), Some("unknown"), "permission defaults to unknown, never granted");
        assert_eq!(a.get("system_blocked").and_then(|v| v.b()), Some(false));
        assert_eq!(a.get("unique_event_count").and_then(|v| v.f()), Some(0.0));
        assert_eq!(a.get("duplicates").and_then(|v| v.f()), Some(0.0));
        assert_eq!(a.get("system_alerts").and_then(|v| v.f()), Some(0.0));
        assert_eq!(a.get("history").and_then(|v| v.idx(0)), None);
        // A persisted doc with sensitive-looking stored fields: the API maps entries to the
        // generic public title/body (redacted per alerts policy) and dedupes by (kind, id).
        fs::write(
            dir.join("run/alerts.json"),
            r#"{"version":1,"notifications":false,"permission":"denied","system_blocked":true,"duplicates":2,"system_alerts":0,
                "history":[
                  {"id":"evt-1","kind":"deposit","at":1700000000,"amount_z0":"123.45678901","title":"secret title","body":"secret body z0addr txid"},
                  {"id":"evt-1","kind":"deposit","at":1700000001,"amount_z0":"9"},
                  {"id":"evt-2","kind":"bond_confirmed","at":1700000002,"amount_z0":"100"},
                  {"id":"evt-3","kind":"restart","at":1700000003},
                  {"id":"evt-4","kind":"monitor_failed","at":1700000004}
                ]}"#,
        )
        .unwrap();
        let raw = acc_alerts_status_json(&dir);
        assert!(!raw.contains("123.45678901"), "{raw}");
        assert!(!raw.contains("secret title") && !raw.contains("secret body") && !raw.contains("z0addr"), "{raw}");
        let a = acc_json(&raw);
        assert_eq!(a.get("permission").and_then(|v| v.s()), Some("denied"));
        assert_eq!(a.get("system_blocked").and_then(|v| v.b()), Some(true));
        assert_eq!(a.get("unique_event_count").and_then(|v| v.f()), Some(3.0));
        assert_eq!(a.get("duplicates").and_then(|v| v.f()), Some(2.0));
        let hist = a.get("history").and_then(|v| match v { J::Arr(x) => Some(x.clone()), _ => None }).unwrap();
        assert_eq!(hist.len(), 4);
        assert_eq!(hist[0].get("kind").and_then(|v| v.s()), Some("deposit"));
        assert_eq!(hist[0].get("title").and_then(|v| v.s()), Some("New deposit"));
        assert_eq!(hist[0].get("body").and_then(|v| v.s()), Some("Open the app to view your updated balance."));
        assert_eq!(hist[0].get("at").and_then(|v| v.f()), Some(1_700_000_000.0));
        assert_eq!(hist[2].get("title").and_then(|v| v.s()), Some("Bond created"));
        // Enabling requires fresh auth and persists nothing when refused.
        let e = acc_route_alerts_settings(&b, r#"{"notifications":true}"#, false, 100).unwrap_err();
        assert!(e.contains("reauth required"), "{e}");
        assert!(!fs::read_to_string(dir.join("run/alerts.json")).unwrap().contains("\"notifications\":true"));
        // Malformed body / missing field.
        assert!(acc_route_alerts_settings(&b, r#"{"notifications":"yes"}"#, true, 100).unwrap_err().contains("notifications"));
        // Enable with fresh auth preserves the app-written history/permission fields.
        let a = acc_json(&acc_route_alerts_settings(&b, r#"{"notifications":true}"#, true, 100).unwrap());
        assert_eq!(a.get("notifications").and_then(|v| v.b()), Some(true));
        assert_eq!(a.get("permission").and_then(|v| v.s()), Some("denied"));
        assert_eq!(a.get("history").and_then(|v| v.idx(0)).and_then(|h| h.get("kind")).and_then(|v| v.s()), Some("deposit"));
        let on_disk = acc_json(&fs::read_to_string(dir.join("run/alerts.json")).unwrap());
        assert_eq!(on_disk.get("notifications").and_then(|v| v.b()), Some(true));
        assert_eq!(on_disk.get("history").and_then(|v| v.idx(0)).and_then(|h| h.get("amount_z0")).and_then(|v| v.s()), Some("123.45678901"), "stored history is preserved");
        // Disabling is always allowed without fresh auth.
        let a = acc_json(&acc_route_alerts_settings(&b, r#"{"notifications":false}"#, false, 101).unwrap());
        assert_eq!(a.get("notifications").and_then(|v| v.b()), Some(false));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bond_cache_parse_reconcile_and_state_transitions() {
        let out = "height 47546 epoch 16; window 46140..48959 (open); eligible weight 161600.00000000 Z0\n\
                   pending stake queue: 1 bond(s) not created yet: 1 x 100.00000000 Z0\n\
                   #0   100.00000000 Z0 open  from epoch 16  active    claims 0 (0.00000000 Z0)  missed 0\n\
                   #1   100.00000000 Z0 open  from epoch 16  pending activation    claims 0 (0.00000000 Z0)  missed 0\n\
                   #2 1,000.00000000 Z0 term   4  epochs 16..19  exit from 20  active  claims 1 (2.50000000 Z0)  missed 0\n\
                   no bonds\n";
        let l = acc_parse_bond_rows(out);
        assert_eq!(l.height, Some(47546));
        assert_eq!(l.count, 3);
        assert_eq!(l.count_100z0, 2);
        assert_eq!(l.sum_atoms, 120_000_000_000);
        assert_eq!(acc_parse_bond_rows("no bonds\n").count, 0);
        assert_eq!(acc_parse_bond_rows("").height, None);

        let (_, dir) = acc_test_base("acc-reconcile");
        let mut e = autobond::Engine::new();
        e.enable("z0w1:testidentity", "open", 0, true, 100).unwrap();
        let mut ins = autobond::BondInputs::default();
        ins.auto = true;
        ins.authorised = true;
        ins.term_approved = true;
        ins.online = true;
        ins.fresh = true;
        ins.tip_matches = true;
        ins.spending_locked = true;
        ins.free_spendable_atoms = autobond::THRESHOLD_ATOMS;
        ins.prepared_note = true;
        let ev = e.queue_proposal(&ins, 100, "tipA").unwrap();
        assert_eq!(ev.state, autobond::AutoState::Approval);
        let pv = e.prepare_approval(&ins, true, 101).unwrap();
        assert!(!pv.preview_changed);
        let c = e.commit_approval(&ins, true, false, 102).unwrap();
        assert_eq!(c.intent_id, 1);
        assert_eq!(c.plan.bond_atoms, autobond::BOND_ATOMS);
        assert_eq!(e.pending.as_ref().map(|p| p.state), Some(autobond::IntentState::Submitting));
        acc_persist_engine(&dir, &e).unwrap();
        acc_save_bonds_before(&dir, 1, Some((true, Vec::new())), 102).unwrap();
        // Cache fetched BEFORE the approval cannot confirm.
        fs::write(dir.join("run/wallet.bonds.json"), r#"{"at":50,"out":"height 500 epoch 1; window 1..2 (open); eligible weight 0 Z0\n#0  100.00000000 Z0 open from epoch 1 active claims 0 (0 Z0) missed 0\n"}"#).unwrap();
        assert!(!acc_reconcile_engine(&dir, &mut e, 103, false), "a running Submitting job is never resolved early");
        assert_eq!(e.pending.as_ref().map(|p| p.state), Some(autobond::IntentState::Submitting));
        // A freshly approved Submitting intent stays Submitting inside the 120 s grace window
        // even with no job marker (a status poll can never wedge it to Unknown).
        assert!(!acc_reconcile_engine(&dir, &mut e, 180, true));
        assert_eq!(e.pending.as_ref().map(|p| p.state), Some(autobond::IntentState::Submitting));
        // A leftover Submitting intent past the grace window with no running job -> Unknown, blocking new bonds.
        assert!(acc_reconcile_engine(&dir, &mut e, 300, true));
        assert_eq!(e.pending.as_ref().map(|p| p.state), Some(autobond::IntentState::Unknown));
        // Cache at/after approval but with the SAME baseline count cannot confirm.
        fs::write(dir.join("run/wallet.bonds.json"), r#"{"at":200,"out":"height 500 epoch 1; window 1..2 (open); eligible weight 0 Z0\nno bonds\n"}"#).unwrap();
        assert!(!acc_reconcile_engine(&dir, &mut e, 105, true));
        assert_eq!(e.pending.as_ref().map(|p| p.state), Some(autobond::IntentState::Unknown));
        // A newer cache showing an ADDITIONAL exact 100 Z0 bond confirms once with its height.
        fs::write(dir.join("run/wallet.bonds.json"), r#"{"at":200,"out":"height 777 epoch 3; window 1..2 (open); eligible weight 0 Z0\n#0  100.00000000 Z0 open from epoch 1 active claims 0 (0 Z0) missed 0\n"}"#).unwrap();
        assert!(acc_reconcile_engine(&dir, &mut e, 106, true));
        assert!(e.pending.is_none());
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.confirmed_bond_values(), vec![autobond::BOND_ATOMS]);
        assert_eq!(e.history[0].confirmed_height, Some(777));
        assert!(!acc_reconcile_engine(&dir, &mut e, 107, true), "idempotent: nothing pending");
        // Unknown baseline (no cache at commit time) never guesses a confirmation.
        let mut e2 = autobond::Engine::new();
        e2.enable("z0w1:testidentity", "open", 0, true, 100).unwrap();
        e2.queue_proposal(&ins, 100, "tipA").unwrap();
        e2.prepare_approval(&ins, true, 101).unwrap();
        e2.commit_approval(&ins, true, false, 102).unwrap();
        e2.mark_broadcast(1, "txid-broadcast", 103).unwrap();
        assert_eq!(e2.pending.as_ref().map(|p| p.state), Some(autobond::IntentState::Broadcast));
        acc_save_bonds_before(&dir, 1, None, 102).unwrap();
        assert!(acc_reconcile_engine(&dir, &mut e2, 110, true));
        assert_eq!(e2.pending.as_ref().map(|p| p.state), Some(autobond::IntentState::Pending), "Broadcast with no confirmation -> Pending");
        assert_eq!(e2.confirmed_count(), 0, "a broadcast intent is never a confirmed bond");
        // Cancel only touches a Proposed proposal.
        let mut e3 = autobond::Engine::new();
        e3.enable("z0w1:testidentity", "open", 0, true, 100).unwrap();
        e3.queue_proposal(&ins, 100, "tipA").unwrap();
        assert!(e3.cancel_proposal("owner cancelled", 101));
        assert!(e3.pending.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn storage_contract_fixture_matches_release_checks_example() {
        // Same model inputs as the owner-device regression fixture (approx 6.63 GB/day fill).
        let mib_day = 6_630_000_000.0 / 1_048_576.0;
        let fin = forecast::Inputs {
            now: 1_800_000_000,
            depth: Some(20_160),
            tip: 57_793,
            scan: forecast::ScanInfo::Complete(forecast::ScanComplete {
                age_secs: 30,
                first_whole: Some(53_001),
                ..Default::default()
            }),
            free_bytes: 75_000_000_000,
            reserve_bytes: forecast::STOP_RESERVE_BYTES,
            phys_state: "estimate".to_string(),
            phys_mib_per_day: Some(mib_day),
            phys_window_min: 355,
            last_prune_error: String::new(),
            punch_supported: Some(true),
            ..Default::default()
        };
        let ci = acc_storage_contract_input(&fin, 2880.0);
        assert_eq!(ci.depth, Some(20_160));
        assert_eq!(ci.first_full, Some(53_001));
        assert_eq!(ci.tip, 57_793);
        assert_eq!(ci.seconds_per_block, 30);
        assert_eq!(ci.allocated_gb_day.as_deref(), Some("6.63"));
        assert_eq!(ci.free_gb, "75.00");
        assert_eq!(ci.reserve_gb, "5.37");
        assert_eq!(ci.observed_seconds, 21_300);
        assert!(ci.healthy);
        assert_eq!(ci.projected_bytes_day, None);
        let v = forecast::contract_eval(&ci);
        assert_eq!(v.phase, "filling");
        assert_eq!(v.measured_gb_day.as_deref(), Some("6.63"));
        assert_eq!(v.eligibility, Some(73_161));
        assert_eq!(v.remaining_blocks, Some(15_368));
        assert_eq!(v.days_to_eligibility.as_deref(), Some("5.34"));
        assert_eq!(v.extra_gb.as_deref(), Some("35.38"));
        assert_eq!(v.free_after_gb.as_deref(), Some("39.62"));
        assert_eq!(v.model_label, "projected");
        assert_eq!(v.projected_mb_day, None);
        assert_eq!(v.projected_30d_gb, None);
        assert!(!v.reserve_warning);
        assert!(!v.reclaim_warning);
        assert_eq!(v.cutoff, Some(37_633));
        assert!(!v.unconditional_days_left);
        assert!(!v.assumes_reclaimed);
        assert!(!v.eligible_now);
        assert!(!v.substituted_model_for_measurement);
        let j = acc_json(&v.to_json());
        for k in [
            "phase", "measured_gb_day", "eligibility", "remaining_blocks", "days_to_eligibility", "extra_gb",
            "free_after_gb", "model_label", "projected_mb_day", "projected_30d_gb", "reserve_warning",
            "reclaim_warning", "cutoff", "unconditional_days_left", "assumes_reclaimed", "eligible_now",
            "substituted_model_for_measurement",
        ] {
            assert!(j.get(k).is_some(), "missing contract key {k}");
        }
        // Insufficient samples: no measurement -> nulls, never a substituted model value.
        let mut none_fin = fin.clone();
        none_fin.scan = forecast::ScanInfo::Pending;
        let ci2 = acc_storage_contract_input(&none_fin, 2880.0);
        assert_eq!(ci2.allocated_gb_day.as_deref(), Some("6.63"));
        let v2 = forecast::contract_eval(&ci2);
        assert_eq!(v2.phase, "insufficient_data");
        assert_eq!(v2.measured_gb_day, None);
        assert_eq!(v2.eligibility, None);
        assert_eq!(v2.days_to_eligibility, None);
        let mut flat = fin.clone();
        flat.phys_state = "flat".to_string();
        let ci3 = acc_storage_contract_input(&flat, 2880.0);
        assert_eq!(ci3.allocated_gb_day, None, "non-measured state never reports an allocated rate");
        assert_eq!(forecast::contract_eval(&ci3).phase, "insufficient_data");
        // Health inputs: prune error or unsupported hole punching -> healthy false.
        let mut bad = fin.clone();
        bad.last_prune_error = "punch failed".to_string();
        assert!(!acc_storage_contract_input(&bad, 2880.0).healthy);
        let mut bad2 = fin.clone();
        bad2.punch_supported = Some(false);
        assert!(!acc_storage_contract_input(&bad2, 2880.0).healthy);
    }

    #[test]
    fn status_embeds_watch_alerts_and_storage_contract_without_changing_existing_fields() {
        let (b, dir) = acc_test_base("acc-status-embed");
        let recs: Vec<(u8, u64, u64)> = vec![(2, 53_000, 400), (1, 53_001, 400), (1, 53_002, 400)];
        fs::write(dir.join("data/blocks.z0"), acc_min_store(&recs)).unwrap();
        let now = now_unix();
        fs::write(
            dir.join("run/manager.state"),
            format!(
                r#"{{"updated":{now},"height":57793,"rpc_ok":true,"core_running_version":"3.0.2 (g634501b)","storage":{{"forecast_state":"estimate","physical_mb_per_day":6322.87548828125,"physical_window_min":355,"physical_samples":36,"stop_threshold_mb":5120,"available_mb":71525,"low_storage_stop":false}}}}"#
            ),
        )
        .unwrap();
        refresh_store_index(&b, now);
        let raw = status(&b);
        let st = acc_json(&raw);
        // Additive top-level objects, parsed from the emitted text (exact integers stay exact).
        let w = st.get("watch").cloned().unwrap();
        assert_eq!(w.get("ok").and_then(|v| v.b()), Some(true));
        assert_eq!(w.get("watch").and_then(|v| v.b()), Some(false));
        assert_eq!(w.get("balance_state").and_then(|v| v.s()), Some("cached"));
        let al = st.get("alerts").cloned().unwrap();
        assert_eq!(al.get("ok").and_then(|v| v.b()), Some(true));
        assert_eq!(al.get("notifications").and_then(|v| v.b()), Some(false));
        // Storage Saver contract attached at storage_saver.forecast.contract.
        let ss = st.get("storage_saver").cloned().unwrap();
        assert!(ss.get("state").is_some() && ss.get("phase").is_some(), "existing saver fields untouched");
        let contract = ss.get("forecast").and_then(|f| f.get("contract")).cloned().expect("storage_saver.forecast.contract");
        assert_eq!(contract.get("model_label").and_then(|v| v.s()), Some("projected"));
        assert_eq!(contract.get("substituted_model_for_measurement").and_then(|v| v.b()), Some(false));
        assert!(contract.get("phase").and_then(|v| v.s()).is_some());
        // /api/storage/forecast returns the same contract object.
        let ep = acc_json(&acc_storage_forecast_json(&b));
        assert_eq!(ep, contract);
        // Existing status keys still present.
        for k in ["node", "wallet", "storage", "storage_saver", "voter", "miner", "system", "signing_eligibility"] {
            assert!(st.get(k).is_some(), "status lost existing key {k}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn exact_atom_json_and_enrichment_helpers() {
        // AJ emits exact integers beyond f64 precision (1e16 atoms would round through f64).
        let big: u128 = 10_000_000_000_000_000;
        let obj = AJ::obj(vec![
            ("atoms", AJ::U(big)),
            ("z0", AJ::Str("100".into())),
            ("t", AJ::Bool(true)),
            ("n", AJ::Null),
            ("arr", AJ::Arr(vec![AJ::U(big), AJ::opt_u64(Some(5))])),
            ("nested", AJ::obj(vec![("k", AJ::Str("v\"q".into()))])),
        ])
        .to_json();
        assert_eq!(obj, r#"{"atoms":10000000000000000,"z0":"100","t":true,"n":null,"arr":[10000000000000000,5],"nested":{"k":"v\"q"}}"#);
        // Enrichment inserts fields into a JSON object without breaking {} or escaping.
        assert_eq!(acc_json_insert_fields("{}", &[("a", AJ::U(1))]), r#"{"a":1}"#);
        assert_eq!(acc_json_insert_fields(r#"{"x":1}"#, &[("a", AJ::Bool(true)), ("b", AJ::Str("z".into()))]), r#"{"x":1,"a":true,"b":"z"}"#);
        assert_eq!(acc_json_insert_fields("null", &[("a", AJ::U(1))]), "null");
        // Engine status JSON carries exact big atoms and remains valid after enrichment.
        let mut e = autobond::Engine::new();
        e.enable("z0w1:testidentity", "open", 1_000_000, true, 100).unwrap();
        let mut ins = autobond::BondInputs::default();
        ins.auto = true;
        ins.authorised = true;
        ins.term_approved = true;
        ins.free_spendable_atoms = big;
        ins.max_fee_atoms = 1_000_000;
        ins.prepared_note = true;
        let base = e.status_json(&ins);
        assert!(base.contains("\"fee_atoms\":0"), "{base}");
        let enriched = acc_json_insert_fields(&base, &[("fee_limit_z0", AJ::Str("0.01".into())), ("identity", AJ::Str("z0w1:short".into()))]);
        assert!(enriched.starts_with('{') && enriched.ends_with('}'));
        assert!(enriched.contains("\"fee_limit_z0\":\"0.01\""));
        let _ = acc_json(&enriched);
        // Fee parsing: atoms, exact Z0, agreement, cap and bounds.
        let p = |s: &str| acc_parse_fee_limit(&acc_json(s), false);
        assert_eq!(p("{}").unwrap(), None);
        assert_eq!(acc_parse_fee_limit(&acc_json("{}"), true).unwrap_err(), "max_fee_atoms or max_fee_z0 is required");
        assert_eq!(p(r#"{"max_fee_atoms":0}"#).unwrap(), Some(0));
        assert_eq!(p(r#"{"max_fee_z0":"0.01000000"}"#).unwrap(), Some(1_000_000));
        assert_eq!(p(r#"{"max_fee_atoms":1000000,"max_fee_z0":"0.01"}"#).unwrap(), Some(1_000_000));
        assert_eq!(p(r#"{"max_fee_z0":"10"}"#).unwrap(), Some(1_000_000_000));
        assert!(p(r#"{"max_fee_z0":"10.00000001"}"#).unwrap_err().contains("cap"));
        assert!(p(r#"{"max_fee_atoms":-1}"#).is_err());
        assert!(p(r#"{"max_fee_atoms":1.5}"#).is_err());
        assert!(p(r#"{"max_fee_z0":"abc"}"#).is_err());
        assert!(p(r#"{"max_fee_z0":"0.000000001"}"#).is_err());
        assert_eq!(acc_validate_term("").unwrap(), "open");
        assert_eq!(acc_validate_term(" open ").unwrap(), "open");
        assert!(acc_validate_term("90").is_err());
    }

    #[test]
    fn stake_output_classification_is_conservative() {
        assert_eq!(acc_stake_output_submitted("1 bond(s) submitted; run `z0-wallet staking-daemon`"), Some(true));
        assert_eq!(acc_stake_output_submitted("0 bond(s) submitted; run x"), Some(false));
        assert_eq!(acc_stake_output_submitted("dry run: nothing created"), Some(false));
        assert_eq!(acc_stake_output_submitted("100.00000000 Z0 in 1 bond(s): 1 x 100.00000000 Z0\n3 bond(s) submitted"), Some(true));
        assert_eq!(acc_stake_output_submitted("some other output"), None);
        assert!(acc_stake_failure_predates_broadcast("error: wallet is locked"));
        assert!(acc_stake_failure_predates_broadcast("refused: term must be one of [30, 90]"));
        assert!(acc_stake_failure_predates_broadcast("dry run: nothing created"));
        assert!(!acc_stake_failure_predates_broadcast("1 bond(s) submitted; error later"));
        assert!(!acc_stake_failure_predates_broadcast("connection reset by peer"));
        assert!(!acc_stake_failure_predates_broadcast(""));
    }

    #[test]
    fn watch_snapshot_parser_fails_closed_on_partial_or_invalid_inputs() {
        let good = r#"{"view_level":"full","connected":true,"canonical":true,"node_height":10,"scan_height":10,"node_tip_hash":"aa","scan_tip_hash":"aa","last_good_height":9,"last_good_hash":"aa","snapshot_at":100,"ledger":{"spendable_atoms":1,"immature_atoms":0,"bonded_atoms":0,"bond_count":0,"pending_change_atoms":0,"pending_out_atoms":0,"deposits_atoms":0,"mining_rewards_atoms":0,"staking_rewards_atoms":0,"note_count":1}}"#;
        let j = parse_json(good).unwrap();
        let ins = acc_parse_watch_snapshot(&j).expect("complete snapshot parses");
        assert_eq!(ins.scan_height, 10);
        assert_eq!(ins.ledger.spendable_atoms, 1);
        // Missing/empty tip hashes, zero heights, missing snapshot time or missing ledger fields
        // are rejected (never evaluated as Live/Green with zeroed data).
        for (needle, repl) in [
            ("\"node_tip_hash\":\"aa\"", "\"node_tip_hash\":\"\""),
            ("\"scan_tip_hash\":\"aa\"", "\"scan_tip_hash\":\"\""),
            ("\"node_height\":10", "\"node_height\":0"),
            ("\"scan_height\":10", "\"scan_height\":0"),
            ("\"snapshot_at\":100", "\"snapshot_at\":0"),
            ("\"bonded_atoms\":0,", ""),
            ("\"note_count\":1", "\"note_count\":null"),
        ] {
            let bad = good.replace(needle, repl);
            let j = parse_json(&bad).unwrap();
            assert!(acc_parse_watch_snapshot(&j).is_none(), "must reject: {needle} -> {repl}");
        }
    }

    #[test]
    fn contract_input_helper_gb_formatting_is_half_up_two_decimals() {
        assert_eq!(acc_gb_cents_from_bytes(75_000_000_000), "75.00");
        assert_eq!(acc_gb_cents_from_bytes(5_368_709_120), "5.37");
        assert_eq!(acc_gb_cents_from_bytes(5_000_000), "0.01");
        assert_eq!(acc_gb_cents_from_bytes(4_999_999), "0.00");
        assert_eq!(acc_gb2_from_mib_per_day(6_630_000_000.0 / 1_048_576.0).as_deref(), Some("6.63"));
        assert_eq!(acc_gb2_from_mib_per_day(0.0), None);
        assert_eq!(acc_gb2_from_mib_per_day(f64::NAN), None);
    }

    #[test]
    fn autostake_prepare_commit_guards_and_recovery_pause() {
        let (b, dir) = acc_test_base("acc-auto-guards");
        acc_write_wallet_header(&dir, "0011223344556677");
        let id = b.wallet.identity_basis();
        // Automatic staking off -> prepare reports no proposal is required and signs nothing.
        let e = acc_route_autostake_prepare(&b, "{}", true, true, 4000).unwrap_err();
        assert!(e.contains("no bond proposal is required right now (disabled)"), "{e}");
        // Enabled but no queued proposal -> commit refuses.
        acc_route_autostake_enable(&b, r#"{"term":"open"}"#, true, 4010).unwrap();
        let e = acc_route_autostake_commit(&b, "{}", true, true, 4011).unwrap_err();
        assert!(e.contains("no pending bond proposal"), "{e}");
        // Security review fix: a request can never choose a send fee or a preparation payment;
        // the capped policy fixes the fee at zero and requires a prepared exact note.
        let e = acc_route_autostake_commit(&b, r#"{"send_fee":"50"}"#, true, true, 4011).unwrap_err();
        assert!(e.contains("send_fee is not accepted"), "{e}");
        let e = acc_route_autostake_commit(&b, r#"{"allow_preparation":true}"#, true, true, 4011).unwrap_err();
        assert!(e.contains("same-wallet preparation is not available"), "{e}");
        let e = acc_route_autostake_prepare(&b, r#"{"allow_preparation":true}"#, true, true, 4011).unwrap_err();
        assert!(e.contains("same-wallet preparation is not available"), "{e}");
        // Queue a durable Proposed proposal by hand: commit without a recorded prepared preview
        // refuses as "inputs changed" and leaves the proposal untouched (no signature).
        let mut e = autobond::Engine::new();
        e.enable(&id, "open", 0, true, 4012).unwrap();
        let mut ins = autobond::BondInputs::default();
        ins.auto = true;
        ins.authorised = true;
        ins.term_approved = true;
        ins.online = true;
        ins.fresh = true;
        ins.tip_matches = true;
        ins.spending_locked = true;
        ins.free_spendable_atoms = autobond::THRESHOLD_ATOMS;
        ins.prepared_note = true;
        e.queue_proposal(&ins, 4013, "tipX").unwrap();
        assert_eq!(e.pending.as_ref().map(|p| p.state), Some(autobond::IntentState::Proposed));
        acc_persist_engine(&dir, &e).unwrap();
        let err = acc_route_autostake_commit(&b, "{}", true, true, 4014).unwrap_err();
        assert!(err.contains("inputs changed") && err.contains("fresh authentication and confirmation required"), "{err}");
        let after = acc_load_engine(&dir);
        assert_eq!(after.pending.as_ref().map(|p| p.state), Some(autobond::IntentState::Proposed));
        assert_eq!(after.confirmed_count(), 0);
        // A duplicate commit attempt is refused the same way; no job or history entry exists.
        assert!(acc_route_autostake_commit(&b, r#"{"owner_confirmed_fee":true}"#, true, true, 4015).unwrap_err().contains("inputs changed"));
        assert!(after.history.is_empty());
        // Cancel drops the Proposed proposal without any signature.
        let st = acc_json(&acc_route_autostake_cancel(&b, 4016));
        assert_eq!(st.get("cancelled").and_then(|v| v.b()), Some(true));
        assert_eq!(st.get("confirmed_new_bonds").and_then(|v| v.f()), Some(0.0));
        assert!(acc_load_engine(&dir).pending.is_none());

        // Recovery pause rules: a completed wallet recovery newer than the authorisation keeps
        // automatic staking paused until the owner re-authorises.
        let facts = AccWalletFacts {
            unlocked: true,
            rpc_running: true,
            busy: false,
            recovering: false,
            restore_pending: false,
            balance_unlocked_atoms: None,
            balance_immature_atoms: None,
            balance_pending_out_atoms: None,
            balance_height: None,
            sync_error_active: false,
            sync_error_present: false,
            lag_blocks: None,
            sync_height: None,
            balance_stale: false,
        };
        fs::create_dir_all(dir.join("run/vote-journal-recovery")).unwrap();
        fs::write(dir.join("run/vote-journal-recovery/state-wallet.json"), r#"{"phase":"completed","completed_at":4020}"#).unwrap();
        let mut eng = autobond::Engine::new();
        eng.enable(&id, "open", 0, true, 4019).unwrap();
        assert!(acc_recovery_pending(&dir, &eng, &facts), "recovery completed after authorisation pauses");
        eng.settings.authorised_at = 4021;
        assert!(!acc_recovery_pending(&dir, &eng, &facts), "re-authorisation after recovery resumes");
        fs::write(dir.join("run/vote-journal-recovery/state-wallet.json"), r#"{"phase":"validated"}"#).unwrap();
        assert!(acc_recovery_pending(&dir, &eng, &facts), "recovery in progress pauses");
        fs::remove_file(dir.join("run/vote-journal-recovery/state-wallet.json")).unwrap();
        assert!(!acc_recovery_pending(&dir, &eng, &facts));
        let mut rec = facts.clone();
        rec.recovering = true;
        assert!(acc_recovery_pending(&dir, &eng, &rec));
        // Identity mismatch on the status route disables the engine (fail closed).
        let e = acc_route_autostake_disable(&b, 4025).unwrap();
        let _ = e;
        let _ = fs::remove_dir_all(&dir);
    }
}
