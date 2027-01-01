//! v3.2.0 Storage Saver forecast model (pure std, no I/O, no external crates).
//!
//! One deterministic model computes the retention phase and the forecast from measured inputs;
//! the dashboard only gathers inputs and the UI only formats. Every number carries its source
//! (measured, projection or unknown): there is no fallback rate and no invented value.
//!
//! Inputs (see [`Inputs`]): the running prune policy (depth, checkpoint-only, archive, cache
//! limit), the chain tip / finalized height / block target, the compiled assume-valid checkpoint
//! height (only when the running core matches the bundled core), the store scan summary
//! (lowest full-proof record, recent whole/digest means, scan age), free space and the stop
//! reserve, the app's measured allocated growth and post-fill window, prune-log / observation
//! state and the statements cache size.
//!
//! Outputs (see [`Forecast`]): phase (`off`, `paused_blocked`, `saver_enabled`, `insufficient_data`,
//! `filling`, `eligible`, `reclaiming`, `steady_growth`), cutoff/eligibility, fill plan,
//! reserve-first warning, post-fill measurement/projection, time to the stop reserve, an optional
//! clearly-labelled constant-rate scenario, and one readable summary plus a short headline.
//!
//! Truthfulness rules (brief + design doc STORAGE_FORECAST_DESIGN.md):
//! * filling ≠ eligible ≠ reclaiming ≠ steady: a 0 B prune report while filling is normal;
//! * saved bytes are never added: punched allocation difference, prune-log-reported bytes and the
//!   one-time cache compaction are separate figures;
//! * the old linear "days to reserve" is never a headline: it may only appear as the labelled
//!   constant-rate scenario when it is not a forecast;
//! * the post-fill rate is measured only from comparable post-fill samples; the digest model is a
//!   projection; otherwise unknown.

pub const GIB: u64 = 1_073_741_824;
/// Free space the Android service keeps before its graceful stop (5 GiB).
pub const STOP_RESERVE_BYTES: u64 = 5 * GIB;
/// Free space above which the low-storage hold resumes (8 GiB).
pub const RESUME_BYTES: u64 = 8 * GIB;
/// z0-node votes::REORG_HORIZON (undo data horizon).
pub const REORG_HORIZON: u64 = 20_160;
/// One day of 30 s blocks (upstream default prune depth).
pub const DEFAULT_DEPTH: u64 = 2_880;
/// A reclaim event keeps the phase "reclaiming" while it is this recent (seconds).
pub const RECLAIM_ACTIVE_SECS: u64 = 900;
/// Post-fill measurement is trusted only after the passes settled for this long (seconds).
pub const POST_FILL_SETTLE_SECS: u64 = 1_200;
/// A store scan older than this is not used for height claims (seconds).
pub const SCAN_STALE_SECS: u64 = 900;
/// A `run/storage.fill-since` marker older than this is ignored by the app (7 days).
pub const FILL_SINCE_MAX_AGE_SECS: u64 = 7 * 86_400;
pub const DEFAULT_BLOCK_SECS: f64 = 30.0;
/// `run/storage-observe` persisted observation schema.
pub const OBSERVE_VERSION: u32 = 1;

// ---------------------------------------------------------------------------------------------
// Inputs
// ---------------------------------------------------------------------------------------------

/// Store scan summary for the forecast. `Pending` = the background index has not finished its
/// first walk yet; `Truncated` / `Unavailable` = the walk failed; `Complete` carries the walk age
/// and what was found.
#[derive(Clone, Debug, PartialEq)]
pub enum ScanInfo {
    Pending,
    Truncated,
    Unavailable,
    Complete(ScanComplete),
}

impl Default for ScanInfo {
    fn default() -> Self {
        ScanInfo::Pending
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScanComplete {
    /// Seconds since this store index was last refreshed.
    pub age_secs: u64,
    /// Lowest full-proof (whole) record stored in blocks.z0 (store-wide); None = no whole record.
    pub first_whole: Option<u64>,
    pub whole_blocks: u64,
    pub digest_blocks: u64,
    pub max_digest_height: Option<u64>,
    pub recent_whole_count: u64,
    pub recent_whole_mean_bytes: Option<f64>,
    pub recent_digest_count: u64,
    pub recent_digest_mean_bytes: Option<f64>,
    pub recent_digest_seal_mean_bytes: Option<f64>,
    pub all_digest_mean_bytes: Option<f64>,
    pub all_digest_seal_mean_bytes: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Inputs {
    pub now: u64,
    // ---- node / runtime state
    pub node_running: bool,
    pub rpc_ok: bool,
    pub replaying: bool,
    pub caught_up: bool,
    pub low_storage_stop: bool,
    pub pending_restart: bool,
    /// The running z0d's startup banner confirmed its storage policy (running_known).
    pub policy_known: bool,
    pub running_archive: bool,
    pub checkpoint_only: bool,
    /// Running prune depth (None for archive / unknown).
    pub depth: Option<u64>,
    pub cache_mb: Option<u64>,
    pub cache_failed: bool,
    // ---- configured policy (only used when the node is stopped: archive off / node_paused)
    pub configured_archive: bool,
    pub configured_checkpoint_only: bool,
    pub configured_depth: Option<u64>,
    // ---- saver display state (for wording only: never changes the forecast)
    pub saver_active: bool,
    // ---- chain
    pub tip: u64,
    pub finalized: u64,
    pub block_target_secs: f64,
    /// Measured block cadence over the dashboard's sample ring (blocks/day), when available.
    pub blocks_per_day_measured: Option<f64>,
    /// Compiled assume-valid checkpoint height; Some only when the running core matches the
    /// bundled core (the checkpoint list is never inferred from local records).
    pub checkpoint_h: Option<u64>,
    // ---- reorg stats from getinfo.finality.reorg (informational only)
    pub reorg_rpc_horizon: Option<u64>,
    pub reorg_beyond_horizon: Option<u64>,
    pub reorg_deepest: Option<u64>,
    // ---- store scan
    pub scan: ScanInfo,
    // ---- space
    pub free_bytes: u64,
    pub reserve_bytes: u64,
    // ---- app-wide measured allocated growth (StoragePolicy, run/storage.alloc.history)
    pub phys_state: String,
    /// MiB per day as emitted by the app (`physical_mb_per_day`).
    pub phys_mib_per_day: Option<f64>,
    pub phys_window_min: u64,
    pub phys_samples: u64,
    pub phys_low_mib_per_day: Option<f64>,
    pub phys_high_mib_per_day: Option<f64>,
    // ---- app post-fill window (samples after run/storage.fill-since)
    pub post_fill_state: String,
    pub post_fill_mib_per_day: Option<f64>,
    pub post_fill_window_min: u64,
    pub post_fill_samples: u64,
    pub post_fill_low_mib_per_day: Option<f64>,
    pub post_fill_high_mib_per_day: Option<f64>,
    // ---- prune log / observation state (dashboard)
    pub last_prune_error: String,
    pub last_prune_event: String,
    pub punch_supported: Option<bool>,
    pub reclaimed_logged_bytes: u64,
    pub reclaimed_bytes: u64,
    pub prune_events_in_log: u64,
    /// Unix time this dashboard first observed the latest successful reclaim (persisted).
    pub last_success_at: Option<u64>,
    /// Unix time this dashboard first observed reclaim activity (persisted).
    pub last_reclaim_at: Option<u64>,
    pub reclaim_ever: bool,
    /// Persisted fill-complete marker (set when the retention window first became full).
    pub fill_complete_at: Option<u64>,
    /// `run/storage.fill-since` written by the dashboard for the app's post-fill window.
    pub post_fill_since: Option<u64>,
    // ---- statements cache
    pub statements_bytes: u64,
}

// ---------------------------------------------------------------------------------------------
// Minimal JSON writer
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum FJ {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<FJ>),
    Obj(Vec<(&'static str, FJ)>),
}

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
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
    o
}

impl FJ {
    pub fn opt_num(v: Option<f64>) -> FJ {
        match v {
            Some(x) if x.is_finite() => FJ::Num(x),
            _ => FJ::Null,
        }
    }
    pub fn opt_u64(v: Option<u64>) -> FJ {
        v.map(|x| FJ::Num(x as f64)).unwrap_or(FJ::Null)
    }
    pub fn opt_str(v: &str) -> FJ {
        if v.is_empty() {
            FJ::Null
        } else {
            FJ::Str(v.to_string())
        }
    }
    pub fn opt_bool(v: Option<bool>) -> FJ {
        v.map(FJ::Bool).unwrap_or(FJ::Null)
    }
    pub fn to_json(&self) -> String {
        let mut o = String::new();
        self.write(&mut o);
        o
    }
    fn write(&self, o: &mut String) {
        match self {
            FJ::Null => o.push_str("null"),
            FJ::Bool(b) => o.push_str(if *b { "true" } else { "false" }),
            FJ::Num(n) => {
                if n.is_finite() {
                    // Round-trip precision without exponent surprises in the UI.
                    if *n == n.trunc() && n.abs() < 9.0e15 {
                        o.push_str(&format!("{}", *n as i64));
                    } else {
                        o.push_str(&format!("{n}"));
                    }
                } else {
                    o.push_str("null");
                }
            }
            FJ::Str(s) => {
                o.push('"');
                o.push_str(&esc(s));
                o.push('"');
            }
            FJ::Arr(a) => {
                o.push('[');
                for (i, x) in a.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    x.write(o);
                }
                o.push(']');
            }
            FJ::Obj(v) => {
                o.push('{');
                for (i, (k, x)) in v.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    o.push('"');
                    o.push_str(k);
                    o.push_str("\":");
                    x.write(o);
                }
                o.push('}');
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Text helpers (shared by the summary and the tests)
// ---------------------------------------------------------------------------------------------

/// Decimal byte size with the dashboard's units (1 GB = 1e9 B).
pub fn fmt_bytes(b: f64) -> String {
    if !b.is_finite() || b < 0.0 {
        return "—".into();
    }
    if b < 1000.0 {
        return format!("{:.0} B", b);
    }
    let units = ["KB", "MB", "GB", "TB"];
    let mut v = b;
    let mut i: usize = 0;
    loop {
        v /= 1000.0;
        if v < 1000.0 || i + 1 >= units.len() {
            break;
        }
        i += 1;
    }
    let d = if v >= 100.0 {
        0
    } else if v >= 10.0 {
        1
    } else {
        2
    };
    format!("{:.*} {}", d, v, units[i])
}

/// Days with two significant decimals below 10 days and one above.
pub fn fmt_days(d: f64) -> String {
    if !d.is_finite() || d < 0.0 {
        "—".into()
    } else if d >= 10.0 {
        format!("{:.1}", d)
    } else {
        format!("{:.2}", d)
    }
}

pub fn fmt_int(n: u64) -> String {
    let s = n.to_string();
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            o.push(',');
        }
        o.push(c);
    }
    o
}

/// Parse a `z0d: dropped the proofs of N stored blocks (M MiB reclaimed)` line: (N, bytes).
pub fn parse_dropped_event(line: &str) -> Option<(u64, u64)> {
    let l = line.trim();
    let after = l.split("dropped the proofs of").nth(1)?;
    let blocks: u64 = after.trim_start().split_whitespace().next()?.parse().ok()?;
    if !l.contains("MiB reclaimed") {
        return Some((blocks, 0));
    }
    let before = l.split("MiB reclaimed").next()?;
    let num = before.trim_end().rsplit(|c: char| !(c.is_ascii_digit() || c == '.')).next()?;
    let mib: f64 = num.parse().ok()?;
    if !mib.is_finite() || mib < 0.0 {
        return None;
    }
    Some((blocks, (mib * 1_048_576.0).round() as u64))
}

/// Parse `z0d: gave back N MiB left by dropped proofs` → bytes.
pub fn parse_gave_back(line: &str) -> Option<u64> {
    let after = line.split("z0d: gave back ").nth(1)?;
    let num = after.trim_start().split_whitespace().next()?;
    // the number may be attached to the unit ("12 MiB" or "12MiB")
    let digits: String = num.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let mib: f64 = digits.parse().ok()?;
    if !mib.is_finite() || mib < 0.0 {
        return None;
    }
    Some((mib * 1_048_576.0).round() as u64)
}

// ---------------------------------------------------------------------------------------------
// Output
// ---------------------------------------------------------------------------------------------

pub const PHASE_OFF: &str = "off";
pub const PHASE_PAUSED: &str = "paused_blocked";
pub const PHASE_SAVER_ENABLED: &str = "saver_enabled";
pub const PHASE_INSUFFICIENT: &str = "insufficient_data";
pub const PHASE_FILLING: &str = "filling";
pub const PHASE_ELIGIBLE: &str = "eligible";
pub const PHASE_RECLAIMING: &str = "reclaiming";
pub const PHASE_STEADY: &str = "steady_growth";

pub const SCENARIO_LABEL: &str = "Constant-rate scenario — assumes the current measured fill rate continues unchanged; it is not a forecast, a projection of post-fill growth, or an expiry date.";

#[derive(Clone, Debug)]
pub struct Forecast {
    pub now: u64,
    pub phase: &'static str,
    pub reason: &'static str,
    pub phase_label: String,
    pub headline: String,
    pub summary: String,
    // policy
    pub policy_known: bool,
    pub archive: bool,
    pub checkpoint_only: bool,
    pub depth: Option<u64>,
    pub cache_mb: Option<u64>,
    pub cache_failed: bool,
    pub reorg_horizon: u64,
    pub reorg_base: u64,
    pub finalized: u64,
    pub tip: u64,
    pub checkpoint_h: Option<u64>,
    pub checkpoint_known: bool,
    pub assumed_cap: Option<u64>,
    pub lag_blocks: u64,
    pub cutoff: Option<u64>,
    pub cutoff_basis: &'static str,
    pub first_whole: Option<u64>,
    pub whole_blocks: u64,
    pub digest_blocks: u64,
    pub max_digest_height: Option<u64>,
    pub scan_complete: bool,
    pub scan_age_secs: Option<u64>,
    pub scan_truncated: bool,
    pub window_full: bool,
    pub fill_complete: bool,
    pub eligibility_possible: bool,
    pub checkpoint_bound: bool,
    pub eligibility_height: Option<u64>,
    pub eligibility_blocks: Option<u64>,
    pub eligibility_eta_secs: Option<f64>,
    pub eligibility_eta_days: Option<f64>,
    pub block_rate_per_day: f64,
    pub block_rate_source: &'static str,
    pub free_bytes: f64,
    pub reserve_bytes: f64,
    // fill
    pub fill_bytes: Option<f64>,
    pub fill_source: &'static str,
    pub fill_rate_bytes_per_day: Option<f64>,
    pub fill_rate_low: Option<f64>,
    pub fill_rate_high: Option<f64>,
    pub fill_window_min: u64,
    pub fill_samples: u64,
    pub fill_model_bytes: Option<f64>,
    pub fill_model_disagrees: bool,
    pub whole_record_mean_bytes: Option<f64>,
    pub projected_free_bytes: Option<f64>,
    pub projected_free_above_reserve_bytes: Option<f64>,
    pub reserve_first: bool,
    pub reserve_first_time_days: Option<f64>,
    // time to reserve
    pub time_state: &'static str,
    pub time_basis: &'static str,
    pub time_to_reserve_days: Option<f64>,
    pub time_to_reserve_low_days: Option<f64>,
    pub time_to_reserve_high_days: Option<f64>,
    // constant-rate scenario
    pub scenario_applicable: bool,
    pub scenario_days: Option<f64>,
    pub scenario_low_days: Option<f64>,
    pub scenario_high_days: Option<f64>,
    pub scenario_rate_bytes_per_day: Option<f64>,
    // post-fill
    pub post_rate_state: &'static str,
    pub post_measured_state: String,
    pub post_measured_bytes_per_day: Option<f64>,
    pub post_measured_window_min: u64,
    pub post_measured_samples: u64,
    pub post_measured_low: Option<f64>,
    pub post_measured_high: Option<f64>,
    pub post_model_bytes_per_day: Option<f64>,
    pub post_model_source: &'static str,
    pub cache_capped: bool,
    pub reduction_pct_projection: Option<f64>,
    pub post_fill_since: Option<u64>,
    // app-wide measured allocated growth
    pub phys_state: String,
    pub phys_mib_per_day: Option<f64>,
    pub phys_window_min: u64,
    pub phys_samples: u64,
    pub phys_low_mib_per_day: Option<f64>,
    pub phys_high_mib_per_day: Option<f64>,
    pub blocks_per_day_measured: Option<f64>,
    // prune
    pub last_prune_error: String,
    pub last_prune_event: String,
    pub prune_events_in_log: u64,
    pub reported_bytes: u64,
    pub punched_bytes: u64,
    pub reclaim_recent: bool,
    pub reclaim_age_secs: Option<u64>,
    pub last_success_at: Option<u64>,
    pub last_reclaim_at: Option<u64>,
    pub reclaim_blocks: Option<u64>,
    pub reclaim_bytes_reported: Option<u64>,
    pub gave_back_bytes: Option<u64>,
    pub zero_normal: bool,
    pub zero_text: String,
    // cache
    pub statements_bytes: u64,
    pub cache_limit_bytes: Option<f64>,
    pub cache_pct: Option<f64>,
    pub cache_saturated: bool,
    // reorg rpc passthrough
    pub reorg_rpc_horizon: Option<u64>,
    pub reorg_beyond_horizon: Option<u64>,
    pub reorg_deepest: Option<u64>,
    pub punch_supported: Option<bool>,
    pub low_storage_stop: bool,
}

impl Forecast {
    pub fn is_unknown_time(&self) -> bool {
        self.time_to_reserve_days.is_none()
    }

    /// JSON object for `storage.forecast` (additive `/api/status` field).
    pub fn to_json(&self) -> String {
        use FJ::*;
        let opt_num = FJ::opt_num;
        let opt_u64 = FJ::opt_u64;
        let opt_str = FJ::opt_str;
        let opt_bool = FJ::opt_bool;
        let obj = Obj(vec![
            ("model", Str("v3.2.0-storage-forecast".into())),
            ("computed_at", Num(self.now as f64)),
            ("phase", Str(self.phase.into())),
            ("reason", Str(self.reason.into())),
            ("phase_label", Str(self.phase_label.clone())),
            ("headline", Str(self.headline.clone())),
            ("summary", Str(self.summary.clone())),
            ("tip_height", Num(self.tip as f64)),
            ("finalized_height", Num(self.finalized as f64)),
            ("policy", Obj(vec![
                ("known", Bool(self.policy_known)),
                ("archive", Bool(self.archive)),
                ("checkpoint_only", Bool(self.checkpoint_only)),
                ("depth", opt_u64(self.depth)),
                ("cache_mb", opt_u64(self.cache_mb)),
                ("cache_failed", Bool(self.cache_failed)),
                ("reorg_horizon_blocks", Num(self.reorg_horizon as f64)),
                ("reorg_base", Num(self.reorg_base as f64)),
                ("reorg_base_basis", Str("derived".into())),
                ("checkpoint_height", opt_u64(self.checkpoint_h)),
                ("checkpoint_known", Bool(self.checkpoint_known)),
                ("assumed_cap", opt_u64(self.assumed_cap)),
                ("lag_blocks", Num(self.lag_blocks as f64)),
            ])),
            ("cutoff", opt_u64(self.cutoff)),
            ("cutoff_basis", Str(self.cutoff_basis.into())),
            ("eligible_height", opt_u64(self.cutoff)),
            ("first_whole_height", opt_u64(self.first_whole)),
            ("whole_blocks", Num(self.whole_blocks as f64)),
            ("digest_blocks", Num(self.digest_blocks as f64)),
            ("max_digest_height", opt_u64(self.max_digest_height)),
            ("scan_complete", Bool(self.scan_complete)),
            ("scan_age_secs", opt_u64(self.scan_age_secs)),
            ("scan_truncated", Bool(self.scan_truncated)),
            ("scan", Obj(vec![
                ("complete", Bool(self.scan_complete)),
                ("age_secs", opt_u64(self.scan_age_secs)),
                ("truncated", Bool(self.scan_truncated)),
                ("first_whole_height", opt_u64(self.first_whole)),
                ("whole_blocks", Num(self.whole_blocks as f64)),
                ("digest_blocks", Num(self.digest_blocks as f64)),
                ("max_digest_height", opt_u64(self.max_digest_height)),
            ])),
            ("window_full", Bool(self.window_full)),
            ("fill_complete", Bool(self.fill_complete)),
            ("eligibility_possible", Bool(self.eligibility_possible)),
            ("checkpoint_bound", Bool(self.checkpoint_bound)),
            ("eligibility_height", opt_u64(self.eligibility_height)),
            ("eligibility_blocks", opt_u64(self.eligibility_blocks)),
            ("eligibility_eta_secs", opt_num(self.eligibility_eta_secs)),
            ("eligibility_eta_days", opt_num(self.eligibility_eta_days)),
            ("block_rate_per_day", Num(self.block_rate_per_day)),
            ("block_rate_source", Str(self.block_rate_source.into())),
            ("free_bytes", Num(self.free_bytes)),
            ("reserve_bytes", Num(self.reserve_bytes)),
            ("fill", Obj(vec![
                ("bytes", opt_num(self.fill_bytes)),
                ("source", Str(self.fill_source.into())),
                ("rate_bytes_per_day", opt_num(self.fill_rate_bytes_per_day)),
                ("rate_low_bytes_per_day", opt_num(self.fill_rate_low)),
                ("rate_high_bytes_per_day", opt_num(self.fill_rate_high)),
                ("window_min", Num(self.fill_window_min as f64)),
                ("samples", Num(self.fill_samples as f64)),
                ("model_bytes", opt_num(self.fill_model_bytes)),
                ("model_disagrees", Bool(self.fill_model_disagrees)),
                ("whole_record_mean_bytes", opt_num(self.whole_record_mean_bytes)),
            ])),
            ("projected_free_bytes", opt_num(self.projected_free_bytes)),
            ("projected_free_above_reserve_bytes", opt_num(self.projected_free_above_reserve_bytes)),
            ("reserve_first", Bool(self.reserve_first)),
            ("reserve_first_time_days", opt_num(self.reserve_first_time_days)),
            ("time_to_reserve", Obj(vec![
                ("state", Str(self.time_state.into())),
                ("basis", Str(self.time_basis.into())),
                ("days", opt_num(self.time_to_reserve_days)),
                ("low_days", opt_num(self.time_to_reserve_low_days)),
                ("high_days", opt_num(self.time_to_reserve_high_days)),
            ])),
            ("scenario", Obj(vec![
                ("applicable", Bool(self.scenario_applicable)),
                ("days", opt_num(self.scenario_days)),
                ("low_days", opt_num(self.scenario_low_days)),
                ("high_days", opt_num(self.scenario_high_days)),
                ("rate_bytes_per_day", opt_num(self.scenario_rate_bytes_per_day)),
                ("label", if self.scenario_applicable { Str(SCENARIO_LABEL.into()) } else { Null }),
            ])),
            ("post_fill", Obj(vec![
                ("rate_state", Str(self.post_rate_state.into())),
                ("measured_state", opt_str(&self.post_measured_state)),
                ("measured_bytes_per_day", opt_num(self.post_measured_bytes_per_day)),
                ("measured_window_min", Num(self.post_measured_window_min as f64)),
                ("measured_samples", Num(self.post_measured_samples as f64)),
                ("measured_low_bytes_per_day", opt_num(self.post_measured_low)),
                ("measured_high_bytes_per_day", opt_num(self.post_measured_high)),
                ("model_bytes_per_day", opt_num(self.post_model_bytes_per_day)),
                ("model_source", Str(self.post_model_source.into())),
                ("cache_capped", Bool(self.cache_capped)),
                ("reduction_pct_projection", opt_num(self.reduction_pct_projection)),
                ("fill_since", opt_u64(self.post_fill_since)),
            ])),
            ("app_wide", Obj(vec![
                ("forecast_state", opt_str(&self.phys_state)),
                ("physical_mib_per_day", opt_num(self.phys_mib_per_day)),
                ("physical_bytes_per_day", opt_num(self.fill_rate_bytes_per_day)),
                ("window_min", Num(self.phys_window_min as f64)),
                ("samples", Num(self.phys_samples as f64)),
                ("rate_low_mib_per_day", opt_num(self.phys_low_mib_per_day)),
                ("rate_high_mib_per_day", opt_num(self.phys_high_mib_per_day)),
                ("blocks_per_day_measured", opt_num(self.blocks_per_day_measured)),
            ])),
            ("prune", Obj(vec![
                ("recent", Bool(self.reclaim_recent)),
                ("age_secs", opt_u64(self.reclaim_age_secs)),
                ("last_success_at", opt_u64(self.last_success_at)),
                ("last_reclaim_at", opt_u64(self.last_reclaim_at)),
                ("last_success_blocks", opt_u64(self.reclaim_blocks)),
                ("last_success_bytes", opt_u64(self.reclaim_bytes_reported)),
                ("gave_back_bytes", opt_u64(self.gave_back_bytes)),
                ("events_in_log", Num(self.prune_events_in_log as f64)),
                ("reported_bytes", Num(self.reported_bytes as f64)),
                ("last_event", opt_str(&self.last_prune_event)),
                ("last_error", opt_str(&self.last_prune_error)),
                ("zero_normal", Bool(self.zero_normal)),
                ("zero_text", Str(self.zero_text.clone())),
            ])),
            ("reorg", Obj(vec![
                ("horizon_blocks", Num(self.reorg_horizon as f64)),
                ("base_derived", Num(self.reorg_base as f64)),
                ("base_basis", Str("derived".into())),
                ("rpc_horizon_blocks", opt_u64(self.reorg_rpc_horizon)),
                ("beyond_horizon", opt_u64(self.reorg_beyond_horizon)),
                ("deepest", opt_u64(self.reorg_deepest)),
            ])),
            ("checkpoint", Obj(vec![
                ("bundled_height", opt_u64(self.checkpoint_h)),
                ("known", Bool(self.checkpoint_known)),
                ("cap", opt_u64(self.assumed_cap)),
                ("source", Str(if self.checkpoint_known { "bundled-mainnet" } else { "unknown" }.into())),
            ])),
            ("cache", Obj(vec![
                ("bytes", Num(self.statements_bytes as f64)),
                ("limit_mb", opt_u64(self.cache_mb)),
                ("limit_bytes", opt_num(self.cache_limit_bytes)),
                ("pct", opt_num(self.cache_pct)),
                ("enabled", Bool(self.cache_mb.is_some())),
                ("failed", Bool(self.cache_failed)),
                ("saturated", Bool(self.cache_saturated)),
            ])),
            ("savings", Obj(vec![
                ("punched_bytes", Num(self.punched_bytes as f64)),
                ("prune_logged_bytes", Num(self.reported_bytes as f64)),
                ("cache_compaction", Str("not_measured_separately".into())),
                ("total", Null),
                ("note", Str("punched allocation difference, prune-log-reported bytes and the one-time cache compaction are separate figures and are never added together".into())),
            ])),
            ("punch_supported", opt_bool(self.punch_supported)),
            ("low_storage_stop", Bool(self.low_storage_stop)),
        ]);
        obj.to_json()
    }
}

fn phase_label_for(phase: &str, reason: &str) -> String {
    match phase {
        PHASE_OFF => "Storage Saver off (archive)".into(),
        PHASE_PAUSED => format!(
            "Paused or blocked — {}",
            match reason {
                "low_storage" => "low storage",
                "prune_error" => "prune error",
                "unsupported_fs" => "unsupported filesystem",
                "pending_restart" => "restart pending",
                "node_paused" => "node paused",
                "replaying" => "replaying",
                "checkpoint_bound" => "checkpoint limit",
                _ => "blocked",
            }
        ),
        PHASE_INSUFFICIENT => format!(
            "Insufficient data — {}",
            match reason {
                "policy_unconfirmed" => "running policy not confirmed",
                "node_unavailable" => "node RPC unavailable",
                "no_chain_tip" => "no chain tip",
                "syncing" => "node not synced yet",
                "store_scan_truncated" => "store scan incomplete (truncated)",
                "store_scan_unavailable" => "store scan unavailable",
                "store_scan_stale" => "store scan out of date",
                "checkpoint_unknown" => "checkpoint height unknown",
                "no_full_proofs_yet" => "no full-proof record stored yet",
                _ => "prerequisites missing",
            }
        ),
        PHASE_SAVER_ENABLED => "Storage Saver enabled — collecting measurements".into(),
        PHASE_FILLING => "Filling retention window".into(),
        PHASE_ELIGIBLE => "Eligible for pruning".into(),
        PHASE_RECLAIMING => "Reclaiming space".into(),
        PHASE_STEADY => "Steady growth measured".into(),
        _ => "Unknown".into(),
    }
}

fn short_reason(reason: &str) -> &'static str {
    match reason {
        "low_storage" => "low storage",
        "prune_error" => "prune error",
        "unsupported_fs" => "unsupported filesystem",
        "pending_restart" => "restart pending",
        "node_paused" => "node paused",
        "replaying" => "replaying",
        "checkpoint_bound" => "checkpoint limit",
        "policy_unconfirmed" => "running policy not confirmed",
        "node_unavailable" => "node RPC unavailable",
        "no_chain_tip" => "no chain tip",
        "syncing" => "node not synced yet",
        "store_scan_truncated" => "store scan incomplete (truncated)",
        "store_scan_unavailable" => "store scan unavailable",
        "store_scan_stale" => "store scan out of date",
        "checkpoint_unknown" => "checkpoint height unknown",
        "no_full_proofs_yet" => "no full-proof record stored yet",
        _ => "prerequisites missing",
    }
}

/// Plain-words policy sentence prefix (never claims a mode the running node did not announce).
fn policy_sentence(i: &Inputs, archive: bool, checkpoint_only: bool, depth: Option<u64>, cp_known: bool, cp_h: Option<u64>) -> String {
    if archive {
        return "Archive mode is on: every block is kept with its proofs and nothing is pruned, so no retention forecast is produced.".into();
    }
    if !i.policy_known {
        if i.node_running {
            return "The running node's storage policy is not confirmed yet, so no retention forecast is produced.".into();
        }
        return if i.configured_archive {
            "Archive mode is configured: every block is kept with its proofs and nothing is pruned.".into()
        } else {
            "The node is not running, so the retention forecast is paused.".into()
        };
    }
    let d = depth.unwrap_or(DEFAULT_DEPTH);
    let reorg = if checkpoint_only { REORG_HORIZON } else { d.min(REORG_HORIZON) };
    if checkpoint_only {
        let cp = match (cp_known, cp_h) {
            (true, Some(c)) => format!("below the assume-valid checkpoint {}", fmt_int(c)),
            _ => "only below the assume-valid checkpoint (height unknown)".to_string(),
        };
        return format!(
            "Gabara Storage Saver is off (stock checkpoint-only retention): full proofs are kept {cp} at depth {} blocks and older proofs are rewritten to digest form; a reorganisation deeper than {} blocks is not followed.",
            fmt_int(d),
            fmt_int(reorg)
        );
    }
    if i.saver_active && d == 20_160 {
        format!("Storage Saver is active and keeps 20,160 blocks of full proofs (seven days); a reorganisation deeper than 20,160 blocks is not followed.")
    } else if i.saver_active && d == DEFAULT_DEPTH {
        format!("Storage Saver is active with the one-day profile and keeps 2,880 blocks of full proofs (about one day); a reorganisation deeper than 2,880 blocks is not followed.")
    } else {
        format!(
            "The running node keeps the latest {} blocks of full proofs; older proofs are rewritten to digest form and may be removed; a reorganisation deeper than {} blocks is not followed.",
            fmt_int(d),
            reorg
        )
    }
}

fn pass_reason_text(reason: &str) -> &'static str {
    match reason {
        "awaiting_pass" => "Waiting for the next prune pass",
        "pass_reported_nothing_new" => "The last prune pass reported nothing new",
        _ => "Eligible",
    }
}

// ---------------------------------------------------------------------------------------------
// Evaluation
// ---------------------------------------------------------------------------------------------

pub fn evaluate(i: &Inputs) -> Forecast {
    let now = i.now;
    let reserve = if i.reserve_bytes > 0 { i.reserve_bytes } else { STOP_RESERVE_BYTES };
    let free = i.free_bytes;

    // ---- policy resolution
    let archive = if i.policy_known {
        i.running_archive
    } else {
        !i.node_running && i.configured_archive
    };
    let (checkpoint_only, depth, cache_mb, cache_failed) = if i.policy_known {
        (i.checkpoint_only && !i.running_archive, if i.running_archive { None } else { i.depth }, i.cache_mb, i.cache_failed)
    } else if !i.node_running {
        (i.configured_checkpoint_only && !i.configured_archive, if i.configured_archive { None } else { i.configured_depth }, None, false)
    } else {
        (i.checkpoint_only, i.depth, i.cache_mb, i.cache_failed)
    };
    let cp_h = i.checkpoint_h;
    let cp_known = cp_h.is_some();
    let reorg_horizon = if checkpoint_only { REORG_HORIZON } else { depth.unwrap_or(DEFAULT_DEPTH).min(REORG_HORIZON) };
    let reorg_base = if i.tip > 0 { i.tip.saturating_sub(reorg_horizon).max(i.finalized) } else { i.finalized };
    let lag_blocks = if checkpoint_only { depth.unwrap_or(DEFAULT_DEPTH).max(REORG_HORIZON) } else { depth.unwrap_or(DEFAULT_DEPTH) };

    // Scan summary
    let (scan_complete, scan_age, scan_truncated, sc): (bool, Option<u64>, bool, Option<&ScanComplete>) = match &i.scan {
        ScanInfo::Complete(c) => (true, Some(c.age_secs), false, Some(c)),
        ScanInfo::Truncated => (false, None, true, None),
        ScanInfo::Unavailable => (false, None, false, None),
        ScanInfo::Pending => (false, None, false, None),
    };
    let first_whole = sc.and_then(|c| c.first_whole);

    // Cutoff: reorg-base and checkpoint aware (z0d prune::bounds / limits).
    let deep: Option<u64> = depth.map(|d| i.tip.saturating_sub(d).min(reorg_base));
    let assumed_cap: Option<u64> = cp_h.map(|cp| cp.min(i.tip));
    let cutoff: Option<u64> = if archive || !i.policy_known || i.tip == 0 {
        None
    } else if checkpoint_only {
        match (deep, assumed_cap) {
            (Some(dp), Some(cap)) => Some(dp.min(cap)),
            _ => None,
        }
    } else {
        deep
    };
    let cutoff_basis: &'static str = if archive || !i.policy_known || cutoff.is_none() {
        "none"
    } else if checkpoint_only && assumed_cap.map_or(false, |cap| deep.map_or(false, |dp| cap < dp)) {
        "checkpoint_cap"
    } else if checkpoint_only && depth.map_or(false, |d| d < REORG_HORIZON) {
        "reorg_base"
    } else {
        "depth"
    };
    let window_full_now = cutoff.zip(first_whole).map_or(false, |(c, fw)| c >= fw);
    let checkpoint_bound = checkpoint_only && cp_known && !archive && first_whole.map_or(false, |fw| fw > cp_h.unwrap_or(u64::MAX));
    let eligibility_possible = !archive && i.policy_known && match (checkpoint_only, sc) {
        (_, None) => false,
        (true, Some(_)) => cp_known && first_whole.map_or(false, |fw| fw <= cp_h.unwrap_or(0)),
        (false, Some(_)) => first_whole.is_some(),
    };

    // Block rate: measured cadence when plausible, else the nominal target.
    let target = if i.block_target_secs.is_finite() && i.block_target_secs > 0.0 { i.block_target_secs } else { DEFAULT_BLOCK_SECS };
    let nominal_bpd = 86_400.0 / target;
    let measured_bpd = i.blocks_per_day_measured.filter(|b| b.is_finite() && *b > 0.0 && *b >= 0.25 * nominal_bpd && *b <= 4.0 * nominal_bpd);
    let block_rate = measured_bpd.unwrap_or(nominal_bpd);
    let block_rate_source: &'static str = if measured_bpd.is_some() { "measured" } else { "nominal" };

    // ---- app-wide measured allocated growth (MiB/day → bytes/day)
    let rate_from_mib = |v: Option<f64>| v.filter(|x| x.is_finite() && *x > 0.0).map(|x| x * 1_048_576.0);
    let phys_is_estimate = i.phys_state == "estimate";
    let fill_rate = if phys_is_estimate { rate_from_mib(i.phys_mib_per_day) } else { None };
    let fill_rate_low = if phys_is_estimate { rate_from_mib(i.phys_low_mib_per_day) } else { None };
    let fill_rate_high = if phys_is_estimate { rate_from_mib(i.phys_high_mib_per_day) } else { None };
    let post_is_estimate = i.post_fill_state == "estimate";
    let post_measured_rate = if post_is_estimate { rate_from_mib(i.post_fill_mib_per_day) } else { None };
    let post_measured_low = if post_is_estimate { rate_from_mib(i.post_fill_low_mib_per_day) } else { None };
    let post_measured_high = if post_is_estimate { rate_from_mib(i.post_fill_high_mib_per_day) } else { None };
    let post_flat = i.post_fill_state == "flat or shrinking";
    let post_variable = i.post_fill_state == "variable";
    let post_supported = post_measured_rate.is_some() || post_flat || post_variable;

    // ---- post-fill digest projection (model, never measured)
    let recent_digest = match (sc, sc.and_then(|c| c.recent_digest_mean_bytes), sc.and_then(|c| c.recent_digest_seal_mean_bytes)) {
        (Some(c), Some(m), Some(seal)) if c.recent_digest_count > 0 && m > 0.0 => Some((m, seal, "recent_digest")),
        _ => None,
    };
    let all_digest = match (sc.and_then(|c| c.all_digest_mean_bytes), sc.and_then(|c| c.all_digest_seal_mean_bytes)) {
        (Some(m), Some(seal)) if m > 0.0 => Some((m, seal, "all_digest")),
        _ => None,
    };
    let digest_cohort = recent_digest.or(all_digest);
    let cache_limit_bytes: Option<f64> = cache_mb.filter(|mb| *mb > 0).map(|mb| mb as f64 * 1_048_576.0);
    let cache_pct = cache_limit_bytes.map(|c| if c > 0.0 { i.statements_bytes as f64 / c * 100.0 } else { 0.0 });
    let cache_saturated = cache_pct.map_or(false, |p| p >= 90.0);
    let cache_capped = !cache_failed && cache_pct.map_or(false, |p| p >= 85.0);
    let post_model_source: &'static str = match digest_cohort {
        Some((_, _, s)) => s,
        None => "none",
    };
    let post_model_bytes_per_day: Option<f64> = digest_cohort.map(|(d, seal, _)| {
        let statements_term = if cache_capped { 0.0 } else { (d - seal + 23.0).max(0.0) };
        (d + statements_term) * block_rate
    });
    let post_rate_state: &'static str = if post_measured_rate.is_some() {
        "measured"
    } else if post_model_bytes_per_day.is_some() {
        "projection"
    } else {
        "unknown"
    };
    let reduction_pct_projection = match (post_model_bytes_per_day, fill_rate) {
        (Some(m), Some(r)) if r > 0.0 && m > 0.0 => Some((1.0 - m / r) * 100.0),
        _ => None,
    };

    // ---- reclaim observation
    let reclaim_age = i.last_reclaim_at.map(|t| now.saturating_sub(t)).filter(|a| *a <= 60 * 86_400);
    let reclaim_recent = reclaim_age.map_or(false, |a| a <= POST_FILL_SETTLE_SECS);
    let reclaim_active = reclaim_age.map_or(false, |a| a <= RECLAIM_ACTIVE_SECS);
    let app_shrinking = i.phys_state == "flat or shrinking";

    // ---- phase state machine (first match wins)
    let mut phase: &'static str;
    let mut reason: &'static str = "";
    if archive {
        phase = PHASE_OFF;
        reason = "archive";
    } else if i.low_storage_stop {
        phase = PHASE_PAUSED;
        reason = "low_storage";
    } else if !i.last_prune_error.is_empty() {
        phase = PHASE_PAUSED;
        reason = "prune_error";
    } else if i.punch_supported == Some(false) {
        phase = PHASE_PAUSED;
        reason = "unsupported_fs";
    } else if i.pending_restart {
        phase = PHASE_PAUSED;
        reason = "pending_restart";
    } else if i.replaying {
        phase = PHASE_PAUSED;
        reason = "replaying";
    } else if !i.node_running {
        phase = PHASE_PAUSED;
        reason = "node_paused";
    } else if !i.policy_known {
        phase = PHASE_INSUFFICIENT;
        reason = "policy_unconfirmed";
    } else if !i.rpc_ok {
        phase = PHASE_INSUFFICIENT;
        reason = "node_unavailable";
    } else if i.tip == 0 {
        phase = PHASE_INSUFFICIENT;
        reason = "no_chain_tip";
    } else if !i.caught_up {
        phase = PHASE_INSUFFICIENT;
        reason = "syncing";
    } else {
        match &i.scan {
            ScanInfo::Pending => {
                phase = PHASE_SAVER_ENABLED;
                reason = "warming_up";
            }
            ScanInfo::Truncated => {
                phase = PHASE_INSUFFICIENT;
                reason = "store_scan_truncated";
            }
            ScanInfo::Unavailable => {
                phase = PHASE_INSUFFICIENT;
                reason = "store_scan_unavailable";
            }
            ScanInfo::Complete(c) if c.age_secs > SCAN_STALE_SECS => {
                phase = PHASE_INSUFFICIENT;
                reason = "store_scan_stale";
            }
            ScanInfo::Complete(c) => {
                if checkpoint_only && !cp_known {
                    phase = PHASE_INSUFFICIENT;
                    reason = "checkpoint_unknown";
                } else if c.first_whole.is_none() {
                    phase = PHASE_INSUFFICIENT;
                    reason = "no_full_proofs_yet";
                } else if checkpoint_bound {
                    phase = PHASE_PAUSED;
                    reason = "checkpoint_bound";
                } else if !window_full_now && i.fill_complete_at.is_none() {
                    phase = PHASE_FILLING;
                } else {
                    // The retention window is full (now or previously observed).
                    let shrinking_after = app_shrinking && i.fill_complete_at.is_some();
                    if reclaim_active || shrinking_after {
                        phase = PHASE_RECLAIMING;
                    } else if post_supported && !reclaim_recent {
                        phase = PHASE_STEADY;
                    } else {
                        phase = PHASE_ELIGIBLE;
                        reason = if i.reclaim_ever || i.last_success_at.is_some() || reclaim_age.is_some() {
                            "pass_reported_nothing_new"
                        } else {
                            "awaiting_pass"
                        };
                    }
                }
            }
        }
    }
    let fill_complete = i.fill_complete_at.is_some() || (window_full_now && (phase == PHASE_ELIGIBLE || phase == PHASE_RECLAIMING || phase == PHASE_STEADY));

    // Eligibility height: while filling, the first whole record becomes eligible at
    // first_whole + lag. Once the window is full it is the next record above the cutoff.
    let mut eligibility_height: Option<u64> = None;
    let mut eligibility_blocks: Option<u64> = None;
    if phase == PHASE_FILLING && eligibility_possible {
        if let Some(fw) = first_whole {
            let h = fw.saturating_add(lag_blocks);
            eligibility_height = Some(h);
            eligibility_blocks = Some(h.saturating_sub(i.tip));
        }
    } else if phase == PHASE_ELIGIBLE {
        if let Some(fw) = first_whole {
            if cutoff.map_or(true, |c| c < fw) {
                let h = fw.saturating_add(lag_blocks);
                eligibility_height = Some(h);
                eligibility_blocks = Some(h.saturating_sub(i.tip));
            } else {
                eligibility_height = Some(fw);
                eligibility_blocks = Some(0);
            }
        }
    }
    let eligibility_eta_secs = eligibility_blocks.map(|b| b as f64 * 86_400.0 / block_rate);
    let eligibility_eta_days = eligibility_eta_secs.map(|s| s / 86_400.0);

    // ---- fill plan
    let recent_whole_mean = sc.and_then(|c| if c.recent_whole_count > 0 { c.recent_whole_mean_bytes } else { None }).filter(|m| m.is_finite() && *m > 0.0);
    let fill_model_bytes = match (eligibility_blocks, recent_whole_mean) {
        (Some(b), Some(m)) if phase == PHASE_FILLING || phase == PHASE_ELIGIBLE => Some(b as f64 * m),
        _ => None,
    };
    let fill_rate_est = match (fill_rate, eligibility_eta_days) {
        (Some(r), Some(d)) if phase == PHASE_FILLING || phase == PHASE_ELIGIBLE => Some(r * d),
        _ => None,
    };
    let active_forecast = phase == PHASE_FILLING || phase == PHASE_ELIGIBLE || phase == PHASE_RECLAIMING || phase == PHASE_STEADY;
    let (fill_bytes, fill_source): (Option<f64>, &'static str) = if active_forecast {
        match (fill_rate_est, fill_model_bytes) {
            (Some(r), _) => (Some(r), "measured_rate"),
            (None, Some(m)) => (Some(m), "whole_record_model"),
            _ => (None, "none"),
        }
    } else {
        (None, "none")
    };
    let fill_model_disagrees = match (fill_rate_est, fill_model_bytes) {
        (Some(a), Some(b)) if a > 0.0 && b > 0.0 => (a - b).abs() / a.max(b) > 0.35,
        _ => false,
    };
    let projected_free_bytes = if phase == PHASE_FILLING { fill_bytes.map(|f| free as f64 - f) } else { None };
    let projected_free_above_reserve_bytes = projected_free_bytes.map(|p| p - reserve as f64);
    let reserve_first = if phase == PHASE_FILLING {
        free <= reserve || projected_free_bytes.map_or(false, |p| p <= reserve as f64)
    } else {
        free <= reserve && matches!(phase, PHASE_ELIGIBLE | PHASE_RECLAIMING | PHASE_STEADY)
    };
    let reserve_first_time_days = if reserve_first {
        match fill_rate {
            Some(r) if r > 0.0 => Some(((free as f64 - reserve as f64).max(0.0)) / r),
            _ => None,
        }
    } else {
        None
    };

    // ---- time to the stop reserve (never a linear fill-rate headline)
    let mut time_state: &'static str = "unknown";
    let mut time_basis: &'static str = "none";
    let mut time_days: Option<f64> = None;
    let mut time_low: Option<f64> = None;
    let mut time_high: Option<f64> = None;
    let usable = (free as f64 - reserve as f64).max(0.0);
    if reserve_first && matches!(phase, PHASE_FILLING | PHASE_ELIGIBLE | PHASE_RECLAIMING | PHASE_STEADY) {
        if let Some(d) = reserve_first_time_days {
            time_state = "estimate";
            time_basis = "reserve_first";
            time_days = Some(d);
            match (fill_rate_low, fill_rate_high) {
                (Some(low), Some(high)) if low > 0.0 && high > 0.0 => {
                    time_low = Some(usable / high);
                    time_high = Some(usable / low);
                }
                _ => {}
            }
        }
    } else if phase == PHASE_STEADY && !reclaim_recent && free > reserve {
        if let Some(r) = post_measured_rate {
            if r > 0.0 {
                time_state = "estimate";
                time_basis = "measured_post_fill";
                time_days = Some(usable / r);
                match (post_measured_low, post_measured_high) {
                    (Some(low), Some(high)) if low > 0.0 && high > 0.0 => {
                        time_low = Some(usable / high);
                        time_high = Some(usable / low);
                    }
                    _ => {}
                }
            }
        }
    } else if phase == PHASE_FILLING && !reserve_first {
        if let (Some(rp), Some(tf), Some(pf)) = (post_measured_rate, eligibility_eta_days, projected_free_bytes) {
            if rp > 0.0 && pf > reserve as f64 {
                time_state = "estimate";
                time_basis = "fill_then_measured_post_fill";
                time_days = Some(tf + (pf - reserve as f64) / rp);
            }
        }
    }

    // ---- optional constant-rate scenario (never a forecast or expiry date)
    let scenario_applicable = matches!(phase, PHASE_FILLING | PHASE_ELIGIBLE)
        && !reserve_first
        && free > reserve
        && fill_rate.is_some()
        && post_measured_rate.is_none()
        && !(phase == PHASE_STEADY);
    let (scenario_days, scenario_low, scenario_high) = if scenario_applicable {
        let r = fill_rate.unwrap_or(0.0);
        let d = if r > 0.0 { Some(usable / r) } else { None };
        let lo = match fill_rate_high {
            Some(hi) if hi > 0.0 => Some(usable / hi),
            _ => None,
        };
        let hi_d = match fill_rate_low {
            Some(lo_r) if lo_r > 0.0 => Some(usable / lo_r),
            _ => None,
        };
        (d, lo, hi_d)
    } else {
        (None, None, None)
    };

    // ---- prune summary text pieces
    let (reclaim_blocks, reclaim_bytes_reported) = parse_dropped_event(&i.last_prune_event).map(|(b, by)| (Some(b), Some(by))).unwrap_or((None, None));
    let gave_back_bytes: Option<u64> = if i.last_prune_event.is_empty() && i.last_success_at.is_some() { Some(i.reclaimed_logged_bytes) } else { None };
    let zero_normal = phase == PHASE_FILLING && i.reclaimed_logged_bytes == 0 && i.last_prune_error.is_empty();
    let zero_text: String = if zero_normal {
        format!(
            "0 B reported — normal while filling (oldest full proof {} becomes eligible at tip {})",
            first_whole.map(fmt_int).unwrap_or_else(|| "unknown".into()),
            eligibility_height.map(fmt_int).unwrap_or_else(|| "unknown".into())
        )
    } else if i.reclaimed_logged_bytes == 0 {
        "0 B reported in the current log tail".into()
    } else {
        format!("{} reported in the current log tail", fmt_bytes(i.reclaimed_logged_bytes as f64))
    };

    // ---- summary + headline
    let phase_label = phase_label_for(phase, reason);
    let policy_text = policy_sentence(i, archive, checkpoint_only, depth, cp_known, cp_h);
    let free_s = fmt_bytes(free as f64);
    let reserve_s = fmt_bytes(reserve as f64);
    let summary: String;
    let headline: String;
    match phase {
        PHASE_OFF => {
            summary = policy_text.clone();
            headline = "Archive mode — nothing is pruned; no retention forecast".into();
        }
        PHASE_PAUSED => {
            let extra = match reason {
                "low_storage" => format!("Low-storage stop is active: the node is paused to protect your data, and free space is {free_s} against the {reserve_s} stop reserve. The retention forecast resumes when the node resumes above the low-storage resume threshold."),
                "prune_error" => format!("The last prune pass failed: {}. No retention forecast is produced while the error stands.", i.last_prune_error.trim()),
                "unsupported_fs" => "The data filesystem does not support hole punching, so pruning cannot release space on this volume.".to_string(),
                "pending_restart" => "Saved storage settings differ from the running node; one graceful restart is required before the new profile's forecast applies. No profile is changed automatically.".to_string(),
                "replaying" => "The node is replaying its stored blocks; the retention forecast resumes when the replay finishes.".to_string(),
                "node_paused" => "The node is not running; the retention forecast resumes when it starts and syncs.".to_string(),
                "checkpoint_bound" => format!(
                    "The oldest stored full-proof record is {} but this checkpoint-only profile only prunes proofs at or below the assume-valid checkpoint {}; nothing stored can ever be pruned in this profile, so no fill forecast exists.",
                    first_whole.map(fmt_int).unwrap_or_else(|| "unknown".into()),
                    cp_h.map(fmt_int).unwrap_or_else(|| "unknown".into())
                ),
                _ => "The retention forecast is unavailable.".to_string(),
            };
            summary = format!("{policy_text} {extra}");
            headline = format!("Paused or blocked — {}", short_reason(reason));
        }
        PHASE_INSUFFICIENT => {
            let extra = match reason {
                "policy_unconfirmed" => "The running node's startup banner has not been confirmed (or the node is replaying), so the applied storage policy and cutoff are unknown.".to_string(),
                "node_unavailable" => "The node RPC is not answering, so the chain tip and cutoff are unknown.".to_string(),
                "no_chain_tip" => "The chain tip is not available yet.".to_string(),
                "syncing" => "The node has not caught up with the network yet; the retention forecast appears after the initial sync.".to_string(),
                "store_scan_truncated" => "The blocks.z0 store scan did not complete (truncated or unreadable), so the lowest stored full-proof height is unknown and no eligibility or fill figure is invented.".to_string(),
                "store_scan_unavailable" => "The blocks.z0 store scan is unavailable, so the lowest stored full-proof height is unknown.".to_string(),
                "store_scan_stale" => "The store measurement is out of date, so the lowest stored full-proof height is not used until it is refreshed.".to_string(),
                "checkpoint_unknown" => "This checkpoint-only profile caps pruning at the compiled assume-valid checkpoint, but the running core version does not match the bundled core so the checkpoint height is unknown.".to_string(),
                "no_full_proofs_yet" => "No full-proof record is stored yet (the store currently holds only digest-form records), so there is no eligibility height to show.".to_string(),
                _ => "Prerequisites for the retention forecast are missing.".to_string(),
            };
            summary = format!("{policy_text} {extra}");
            headline = format!("Insufficient data — {}", short_reason(reason));
        }
        PHASE_SAVER_ENABLED => {
            summary = format!("{policy_text} The storage profile is confirmed; the dashboard is collecting its first store measurement and the allocation samples before it projects retention. No numbers are invented before the measurement completes.");
            headline = "Storage Saver enabled — collecting measurements".into();
        }
        PHASE_FILLING => {
            let fw = first_whole.unwrap_or(0);
            let mut s2 = match (eligibility_height, eligibility_blocks, eligibility_eta_days) {
                (Some(eh), Some(eb), Some(d)) => format!(
                    "The retention window is still filling: the oldest full-proof block stored is {} and it becomes eligible for pruning at chain height {} — about {} blocks (≈{} days).",
                    fmt_int(fw),
                    fmt_int(eh),
                    fmt_int(eb),
                    fmt_days(d)
                ),
                (Some(eh), Some(eb), None) => format!(
                    "The retention window is still filling: the oldest full-proof block stored is {} and it becomes eligible for pruning at chain height {} — about {} blocks (time unknown: block rate unavailable).",
                    fmt_int(fw),
                    fmt_int(eh),
                    fmt_int(eb)
                ),
                _ => format!("The retention window is still filling: the oldest full-proof block stored is {}.", fmt_int(fw)),
            };
            if fill_source == "whole_record_model" {
                s2.push_str(" Fill until then is projected from the recent whole-record mean — a projection, not a measurement.");
            }
            let s3 = if reserve_first {
                match (fill_bytes, reserve_first_time_days) {
                    (Some(f), Some(t)) => format!(
                        "Free space is {free_s} and the additional fill (≈{}) exceeds the usable space above the {reserve_s} stop reserve, so the reserve is reached before the retention window fills: at the measured fill rate the reserve is reached in ≈{} days, and the low-storage stop pauses the node before the window is full.",
                        fmt_bytes(f),
                        fmt_days(t)
                    ),
                    _ => format!(
                        "Free space is {free_s} and the additional fill is projected to exceed the usable space above the {reserve_s} stop reserve, so the reserve is reached before the retention window fills, but the remaining time is unknown because no measured allocation rate is available."
                    ),
                }
            } else {
                match (projected_free_bytes, fill_bytes) {
                    (Some(p), Some(f)) => format!(
                        "Free space is {free_s} and is projected at ≈{} when the window is full, above the {reserve_s} stop reserve (additional fill ≈{}).",
                        fmt_bytes(p),
                        fmt_bytes(f)
                    ),
                    _ => format!(
                        "Free space is {free_s}; the additional fill until the window is full is unknown (no measured allocation rate and no whole-record mean), and the stop reserve is {reserve_s}."
                    ),
                }
            };
            let mut s4 = if let Some(r) = post_measured_rate {
                format!(
                    "Post-fill growth is measured at {}/day over {} min, so the stop reserve is estimated in ≈{} days.",
                    fmt_bytes(r),
                    i.post_fill_window_min,
                    time_days.map(fmt_days).unwrap_or_else(|| "—".into())
                )
            } else {
                "Post-fill growth is not measured yet, so the time to the stop reserve after filling is not estimated.".to_string()
            };
            if scenario_applicable {
                if let (Some(sd), Some(sr)) = (scenario_days, fill_rate) {
                    s4.push_str(&format!(
                        " A constant-rate scenario of the current measured fill rate ({}/day) gives ≈{} days, which assumes the fill rate continues unchanged and is not a forecast or an expiry date.",
                        fmt_bytes(sr),
                        fmt_days(sd)
                    ));
                }
            }
            if zero_normal {
                s4.push_str(" A 0 B prune result is normal while filling.");
            }
            summary = format!("{policy_text} {s2} {s3} {s4}");
            headline = if reserve_first {
                match reserve_first_time_days {
                    Some(t) => format!("Reserve reached before fill — ≈{} days to the {} stop reserve", fmt_days(t), reserve_s),
                    None => format!("Reserve reached before fill — time unknown ({} stop reserve)", reserve_s),
                }
            } else {
                match (eligibility_eta_days, projected_free_bytes) {
                    (Some(d), Some(p)) => {
                        let tail = match time_days {
                            Some(td) => format!("≈{} days to the stop reserve after fill", fmt_days(td)),
                            None => "post-fill stop-reserve time not estimable yet".to_string(),
                        };
                        format!("Filling retention window — fills in ≈{} days; ≈{} free when full; {}", fmt_days(d), fmt_bytes(p), tail)
                    }
                    (Some(d), None) => format!("Filling retention window — fills in ≈{} days; post-fill stop-reserve time not estimable yet", fmt_days(d)),
                    _ => "Filling retention window — eligibility height unknown".to_string(),
                }
            };
        }
        PHASE_ELIGIBLE => {
            let fw = first_whole.unwrap_or(0);
            let co = cutoff.unwrap_or(0);
            let mut s2 = if co >= fw {
                format!(
                    "The retention window is full: the oldest full-proof block stored is {} and the prune cutoff is {} ({}).",
                    fmt_int(fw),
                    fmt_int(co),
                    cutoff_basis_text(cutoff_basis)
                )
            } else {
                format!(
                    "The retention window is full: the oldest retained full-proof record is {} and the current prune cutoff is {} ({}); it becomes eligible again at chain height {}.",
                    fmt_int(fw),
                    fmt_int(co),
                    cutoff_basis_text(cutoff_basis),
                    eligibility_height.map(fmt_int).unwrap_or_else(|| "unknown".into())
                )
            };
            s2.push(' ');
            s2.push_str(if reason == "awaiting_pass" {
                "Pruning is eligible up to the cutoff; z0d runs a prune pass about every 10 minutes."
            } else {
                "The last prune pass reported nothing new in the current log tail."
            });
            let mut s3 = if let Some(r) = post_measured_rate {
                format!(
                    "Post-fill growth is measured at {}/day over {} min, so the stop reserve is estimated in ≈{} days.",
                    fmt_bytes(r),
                    i.post_fill_window_min,
                    time_days.map(fmt_days).unwrap_or_else(|| "—".into())
                )
            } else {
                "Post-fill growth is not measured yet, so the time to the stop reserve is not estimated.".to_string()
            };
            if scenario_applicable {
                if let (Some(sd), Some(sr)) = (scenario_days, fill_rate) {
                    s3.push_str(&format!(
                        " A constant-rate scenario of the current measured fill rate ({}/day) gives ≈{} days, which is not a forecast or an expiry date.",
                        fmt_bytes(sr),
                        fmt_days(sd)
                    ));
                }
            }
            summary = format!("{policy_text} {s2} {s3}");
            headline = if co >= fw {
                format!("Eligible for pruning at ≤ {} — oldest full proof {}", fmt_int(co), fmt_int(fw))
            } else {
                format!(
                    "Window full — oldest full proof {} next eligible at tip {} ({})",
                    fmt_int(fw),
                    eligibility_height.map(fmt_int).unwrap_or_else(|| "unknown".into()),
                    eligibility_eta_days.map(|d| format!("≈{} days", fmt_days(d))).unwrap_or_else(|| "time unknown".into())
                )
            };
        }
        PHASE_RECLAIMING => {
            let what = if i.phys_state == "flat or shrinking" && !reclaim_active {
                "the allocated data directory size is shrinking after eligibility; growth measurement is paused until the prune passes settle.".to_string()
            } else if let (Some(blocks), Some(bytes)) = (reclaim_blocks, reclaim_bytes_reported) {
                format!(
                    "the last reported prune pass dropped {} stored block(s) ({} reported reclaimed{}); growth measurement is paused until the passes settle.",
                    blocks,
                    fmt_bytes(bytes as f64),
                    reclaim_age.map(|a| format!(", observed {} s ago", a)).unwrap_or_default()
                )
            } else if let Some(b) = gave_back_bytes {
                format!("the node gave back {} left by dropped proofs at startup; growth measurement is paused until the passes settle.", fmt_bytes(b as f64))
            } else {
                "a prune pass was observed recently; growth measurement is paused until the passes settle.".to_string()
            };
            summary = format!("{policy_text} Reclamation is in progress: {what} The oldest full-proof record is {} and the prune cutoff is {}.", first_whole.map(fmt_int).unwrap_or_else(|| "unknown".into()), cutoff.map(fmt_int).unwrap_or_else(|| "unknown".into()));
            headline = "Reclaiming space — growth measurement paused while prune passes settle".into();
        }
        PHASE_STEADY => {
            let fw = first_whole.unwrap_or(0);
            let co = cutoff.unwrap_or(0);
            let rate_part = if let Some(r) = post_measured_rate {
                let days_s = match time_days {
                    Some(d) => match (time_low, time_high) {
                        (Some(lo), Some(hi)) => format!("the stop reserve is estimated in ≈{} days (range ≈{}–{} days at the measured rate quartiles)", fmt_days(d), fmt_days(lo), fmt_days(hi)),
                        _ => format!("the stop reserve is estimated in ≈{} days", fmt_days(d)),
                    },
                    None => "the stop reserve is not approaching at this rate".to_string(),
                };
                format!(
                    "Post-fill growth is measured at {}/day over {} min ({} stable samples){}; {}.",
                    fmt_bytes(r),
                    i.post_fill_window_min,
                    i.post_fill_samples,
                    match (post_measured_low, post_measured_high) {
                        (Some(lo), Some(hi)) => format!(", rate range {}–{}/day", fmt_bytes(lo), fmt_bytes(hi)),
                        _ => "; uncertainty not quantified".to_string(),
                    },
                    days_s
                )
            } else if post_flat {
                "Post-fill allocated growth is flat or shrinking, so the stop reserve is not approaching at the measured rate.".to_string()
            } else {
                "Post-fill allocated growth varies too much for a countdown, so no time to the stop reserve is estimated.".to_string()
            };
            summary = format!(
                "{policy_text} {rate_part} The oldest retained full-proof record is {} and the prune cutoff is {} ({}).",
                fmt_int(fw),
                fmt_int(co),
                cutoff_basis_text(cutoff_basis)
            );
            headline = if let Some(r) = post_measured_rate {
                match time_days {
                    Some(d) => format!("Steady growth measured — {}/day (post-fill); ≈{} days to the {} stop reserve", fmt_bytes(r), fmt_days(d), reserve_s),
                    None => format!("Steady growth measured — {}/day (post-fill)", fmt_bytes(r)),
                }
            } else if post_flat {
                "Steady growth measured — not growing (post-fill)".into()
            } else {
                "Steady growth measured — growth varies (post-fill)".into()
            };
        }
        _ => {
            summary = policy_text.clone();
            headline = phase_label.clone();
        }
    }

    Forecast {
        now,
        phase,
        reason,
        phase_label,
        headline,
        summary,
        policy_known: i.policy_known,
        archive,
        checkpoint_only,
        depth,
        cache_mb,
        cache_failed,
        reorg_horizon,
        reorg_base,
        finalized: i.finalized,
        tip: i.tip,
        checkpoint_h: cp_h,
        checkpoint_known: cp_known,
        assumed_cap,
        lag_blocks,
        cutoff,
        cutoff_basis,
        first_whole,
        whole_blocks: sc.map(|c| c.whole_blocks).unwrap_or(0),
        digest_blocks: sc.map(|c| c.digest_blocks).unwrap_or(0),
        max_digest_height: sc.and_then(|c| c.max_digest_height),
        scan_complete,
        scan_age_secs: scan_age,
        scan_truncated,
        window_full: window_full_now || (fill_complete && cutoff.map_or(false, |c| first_whole.map_or(false, |fw| c >= fw))),
        fill_complete,
        eligibility_possible,
        checkpoint_bound,
        eligibility_height,
        eligibility_blocks,
        eligibility_eta_secs,
        eligibility_eta_days,
        block_rate_per_day: block_rate,
        block_rate_source,
        free_bytes: free as f64,
        reserve_bytes: reserve as f64,
        fill_bytes,
        fill_source,
        fill_rate_bytes_per_day: fill_rate,
        fill_rate_low,
        fill_rate_high,
        fill_window_min: if fill_rate.is_some() { i.phys_window_min } else { 0 },
        fill_samples: if fill_rate.is_some() { i.phys_samples } else { 0 },
        fill_model_bytes,
        fill_model_disagrees,
        whole_record_mean_bytes: recent_whole_mean,
        projected_free_bytes,
        projected_free_above_reserve_bytes,
        reserve_first,
        reserve_first_time_days,
        time_state,
        time_basis,
        time_to_reserve_days: time_days,
        time_to_reserve_low_days: time_low,
        time_to_reserve_high_days: time_high,
        scenario_applicable,
        scenario_days,
        scenario_low_days: scenario_low,
        scenario_high_days: scenario_high,
        scenario_rate_bytes_per_day: if scenario_applicable { fill_rate } else { None },
        post_rate_state,
        post_measured_state: i.post_fill_state.clone(),
        post_measured_bytes_per_day: post_measured_rate,
        post_measured_window_min: if post_measured_rate.is_some() { i.post_fill_window_min } else { 0 },
        post_measured_samples: if post_measured_rate.is_some() { i.post_fill_samples } else { 0 },
        post_measured_low,
        post_measured_high,
        post_model_bytes_per_day,
        post_model_source,
        cache_capped,
        reduction_pct_projection,
        post_fill_since: i.post_fill_since,
        phys_state: i.phys_state.clone(),
        phys_mib_per_day: i.phys_mib_per_day.filter(|v| v.is_finite()),
        phys_window_min: i.phys_window_min,
        phys_samples: i.phys_samples,
        phys_low_mib_per_day: i.phys_low_mib_per_day.filter(|v| v.is_finite()),
        phys_high_mib_per_day: i.phys_high_mib_per_day.filter(|v| v.is_finite()),
        blocks_per_day_measured: measured_bpd,
        last_prune_error: i.last_prune_error.clone(),
        last_prune_event: i.last_prune_event.clone(),
        prune_events_in_log: i.prune_events_in_log,
        reported_bytes: i.reclaimed_logged_bytes,
        punched_bytes: i.reclaimed_bytes,
        reclaim_recent,
        reclaim_age_secs: reclaim_age,
        last_success_at: i.last_success_at,
        last_reclaim_at: i.last_reclaim_at,
        reclaim_blocks,
        reclaim_bytes_reported,
        gave_back_bytes,
        zero_normal,
        zero_text,
        statements_bytes: i.statements_bytes,
        cache_limit_bytes,
        cache_pct,
        cache_saturated,
        reorg_rpc_horizon: i.reorg_rpc_horizon,
        reorg_beyond_horizon: i.reorg_beyond_horizon,
        reorg_deepest: i.reorg_deepest,
        punch_supported: i.punch_supported,
        low_storage_stop: i.low_storage_stop,
    }
}

fn cutoff_basis_text(b: &str) -> &'static str {
    match b {
        "depth" => "prune depth",
        "reorg_base" => "reorganisation horizon bound",
        "checkpoint_cap" => "assume-valid checkpoint cap",
        _ => "unknown",
    }
}

// ---------------------------------------------------------------------------------------------
// v3.2.0 release-checks Storage Saver contract view (API/UI mapping, exact decimal strings)
// ---------------------------------------------------------------------------------------------

/// Inputs of the release-checks storage fixture. Decimal amounts are exact strings
/// (1 GB = 1e9 bytes, decimal units; `seconds_per_block`, `observed_seconds` whole seconds).
#[derive(Clone, Debug, PartialEq)]
pub struct ContractInput {
    pub depth: Option<u64>,
    pub first_full: Option<u64>,
    pub tip: u64,
    pub seconds_per_block: u64,
    pub allocated_gb_day: Option<String>,
    pub logical_gb_day: Option<String>,
    pub free_gb: String,
    pub reserve_gb: String,
    pub observed_seconds: u64,
    pub healthy: bool,
    pub projected_bytes_day: Option<u64>,
    pub failed_passes: u64,
    pub allocated_still_rising: bool,
}

/// One contract view: measured values, conditional forecast and runtime-only flags kept apart.
/// Every rate/days/GB field is a 2-decimal string (ROUND_HALF_UP) or None when not measured.
#[derive(Clone, Debug, PartialEq)]
pub struct ContractView {
    pub phase: String,
    pub measured_gb_day: Option<String>,
    /// Logical growth (bytes written). Never substituted for the measured physical rate.
    pub logical_gb_day: Option<String>,
    pub eligibility: Option<u64>,
    pub remaining_blocks: Option<u64>,
    pub days_to_eligibility: Option<String>,
    pub extra_gb: Option<String>,
    pub free_after_gb: Option<String>,
    pub model_label: String,
    pub projected_mb_day: Option<String>,
    pub projected_30d_gb: Option<String>,
    pub reserve_warning: bool,
    pub reclaim_warning: bool,
    pub cutoff: Option<u64>,
    pub unconditional_days_left: bool,
    pub assumes_reclaimed: bool,
    pub eligible_now: bool,
    pub substituted_model_for_measurement: bool,
}

/// Exact decimal string -> integer nano-units (1e-9), non-negative, at most 9 decimals.
fn contract_dec_nano(s: &str) -> Option<i128> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let (int, frac) = match s.split_once('.') {
        Some((a, b)) => (a, b),
        None => (s, ""),
    };
    if int.is_empty() || frac.len() > 9 || !int.chars().all(|c| c.is_ascii_digit()) || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut v: i128 = 0;
    for c in int.chars() {
        v = v.checked_mul(10)?.checked_add((c as u8 - b'0') as i128)?;
    }
    let mut f: i128 = 0;
    for c in frac.chars() {
        f = f * 10 + (c as u8 - b'0') as i128;
    }
    for _ in frac.len()..9 {
        f *= 10;
    }
    v.checked_mul(1_000_000_000)?.checked_add(f)
}

fn contract_fmt_centi(c: i128) -> String {
    let neg = c < 0;
    let a = c.unsigned_abs();
    let s = format!("{}.{:02}", a / 100, a % 100);
    if neg {
        format!("-{s}")
    } else {
        s
    }
}

/// round-half-up division for non-negative integers.
fn contract_div_half_up(num: u128, den: u128) -> u128 {
    if den == 0 {
        return 0;
    }
    (num + den / 2) / den
}

fn contract_fmt_ratio_cents(num: u128, den: u128) -> String {
    contract_fmt_centi(contract_div_half_up(num.saturating_mul(100), den) as i128)
}

fn contract_fmt_signed_ratio_cents(num: i128, den: i128) -> String {
    let neg = num < 0;
    let n = num.unsigned_abs();
    let d = den.unsigned_abs();
    let c = contract_div_half_up(n.saturating_mul(100), d) as i128;
    contract_fmt_centi(if neg { -c } else { c })
}

fn contract_str_or_null(o: &Option<String>) -> FJ {
    match o {
        Some(s) => FJ::Str(s.clone()),
        None => FJ::Null,
    }
}

/// Evaluate the release-checks storage fixture with exact rational arithmetic. The projection
/// model (`projected_bytes_day`) is reported separately and never substituted for a measured
/// rate; `assumes_reclaimed` and `unconditional_days_left` are always false.
pub fn contract_eval(ci: &ContractInput) -> ContractView {
    let free_n = contract_dec_nano(&ci.free_gb).unwrap_or(0);
    let reserve_n = contract_dec_nano(&ci.reserve_gb).unwrap_or(0);
    let logical_gb_day = ci.logical_gb_day.as_deref().and_then(contract_dec_nano).map(|n| contract_fmt_signed_ratio_cents(n, 1_000_000_000));
    let alloc_n = ci.allocated_gb_day.as_deref().and_then(contract_dec_nano);
    let secs = if ci.seconds_per_block > 0 { ci.seconds_per_block as i128 } else { 30 };
    let depth = ci.depth;
    let reclaim_warning = !ci.healthy && ci.failed_passes > 0 && ci.allocated_still_rising;
    let cutoff = match depth {
        Some(d) if ci.tip > 0 => Some(ci.tip.saturating_sub(d)),
        _ => None,
    };
    let insufficient = ci.first_full.is_none() || alloc_n.is_none() || ci.observed_seconds == 0;
    let eligibility = match (ci.first_full, depth) {
        (Some(f), Some(d)) if !insufficient => Some(f.saturating_add(d)),
        _ => None,
    };
    let mut measured_gb_day = None;
    let mut remaining_blocks = None;
    let mut days_to_eligibility = None;
    let mut extra_gb = None;
    let mut free_after_gb = None;
    let mut reserve_warning = false;
    let mut eligible_now = false;
    let mut phase = "insufficient_data";
    if let (Some(elig), Some(an)) = (eligibility, alloc_n) {
        let rem = elig.saturating_sub(ci.tip) as u128;
        eligible_now = ci.tip >= elig;
        phase = if eligible_now { "eligible" } else { "filling" };
        remaining_blocks = Some(rem as u64);
        measured_gb_day = Some(contract_fmt_signed_ratio_cents(an, 1_000_000_000));
        days_to_eligibility = Some(contract_fmt_ratio_cents(rem.saturating_mul(secs as u128), 86_400));
        // Growth until eligibility uses ONLY the allocated rate (bytes actually allocated).
        extra_gb = Some(contract_fmt_ratio_cents(an as u128 * rem * secs as u128, 1_000_000_000u128 * 86_400));
        // free_after = free - allocated_rate * remaining * secs / 86400 (exact rational).
        let num = free_n * 86_400 - an * rem as i128 * secs;
        free_after_gb = Some(contract_fmt_signed_ratio_cents(num, 86_400 * 1_000_000_000));
        let free_after_centi = contract_div_half_up(num.unsigned_abs().saturating_mul(100), (86_400u128 * 1_000_000_000)) as i128;
        let free_after_centi = if num < 0 { -free_after_centi } else { free_after_centi };
        let reserve_centi = contract_div_half_up(reserve_n.unsigned_abs().saturating_mul(100), 1_000_000_000) as i128;
        reserve_warning = free_after_centi < reserve_centi;
    }
    let (projected_mb_day, projected_30d_gb) = match ci.projected_bytes_day {
        Some(b) => (
            Some(contract_fmt_ratio_cents(b as u128, 1_000_000)),
            Some(contract_fmt_ratio_cents(b as u128 * 30, 1_000_000_000)),
        ),
        None => (None, None),
    };
    ContractView {
        phase: phase.to_string(),
        measured_gb_day,
        logical_gb_day,
        eligibility,
        remaining_blocks,
        days_to_eligibility,
        extra_gb,
        free_after_gb,
        model_label: "projected".to_string(),
        projected_mb_day,
        projected_30d_gb,
        reserve_warning,
        reclaim_warning,
        cutoff,
        unconditional_days_left: false,
        assumes_reclaimed: false,
        eligible_now,
        substituted_model_for_measurement: false,
    }
}

impl ContractView {
    pub fn to_json(&self) -> String {
        use FJ::*;
        let opt_u64 = FJ::opt_u64;
        Obj(vec![
            ("phase", Str(self.phase.clone())),
            ("measured_gb_day", contract_str_or_null(&self.measured_gb_day)),
            ("logical_gb_day", contract_str_or_null(&self.logical_gb_day)),
            ("eligibility", opt_u64(self.eligibility)),
            ("remaining_blocks", opt_u64(self.remaining_blocks)),
            ("days_to_eligibility", contract_str_or_null(&self.days_to_eligibility)),
            ("extra_gb", contract_str_or_null(&self.extra_gb)),
            ("free_after_gb", contract_str_or_null(&self.free_after_gb)),
            ("model_label", Str(self.model_label.clone())),
            ("projected_mb_day", contract_str_or_null(&self.projected_mb_day)),
            ("projected_30d_gb", contract_str_or_null(&self.projected_30d_gb)),
            ("reserve_warning", Bool(self.reserve_warning)),
            ("reclaim_warning", Bool(self.reclaim_warning)),
            ("cutoff", opt_u64(self.cutoff)),
            ("unconditional_days_left", Bool(self.unconditional_days_left)),
            ("assumes_reclaimed", Bool(self.assumes_reclaimed)),
            ("eligible_now", Bool(self.eligible_now)),
            ("substituted_model_for_measurement", Bool(self.substituted_model_for_measurement)),
        ])
        .to_json()
    }
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const GB: f64 = 1_000_000_000.0;
    /// 6.63 GB/day in MiB/day (the app emits MiB/day).
    const FIXTURE_RATE_MIB_DAY: f64 = 6_630_000_000.0 / 1_048_576.0;
    /// 2,303,487 B ≈ the implied whole-record mean of the fixture (2.3035 MB).
    const FIXTURE_WHOLE_MEAN: f64 = 2_303_487.0;

    fn scan(age_secs: u64, first_whole: Option<u64>) -> ScanInfo {
        ScanInfo::Complete(ScanComplete {
            age_secs,
            first_whole,
            whole_blocks: first_whole.map(|fw| 57_793u64.saturating_sub(fw) + 1).unwrap_or(0),
            digest_blocks: first_whole.map(|fw| fw.saturating_sub(1)).unwrap_or(0),
            max_digest_height: first_whole.and_then(|fw| fw.checked_sub(1)),
            recent_whole_count: 2_880,
            recent_whole_mean_bytes: Some(FIXTURE_WHOLE_MEAN),
            recent_digest_count: 0,
            recent_digest_mean_bytes: None,
            recent_digest_seal_mean_bytes: None,
            all_digest_mean_bytes: None,
            all_digest_seal_mean_bytes: None,
        })
    }

    /// The owner's device regression fixture (test inputs only; never constants in production).
    fn fixture() -> Inputs {
        Inputs {
            now: 1_800_000_000,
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
            reorg_rpc_horizon: None,
            reorg_beyond_horizon: None,
            reorg_deepest: None,
            scan: scan(30, Some(53_001)),
            free_bytes: 75_000_000_000,
            reserve_bytes: STOP_RESERVE_BYTES,
            phys_state: "estimate".into(),
            phys_mib_per_day: Some(FIXTURE_RATE_MIB_DAY),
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

    fn assert_close(a: f64, b: f64, rel: f64, what: &str) {
        let tol = rel * b.abs().max(1.0);
        assert!((a - b).abs() <= tol, "{what}: got {a}, want {b} (tol {tol})");
    }

    #[test]
    fn regression_fixture_owner_device_filling() {
        let f = evaluate(&fixture());
        assert_eq!(f.phase, PHASE_FILLING);
        assert_eq!(f.cutoff, Some(37_633), "cutoff = tip - min(depth, reorg horizon)");
        assert_eq!(f.cutoff_basis, "depth");
        assert_eq!(f.reorg_horizon, 20_160);
        assert_eq!(f.reorg_base, 37_633);
        assert_eq!(f.first_whole, Some(53_001));
        assert_eq!(f.checkpoint_h, Some(56_400));
        assert!(!f.window_full);
        assert!(!f.fill_complete);
        assert!(f.eligibility_possible);
        assert_eq!(f.eligibility_height, Some(73_161), "53,001 + 20,160");
        assert_eq!(f.eligibility_blocks, Some(15_368), "73,161 - 57,793");
        assert_close(f.eligibility_eta_secs.unwrap(), 461_040.0, 1e-9, "eta secs");
        assert_close(f.eligibility_eta_days.unwrap(), 461_040.0 / 86_400.0, 1e-9, "eta days");
        assert_close(f.eligibility_eta_days.unwrap(), 5.3361, 1e-3, "eta days approx");
        assert_eq!(f.fill_source, "measured_rate");
        let fill_expected = 6_630_000_000.0 * 461_040.0 / 86_400.0;
        assert_close(f.fill_bytes.unwrap(), fill_expected, 1e-9, "fill bytes (6.63 GB/day x 5.3361 d)");
        assert_close(f.fill_bytes.unwrap(), 35.38e9, 1e-3, "≈35.4 GB");
        assert_eq!(fmt_bytes(f.fill_bytes.unwrap()), "35.4 GB");
        assert_close(f.fill_model_bytes.unwrap(), 15_368.0 * FIXTURE_WHOLE_MEAN, 1e-9, "whole-record model fill");
        assert_eq!(fmt_bytes(f.fill_model_bytes.unwrap()), "35.4 GB");
        assert!(!f.fill_model_disagrees, "the measured rate and the whole-record model agree within 35 %");
        assert_close(f.projected_free_bytes.unwrap(), 75_000_000_000.0 - fill_expected, 1e-9, "projected free");
        assert_eq!(fmt_bytes(f.projected_free_bytes.unwrap()), "39.6 GB");
        assert!(f.projected_free_above_reserve_bytes.unwrap() > 34_000_000_000.0);
        assert!(!f.reserve_first);
        // Post-fill rate is unknown; the headline time to the reserve is NOT the linear 10.5 days.
        assert_eq!(f.post_rate_state, "unknown");
        assert_eq!(f.time_state, "unknown");
        assert!(f.time_to_reserve_days.is_none());
        assert_eq!(f.time_basis, "none");
        // The old linear figure appears ONLY as the clearly labelled constant-rate scenario.
        assert!(f.scenario_applicable);
        assert_close(f.scenario_days.unwrap(), (75_000_000_000.0 - 5_368_709_120.0) / 6_630_000_000.0, 1e-9, "scenario days");
        assert_close(f.scenario_days.unwrap(), 10.5025, 1e-3, "scenario ~10.5 days");
        assert!(SCENARIO_LABEL.contains("not a forecast"));
        assert!(SCENARIO_LABEL.contains("expiry date"));
        // 0 B prune report is normal while filling.
        assert_eq!(f.reported_bytes, 0);
        assert!(f.zero_normal);
        assert!(f.zero_text.contains("normal while filling"));
        // Summary states the fill plan, projected free, reserve and the unknown post-fill time.
        assert!(f.summary.contains("20,160 blocks of full proofs (seven days)"), "{}", f.summary);
        assert!(f.summary.contains("oldest full-proof block stored is 53,001"), "{}", f.summary);
        assert!(f.summary.contains("chain height 73,161"), "{}", f.summary);
        assert!(f.summary.contains("≈5.34 days"), "{}", f.summary);
        assert!(f.summary.contains("75.0 GB"), "{}", f.summary);
        assert!(f.summary.contains("≈39.6 GB"), "{}", f.summary);
        assert!(f.summary.contains("5.37 GB stop reserve"), "{}", f.summary);
        assert!(f.summary.contains("Post-fill growth is not measured yet"), "{}", f.summary);
        assert!(f.summary.contains("not a forecast or an expiry date"), "{}", f.summary);
        assert!(f.summary.contains("0 B prune result is normal while filling"), "{}", f.summary);
        assert!(f.headline.starts_with("Filling retention window — fills in ≈5.34 days; ≈39.6 GB free when full"), "{}", f.headline);
        assert!(f.headline.contains("not estimable yet"), "{}", f.headline);
        // The JSON round-trips through the dashboard's own parser shape.
        let js = f.to_json();
        assert!(js.contains("\"phase\":\"filling\""), "{js}");
        assert!(js.contains("\"eligibility_height\":73161"), "{js}");
        assert!(js.contains("\"reserve_first\":false"), "{js}");
        assert!(js.contains("\"rate_state\":\"unknown\""), "{js}");
    }

    #[test]
    fn regression_fixture_boundary_73160_and_73161() {
        let mut i = fixture();
        i.tip = 73_160;
        let f = evaluate(&i);
        assert_eq!(f.cutoff, Some(53_000));
        assert_eq!(f.first_whole, Some(53_001));
        assert!(!f.window_full, "at tip 73,160 the oldest full proof is only 20,159 below the tip");
        assert_eq!(f.phase, PHASE_FILLING, "the last block is still filling");
        assert_eq!(f.eligibility_height, Some(73_161));
        assert_eq!(f.eligibility_blocks, Some(1));
        assert_close(f.eligibility_eta_secs.unwrap(), 30.0, 1e-9, "30 s left");
        assert_close(f.fill_bytes.unwrap(), 6_630_000_000.0 * 30.0 / 86_400.0, 1e-6, "one block of fill ≈2.3 MB");
        assert_eq!(fmt_bytes(f.fill_bytes.unwrap()), "2.30 MB");

        let mut i2 = fixture();
        i2.tip = 73_161;
        let f2 = evaluate(&i2);
        assert_eq!(f2.cutoff, Some(53_001));
        assert!(f2.window_full, "at tip 73,161 the first full proof is exactly depth blocks below the tip");
        assert_eq!(f2.phase, PHASE_ELIGIBLE);
        assert_eq!(f2.reason, "awaiting_pass");
        assert_eq!(f2.phase_label, "Eligible for pruning");
        assert!(f2.time_to_reserve_days.is_none());
        assert!(f2.summary.contains("Pruning is eligible up to the cutoff"), "{}", f2.summary);
        assert!(f2.headline.contains("Eligible for pruning at ≤ 53,001"), "{}", f2.headline);
        // With the fill-complete marker persisted the phase stays eligible while the pass runs.
        i2.fill_complete_at = Some(i2.now - 60);
        let f3 = evaluate(&i2);
        assert_eq!(f3.phase, PHASE_ELIGIBLE);
        assert!(f3.fill_complete);
    }

    #[test]
    fn reserve_first_warning_fixture_free_30gb() {
        let mut i = fixture();
        i.free_bytes = 30_000_000_000;
        let f = evaluate(&i);
        assert_eq!(f.phase, PHASE_FILLING);
        assert!(f.reserve_first, "usable 24.63 GB < 35.4 GB fill");
        assert_close(f.reserve_first_time_days.unwrap(), (30_000_000_000.0 - 5_368_709_120.0) / 6_630_000_000.0, 1e-9, "reserve-first time");
        assert_close(f.reserve_first_time_days.unwrap(), 3.714, 1e-2, "3.71 days");
        assert_eq!(f.time_state, "estimate");
        assert_eq!(f.time_basis, "reserve_first");
        assert_close(f.time_to_reserve_days.unwrap(), f.reserve_first_time_days.unwrap(), 1e-12, "headline time is the reserve-first number");
        assert!(!f.scenario_applicable, "no constant-rate scenario when the reserve is reached first");
        assert!(f.scenario_days.is_none());
        assert!(f.summary.contains("exceeds the usable space above the 5.37 GB stop reserve, so the reserve is reached before the retention window fills"), "{}", f.summary);
        assert!(f.summary.contains("reached in ≈3.72 days"), "{}", f.summary);
        assert!(!f.summary.contains("-5.4 GB") && !f.summary.contains("≈-"), "no negative projected free space in the text: {}", f.summary);
        assert!(f.headline.starts_with("Reserve reached before fill — ≈3.72 days"), "{}", f.headline);

        // reserve-first without a measured rate: warning still raised, time unknown.
        let mut i2 = i.clone();
        i2.phys_state = "variable".into();
        i2.phys_mib_per_day = None;
        let f2 = evaluate(&i2);
        assert!(f2.reserve_first, "fill is projected by the whole-record model and still exceeds usable");
        assert!(f2.reserve_first_time_days.is_none());
        assert!(f2.time_to_reserve_days.is_none());
        assert!(f2.summary.contains("remaining time is unknown because no measured allocation rate is available"), "{}", f2.summary);
        assert!(f2.headline.starts_with("Reserve reached before fill — time unknown"), "{}", f2.headline);

        // free already at or below the reserve
        let mut i3 = fixture();
        i3.free_bytes = 4_000_000_000;
        let f3 = evaluate(&i3);
        assert!(f3.reserve_first);
        assert_eq!(f3.reserve_first_time_days, Some(0.0));
    }

    #[test]
    fn steady_growth_measured_uses_post_fill_rate_only() {
        let mut i = fixture();
        i.tip = 80_000;
        i.fill_complete_at = Some(i.now - 3_600);
        i.last_reclaim_at = Some(i.now - 2_000);
        i.reclaim_ever = true;
        i.last_success_at = Some(i.now - 2_000);
        i.last_prune_event = "z0d: dropped the proofs of 1 stored blocks (2 MiB reclaimed)".into();
        i.reclaimed_logged_bytes = 2_097_152;
        i.scan = scan(30, Some(59_841));
        i.free_bytes = 60_000_000_000;
        i.post_fill_state = "estimate".into();
        i.post_fill_mib_per_day = Some(0.25e9 / 1_048_576.0);
        i.post_fill_window_min = 45;
        i.post_fill_samples = 5;
        i.post_fill_low_mib_per_day = Some(0.2e9 / 1_048_576.0);
        i.post_fill_high_mib_per_day = Some(0.3e9 / 1_048_576.0);
        i.phys_state = "estimate".into();
        let f = evaluate(&i);
        assert_eq!(f.phase, PHASE_STEADY);
        assert_eq!(f.post_rate_state, "measured");
        assert_close(f.post_measured_bytes_per_day.unwrap(), 0.25e9, 1e-9, "post-fill rate");
        assert_eq!(f.time_state, "estimate");
        assert_eq!(f.time_basis, "measured_post_fill");
        assert_close(f.time_to_reserve_days.unwrap(), (60_000_000_000.0 - 5_368_709_120.0) / 0.25e9, 1e-9, "time to reserve");
        assert_close(f.time_to_reserve_low_days.unwrap(), (60_000_000_000.0 - 5_368_709_120.0) / 0.3e9, 1e-9, "low days use the high rate");
        assert_close(f.time_to_reserve_high_days.unwrap(), (60_000_000_000.0 - 5_368_709_120.0) / 0.2e9, 1e-9, "high days use the low rate");
        assert!(!f.scenario_applicable, "a measured post-fill rate replaces the constant-rate scenario");
        assert!(f.summary.contains("Post-fill growth is measured at"), "{}", f.summary);
        assert!(f.headline.starts_with("Steady growth measured — "), "{}", f.headline);
        assert!(f.headline.contains("days to the 5.37 GB stop reserve"), "{}", f.headline);

        // Flat / shrinking post-fill: measured, no countdown.
        let mut i2 = i.clone();
        i2.post_fill_state = "flat or shrinking".into();
        i2.post_fill_mib_per_day = None;
        let f2 = evaluate(&i2);
        assert_eq!(f2.phase, PHASE_STEADY);
        assert!(f2.time_to_reserve_days.is_none());
        assert!(f2.summary.contains("flat or shrinking"), "{}", f2.summary);

        // Variable post-fill: measured, no countdown.
        let mut i3 = i.clone();
        i3.post_fill_state = "variable".into();
        i3.post_fill_mib_per_day = None;
        let f3 = evaluate(&i3);
        assert_eq!(f3.phase, PHASE_STEADY);
        assert!(f3.time_to_reserve_days.is_none());
        assert!(f3.summary.contains("varies too much"), "{}", f3.summary);
    }

    #[test]
    fn reclaiming_phase_pauses_measurement_until_passes_settle() {
        let mut i = fixture();
        i.tip = 73_200;
        i.fill_complete_at = Some(i.now - 600);
        i.last_reclaim_at = Some(i.now - 120);
        i.reclaim_ever = true;
        i.last_success_at = Some(i.now - 120);
        i.last_prune_event = "z0d: dropped the proofs of 1 stored blocks (2 MiB reclaimed)".into();
        i.reclaimed_logged_bytes = 2_097_152;
        i.scan = scan(30, Some(53_002));
        let f = evaluate(&i);
        assert_eq!(f.phase, PHASE_RECLAIMING);
        assert!(f.reclaim_recent);
        assert_eq!(f.reclaim_blocks, Some(1));
        assert_eq!(f.reclaim_bytes_reported, Some(2_097_152));
        assert!(f.time_to_reserve_days.is_none(), "no countdown while reclamation distorts the rate");
        assert!(!f.scenario_applicable);
        assert!(f.summary.contains("Reclamation is in progress"), "{}", f.summary);
        assert!(f.summary.contains("dropped 1 stored block(s)"), "{}", f.summary);
        // Reported bytes and punched bytes are separate figures, never summed.
        let js = f.to_json();
        assert!(js.contains("\"total\":null"), "{js}");
        assert!(js.contains("never added together"), "{js}");

        // A shrinking allocated trend after eligibility is reclaiming too (no log line yet).
        let mut i2 = fixture();
        i2.tip = 73_200;
        i2.fill_complete_at = Some(i2.now - 600);
        i2.phys_state = "flat or shrinking".into();
        i2.phys_mib_per_day = None;
        i2.scan = scan(30, Some(53_002));
        let f2 = evaluate(&i2);
        assert_eq!(f2.phase, PHASE_RECLAIMING);
        assert!(f2.summary.contains("shrinking after eligibility"), "{}", f2.summary);

        // After the settle window without a post-fill measurement the phase returns to eligible.
        let mut i3 = i.clone();
        i3.last_reclaim_at = Some(i3.now - 1_300);
        let f3 = evaluate(&i3);
        assert_eq!(f3.phase, PHASE_ELIGIBLE);
        assert!(!f3.reclaim_recent);
        assert!(f3.summary.contains("last prune pass reported nothing new"), "{}", f3.summary);
    }

    #[test]
    fn checkpoint_only_semantics() {
        // Stock checkpoint-only (40,320) with the compiled 56,400 checkpoint at the fixture tip:
        // cutoff = min(tip - 40,320, checkpoint) = 17,473 and the oldest whole record (53,001) is
        // below the checkpoint, so it becomes eligible only at tip 93,321.
        let mut i = fixture();
        i.checkpoint_only = true;
        i.depth = Some(40_320);
        i.saver_active = false;
        let f = evaluate(&i);
        assert_eq!(f.cutoff, Some(17_473));
        assert_eq!(f.cutoff_basis, "depth");
        assert_eq!(f.lag_blocks, 40_320);
        assert_eq!(f.phase, PHASE_FILLING);
        assert_eq!(f.eligibility_height, Some(53_001 + 40_320));
        assert_eq!(f.reorg_horizon, 20_160);
        assert!(f.eligibility_possible);

        // A full proof ABOVE the checkpoint can never be pruned in this profile: checkpoint bound.
        let mut i2 = i.clone();
        i2.scan = scan(30, Some(57_000));
        let f2 = evaluate(&i2);
        assert!(f2.checkpoint_bound);
        assert!(!f2.eligibility_possible);
        assert_eq!(f2.phase, PHASE_PAUSED);
        assert_eq!(f2.reason, "checkpoint_bound");
        assert!(f2.eligibility_height.is_none(), "no invented fill ETA");
        assert!(f2.summary.contains("nothing stored can ever be pruned"), "{}", f2.summary);

        // The old 53,000 checkpoint from z0 3.0.1 gives the same checkpoint-bound result for 53,001.
        let mut i3 = i.clone();
        i3.checkpoint_h = Some(53_000);
        let f3 = evaluate(&i3);
        assert!(f3.checkpoint_bound);
        assert_eq!(f3.phase, PHASE_PAUSED);

        // Below the checkpoint the cap does not bind (base fixture tip 47,611, depth 40,320).
        let mut i4 = i.clone();
        i4.tip = 47_611;
        i4.scan = scan(30, Some(1));
        i4.fill_complete_at = Some(i4.now - 60_000);
        let f4 = evaluate(&i4);
        assert_eq!(f4.cutoff, Some(7_291), "tip 47,611 - 40,320; the checkpoint cap does not bind below the checkpoint");
        assert_eq!(f4.phase, PHASE_ELIGIBLE);

        // Above the checkpoint the cap binds once tip - depth > checkpoint (tip 100,000).
        let mut i5 = i.clone();
        i5.tip = 100_000;
        i5.scan = scan(30, Some(59_000));
        i5.fill_complete_at = Some(i5.now - 60_000);
        let f5 = evaluate(&i5);
        assert_eq!(f5.cutoff, Some(56_400));
        assert_eq!(f5.cutoff_basis, "checkpoint_cap");
        // first whole 59,000 is above the checkpoint 56,400 -> checkpoint bound (paused), not eligible
        assert!(f5.checkpoint_bound);
        assert_eq!(f5.phase, PHASE_PAUSED);

        // A first whole record at or below the capped cutoff (56,400) is eligible when the cap binds.
        let mut i5b = i.clone();
        i5b.tip = 100_000;
        i5b.scan = scan(30, Some(56_000));
        i5b.fill_complete_at = Some(i5b.now - 60_000);
        let f5b = evaluate(&i5b);
        assert_eq!(f5b.cutoff, Some(56_400));
        assert_eq!(f5b.cutoff_basis, "checkpoint_cap");
        assert_eq!(f5b.phase, PHASE_ELIGIBLE);
        assert!(!f5b.checkpoint_bound);

        // checkpoint-only with depth < 20,160: the reorg horizon binds (custom 2,880).
        let mut i6 = fixture();
        i6.checkpoint_only = true;
        i6.depth = Some(2_880);
        let f6 = evaluate(&i6);
        assert_eq!(f6.cutoff, Some(37_633), "tip 57,793 - 20,160 reorg horizon");
        assert_eq!(f6.cutoff_basis, "reorg_base");
        assert_eq!(f6.lag_blocks, 20_160);
        assert_eq!(f6.eligibility_height, Some(53_001 + 20_160));

        // checkpoint-only with an unknown checkpoint height (core mismatch): insufficient.
        let mut i7 = i.clone();
        i7.checkpoint_h = None;
        let f7 = evaluate(&i7);
        assert_eq!(f7.phase, PHASE_INSUFFICIENT);
        assert_eq!(f7.reason, "checkpoint_unknown");
    }

    #[test]
    fn one_day_profile_filling_and_legacy_profiles() {
        // One-day profile (2,880 past the checkpoint): tip 57,793, first whole 57,000.
        let mut i = fixture();
        i.depth = Some(2_880);
        i.scan = scan(30, Some(57_000));
        let f = evaluate(&i);
        assert_eq!(f.cutoff, Some(54_913));
        assert_eq!(f.eligibility_height, Some(57_000 + 2_880));
        assert_eq!(f.eligibility_blocks, Some(2_087));
        assert_close(f.eligibility_eta_days.unwrap(), 2_087.0 / 2_880.0, 1e-9, "one-day eta");
        assert_close(f.eligibility_eta_days.unwrap(), 0.7247, 1e-3, "≈0.72 days");
        assert_eq!(f.phase, PHASE_FILLING);
        assert!(f.summary.contains("one-day profile"), "{}", f.summary);
        assert!(f.summary.contains("reorganisation deeper than 2,880 blocks is not followed"), "{}", f.summary);

        // Custom past-checkpoint depth 10,080.
        let mut i2 = fixture();
        i2.depth = Some(10_080);
        i2.saver_active = false;
        let f2 = evaluate(&i2);
        assert_eq!(f2.cutoff, Some(47_713));
        assert_eq!(f2.eligibility_height, Some(53_001 + 10_080));
        assert_eq!(f2.phase, PHASE_FILLING);

        // Archive: off, nothing pruned, no forecast.
        let mut i3 = fixture();
        i3.running_archive = true;
        let f3 = evaluate(&i3);
        assert_eq!(f3.phase, PHASE_OFF);
        assert!(f3.cutoff.is_none());
        assert!(f3.time_to_reserve_days.is_none());
        assert!(f3.summary.contains("Archive mode is on"), "{}", f3.summary);

        // Legacy stock when the node is stopped and archive is configured: off.
        let mut i4 = fixture();
        i4.policy_known = false;
        i4.node_running = false;
        i4.configured_archive = true;
        let f4 = evaluate(&i4);
        assert_eq!(f4.phase, PHASE_OFF);
    }

    #[test]
    fn fresh_store_mixed_histories_and_scan_states() {
        // Fresh store after sync: no whole record yet -> insufficient, no invented eligibility.
        let mut i = fixture();
        i.scan = ScanInfo::Complete(ScanComplete { age_secs: 10, first_whole: None, whole_blocks: 0, digest_blocks: 15_000, max_digest_height: Some(57_793), ..Default::default() });
        let f = evaluate(&i);
        assert_eq!(f.phase, PHASE_INSUFFICIENT);
        assert_eq!(f.reason, "no_full_proofs_yet");
        assert!(f.eligibility_height.is_none());
        assert!(f.summary.contains("No full-proof record is stored yet"), "{}", f.summary);

        // Truncated scan: unknown, never max_digest_height as a substitute.
        let mut i2 = fixture();
        i2.scan = ScanInfo::Truncated;
        let f2 = evaluate(&i2);
        assert_eq!(f2.phase, PHASE_INSUFFICIENT);
        assert_eq!(f2.reason, "store_scan_truncated");
        assert!(f2.first_whole.is_none());

        // Stale scan (> 900 s) -> insufficient.
        let mut i3 = fixture();
        i3.scan = scan(901, Some(53_001));
        let f3 = evaluate(&i3);
        assert_eq!(f3.phase, PHASE_INSUFFICIENT);
        assert_eq!(f3.reason, "store_scan_stale");

        // Pending first walk -> saver_enabled collecting measurements.
        let mut i4 = fixture();
        i4.scan = ScanInfo::Pending;
        let f4 = evaluate(&i4);
        assert_eq!(f4.phase, PHASE_SAVER_ENABLED);
        assert_eq!(f4.reason, "warming_up");

        // Mixed proof history: whole records below a digest gap (first whole 1, max digest 28,698).
        let mut i5 = fixture();
        i5.scan = ScanInfo::Complete(ScanComplete { age_secs: 20, first_whole: Some(1), whole_blocks: 43_451, digest_blocks: 4_188, max_digest_height: Some(28_698), recent_whole_count: 2_880, recent_whole_mean_bytes: Some(FIXTURE_WHOLE_MEAN), ..Default::default() });
        i5.fill_complete_at = Some(i5.now - 86_400);
        let f5 = evaluate(&i5);
        assert_eq!(f5.phase, PHASE_ELIGIBLE);
        assert_eq!(f5.cutoff, Some(37_633));
        assert!(f5.summary.contains("oldest full-proof block stored is 1"), "{}", f5.summary);
    }

    #[test]
    fn rate_unavailable_uses_whole_record_model_and_omits_scenario() {
        let mut i = fixture();
        i.phys_state = "insufficient".into();
        i.phys_mib_per_day = None;
        i.phys_window_min = 0;
        i.phys_samples = 2;
        let f = evaluate(&i);
        assert_eq!(f.phase, PHASE_FILLING);
        assert_eq!(f.fill_source, "whole_record_model");
        assert_close(f.fill_bytes.unwrap(), 15_368.0 * FIXTURE_WHOLE_MEAN, 1e-9, "projection fill");
        assert!(f.scenario_applicable == false, "scenario needs a measured fill rate");
        assert!(f.scenario_days.is_none());
        assert_eq!(f.eligibility_height, Some(73_161), "eligibility height still shown");
        assert!(f.summary.contains("projected from the recent whole-record mean — a projection, not a measurement"), "{}", f.summary);
        assert!(!f.summary.contains("not a forecast or an expiry date"), "no constant-rate scenario without a measured rate: {}", f.summary);

        // Variable fill rate: no countdown, fill through the model; no scenario.
        let mut i2 = fixture();
        i2.phys_state = "variable".into();
        i2.phys_mib_per_day = None;
        let f2 = evaluate(&i2);
        assert_eq!(f2.fill_source, "whole_record_model");
        assert!(!f2.scenario_applicable);

        // No rate and no whole-record mean: fill unknown, no invented number.
        let mut i3 = fixture();
        i3.phys_state = "flat or shrinking".into();
        i3.phys_mib_per_day = None;
        i3.scan = ScanInfo::Complete(ScanComplete { age_secs: 20, first_whole: Some(53_001), whole_blocks: 4_793, recent_whole_count: 0, ..Default::default() });
        let f3 = evaluate(&i3);
        assert_eq!(f3.fill_source, "none");
        assert!(f3.fill_bytes.is_none());
        assert!(f3.projected_free_bytes.is_none());
        assert!(f3.summary.contains("additional fill until the window is full is unknown"), "{}", f3.summary);
    }

    #[test]
    fn paused_blocked_and_insufficient_reasons() {
        let cases: Vec<(Box<dyn Fn(&mut Inputs)>, &str, &str)> = vec![
            (Box::new(|i: &mut Inputs| i.low_storage_stop = true), PHASE_PAUSED, "low_storage"),
            (Box::new(|i: &mut Inputs| i.last_prune_error = "z0d: proof pruning: disk error".into()), PHASE_PAUSED, "prune_error"),
            (Box::new(|i: &mut Inputs| i.punch_supported = Some(false)), PHASE_PAUSED, "unsupported_fs"),
            (Box::new(|i: &mut Inputs| i.pending_restart = true), PHASE_PAUSED, "pending_restart"),
            (Box::new(|i: &mut Inputs| i.replaying = true), PHASE_PAUSED, "replaying"),
            (Box::new(|i: &mut Inputs| i.node_running = false), PHASE_PAUSED, "node_paused"),
            (Box::new(|i: &mut Inputs| i.policy_known = false), PHASE_INSUFFICIENT, "policy_unconfirmed"),
            (Box::new(|i: &mut Inputs| i.rpc_ok = false), PHASE_INSUFFICIENT, "node_unavailable"),
            (Box::new(|i: &mut Inputs| { i.tip = 0; }), PHASE_INSUFFICIENT, "no_chain_tip"),
            (Box::new(|i: &mut Inputs| i.caught_up = false), PHASE_INSUFFICIENT, "syncing"),
            (Box::new(|i: &mut Inputs| i.scan = ScanInfo::Unavailable), PHASE_INSUFFICIENT, "store_scan_unavailable"),
        ];
        for (mutate, want_phase, want_reason) in cases {
            let mut i = fixture();
            mutate(&mut i);
            let f = evaluate(&i);
            assert_eq!(f.phase, want_phase, "reason {want_reason}: {}", f.summary);
            assert_eq!(f.reason, want_reason);
            assert!(f.time_to_reserve_days.is_none(), "no forecast while {want_reason}");
            assert!(!f.scenario_applicable, "no scenario for {want_reason}");
            assert!(!f.phase_label.is_empty());
            assert!(!f.headline.is_empty());
        }
        // Unsupported hole punch (None = probe unknown) is not an error.
        let mut i = fixture();
        i.punch_supported = None;
        assert_eq!(evaluate(&i).phase, PHASE_FILLING);
        // A standing prune error clears the forecast even while filling; the 0 B note is not an error.
        let mut i2 = fixture();
        assert!(evaluate(&i2).zero_normal);
        i2.last_prune_error = "z0d: proof pruning: io error".into();
        let f2 = evaluate(&i2);
        assert_eq!(f2.phase, PHASE_PAUSED);
        assert_eq!(f2.reason, "prune_error");
        assert!(!f2.zero_normal);
    }

    #[test]
    fn cache_saturation_and_digest_projection() {
        let mut i = fixture();
        i.scan = ScanInfo::Complete(ScanComplete {
            age_secs: 20,
            first_whole: Some(53_001),
            whole_blocks: 4_793,
            digest_blocks: 2_880,
            max_digest_height: Some(53_000),
            recent_whole_count: 2_880,
            recent_whole_mean_bytes: Some(FIXTURE_WHOLE_MEAN),
            recent_digest_count: 2_880,
            recent_digest_mean_bytes: Some(39_549.5),
            recent_digest_seal_mean_bytes: Some(2_925.6),
            all_digest_mean_bytes: Some(39_549.5),
            all_digest_seal_mean_bytes: Some(2_925.6),
        });
        // statements 235.7 MB of 256 MiB (= 268.4 MB) -> 87.8 %: capped -> no statements growth
        // (>= 85 % capped; saturation is called at >= 90 %).
        let f = evaluate(&i);
        assert!(f.cache_capped);
        assert!(!f.cache_saturated);
        assert_eq!(f.post_rate_state, "projection");
        assert_eq!(f.post_model_source, "recent_digest");
        assert_close(f.post_model_bytes_per_day.unwrap(), 39_549.5 * 2_880.0, 1e-9, "capped projection = digest record bytes only");
        let js = f.to_json();
        assert!(js.contains("\"rate_state\":\"projection\""), "{js}");
        assert!(js.contains("\"cache_capped\":true"), "{js}");
        let red = f.reduction_pct_projection.unwrap();
        assert!(red > 90.0 && red < 99.5, "reduction is only a labelled projection: {red}");
        let mut i_sat = i.clone();
        i_sat.statements_bytes = 250_000_000; // 93 % of 256 MiB
        let f_sat = evaluate(&i_sat);
        assert!(f_sat.cache_saturated && f_sat.cache_capped);

        // Below the cap: the statements term is included (unbounded until the cap).
        let mut i2 = i.clone();
        i2.statements_bytes = 100_000_000;
        let f2 = evaluate(&i2);
        assert!(!f2.cache_capped);
        let expected = (39_549.5 + (39_549.5 - 2_925.6 + 23.0)) * 2_880.0;
        assert_close(f2.post_model_bytes_per_day.unwrap(), expected, 1e-9, "uncapped projection");

        // Unbounded cache (no limit): projection includes the statements term, labelled unbounded.
        let mut i3 = i.clone();
        i3.cache_mb = None;
        let f3 = evaluate(&i3);
        assert!(!f3.cache_capped);
        assert_close(f3.post_model_bytes_per_day.unwrap(), expected, 1e-9, "unbounded projection");
        assert_eq!(f3.post_model_source, "recent_digest");

        // No digest cohort: projection unknown.
        let i4 = fixture();
        let f4 = evaluate(&i4);
        assert_eq!(f4.post_rate_state, "unknown");
        assert!(f4.post_model_bytes_per_day.is_none());
        assert!(f4.reduction_pct_projection.is_none());
    }

    #[test]
    fn stale_telemetry_and_changing_rates() {
        // App telemetry missing (manager.state stale -> no app fields): fill via model, no scenario.
        let mut i = fixture();
        i.phys_state.clear();
        i.phys_mib_per_day = None;
        i.phys_window_min = 0;
        i.phys_samples = 0;
        let f = evaluate(&i);
        assert_eq!(f.fill_source, "whole_record_model");
        assert!(!f.scenario_applicable);
        // Quartiles give an uncertainty range on the measured rate.
        let mut i2 = fixture();
        i2.phys_low_mib_per_day = Some(5.0e9 / 1_048_576.0);
        i2.phys_high_mib_per_day = Some(8.0e9 / 1_048_576.0);
        let f2 = evaluate(&i2);
        assert_close(f2.scenario_low_days.unwrap(), (75_000_000_000.0 - 5_368_709_120.0) / 8.0e9, 1e-9, "scenario low uses the high rate");
        assert_close(f2.scenario_high_days.unwrap(), (75_000_000_000.0 - 5_368_709_120.0) / 5.0e9, 1e-9, "scenario high uses the low rate");
        // Fill rate and post-fill rate differ: the fill rate never leaks into the post-fill time.
        let mut i3 = fixture();
        i3.fill_complete_at = Some(i3.now - 3_600);
        i3.tip = 80_000;
        i3.scan = scan(30, Some(59_841));
        i3.post_fill_state = "estimate".into();
        i3.post_fill_mib_per_day = Some(0.1e9 / 1_048_576.0);
        i3.post_fill_window_min = 30;
        i3.post_fill_samples = 4;
        let f3 = evaluate(&i3);
        assert_eq!(f3.phase, PHASE_STEADY);
        assert_close(f3.time_to_reserve_days.unwrap(), (75_000_000_000.0 - 5_368_709_120.0) / 0.1e9, 1e-9, "post-fill rate, not the 6.63 GB/day fill rate");
        assert!(f3.time_to_reserve_days.unwrap() > 600.0, "not ~10.5 days");
    }

    #[test]
    fn reorg_finality_and_measured_block_rate() {
        // Finality raising reorg_base never changes the past-checkpoint cutoff (horizon <= depth).
        let mut i = fixture();
        i.finalized = 60_000;
        i.tip = 70_000;
        i.scan = scan(30, Some(50_000));
        let f = evaluate(&i);
        assert_eq!(f.cutoff, Some(49_840), "tip - depth");
        assert_eq!(f.cutoff_basis, "depth");
        assert_eq!(f.reorg_base, 60_000, "finalized height raises the derived reorg base");

        // Reorg lowering the tip below first_whole: window no longer full; no eligibility claim.
        let mut i2 = fixture();
        i2.tip = 52_000;
        i2.fill_complete_at = Some(i2.now - 86_400);
        i2.scan = scan(30, Some(53_001));
        let f2 = evaluate(&i2);
        assert_eq!(f2.cutoff, Some(31_840));
        assert_eq!(f2.phase, PHASE_ELIGIBLE, "the fill-complete marker keeps the steady-state phases");
        assert_eq!(f2.eligibility_height, Some(53_001 + 20_160));
        assert_eq!(f2.eligibility_blocks, Some(53_001 + 20_160 - 52_000));
        assert!(f2.headline.contains("next eligible at tip 73,161"), "{}", f2.headline);

        // Measured block rate within 0.25x-4x of nominal replaces the nominal cadence.
        let mut i3 = fixture();
        i3.blocks_per_day_measured = Some(2_880.0);
        let f3 = evaluate(&i3);
        assert_eq!(f3.block_rate_source, "measured");
        assert_close(f3.eligibility_eta_days.unwrap(), 15_368.0 / 2_880.0, 1e-9, "measured cadence equals nominal here");
        // Implausible cadence (10x nominal) falls back to the nominal target.
        let mut i4 = fixture();
        i4.blocks_per_day_measured = Some(28_800.0);
        let f4 = evaluate(&i4);
        assert_eq!(f4.block_rate_source, "nominal");
        // Another chain cadence changes the nominal ETA (15 s blocks: faster fill, scenario still applies).
        let mut i5 = fixture();
        i5.block_target_secs = 15.0;
        let f5 = evaluate(&i5);
        assert_close(f5.eligibility_eta_secs.unwrap(), 15_368.0 * 15.0, 1e-9, "15 s target");
        assert!(f5.scenario_applicable);
        // A slow cadence (60 s blocks) makes the fill longer than the usable space: reserve-first.
        let mut i6 = fixture();
        i6.block_target_secs = 60.0;
        let f6 = evaluate(&i6);
        assert!(f6.reserve_first, "10.67 days of fill at 6.63 GB/day exceeds the 69.6 GB usable space");
        assert!(!f6.scenario_applicable);
    }

    #[test]
    fn event_line_parsers_and_formatters() {
        assert_eq!(parse_dropped_event("z0d: dropped the proofs of 12 stored blocks (27 MiB reclaimed)"), Some((12, 27 * 1_048_576)));
        assert_eq!(parse_dropped_event("z0d: dropped the proofs of 1 stored blocks (2 MiB reclaimed)"), Some((1, 2 * 1_048_576)));
        assert_eq!(parse_dropped_event("z0d: proof pruning: disk error"), None);
        assert_eq!(parse_gave_back("z0d: gave back 40 MiB left by dropped proofs"), Some(40 * 1_048_576));
        assert_eq!(parse_gave_back("z0d: statements index: 5 blocks added"), None);
        assert_eq!(fmt_bytes(0.0), "0 B");
        assert_eq!(fmt_bytes(5_368_709_120.0), "5.37 GB");
        assert_eq!(fmt_bytes(75_000_000_000.0), "75.0 GB");
        assert_eq!(fmt_bytes(39_618_583_333.0), "39.6 GB");
        assert_eq!(fmt_bytes(113_902_560.0), "114 MB");
        assert_eq!(fmt_bytes(1_048_576.0), "1.05 MB");
        assert_eq!(fmt_days(5.3361), "5.34");
        assert_eq!(fmt_days(10.5025), "10.5");
        assert_eq!(fmt_int(73_161), "73,161");
        // The labelled scenario text never reads as a forecast or an expiry date.
        assert!(SCENARIO_LABEL.starts_with("Constant-rate scenario"));
        assert!(SCENARIO_LABEL.contains("not a forecast"));
    }
}

#[cfg(test)]
mod contract_tests {
    use super::*;

    fn base(tip: u64) -> ContractInput {
        ContractInput {
            depth: Some(20_160),
            first_full: Some(53_001),
            tip,
            seconds_per_block: 30,
            allocated_gb_day: Some("6.63".into()),
            logical_gb_day: Some("6.87".into()),
            free_gb: "75.00".into(),
            reserve_gb: "5.37".into(),
            observed_seconds: 21_300,
            healthy: true,
            projected_bytes_day: None,
            failed_passes: 0,
            allocated_still_rising: false,
        }
    }

    #[test]
    fn contract_fill_and_boundaries() {
        let v = contract_eval(&base(57_793));
        assert_eq!(v.phase, "filling");
        assert_eq!(v.measured_gb_day.as_deref(), Some("6.63"));
        assert_eq!(v.eligibility, Some(73_161));
        assert_eq!(v.remaining_blocks, Some(15_368));
        assert_eq!(v.days_to_eligibility.as_deref(), Some("5.34"));
        assert_eq!(v.extra_gb.as_deref(), Some("35.38"));
        assert_eq!(v.free_after_gb.as_deref(), Some("39.62"));
        assert_eq!(v.model_label, "projected");
        assert!(!v.reserve_warning && !v.reclaim_warning);
        assert_eq!(v.cutoff, Some(37_633));
        assert!(!v.unconditional_days_left && !v.assumes_reclaimed && !v.eligible_now);
        assert!(!v.substituted_model_for_measurement);
        let before = contract_eval(&base(73_160));
        assert_eq!(before.eligibility, Some(73_161));
        assert_eq!(before.remaining_blocks, Some(1));
        assert_eq!(before.cutoff, Some(53_000));
        assert!(!before.eligible_now);
        assert_eq!(before.phase, "filling");
        let at = contract_eval(&base(73_161));
        assert_eq!(at.remaining_blocks, Some(0));
        assert_eq!(at.cutoff, Some(53_001));
        assert!(at.eligible_now);
        assert_eq!(at.phase, "eligible");
        assert!(!at.assumes_reclaimed);
    }

    #[test]
    fn contract_profiles_and_specials() {
        let mut p1 = base(57_793);
        p1.depth = Some(2_880);
        p1.first_full = Some(53_001);
        let v1 = contract_eval(&p1);
        assert_eq!(v1.eligibility, Some(55_881));
        assert_eq!(v1.remaining_blocks, Some(0));
        assert_eq!(v1.cutoff, Some(54_913));
        let mut p2 = base(57_793);
        p2.depth = Some(20_160);
        p2.first_full = Some(56_401);
        let v2 = contract_eval(&p2);
        assert_eq!(v2.eligibility, Some(76_561));
        assert_eq!(v2.remaining_blocks, Some(18_768));
        assert_eq!(v2.cutoff, Some(37_633));
        let mut ins = base(57_793);
        ins.first_full = None;
        ins.allocated_gb_day = None;
        ins.observed_seconds = 0;
        let vi = contract_eval(&ins);
        assert_eq!(vi.measured_gb_day, None);
        assert_eq!(vi.eligibility, None);
        assert_eq!(vi.days_to_eligibility, None);
        assert!(!vi.unconditional_days_left);
        assert_eq!(vi.phase, "insufficient_data");
        let mut low = base(57_793);
        low.free_gb = "10.00".into();
        let vl = contract_eval(&low);
        assert!(vl.reserve_warning);
        assert!(!vl.assumes_reclaimed);
        assert_eq!(vl.extra_gb.as_deref(), Some("35.38"));
        assert_eq!(vl.free_after_gb.as_deref(), Some("-25.38"));
        let mut bad = base(80_000);
        bad.healthy = false;
        bad.failed_passes = 3;
        bad.allocated_still_rising = true;
        let vb = contract_eval(&bad);
        assert!(vb.reclaim_warning);
        assert!(!vb.assumes_reclaimed);
    }

    #[test]
    fn contract_models_are_not_measurements() {
        let mut m = base(80_000);
        m.projected_bytes_day = Some(219_152_384);
        let vm = contract_eval(&m);
        assert_eq!(vm.model_label, "projected");
        assert_eq!(vm.projected_mb_day.as_deref(), Some("219.15"));
        assert_eq!(vm.projected_30d_gb.as_deref(), Some("6.57"));
        assert_eq!(vm.measured_gb_day.as_deref(), Some("6.63"));
        assert!(!vm.substituted_model_for_measurement);
        let mut c = base(80_000);
        c.projected_bytes_day = Some(104_000_000);
        let vc = contract_eval(&c);
        assert_eq!(vc.projected_mb_day.as_deref(), Some("104.00"));
        assert_eq!(vc.projected_30d_gb.as_deref(), Some("3.12"));
        assert_eq!(vc.measured_gb_day.as_deref(), Some("6.63"));
        assert!(!vc.substituted_model_for_measurement);
    }

    #[test]
    fn contract_json_has_all_fields() {
        let j = contract_eval(&base(57_793)).to_json();
        for k in [
            "phase","measured_gb_day","eligibility","remaining_blocks","days_to_eligibility","extra_gb","free_after_gb","model_label","projected_mb_day","projected_30d_gb","reserve_warning","reclaim_warning","cutoff","unconditional_days_left","assumes_reclaimed","eligible_now","substituted_model_for_measurement",
        ] {
            assert!(j.contains(&format!("\"{k}\":")), "missing {k} in {j}");
        }
        assert!(j.contains("\"eligibility\":73161"));
        assert!(j.contains("\"extra_gb\":\"35.38\""));
        assert!(j.contains("\"projected_mb_day\":null"));
    }
}
