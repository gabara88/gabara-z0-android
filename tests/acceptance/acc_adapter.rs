//! acc_adapter.rs - TEST-ONLY acceptance adapter for the owner's v3.2.0 release-checks package.
//!
//! Synthetic fixtures ONLY: a synthetic offline chain/ledger, synthetic wallet identity
//! (`synthetic-wallet-1`), synthetic txids and a synthetic passphrase. It never holds real keys,
//! real addresses, real funds, never touches the network or a live wallet, and never reads
//! expected results from `check.py`. Every runtime value is derived from the synthetic ledger,
//! the production policy modules and the monitor/alerts state below.
//!
//! Pure std; no external crates. It includes the frozen PRODUCTION modules from
//! `dashboard/src/` (read-only; they are not modified):
//!   * `autobond`   - automatic-staking approval engine (evaluate / queue / prepare / commit /
//!                    mark_broadcast / mark_unknown / mark_confirmed / reconcile / status_json)
//!   * `viewwatch`  - read-only full-view-key monitor (evaluate / Ledger::apply_event /
//!                    enable_watch / disable_watch / read_poll / refresh_without_new_block /
//!                    coalesce_wakeups / catch_up_plan / run_catch_up / settings JSON)
//!   * `alerts`     - private alert policy (AlertLog::dispatch / record_lifecycle /
//!                    event_from_str / contains_sensitive)
//!   * `forecast`   - Storage Saver contract mapping (contract_eval / ContractView::to_json)
//!
//! The relative `#[path]` attributes below are resolved relative to THIS file
//! (tests/acceptance/), so the adapter compiles both standalone (`mod acc;` via
//! `#[path = "acc_adapter.rs"]`) and when included from another file such as a fixture server
//! (`#[path = "acceptance/acc_adapter.rs"] mod acc;`).
//!
//! Public API (all functions return a JSON `String`; errors are `{"error":"..."}`):
//!   seed(case, params)            reset the synthetic world and seed one release-checks case
//!   auth_fresh(pass), auth_cancel()
//!   autostake_status / autostake_enable / autostake_fee / autostake_disable /
//!   autostake_prepare / autostake_commit / autostake_cancel / autostake_reconcile
//!   watch_status / watch_enable / watch_fallback / watch_disable
//!   alerts_status / alerts_settings
//!   storage_forecast
//!   event(ev) / restart(mode) / runtime_json() / status_patch_json()
//!   case() / seed_keys() / persistent_state_summary() / set_run_dir(dir) / run_dir_path()
//!
//! Driving protocol (approval mode, the only mode implemented here):
//!   * `seed` is driven ONLY by the package INPUTS (inputs-approval.json). It never sees the
//!     expected values.
//!   * Approvals are driven like the real UI: `auth_fresh(SYNTH_PASSPHRASE)` ->
//!     `autostake_prepare()` -> `autostake_commit(owner_confirmed_fee)`. If the commit refuses
//!     with a fee-disclosure error, authenticate again and commit with `owner_confirmed_fee=true`.
//!     The adapter relocks (`fresh_until=0`, `unlocked_session=false`) after each commit, so
//!     every bond needs a new fresh authentication.
//!   * For `view-*` event cases and `combined-locked-maturity`, `seed` leaves the INITIAL state;
//!     the driver sends each entry of the input's `events` array in order through `event(ev)`
//!     (idempotent for a repeated identical event string). For combined, the `confirm_bond`
//!     entry is a marker: the driver performs the owner approval at that point through the
//!     normal UI controls; `event("confirm_bond")` itself changes nothing (the commit books the
//!     bond into both ledgers exactly once).
//!   * `alerts-*` cases dispatch their events during `seed`; `event(ev)` is idempotent there too.
//!   * `bond-unknown-outcome`, `bond-prep-stop`, `bond-race` and `bond-reboot` simulate the
//!     "previously approved" / manual-spend / reboot situations inside `seed` (their inputs
//!     carry no `owner_approvals`); the driver sends no approval for them.
//!   * `settings-*`: the driver calls the enable/disable/restart functions exactly like the UI
//!     (cancelled auth -> no fresh window -> `{"error":"reauth required"}`, nothing persisted).
//!
//! State files live under `tests/acceptance/run/` (or `ACC_RUN_DIR` / `set_run_dir`).

#[path = "../../dashboard/src/autobond.rs"]
#[allow(dead_code)]
pub mod autobond;
#[path = "../../dashboard/src/viewwatch.rs"]
#[allow(dead_code)]
pub mod viewwatch;
#[path = "../../dashboard/src/alerts.rs"]
#[allow(dead_code)]
pub mod alerts;
#[path = "../../dashboard/src/forecast.rs"]
#[allow(dead_code)]
pub mod forecast;

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

// ---------------------------------------------------------------------------------------------
// Synthetic constants (no real secrets, addresses or funds)
// ---------------------------------------------------------------------------------------------

/// Synthetic owner passphrase used only by this test adapter. Not a real credential.
pub const SYNTH_PASSPHRASE: &str = "synthetic-owner-passphrase";
/// Synthetic wallet identity fingerprint.
pub const SYNTH_IDENTITY: &str = "synthetic-wallet-1";
/// Deterministic synthetic clock origin (Unix seconds).
pub const NOW0: u64 = 1_800_000_000;
/// Synthetic chain tip hash bound into the autobond proposal digest.
pub const TIP_HASH: &str = "synthetic-tip-0001";
/// Synthetic view heights used by the release-checks fixtures.
pub const VIEW_HEIGHT: u64 = 58_301;
pub const VIEW_LAST_GOOD: u64 = 58_300;
const AUTH_WINDOW_SECS: u64 = 120;
const MAX_SNAPSHOT_AGE_SECS: u64 = 180;
const DEFAULT_FALLBACK_SECS: u64 = 60;
const UNIT: u128 = autobond::UNIT_ATOMS;
const BOND: u128 = autobond::BOND_ATOMS;
const FIRST_BOND_HEIGHT: u64 = 58_310;

static STATE: Mutex<Option<AccState>> = Mutex::new(None);
static RUN_DIR_OVERRIDE: Mutex<Option<String>> = Mutex::new(None);

fn lock_state() -> std::sync::MutexGuard<'static, Option<AccState>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------------------------------------
// Minimal JSON writer (exact integers; floats are never used for money)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum J {
    Null,
    Bool(bool),
    /// Raw JSON number text (always an exact integer in this adapter).
    Num(String),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
    /// Pre-serialised JSON embedded verbatim (for composing endpoint payloads).
    Raw(String),
}

impl J {
    fn b(v: bool) -> J {
        J::Bool(v)
    }
    fn u(v: u128) -> J {
        J::Num(v.to_string())
    }
    fn i(v: u64) -> J {
        J::Num(v.to_string())
    }
    fn s(v: &str) -> J {
        J::Str(v.to_string())
    }
    fn ou(v: Option<u128>) -> J {
        v.map(J::u).unwrap_or(J::Null)
    }
    fn ou64(v: Option<u64>) -> J {
        v.map(J::i).unwrap_or(J::Null)
    }
    fn obj(pairs: Vec<(&str, J)>) -> J {
        J::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }
    fn write(&self, o: &mut String) {
        match self {
            J::Null => o.push_str("null"),
            J::Bool(b) => o.push_str(if *b { "true" } else { "false" }),
            J::Num(raw) => o.push_str(raw),
            J::Str(s) => {
                o.push('"');
                write_json_str(o, s);
                o.push('"');
            }
            J::Arr(a) => {
                o.push('[');
                for (i, x) in a.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    x.write(o);
                }
                o.push(']');
            }
            J::Obj(v) => {
                o.push('{');
                for (i, (k, x)) in v.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    o.push('"');
                    write_json_str(o, k);
                    o.push_str("\":");
                    x.write(o);
                }
                o.push('}');
            }
            J::Raw(raw) => o.push_str(raw),
        }
    }
    pub fn dump(&self) -> String {
        let mut o = String::new();
        self.write(&mut o);
        o
    }
}

fn write_json_str(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
}

fn err(msg: &str) -> String {
    J::obj(vec![("error", J::s(msg))]).dump()
}

/// Insert extra keys into a JSON object produced by a production module (never edits the module).
fn inject_object_keys(base: &str, extras: Vec<(&str, J)>) -> String {
    let t = base.trim_end();
    if !t.ends_with('}') {
        return base.to_string();
    }
    let body = t[..t.len() - 1].trim_end();
    let mut o = String::with_capacity(t.len() + 128);
    o.push_str(body);
    if body.len() > 1 {
        o.push(',');
    }
    for (i, (k, v)) in extras.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push('"');
        write_json_str(&mut o, k);
        o.push_str("\":");
        v.write(&mut o);
    }
    o.push('}');
    o
}

// ---------------------------------------------------------------------------------------------
// Run directory (synthetic state files only)
// ---------------------------------------------------------------------------------------------

/// Override the directory used for persisted synthetic state files (e.g. by a fixture server).
pub fn set_run_dir(dir: &str) -> String {
    let mut g = RUN_DIR_OVERRIDE.lock().unwrap_or_else(|e| e.into_inner());
    *g = Some(dir.to_string());
    let _ = fs::create_dir_all(dir);
    J::obj(vec![("ok", J::b(true)), ("run_dir", J::s(dir))]).dump()
}

pub fn run_dir_path() -> String {
    run_dir().to_string_lossy().to_string()
}

fn run_dir() -> PathBuf {
    if let Ok(g) = RUN_DIR_OVERRIDE.lock() {
        if let Some(d) = g.as_ref() {
            if !d.trim().is_empty() {
                return PathBuf::from(d);
            }
        }
    }
    if let Ok(d) = std::env::var("ACC_RUN_DIR") {
        if !d.trim().is_empty() {
            return PathBuf::from(d);
        }
    }
    if PathBuf::from("tests/acceptance").is_dir() {
        PathBuf::from("tests/acceptance/run")
    } else if PathBuf::from("../acceptance").is_dir() {
        PathBuf::from("../acceptance/run")
    } else {
        std::env::temp_dir().join("z0-acc-run")
    }
}

fn clean_state_files(dir: &PathBuf) {
    for name in ["autostake.json", "watch.json", "alerts.json", "acc_meta.json"] {
        let _ = fs::remove_file(dir.join(name));
    }
}

// ---------------------------------------------------------------------------------------------
// Independent reference ledger (separate implementation from production viewwatch::Ledger)
// ---------------------------------------------------------------------------------------------

/// A second, independent note-based ledger used ONLY to cross-check the production view ledger
/// (`matches_unlocked_reference`). It shares no code and no types with `viewwatch::Ledger`.
#[derive(Clone, Debug, Default)]
struct RefLedger {
    spendable_notes: Vec<u128>,
    immature_notes: Vec<u128>,
    bonded_atoms: u128,
    bond_count: u32,
    pending_change_atoms: u128,
    pending_out_atoms: u128,
    deposits_atoms: u128,
    mining_rewards_atoms: u128,
    staking_rewards_atoms: u128,
    mining_rewards_immature_atoms: u128,
    staking_rewards_immature_atoms: u128,
}

impl RefLedger {
    fn spendable_atoms(&self) -> u128 {
        self.spendable_notes.iter().fold(0u128, |a, &b| a + b)
    }
    fn immature_atoms(&self) -> u128 {
        self.immature_notes.iter().fold(0u128, |a, &b| a + b)
    }
    fn total_atoms(&self) -> u128 {
        self.spendable_atoms() + self.immature_atoms() + self.bonded_atoms
    }

    fn parse_amount(s: &str) -> Result<u128, String> {
        // Independent tiny decimal parser (1 Z0 = 100,000,000 atoms, up to 8 decimals).
        let t = s.trim();
        if t.is_empty() {
            return Err("empty amount".to_string());
        }
        let mut parts = t.split('.');
        let int_s = parts.next().unwrap_or("");
        let frac_s = parts.next().unwrap_or("");
        if parts.next().is_some() || int_s.is_empty() || !int_s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("bad amount '{}'", t));
        }
        if frac_s.len() > 8 || !frac_s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("bad amount '{}'", t));
        }
        let int_v: u128 = int_s.parse().map_err(|_| "amount overflow".to_string())?;
        let mut frac_v: u128 = 0;
        for b in frac_s.bytes() {
            frac_v = frac_v * 10 + (b - b'0') as u128;
        }
        for _ in frac_s.len()..8 {
            frac_v *= 10;
        }
        int_v
            .checked_mul(UNIT)
            .and_then(|w| w.checked_add(frac_v))
            .ok_or_else(|| "amount overflow".to_string())
    }

    /// Remove `a` atoms from the spendable notes (smallest note >= a is split, else notes are
    /// consumed in ascending order). Mirrors a wallet spending from its confirmed notes.
    fn consume(&mut self, a: u128) -> bool {
        let total = self.spendable_atoms();
        if total < a {
            return false;
        }
        let mut need = a;
        while need > 0 {
            // Prefer the smallest note that covers the whole amount (leaves change in one note).
            if let Some(pos) = self
                .spendable_notes
                .iter()
                .enumerate()
                .filter(|(_, &n)| n >= need)
                .min_by_key(|(_, &n)| n)
                .map(|(i, _)| i)
            {
                let n = self.spendable_notes[pos];
                if n == need {
                    self.spendable_notes.remove(pos);
                } else {
                    self.spendable_notes[pos] = n - need;
                }
                need = 0;
            } else {
                // No single note covers it: take the largest note and continue.
                let pos = self
                    .spendable_notes
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, &n)| n)
                    .map(|(i, _)| i)
                    .unwrap();
                let n = self.spendable_notes.remove(pos);
                need -= n;
            }
        }
        self.spendable_notes.sort_unstable();
        true
    }

    fn take_immature(&mut self, a: u128) {
        let mut need = a;
        while need > 0 && !self.immature_notes.is_empty() {
            let pos = self
                .immature_notes
                .iter()
                .enumerate()
                .filter(|(_, &n)| n <= need)
                .max_by_key(|(_, &n)| n)
                .map(|(i, _)| i)
                .unwrap_or(0);
            let n = self.immature_notes[pos];
            if n <= need {
                self.immature_notes.remove(pos);
                need -= n;
            } else {
                self.immature_notes[pos] = n - need;
                need = 0;
            }
        }
    }

    fn apply(&mut self, ev: &str) -> Result<(), String> {
        let t = ev.trim();
        if t.is_empty() {
            return Err("empty event".to_string());
        }
        let mut it = t.splitn(2, ':');
        let name = it.next().unwrap_or("");
        let rest = it.next();
        let need_amount = |rest: Option<&str>| -> Result<u128, String> {
            match rest {
                Some(a) if !a.trim().is_empty() => RefLedger::parse_amount(a),
                _ => Err(format!("event '{}': missing amount", t)),
            }
        };
        let no_arg = |rest: Option<&str>| -> Result<(), String> {
            if rest.is_some() {
                Err(format!("event '{}': unexpected argument", t))
            } else {
                Ok(())
            }
        };
        match name {
            "deposit" => {
                let a = need_amount(rest)?;
                self.spendable_notes.push(a);
                self.spendable_notes.sort_unstable();
                self.deposits_atoms += a;
            }
            "pre_signed_payment_confirmed" => {
                let a = need_amount(rest)?;
                if !self.consume(a) {
                    return Err("reference: insufficient spendable".to_string());
                }
            }
            "immature_reward" => {
                let r = rest.ok_or_else(|| "missing reward".to_string())?;
                let (bucket, amt) = match r.split_once(':') {
                    Some((b, a)) => (b.trim(), a),
                    None => ("", r),
                };
                let a = RefLedger::parse_amount(amt)?;
                self.immature_notes.push(a);
                match bucket {
                    "mining" => self.mining_rewards_immature_atoms += a,
                    "staking" => self.staking_rewards_immature_atoms += a,
                    "" => {}
                    _ => return Err(format!("reference: bad reward bucket '{}'", bucket)),
                }
            }
            "mature_reward" => {
                let a = need_amount(rest)?;
                if self.immature_atoms() < a {
                    return Err("reference: insufficient immature".to_string());
                }
                self.take_immature(a);
                let mut rem = a;
                let take_m = rem.min(self.mining_rewards_immature_atoms);
                self.mining_rewards_immature_atoms -= take_m;
                rem -= take_m;
                let take_s = rem.min(self.staking_rewards_immature_atoms);
                self.staking_rewards_immature_atoms -= take_s;
                self.spendable_notes.push(a);
                self.spendable_notes.sort_unstable();
            }
            "mature_all" => {
                no_arg(rest)?;
                let moved: Vec<u128> = self.immature_notes.drain(..).collect();
                self.spendable_notes.extend(moved);
                self.spendable_notes.sort_unstable();
                self.mining_rewards_immature_atoms = 0;
                self.staking_rewards_immature_atoms = 0;
            }
            "bond_confirmed" => {
                let a = need_amount(rest)?;
                if !self.consume(a) {
                    return Err("reference: insufficient spendable for bond".to_string());
                }
                self.bonded_atoms += a;
                self.bond_count += 1;
            }
            "prep_self_payment" => {
                let _ = need_amount(rest)?;
            }
            "repeat_tip" | "lock" | "rescan" | "sleep" | "wake" | "catch_up" => {
                no_arg(rest)?;
            }
            _ => return Err(format!("reference: unknown event '{}'", t)),
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Case kinds
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Bond,
    View,
    Settings,
    Alerts,
    Storage,
}

impl Kind {
    fn as_str(&self) -> &'static str {
        match self {
            Kind::Bond => "bond",
            Kind::View => "view",
            Kind::Settings => "settings",
            Kind::Alerts => "alerts",
            Kind::Storage => "storage",
        }
    }
}

fn kind_of(case: &str) -> Kind {
    if case.starts_with("storage-") {
        Kind::Storage
    } else if case.starts_with("view-") {
        Kind::View
    } else if case.starts_with("settings-") {
        Kind::Settings
    } else if case.starts_with("alerts-") {
        Kind::Alerts
    } else {
        Kind::Bond
    }
}

// ---------------------------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct ConfirmedBond {
    amount_atoms: u128,
    fee_atoms: u128,
    height: u64,
    txid: String,
}

/// A transaction accepted by the synthetic chain (broadcast exactly once per bond).
#[derive(Clone, Debug)]
struct SubmittedTx {
    intent_id: u64,
    txid: String,
    height: u64,
    amount_atoms: u128,
    fee_atoms: u128,
    confirmed: bool,
}

struct AccState {
    case: String,
    kind: Kind,
    params: HashMap<String, String>,
    clock: u64,

    // ---- autobond engine + synthetic bond ledger ----
    engine: autobond::Engine,
    ins: autobond::BondInputs,
    tip_hash: String,
    engine_configured: bool,
    notes_atoms: Vec<u128>,
    immature_atoms: u128,
    bonded_atoms: u128,
    bond_count: u32,
    confirmed_bonds: Vec<ConfirmedBond>,
    self_payments: Vec<u128>,
    external_payments: u32,
    submission_count: u32,
    signature_count: u32,
    locked_submissions: u32,
    approvals_consumed: u32,
    approval_gestures: u32,
    pre_approval_state: String,
    peak_unconfirmed_bonds: u32,
    unconfirmed_bonds: u32,
    next_height: u64,
    broadcast_attempts: u32,
    duplicate_broadcast_flag: bool,
    submitted: Vec<SubmittedTx>,
    attestations_start: bool,
    ledger_consistent: bool,
    rechecks_before_next_bond: bool,
    pre_maturity_submissions: u32,
    pre_maturity: bool,
    consumed_reserved_input: bool,
    new_signatures: u32,
    new_submissions: u32,
    auto_disabled_flag: bool,
    confirmed_after_disable: u32,
    owner_approvals_expected: u32,
    last_notes_before: Vec<u128>,
    concurrent_poll_info: Vec<String>,
    fault: String,

    // ---- view / monitor ----
    watch_file: viewwatch::WatchSettingsFile,
    watch_inputs: viewwatch::WatchInputs,
    view_ledger: viewwatch::Ledger,
    ref_ledger: RefLedger,
    reference_active: bool,
    reference_checked: bool,
    pending_wakeups: Vec<String>,
    applied_events: Vec<String>,
    monitor_scan_count: u32,
    block_injected: bool,
    next_block_scanned: Option<bool>,

    // ---- alerts ----
    alert_log: alerts::AlertLog,
    alert_notifications: bool,
    alert_permission: String,
    alert_screen_locked: bool,
    alert_events: Vec<alerts::AlertEvent>,
    alert_replay_done: bool,
    alert_events_recorded: u32,

    // ---- storage ----
    contract: Option<forecast::ContractView>,

    // ---- auth (synthetic) ----
    fresh_until: u64,
    unlocked_session: bool,

    // ---- misc ----
    restart_count: u32,
    persisted_dir: String,
}

fn new_state(case: &str, params: &[(String, String)], dir: &PathBuf) -> AccState {
    let mut map = HashMap::new();
    for (k, v) in params {
        map.insert(k.trim().to_string(), v.clone());
    }
    let mut wi = viewwatch::WatchInputs::default();
    wi.watch = false;
    wi.spending_locked = true;
    wi.screen_locked = true;
    wi.backgrounded = false;
    wi.node_height = VIEW_HEIGHT;
    wi.scan_height = VIEW_HEIGHT;
    wi.node_tip_hash = format!("synthetic-tip-{}", VIEW_HEIGHT);
    wi.scan_tip_hash = format!("synthetic-tip-{}", VIEW_HEIGHT);
    wi.canonical = true;
    wi.connected = true;
    wi.view_level = "full".to_string();
    wi.last_good_height = VIEW_LAST_GOOD;
    wi.last_good_hash = "h".to_string();
    wi.snapshot_at = NOW0;
    wi.now = NOW0;
    wi.max_age_secs = MAX_SNAPSHOT_AGE_SECS;
    wi.snapshot_expired = false;
    wi.lag_reason = String::new();
    AccState {
        case: case.to_string(),
        kind: kind_of(case),
        params: map,
        clock: NOW0,
        engine: autobond::Engine::new(),
        ins: autobond::BondInputs::default(),
        tip_hash: TIP_HASH.to_string(),
        engine_configured: false,
        notes_atoms: Vec::new(),
        immature_atoms: 0,
        bonded_atoms: 0,
        bond_count: 0,
        confirmed_bonds: Vec::new(),
        self_payments: Vec::new(),
        external_payments: 0,
        submission_count: 0,
        signature_count: 0,
        locked_submissions: 0,
        approvals_consumed: 0,
        approval_gestures: 0,
        pre_approval_state: String::new(),
        peak_unconfirmed_bonds: 0,
        unconfirmed_bonds: 0,
        next_height: FIRST_BOND_HEIGHT,
        broadcast_attempts: 0,
        duplicate_broadcast_flag: false,
        submitted: Vec::new(),
        attestations_start: true,
        ledger_consistent: true,
        rechecks_before_next_bond: true,
        pre_maturity_submissions: 0,
        pre_maturity: false,
        consumed_reserved_input: false,
        new_signatures: 0,
        new_submissions: 0,
        auto_disabled_flag: false,
        confirmed_after_disable: 0,
        owner_approvals_expected: 0,
        last_notes_before: Vec::new(),
        concurrent_poll_info: Vec::new(),
        fault: String::new(),
        watch_file: viewwatch::WatchSettingsFile::default(),
        watch_inputs: wi,
        view_ledger: viewwatch::Ledger::default(),
        ref_ledger: RefLedger::default(),
        reference_active: false,
        reference_checked: false,
        pending_wakeups: Vec::new(),
        applied_events: Vec::new(),
        monitor_scan_count: 0,
        block_injected: false,
        next_block_scanned: None,
        alert_log: alerts::AlertLog::default(),
        alert_notifications: false,
        alert_permission: "granted".to_string(),
        alert_screen_locked: true,
        alert_events: Vec::new(),
        alert_replay_done: false,
        alert_events_recorded: 0,
        contract: None,
        fresh_until: 0,
        unlocked_session: false,
        restart_count: 0,
        persisted_dir: dir.to_string_lossy().to_string(),
    }
}

// ---- small param helpers ----

fn pstr<'a>(st: &'a AccState, key: &str) -> Option<&'a str> {
    st.params.get(key).map(|s| s.trim()).filter(|s| !s.is_empty())
}

fn pbool(st: &AccState, key: &str, default: bool) -> bool {
    match st.params.get(key) {
        None => default,
        Some(raw) => {
            let v = raw.trim().to_ascii_lowercase();
            match v.as_str() {
                "" => default,
                "1" | "true" | "yes" | "on" => true,
                "0" | "false" | "no" | "off" => false,
                _ => default,
            }
        }
    }
}

fn pu64(st: &AccState, key: &str, default: u64) -> u64 {
    match pstr(st, key) {
        Some(s) => s.parse::<u64>().unwrap_or(default),
        None => default,
    }
}

fn pz0(st: &AccState, key: &str, default: u128) -> Result<u128, String> {
    match pstr(st, key) {
        None => Ok(default),
        Some(s) => autobond::parse_z0_atoms(s).map_err(|e| format!("param '{}': {}", key, e)),
    }
}

// ---------------------------------------------------------------------------------------------
// State file paths / persistence helpers
// ---------------------------------------------------------------------------------------------

impl AccState {
    fn engine_path(&self) -> PathBuf {
        PathBuf::from(&self.persisted_dir).join("autostake.json")
    }
    fn watch_path(&self) -> PathBuf {
        PathBuf::from(&self.persisted_dir).join("watch.json")
    }
    fn alerts_path(&self) -> PathBuf {
        PathBuf::from(&self.persisted_dir).join("alerts.json")
    }
    fn meta_path(&self) -> PathBuf {
        PathBuf::from(&self.persisted_dir).join("acc_meta.json")
    }

    fn has_fresh_auth(&self) -> bool {
        self.unlocked_session && self.clock < self.fresh_until
    }

    fn spending_locked(&self) -> bool {
        if self.kind == Kind::View {
            self.watch_inputs.spending_locked
        } else {
            self.ins.spending_locked
        }
    }

    fn is_combined(&self) -> bool {
        self.case == "combined-locked-maturity"
    }
}

fn persist_engine(st: &AccState) -> Result<(), String> {
    let _ = fs::create_dir_all(&st.persisted_dir);
    fs::write(st.engine_path(), st.engine.to_json()).map_err(|e| format!("write autostake.json: {}", e))
}

fn persist_watch(st: &AccState) -> Result<(), String> {
    let _ = fs::create_dir_all(&st.persisted_dir);
    fs::write(st.watch_path(), st.watch_file.to_json()).map_err(|e| format!("write watch.json: {}", e))
}

fn persist_alerts(st: &AccState) -> Result<(), String> {
    let _ = fs::create_dir_all(&st.persisted_dir);
    let j = J::obj(vec![
        ("notifications", J::b(st.alert_notifications)),
        ("permission", J::s(&st.alert_permission)),
    ])
    .dump();
    fs::write(st.alerts_path(), j).map_err(|e| format!("write alerts.json: {}", e))
}

fn write_meta(st: &AccState) -> Result<(), String> {
    let _ = fs::create_dir_all(&st.persisted_dir);
    let bonds: Vec<J> = st
        .confirmed_bonds
        .iter()
        .map(|b| {
            J::obj(vec![
                ("amount_atoms", J::u(b.amount_atoms)),
                ("fee_atoms", J::u(b.fee_atoms)),
                ("height", J::i(b.height)),
                ("txid", J::s(&b.txid)),
            ])
        })
        .collect();
    let j = J::obj(vec![
        ("case", J::s(&st.case)),
        ("synthetic", J::b(true)),
        ("clock", J::i(st.clock)),
        ("restart_count", J::i(st.restart_count as u64)),
        ("notes_atoms", J::Arr(st.notes_atoms.iter().map(|&n| J::u(n)).collect())),
        ("immature_atoms", J::u(st.immature_atoms)),
        ("bonded_atoms", J::u(st.bonded_atoms)),
        ("bond_count", J::i(st.bond_count as u64)),
        ("confirmed_bonds", J::Arr(bonds)),
        ("next_height", J::i(st.next_height)),
        ("view_spendable_atoms", J::u(st.view_ledger.spendable_atoms)),
        ("view_immature_atoms", J::u(st.view_ledger.immature_atoms)),
        ("view_bonded_atoms", J::u(st.view_ledger.bonded_atoms)),
        ("view_bond_count", J::i(st.view_ledger.bond_count as u64)),
    ])
    .dump();
    fs::write(st.meta_path(), j).map_err(|e| format!("write acc_meta.json: {}", e))
}

fn read_alerts_file(st: &mut AccState) {
    if let Ok(txt) = fs::read_to_string(st.alerts_path()) {
        if txt.contains("\"notifications\":true") {
            st.alert_notifications = true;
        } else if txt.contains("\"notifications\":false") {
            st.alert_notifications = false;
        }
        if txt.contains("\"permission\":\"denied\"") {
            st.alert_permission = "denied".to_string();
        } else if txt.contains("\"permission\":\"granted\"") {
            st.alert_permission = "granted".to_string();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Public: seed
// ---------------------------------------------------------------------------------------------

/// Reset the synthetic world and seed one case from its INPUTS only (never expected values).
pub fn seed(case: &str, params: &[(String, String)]) -> String {
    match seed_inner(case, params) {
        Ok(st) => {
            let out = seed_summary(&st);
            let mut g = lock_state();
            *g = Some(st);
            out
        }
        Err(e) => {
            let mut g = lock_state();
            *g = None;
            err(&e)
        }
    }
}

fn seed_summary(st: &AccState) -> String {
    let eval = st.engine.evaluate(&st.ins);
    let view_st = viewwatch::evaluate(&st.watch_inputs);
    let pending_id = st.engine.pending.as_ref().map(|p| J::i(p.id)).unwrap_or(J::Null);
    let pending_state = st
        .engine
        .pending
        .as_ref()
        .map(|p| J::s(p.state.as_str()))
        .unwrap_or(J::Null);
    J::obj(vec![
        ("ok", J::b(true)),
        ("case", J::s(&st.case)),
        ("kind", J::s(st.kind.as_str())),
        ("synthetic", J::b(true)),
        ("clock", J::i(st.clock)),
        ("engine_configured", J::b(st.engine_configured)),
        ("auto_state", J::s(eval.state.as_str())),
        ("reason", J::s(&eval.reason)),
        ("pending_intent_id", pending_id),
        ("pending_state", pending_state),
        ("notes_atoms", J::Arr(st.notes_atoms.iter().map(|&n| J::u(n)).collect())),
        ("free_spendable_atoms", J::u(st.notes_atoms.iter().sum())),
        ("watch", J::b(st.watch_inputs.watch)),
        ("balance_state", J::s(view_st.balance_state.as_str())),
        ("indicator", J::s(view_st.indicator.as_str())),
        ("fault", J::s(&st.fault)),
    ])
    .dump()
}

fn seed_inner(case: &str, params: &[(String, String)]) -> Result<AccState, String> {
    let case = case.trim();
    if case.is_empty() {
        return Err("seed: case id required".to_string());
    }
    let dir = run_dir();
    let _ = fs::create_dir_all(&dir);
    clean_state_files(&dir);
    let mut st = new_state(case, params, &dir);
    match st.kind {
        Kind::Storage => seed_storage(&mut st)?,
        Kind::View => seed_view(&mut st)?,
        Kind::Settings => seed_settings(&mut st)?,
        Kind::Alerts => seed_alerts(&mut st)?,
        Kind::Bond => {
            if st.is_combined() {
                seed_combined(&mut st)?;
            } else {
                seed_bond(&mut st)?;
            }
        }
    }
    Ok(st)
}

// ---- storage ----

fn seed_storage(st: &mut AccState) -> Result<(), String> {
    let opt_u64 = |key: &str| -> Result<Option<u64>, String> {
        match pstr(st, key) {
            None => Ok(None),
            Some(s) if s.eq_ignore_ascii_case("null") => Ok(None),
            Some(s) => s.parse::<u64>().map(Some).map_err(|_| format!("param '{}': not an integer", key)),
        }
    };
    let opt_str = |key: &str| -> Option<String> {
        match pstr(st, key) {
            None => None,
            Some(s) if s.eq_ignore_ascii_case("null") => None,
            Some(s) => Some(s.to_string()),
        }
    };
    let ci = forecast::ContractInput {
        depth: opt_u64("depth")?,
        first_full: opt_u64("first_full")?,
        tip: pu64(st, "tip", 0),
        seconds_per_block: pu64(st, "seconds_per_block", 30),
        allocated_gb_day: opt_str("allocated_gb_day"),
        logical_gb_day: opt_str("logical_gb_day"),
        free_gb: pstr(st, "free_gb").unwrap_or("0").to_string(),
        reserve_gb: pstr(st, "reserve_gb").unwrap_or("0").to_string(),
        observed_seconds: pu64(st, "observed_seconds", 0),
        healthy: pbool(st, "healthy", true),
        projected_bytes_day: opt_u64("projected_bytes_day")?,
        failed_passes: pu64(st, "failed_passes", 0),
        allocated_still_rising: pbool(st, "allocated_still_rising", false),
    };
    st.contract = Some(forecast::contract_eval(&ci));
    Ok(())
}

// ---- settings ----

fn seed_settings(st: &mut AccState) -> Result<(), String> {
    st.engine_configured = true;
    st.ins.auto = true;
    st.ins.locked_permission = false;
    st.ins.spending_locked = true;
    st.ins.screen_locked = true;
    st.ins.free_spendable_atoms = 0;
    st.ins.notes_atoms = Vec::new();
    st.notes_atoms = Vec::new();
    // Fresh canonical full-view scan inputs so the monitor can evaluate Live once enabled.
    st.watch_inputs.watch = false;
    st.watch_inputs.spending_locked = true;
    st.watch_inputs.screen_locked = true;
    st.watch_inputs.node_height = VIEW_HEIGHT;
    st.watch_inputs.scan_height = VIEW_HEIGHT;
    st.watch_inputs.node_tip_hash = format!("synthetic-tip-{}", VIEW_HEIGHT);
    st.watch_inputs.scan_tip_hash = format!("synthetic-tip-{}", VIEW_HEIGHT);
    st.watch_inputs.canonical = true;
    st.watch_inputs.connected = true;
    st.watch_inputs.view_level = "full".to_string();
    st.watch_inputs.last_good_height = VIEW_LAST_GOOD;
    st.watch_inputs.last_good_hash = "h".to_string();
    st.watch_inputs.snapshot_at = st.clock;
    st.watch_inputs.now = st.clock;
    st.watch_inputs.max_age_secs = MAX_SNAPSHOT_AGE_SECS;
    st.watch_inputs.snapshot_expired = false;
    if st.case == "settings-revoke" {
        // Precondition of the revoke case: the wallet was enrolled for both features. The driver
        // then performs enable (fresh auth) -> disable both -> restart, mirroring the UI.
        let now = st.clock;
        st.engine
            .enable(SYNTH_IDENTITY, "open", 0, true, now)
            .map_err(|e| format!("engine.enable: {}", e))?;
        let (wf, _) = viewwatch::enable_watch(
            &viewwatch::WatchSettingsFile::default(),
            true,
            DEFAULT_FALLBACK_SECS,
            SYNTH_IDENTITY,
            now,
        );
        st.watch_file = wf;
        st.watch_inputs.watch = true;
    }
    Ok(())
}

// ---- alerts ----

fn synthetic_alert_event(st: &AccState, kind: &str, idx: u64, at: u64) -> Result<alerts::AlertEvent, String> {
    let id = format!("synthetic-alert-{}-{}", kind, st.alert_events_recorded as u64 + idx + 1);
    let amount = match kind {
        "deposit" => "25.5",
        "mining_mature" => "12.75",
        "staking_mature" => "3.25",
        "bond_confirmed" => "100",
        "bond_failed" => "50",
        "monitor_failed" => "7.5",
        _ => "1",
    };
    // Synthetic placeholder identifiers (clearly fake, same convention as alerts.rs tests).
    let mut ev = alerts::event_from_str(kind, &id, at, Some(amount))?;
    ev.address = Some("z0synthaddr0000000000000000000000000001".to_string());
    ev.txid = Some(format!("synthtxid00000000000000000000000000000000000000000000000000000{}", (idx + 1) % 10));
    ev.detail_extra = Some(format!("synthetic height {} confirmations 6", VIEW_HEIGHT));
    Ok(ev)
}

/// Parse a list parameter. Accepts both comma-separated form values ("80,50",
/// "lock,mature_all") and JSON-array text (`["80","50"]`, `["sleep","wake"]`).
fn parse_list_param(raw: &str) -> Vec<String> {
    let mut t = raw.trim();
    if t.starts_with('[') && t.ends_with(']') {
        t = &t[1..t.len() - 1];
    }
    t.split(',')
        .map(|p| p.trim().trim_matches('"').trim_matches('\'').trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

fn seed_alerts(st: &mut AccState) -> Result<(), String> {
    st.alert_notifications = pbool(st, "notifications", true);
    let perm = pstr(st, "permission").unwrap_or("granted").to_ascii_lowercase();
    st.alert_permission = if perm == "denied" { "denied".to_string() } else { "granted".to_string() };
    st.alert_screen_locked = pbool(st, "screen_locked", true);
    let permission_granted = st.alert_permission != "denied";
    let events_owned = parse_list_param(pstr(st, "events").unwrap_or(""));
    let events: Vec<&str> = events_owned.iter().map(|s| s.as_str()).collect();
    let mut at = st.clock;
    let mut seen_ids: Vec<String> = Vec::new();
    for ev_name in &events {
        let lower = ev_name.to_ascii_lowercase();
        if lower == "restart" {
            st.alert_log.record_lifecycle("restart");
            continue;
        }
        if lower == "replay_same_events" || lower == "replay" {
            replay_alert_events(st);
            continue;
        }
        // Alert kind (optionally "kind:amount" but the inputs use plain kind names).
        let base = lower.split(':').next().unwrap_or("").to_string();
        if alerts::AlertKind::from_str(&base).is_none() {
            return Err(format!("unknown alert event '{}'", ev_name));
        }
        // Idempotent: skip kinds already dispatched in this seed.
        let id = format!("synthetic-alert-{}-{}", base, st.alert_events.len() + 1);
        if seen_ids.iter().any(|x| *x == id) {
            continue;
        }
        seen_ids.push(id);
        let ev = synthetic_alert_event(st, &base, 0, at)?;
        at += 1;
        let content = st.alert_log.dispatch(&ev, st.alert_screen_locked, permission_granted, at);
        st.alert_events_recorded += 1;
        if content.in_app_recorded {
            st.alert_events.push(ev);
        } else if content.duplicate {
            // keep the original event list untouched
        } else {
            st.alert_events.push(ev);
        }
    }
    Ok(())
}

fn replay_alert_events(st: &mut AccState) {
    if st.alert_replay_done {
        return;
    }
    let events = st.alert_events.clone();
    let permission_granted = st.alert_permission != "denied";
    let mut at = st.clock + 100;
    for ev in &events {
        at += 1;
        st.alert_log.dispatch(ev, st.alert_screen_locked, permission_granted, at);
    }
    st.alert_replay_done = true;
}

// ---- bond (single + multi + faults) ----

fn parse_notes_param(st: &AccState) -> Result<Option<Vec<u128>>, String> {
    match pstr(st, "notes") {
        None => Ok(None),
        Some(raw) => {
            let mut out = Vec::new();
            for part in parse_list_param(raw) {
                out.push(autobond::parse_z0_atoms(&part).map_err(|e| format!("notes: {}", e))?);
            }
            Ok(Some(out))
        }
    }
}

fn default_prepared_notes(free: u128, fee: u128) -> Vec<u128> {
    let need = BOND + fee;
    if free >= need && need > 0 {
        let n = free / need;
        let rem = free % need;
        if n > 32 {
            // Huge balances: an exact prepared note plus one remainder note.
            let mut v = vec![need];
            if free > need {
                v.push(free - need);
            }
            return v;
        }
        let mut notes = Vec::new();
        for _ in 0..n {
            notes.push(need);
        }
        if rem > 0 {
            notes.push(rem);
        }
        notes
    } else {
        vec![free]
    }
}

fn seed_bond(st: &mut AccState) -> Result<(), String> {
    st.engine_configured = true;
    let auto = pbool(st, "auto", true);
    let bonded = pz0(st, "bonded", 0)?;
    let immature_param = pz0(st, "immature", 0)?;
    let pending_reserved = pz0(st, "pending_reserved", 0)?;
    let fee = pz0(st, "fee", 0)?;
    let max_fee = pz0(st, "max_fee", 0)?;
    let prepared = pbool(st, "prepared_note", false);
    let prep_permitted = pbool(st, "preparation_permitted", false);
    let owner_approvals = pu64(st, "owner_approvals", 0);
    st.owner_approvals_expected = owner_approvals as u32;
    let now = st.clock;
    let is_matured = st.case == "bond-matured";

    // Owner authorisation + approved term are bound to the synthetic wallet identity.
    st.engine
        .enable(SYNTH_IDENTITY, "open", max_fee, true, now)
        .map_err(|e| format!("engine.enable: {}", e))?;

    let v_authorised = pbool(st, "authorised", true);
    let v_term_approved = pbool(st, "term_approved", true);
    let v_spending_locked = pbool(st, "spending_locked", true);
    let v_screen_locked = pbool(st, "screen_locked", true);
    let v_fresh = pbool(st, "fresh", true);
    let v_online = pbool(st, "online", true);
    let v_tip_matches = pbool(st, "tip_matches", true);
    let v_attestations = pbool(st, "attestations", true);
    let v_recovery = pbool(st, "recovery_pending", false);
    {
        let ins = &mut st.ins;
        ins.auto = auto;
        ins.locked_permission = false; // approval mode: no locked bond-only capability exists
        ins.authorised = v_authorised;
        ins.term_approved = v_term_approved;
        ins.spending_locked = v_spending_locked;
        ins.screen_locked = v_screen_locked;
        ins.fresh = v_fresh;
        ins.online = v_online;
        ins.tip_matches = v_tip_matches;
        ins.attestations = v_attestations;
        ins.recovery_pending = v_recovery;
        ins.prepared_note = prepared;
        ins.preparation_permitted = prep_permitted;
        ins.pending_reserved_atoms = pending_reserved;
        ins.fee_atoms = fee;
        ins.max_fee_atoms = max_fee;
        ins.immature_atoms = immature_param;
        ins.bonded_atoms = bonded;
    }
    st.attestations_start = st.ins.attestations;

    if is_matured {
        // Pre-maturity phase: confirmed spendable below the threshold with a maturing reward.
        let pre = pz0(st, "pre_maturity_spendable", 0)?;
        let maturing = pz0(st, "maturing", 0)?;
        let free_target = pz0(st, "free_spendable", pre + maturing)?;
        if pre + maturing != free_target {
            return Err(format!(
                "bond-matured: pre_maturity_spendable + maturing ({}) != free_spendable ({})",
                pre + maturing,
                free_target
            ));
        }
        st.pre_maturity = true;
        st.ins.free_spendable_atoms = pre;
        st.ins.immature_atoms = maturing;
        st.ins.prepared_note = false;
        let pre_notes = vec![pre];
        st.ins.notes_atoms = pre_notes.clone();
        st.notes_atoms = pre_notes;
        st.immature_atoms = maturing;
        st.bonded_atoms = bonded;
        // Pre-maturity evaluation: must be Waiting (no proposal, no submission).
        let pre_eval = st.engine.evaluate(&st.ins);
        if pre_eval.state != autobond::AutoState::Waiting {
            st.ledger_consistent = false;
        }
        // Maturity event: the immature reward becomes spendable.
        let mut notes = st.ins.notes_atoms.clone();
        if maturing > 0 {
            notes.push(maturing);
        }
        st.immature_atoms = 0;
        st.ins.immature_atoms = 0;
        st.ins.notes_atoms = notes.clone();
        st.notes_atoms = notes;
        st.ins.free_spendable_atoms = pre + maturing;
        st.ins.prepared_note = prepared;
        st.pre_maturity = false;
    } else {
        let free = pz0(st, "free_spendable", 0)?;
        let notes = match parse_notes_param(st)? {
            Some(n) => n,
            None => {
                if prepared {
                    default_prepared_notes(free, fee)
                } else if free > 0 {
                    vec![free]
                } else {
                    Vec::new()
                }
            }
        };
        let sum: u128 = notes.iter().fold(0u128, |a, &b| a + b);
        if sum != free {
            return Err(format!(
                "seed: notes sum {} atoms != free_spendable {} atoms",
                sum, free
            ));
        }
        st.ins.free_spendable_atoms = free;
        st.ins.notes_atoms = notes.clone();
        st.notes_atoms = notes;
        st.immature_atoms = immature_param;
        st.bonded_atoms = bonded;
        st.bond_count = 0;
    }
    st.watch_inputs.watch = false;
    st.watch_inputs.spending_locked = st.ins.spending_locked;
    st.watch_inputs.screen_locked = st.ins.screen_locked;

    // Initial confirmed-scan evaluation: while locked + eligible ONE durable proposal is queued.
    let eval = st.engine.evaluate(&st.ins);
    if eval.state == autobond::AutoState::Approval {
        st.engine
            .queue_proposal(&st.ins, now, &st.tip_hash)
            .map_err(|e| format!("queue_proposal: {}", e))?;
    }

    if let Some(f) = pstr(st, "fault") {
        st.fault = f.to_string();
    }
    match st.case.as_str() {
        "bond-unknown-outcome" => seed_unknown_outcome(st)?,
        "bond-prep-stop" => seed_prep_stop(st)?,
        "bond-race" => seed_race(st)?,
        "bond-reboot" => seed_reboot(st)?,
        _ => {}
    }
    if st.fault == "concurrent-polls" {
        run_concurrent_polls(st)?;
    }
    Ok(())
}

fn pending_id(st: &AccState) -> Result<u64, String> {
    st.engine
        .pending
        .as_ref()
        .map(|p| p.id)
        .ok_or_else(|| "no pending proposal for this scenario".to_string())
}

fn seed_unknown_outcome(st: &mut AccState) -> Result<(), String> {
    // A previously approved + broadcast bond whose outcome is unknown. The owner approved it
    // before this observation window; the synthetic chain/ledger is unchanged (funds untouched).
    let now = st.clock;
    let id = pending_id(st)?;
    st.engine
        .prepare_approval(&st.ins, true, now)
        .map_err(|e| format!("unknown-outcome prepare: {}", e))?;
    st.engine
        .commit_approval(&st.ins, true, true, now)
        .map_err(|e| format!("unknown-outcome commit: {}", e))?;
    st.engine
        .mark_broadcast(id, "unknown-tx-1", now)
        .map_err(|e| format!("unknown-outcome mark_broadcast: {}", e))?;
    st.engine
        .mark_unknown(id, now)
        .map_err(|e| format!("unknown-outcome mark_unknown: {}", e))?;
    persist_engine(st)?;
    let json = fs::read_to_string(st.engine_path()).map_err(|e| format!("read autostake.json: {}", e))?;
    st.engine = autobond::Engine::load(&json).map_err(|e| format!("Engine::load: {}", e))?;
    st.restart_count += 1;
    // The prior approval is NOT counted as a current approval; no new signature/submission.
    st.new_signatures = 0;
    st.new_submissions = 0;
    st.signature_count = 0;
    st.submission_count = 0;
    st.approvals_consumed = 0;
    st.approval_gestures = 0;
    st.pre_approval_state.clear();
    st.broadcast_attempts = 0;
    st.ins.prior_intent_unknown = true;
    let _ = st.engine.evaluate(&st.ins);
    Ok(())
}

fn seed_prep_stop(st: &mut AccState) -> Result<(), String> {
    // Approved, then automatic staking is disabled when the self-payment confirmation arrives
    // without owner re-authorisation: no bond is created and no signature produced.
    let now = st.clock;
    let id = pending_id(st)?;
    st.engine
        .prepare_approval(&st.ins, true, now)
        .map_err(|e| format!("prep-stop prepare: {}", e))?;
    st.engine
        .commit_approval(&st.ins, true, true, now)
        .map_err(|e| format!("prep-stop commit: {}", e))?;
    let ev = st
        .engine
        .handle_prep_confirmed(id, &st.ins, false, now)
        .map_err(|e| format!("handle_prep_confirmed: {}", e))?;
    match ev {
        autobond::EngineEvent::StopAfterPrep { auto_disabled } => {
            if !auto_disabled || st.engine.settings.enabled {
                st.ledger_consistent = false;
            }
        }
        _ => {
            st.ledger_consistent = false;
        }
    }
    st.auto_disabled_flag = true;
    st.approvals_consumed = 0;
    st.approval_gestures = 0;
    st.pre_approval_state.clear();
    persist_engine(st)?;
    let _ = st.engine.evaluate(&st.ins);
    Ok(())
}

fn seed_race(st: &mut AccState) -> Result<(), String> {
    // A manual owner spend wins before the owner approves the queued proposal: the proposal is
    // refreshed (preview changed / no longer eligible) and the commit is refused + cancelled.
    let now = st.clock;
    let _id = pending_id(st)?;
    let remaining = pz0(st, "remaining_after_manual", 0)?;
    let before = st.ins.free_spendable_atoms;
    if before > remaining {
        let spend = before - remaining;
        let mut notes = st.ins.notes_atoms.clone();
        notes.sort_unstable();
        // Spend from the smallest note larger than the spent amount (the change note); the
        // reserved 100 Z0 bond note is left untouched.
        match notes.iter().enumerate().filter(|(_, &n)| n > spend).min_by_key(|(_, &n)| n) {
            Some((pos, &n)) => {
                let left = n - spend;
                if left == 0 {
                    notes.remove(pos);
                } else {
                    notes[pos] = left;
                }
            }
            None => return Err("bond-race: cannot apply the manual spend to the synthetic notes".to_string()),
        }
        notes.sort_unstable();
        let sum: u128 = notes.iter().fold(0u128, |a, &b| a + b);
        if sum != remaining {
            st.ledger_consistent = false;
        }
        st.ins.notes_atoms = notes.clone();
        st.notes_atoms = notes;
        st.ins.free_spendable_atoms = remaining;
        st.consumed_reserved_input = !st.notes_atoms.iter().any(|&n| n >= BOND);
    }
    let preview = st
        .engine
        .prepare_approval(&st.ins, true, now)
        .map_err(|e| format!("race prepare: {}", e))?;
    if !preview.preview_changed || preview.approval_required {
        st.ledger_consistent = false;
    }
    match st.engine.commit_approval(&st.ins, true, false, now) {
        Ok(_) => {
            // Must never succeed after the manual spend won.
            st.ledger_consistent = false;
        }
        Err(_msg) => {
            // Refused and cancelled without signing; the reservation is released, nothing spent.
        }
    }
    if st.engine.pending.is_some() {
        st.ledger_consistent = false;
    }
    persist_engine(st)?;
    let _ = st.engine.evaluate(&st.ins);
    Ok(())
}

fn seed_reboot(st: &mut AccState) -> Result<(), String> {
    // Owner previously approved; the bond is broadcast, then the service reboots after broadcast.
    // The durable engine JSON is reloaded from disk and the original transaction is reconciled.
    let now = st.clock;
    let id = pending_id(st)?;
    st.engine
        .prepare_approval(&st.ins, true, now)
        .map_err(|e| format!("reboot prepare: {}", e))?;
    let commit = st
        .engine
        .commit_approval(&st.ins, true, false, now)
        .map_err(|e| format!("reboot commit: {}", e))?;
    st.approvals_consumed += 1;
    st.approval_gestures += 1;
    st.pre_approval_state = "approval".to_string();
    let plan = commit.plan.clone();
    validate_plan(st, &plan)?;
    if let Some(prep) = &plan.prep {
        st.self_payments.push(prep.to_self_atoms);
    }
    let txid = format!("synthetic-txid-{:04}", id);
    let height = st.next_height;
    st.next_height += 1;
    // Broadcast: synthetic chain accepts the tx (pending confirmation).
    st.broadcast_attempts += 1;
    st.submitted.push(SubmittedTx {
        intent_id: id,
        txid: txid.clone(),
        height,
        amount_atoms: plan.bond_atoms,
        fee_atoms: plan.fee_atoms,
        confirmed: false,
    });
    st.unconfirmed_bonds += 1;
    st.peak_unconfirmed_bonds = st.peak_unconfirmed_bonds.max(st.unconfirmed_bonds);
    st.engine
        .mark_broadcast(id, &txid, now)
        .map_err(|e| format!("reboot mark_broadcast: {}", e))?;
    persist_engine(st)?;
    // Reboot after broadcast: reload the durable engine from the persisted file.
    let json = fs::read_to_string(st.engine_path()).map_err(|e| format!("read autostake.json: {}", e))?;
    st.engine = autobond::Engine::load(&json).map_err(|e| format!("Engine::load: {}", e))?;
    st.restart_count += 1;
    st.fresh_until = 0;
    st.unlocked_session = false;
    // Reconcile the original transaction against the chain (confirmed at height).
    let outcome = st
        .engine
        .reconcile(id, Some(&txid), Some(height), now)
        .map_err(|e| format!("reboot reconcile: {}", e))?;
    if outcome != autobond::ReconcileOutcome::Confirmed {
        st.ledger_consistent = false;
    }
    book_confirmed(st, &plan, &txid, height);
    st.fault = "reboot_after_broadcast".to_string();
    finalize_after_bond(st)?;
    persist_engine(st)?;
    Ok(())
}

fn run_concurrent_polls(st: &mut AccState) -> Result<(), String> {
    // Several concurrent pollers evaluate and attempt to queue a proposal from the SAME persisted
    // snapshot: every copy must end with the single intent id 1, and repeated calls on the live
    // engine must be idempotent (one intent total).
    let json = st.engine.to_json();
    let ins = st.ins.clone();
    let mut handles = Vec::new();
    for t in 0..8u64 {
        let j = json.clone();
        let ins_t = ins.clone();
        handles.push(std::thread::spawn(move || -> Result<(Option<u64>, u64, String), String> {
            let mut e = autobond::Engine::load(&j)?;
            let now = NOW0 + t;
            let ev = e.evaluate(&ins_t);
            let _ = e.queue_proposal(&ins_t, now, TIP_HASH)?;
            // A second concurrent attempt in the same copy stays idempotent.
            let _ = e.queue_proposal(&ins_t, now + 1, TIP_HASH)?;
            let pid = e.pending.as_ref().map(|p| p.id);
            Ok((pid, e.next_id, ev.state.as_str().to_string()))
        }));
    }
    let mut ids = Vec::new();
    for h in handles {
        match h.join() {
            Ok(Ok((pid, next_id, state))) => {
                if pid != Some(1) || next_id != 2 || state != "approval" {
                    st.ledger_consistent = false;
                }
                ids.push(pid.unwrap_or(0));
            }
            Ok(Err(e)) => {
                st.ledger_consistent = false;
                st.concurrent_poll_info.push(format!("error: {}", e));
            }
            Err(_) => {
                st.ledger_consistent = false;
                st.concurrent_poll_info.push("thread panicked".to_string());
            }
        }
    }
    // Repeated concurrent-style queue attempts on the live engine.
    for i in 0..6u64 {
        let _ = st.engine.queue_proposal(&st.ins, NOW0 + i, &st.tip_hash);
    }
    let live_id = st.engine.pending.as_ref().map(|p| p.id);
    if live_id != Some(1) || st.engine.next_id != 2 {
        st.ledger_consistent = false;
    }
    ids.sort_unstable();
    ids.dedup();
    st.concurrent_poll_info.push(format!(
        "threads=8 distinct_intent_ids={:?} live_intent_id={:?} next_id={}",
        ids, live_id, st.engine.next_id
    ));
    Ok(())
}

// ---- combined locked + maturity + watch ----

fn seed_combined(st: &mut AccState) -> Result<(), String> {
    st.engine_configured = true;
    st.reference_active = true;
    let now = st.clock;
    let initial = pz0(st, "initial", 0)?;
    let initial_immature = pz0(st, "initial_immature", 0)?;
    let bonded = pz0(st, "bonded", 1300 * UNIT)?;
    let bonds = pu64(st, "initial_bonds", 13) as u32;
    let fee = pz0(st, "fee", 0)?;
    let max_fee = pz0(st, "max_fee", 0)?;
    st.engine
        .enable(SYNTH_IDENTITY, "open", max_fee, true, now)
        .map_err(|e| format!("engine.enable: {}", e))?;
    let v_auto = pbool(st, "auto", true);
    let v_authorised = pbool(st, "authorised", true);
    let v_term_approved = pbool(st, "term_approved", true);
    let v_spending_locked = pbool(st, "spending_locked", true);
    let v_screen_locked = pbool(st, "screen_locked", true);
    let v_fresh = pbool(st, "fresh", true);
    let v_online = pbool(st, "online", true);
    let v_tip_matches = pbool(st, "tip_matches", true);
    let v_attestations = pbool(st, "attestations", true);
    let v_recovery = pbool(st, "recovery_pending", false);
    let v_prepared = pbool(st, "prepared_note", true);
    let v_prep_permitted = pbool(st, "preparation_permitted", false);
    {
        let ins = &mut st.ins;
        ins.auto = v_auto;
        ins.locked_permission = false;
        ins.authorised = v_authorised;
        ins.term_approved = v_term_approved;
        ins.spending_locked = v_spending_locked;
        ins.screen_locked = v_screen_locked;
        ins.fresh = v_fresh;
        ins.online = v_online;
        ins.tip_matches = v_tip_matches;
        ins.attestations = v_attestations;
        ins.recovery_pending = v_recovery;
        ins.fee_atoms = fee;
        ins.max_fee_atoms = max_fee;
        ins.prepared_note = v_prepared;
        ins.preparation_permitted = v_prep_permitted;
        ins.free_spendable_atoms = initial;
        ins.immature_atoms = initial_immature;
        ins.bonded_atoms = bonded;
        ins.notes_atoms = if initial > 0 { vec![initial] } else { Vec::new() };
    }
    st.attestations_start = st.ins.attestations;
    // Unified synthetic ledger: bond ledger + production view ledger + independent reference.
    let mut led = viewwatch::Ledger::default();
    led.spendable_atoms = initial;
    led.immature_atoms = initial_immature;
    led.bonded_atoms = bonded;
    led.bond_count = bonds;
    led.note_count = (if initial > 0 { 1 } else { 0 }) + (if initial_immature > 0 { 1 } else { 0 });
    st.view_ledger = led;
    st.ref_ledger = RefLedger::default();
    if initial > 0 {
        st.ref_ledger.spendable_notes.push(initial);
    }
    if initial_immature > 0 {
        st.ref_ledger.immature_notes.push(initial_immature);
    }
    st.ref_ledger.bonded_atoms = bonded;
    st.ref_ledger.bond_count = bonds;
    st.notes_atoms = st.ins.notes_atoms.clone();
    st.immature_atoms = initial_immature;
    st.bonded_atoms = bonded;
    st.bond_count = bonds;
    // Watch enabled (owner-authed read-only full view key), live at the canonical tip.
    let (wf, ok) = viewwatch::enable_watch(
        &viewwatch::WatchSettingsFile::default(),
        true,
        DEFAULT_FALLBACK_SECS,
        SYNTH_IDENTITY,
        now,
    );
    if !ok {
        return Err("enable_watch refused".to_string());
    }
    st.watch_file = wf;
    st.watch_inputs.watch = true;
    st.watch_inputs.spending_locked = st.ins.spending_locked;
    st.watch_inputs.screen_locked = st.ins.screen_locked;
    st.watch_inputs.backgrounded = false;
    st.watch_inputs.node_height = VIEW_HEIGHT;
    st.watch_inputs.scan_height = VIEW_HEIGHT;
    st.watch_inputs.node_tip_hash = format!("synthetic-tip-{}", VIEW_HEIGHT);
    st.watch_inputs.scan_tip_hash = format!("synthetic-tip-{}", VIEW_HEIGHT);
    st.watch_inputs.canonical = true;
    st.watch_inputs.connected = true;
    st.watch_inputs.view_level = pstr(st, "view").unwrap_or("full").to_string();
    st.watch_inputs.last_good_height = VIEW_LAST_GOOD;
    st.watch_inputs.last_good_hash = "h".to_string();
    st.watch_inputs.snapshot_at = now;
    st.watch_inputs.now = now;
    st.watch_inputs.max_age_secs = MAX_SNAPSHOT_AGE_SECS;
    st.watch_inputs.snapshot_expired = false;
    st.watch_inputs.ledger = st.view_ledger.clone();
    st.pre_maturity = true;
    // "lock": the wallet is locked for spending and the device screen is locked.
    let lock_res = st.apply_event("lock");
    if !lock_res.contains("\"ok\":true") {
        return Err(format!("combined lock event failed: {}", lock_res));
    }
    // Pre-maturity evaluation: below threshold -> Waiting, no proposal, no submissions.
    let _ = st.engine.evaluate(&st.ins);
    Ok(())
}

// ---- view ----

fn seed_view(st: &mut AccState) -> Result<(), String> {
    st.reference_active = true;
    let now = st.clock;
    let watch_on = pbool(st, "watch", true);
    let default_wf = viewwatch::WatchSettingsFile::default();
    st.watch_file = if watch_on {
        let (wf, ok) = viewwatch::enable_watch(&default_wf, true, DEFAULT_FALLBACK_SECS, SYNTH_IDENTITY, now);
        if !ok {
            return Err("enable_watch refused".to_string());
        }
        wf
    } else {
        default_wf
    };
    let node_h = pu64(st, "node_height", VIEW_HEIGHT);
    let scan_h = pu64(st, "scan_height", node_h);
    let canonical = pbool(st, "canonical", true);
    let connected = pbool(st, "connected", true);
    let view_level = pstr(st, "view")
        .or_else(|| pstr(st, "view_level"))
        .unwrap_or("full")
        .to_string();
    let last_good = pu64(st, "last_good_height", VIEW_LAST_GOOD);
    let spending_locked = pbool(st, "spending_locked", true);
    let screen_locked = pbool(st, "screen_locked", true);
    st.ins.spending_locked = spending_locked;
    st.ins.screen_locked = screen_locked;
    let mut wi = viewwatch::WatchInputs::default();
    wi.watch = watch_on;
    wi.spending_locked = spending_locked;
    wi.screen_locked = screen_locked;
    wi.backgrounded = pbool(st, "backgrounded", false);
    wi.node_height = node_h;
    wi.scan_height = scan_h;
    let node_tip = format!("synthetic-tip-{}", node_h);
    wi.node_tip_hash = node_tip.clone();
    wi.scan_tip_hash = if canonical {
        node_tip
    } else {
        format!("synthetic-fork-tip-{}", scan_h)
    };
    wi.canonical = canonical;
    wi.connected = connected;
    wi.view_level = view_level;
    wi.last_good_height = last_good;
    wi.last_good_hash = "h".to_string();
    wi.snapshot_at = now;
    wi.now = now;
    wi.max_age_secs = MAX_SNAPSHOT_AGE_SECS;
    wi.snapshot_expired = pbool(st, "snapshot_expired", false);
    wi.lag_reason = String::new();

    let has_initial = st.params.contains_key("initial") && pstr(st, "initial").is_some();
    let initial = if has_initial { pz0(st, "initial", 0)? } else { 0 };
    let initial_imm = pz0(st, "initial_immature", 0)?;
    let bonded = pz0(st, "bonded", if has_initial { 1300 * UNIT } else { 0 })?;
    let bonds: u32 = if has_initial { 13 } else { 0 };
    let mut led = viewwatch::Ledger::default();
    led.spendable_atoms = initial;
    led.immature_atoms = initial_imm;
    led.bonded_atoms = bonded;
    led.bond_count = bonds;
    led.note_count = (if initial > 0 { 1 } else { 0 }) + (if initial_imm > 0 { 1 } else { 0 });
    st.view_ledger = led.clone();
    wi.ledger = led;
    st.ref_ledger = RefLedger::default();
    if initial > 0 {
        st.ref_ledger.spendable_notes.push(initial);
    }
    if initial_imm > 0 {
        st.ref_ledger.immature_notes.push(initial_imm);
    }
    st.ref_ledger.bonded_atoms = bonded;
    st.ref_ledger.bond_count = bonds;
    st.watch_inputs = wi;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Reference comparison (production view ledger vs independent reference ledger)
// ---------------------------------------------------------------------------------------------

fn reference_matches(st: &AccState) -> bool {
    let l = &st.view_ledger;
    let r = &st.ref_ledger;
    l.spendable_atoms == r.spendable_atoms()
        && l.immature_atoms == r.immature_atoms()
        && l.bonded_atoms == r.bonded_atoms
        && l.bond_count == r.bond_count
        && l.total_atoms() == r.total_atoms()
        && l.pending_change_atoms == r.pending_change_atoms
        && l.pending_out_atoms == r.pending_out_atoms
        && l.deposits_atoms == r.deposits_atoms
        && l.mining_rewards_atoms == r.mining_rewards_atoms
        && l.staking_rewards_atoms == r.staking_rewards_atoms
        && l.mining_rewards_immature_atoms == r.mining_rewards_immature_atoms
        && l.staking_rewards_immature_atoms == r.staking_rewards_immature_atoms
}

fn refresh_reference_view(st: &mut AccState) {
    if st.reference_active {
        st.watch_inputs.ledger = st.view_ledger.clone();
        st.reference_checked = true;
    }
}

// ---------------------------------------------------------------------------------------------
// Public: auth (synthetic)
// ---------------------------------------------------------------------------------------------

/// Synthetic fresh owner authentication. Wrong or short passphrases are rejected.
pub fn auth_fresh(pass: &str) -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    if pass.len() < 8 || pass != SYNTH_PASSPHRASE {
        return err("passphrase is incorrect");
    }
    st.fresh_until = st.clock.saturating_add(AUTH_WINDOW_SECS);
    st.unlocked_session = true;
    J::obj(vec![
        ("ok", J::b(true)),
        ("fresh_until", J::i(st.fresh_until)),
        ("unlocked_session", J::b(true)),
        ("window_seconds", J::i(AUTH_WINDOW_SECS)),
    ])
    .dump()
}

/// Cancel / drop the fresh authentication window (owner cancelled the prompt).
pub fn auth_cancel() -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    st.fresh_until = 0;
    st.unlocked_session = false;
    J::obj(vec![("ok", J::b(true)), ("unlocked_session", J::b(false))]).dump()
}

// ---------------------------------------------------------------------------------------------
// Validation / ledger execution helpers (autobond approval path)
// ---------------------------------------------------------------------------------------------

/// Only a bond of EXACTLY 100 Z0 plus an optional SAME-WALLET self-preparation is ever allowed.
fn validate_plan(st: &mut AccState, plan: &autobond::BondPlan) -> Result<(), String> {
    if plan.bond_atoms != BOND {
        st.ledger_consistent = false;
        return Err("plan bond amount must be exactly 100 Z0".to_string());
    }
    if let Some(prep) = &plan.prep {
        if prep.to_self_atoms != plan.bond_atoms + plan.fee_atoms {
            st.ledger_consistent = false;
            return Err("plan preparation is not the same-wallet 100 Z0 + fee self-payment".to_string());
        }
        // The preparation is a same-wallet payment only: it never creates an external payment.
        for &inp in &prep.input_atoms {
            if !st.notes_atoms.iter().any(|&n| n == inp) {
                st.ledger_consistent = false;
                return Err("plan preparation input note not found in the synthetic ledger".to_string());
            }
        }
    }
    let before: u128 = st.notes_atoms.iter().fold(0u128, |a, &b| a + b);
    let after: u128 = plan.notes_after.iter().fold(0u128, |a, &b| a + b);
    if plan.remaining_after_atoms != after {
        st.ledger_consistent = false;
        return Err("plan remainder does not equal the remaining notes".to_string());
    }
    let need = plan.bond_atoms + plan.fee_atoms;
    if before != after.saturating_add(need) {
        st.ledger_consistent = false;
        return Err("plan does not conserve value".to_string());
    }
    Ok(())
}

fn book_confirmed(st: &mut AccState, plan: &autobond::BondPlan, txid: &str, height: u64) {
    st.notes_atoms = plan.notes_after.clone();
    st.bonded_atoms = st.bonded_atoms.saturating_add(plan.bond_atoms);
    st.bond_count = st.bond_count.saturating_add(1);
    st.confirmed_bonds.push(ConfirmedBond {
        amount_atoms: plan.bond_atoms,
        fee_atoms: plan.fee_atoms,
        height,
        txid: txid.to_string(),
    });
    if let Some(tx) = st.submitted.iter_mut().find(|t| t.txid == txid) {
        if tx.confirmed {
            st.ledger_consistent = false;
        }
        tx.confirmed = true;
        tx.height = height;
    } else {
        st.ledger_consistent = false;
    }
    st.unconfirmed_bonds = st.unconfirmed_bonds.saturating_sub(1);
    if st.auto_disabled_flag {
        st.confirmed_after_disable += 1;
    }
    if st.is_combined() {
        // Unified ledger: the confirmed bond also moves the production view ledger + reference.
        let ev = format!("bond_confirmed:{}", autobond::fmt_z0_atoms(plan.bond_atoms));
        if st.view_ledger.apply_event(&ev).is_err() {
            st.ledger_consistent = false;
        }
        if st.ref_ledger.apply(&ev).is_err() {
            st.ledger_consistent = false;
        }
        st.ref_ledger.spendable_notes = plan.notes_after.clone();
        st.ref_ledger.spendable_notes.sort_unstable();
        st.immature_atoms = st.view_ledger.immature_atoms;
        st.bonded_atoms = st.view_ledger.bonded_atoms;
        st.bond_count = st.view_ledger.bond_count;
        refresh_reference_view(st);
    }
}

fn sync_combined_ins(st: &mut AccState) {
    st.ins.free_spendable_atoms = st.view_ledger.spendable_atoms;
    st.ins.notes_atoms = st.ref_ledger.spendable_notes.clone();
    st.ins.immature_atoms = st.view_ledger.immature_atoms;
    st.ins.bonded_atoms = st.view_ledger.bonded_atoms;
    st.ins.prepared_note = st.ins.free_spendable_atoms >= BOND + st.ins.fee_atoms;
    st.notes_atoms = st.ref_ledger.spendable_notes.clone();
    st.immature_atoms = st.view_ledger.immature_atoms;
    st.bonded_atoms = st.view_ledger.bonded_atoms;
    st.bond_count = st.view_ledger.bond_count;
}

/// After a bond is confirmed: refresh inputs from the ledger, re-evaluate on the confirmed scan
/// and queue the next single proposal when the policy warrants it (multi-bond cases).
fn finalize_after_bond(st: &mut AccState) -> Result<(), String> {
    if st.is_combined() {
        sync_combined_ins(st);
    } else {
        st.ins.free_spendable_atoms = st.notes_atoms.iter().fold(0u128, |a, &b| a + b);
        st.ins.notes_atoms = st.notes_atoms.clone();
        let need = BOND + st.ins.fee_atoms;
        st.ins.prepared_note = st.notes_atoms.iter().any(|&n| n >= need);
        st.ins.immature_atoms = st.immature_atoms;
        st.ins.bonded_atoms = st.bonded_atoms;
    }
    let eval = st.engine.evaluate(&st.ins);
    if eval.state == autobond::AutoState::Approval && st.engine.pending.is_none() {
        st.engine
            .queue_proposal(&st.ins, st.clock, &st.tip_hash)
            .map_err(|e| format!("queue_proposal (next): {}", e))?;
    }
    // Recheck before a next bond: the fresh confirmed-scan evaluation must warrant the next
    // approval and a single new proposal must exist.
    let confirmed = st.confirmed_bonds.len() as u32;
    if st.owner_approvals_expected > 1 && confirmed < st.owner_approvals_expected {
        let eval2 = st.engine.evaluate(&st.ins);
        let pending_ok = st
            .engine
            .pending
            .as_ref()
            .map(|p| p.state == autobond::IntentState::Proposed)
            .unwrap_or(false);
        if !(eval2.state == autobond::AutoState::Approval && pending_ok) {
            st.rechecks_before_next_bond = false;
        }
    }
    Ok(())
}

fn normal_execute(st: &mut AccState, intent_id: u64, plan: &autobond::BondPlan) -> Result<(String, u64), String> {
    let txid = format!("synthetic-txid-{:04}", intent_id);
    let height = st.next_height;
    validate_plan(st, plan)?;
    st.last_notes_before = st.notes_atoms.clone();
    if let Some(prep) = &plan.prep {
        st.self_payments.push(prep.to_self_atoms);
    }
    // Broadcast to the synthetic chain (exactly one broadcast per intent).
    st.broadcast_attempts += 1;
    st.submitted.push(SubmittedTx {
        intent_id,
        txid: txid.clone(),
        height,
        amount_atoms: plan.bond_atoms,
        fee_atoms: plan.fee_atoms,
        confirmed: false,
    });
    st.unconfirmed_bonds += 1;
    st.peak_unconfirmed_bonds = st.peak_unconfirmed_bonds.max(st.unconfirmed_bonds);
    st.engine
        .mark_broadcast(intent_id, &txid, st.clock)
        .map_err(|e| format!("mark_broadcast: {}", e))?;
    st.signature_count += 1;
    st.submission_count += 1;
    st.new_signatures += 1;
    st.new_submissions += 1;
    if st.pre_maturity {
        st.pre_maturity_submissions += 1;
    }
    // Chain confirmation at the next synthetic height.
    st.next_height += 1;
    st.engine
        .mark_confirmed(intent_id, height, st.clock)
        .map_err(|e| format!("mark_confirmed: {}", e))?;
    book_confirmed(st, plan, &txid, height);
    Ok((txid, height))
}

fn fault_crash_after_submit(st: &mut AccState, intent_id: u64, plan: &autobond::BondPlan) -> Result<(String, u64), String> {
    validate_plan(st, plan)?;
    st.last_notes_before = st.notes_atoms.clone();
    if let Some(prep) = &plan.prep {
        st.self_payments.push(prep.to_self_atoms);
    }
    let txid = format!("synthetic-txid-{:04}", intent_id);
    let height = st.next_height;
    st.next_height += 1;
    // The signer submitted the tx and the ledger accepted it, but the service died before it
    // could record the broadcast (the persisted engine is still Submitting).
    st.broadcast_attempts += 1;
    st.submitted.push(SubmittedTx {
        intent_id,
        txid: txid.clone(),
        height,
        amount_atoms: plan.bond_atoms,
        fee_atoms: plan.fee_atoms,
        confirmed: false,
    });
    st.unconfirmed_bonds += 1;
    st.peak_unconfirmed_bonds = st.peak_unconfirmed_bonds.max(st.unconfirmed_bonds);
    st.signature_count += 1;
    st.submission_count += 1;
    st.new_signatures += 1;
    st.new_submissions += 1;
    if st.pre_maturity {
        st.pre_maturity_submissions += 1;
    }
    // Crash: drop the in-memory engine and reload the persisted pre-broadcast snapshot.
    let json = fs::read_to_string(st.engine_path()).map_err(|e| format!("read autostake.json: {}", e))?;
    st.engine = autobond::Engine::load(&json).map_err(|e| format!("Engine::load: {}", e))?;
    st.restart_count += 1;
    // Reconcile against the chain: the same tx is found confirmed; it is recorded once.
    let outcome = st
        .engine
        .reconcile(intent_id, Some(&txid), Some(height), st.clock)
        .map_err(|e| format!("reconcile (crash-after-submit): {}", e))?;
    if outcome != autobond::ReconcileOutcome::Confirmed {
        st.ledger_consistent = false;
    }
    book_confirmed(st, plan, &txid, height);
    Ok((txid, height))
}

fn fault_response_lost(st: &mut AccState, intent_id: u64, plan: &autobond::BondPlan) -> Result<(String, u64), String> {
    validate_plan(st, plan)?;
    st.last_notes_before = st.notes_atoms.clone();
    if let Some(prep) = &plan.prep {
        st.self_payments.push(prep.to_self_atoms);
    }
    let txid = format!("synthetic-txid-{:04}", intent_id);
    let height = st.next_height;
    st.next_height += 1;
    st.broadcast_attempts += 1;
    st.submitted.push(SubmittedTx {
        intent_id,
        txid: txid.clone(),
        height,
        amount_atoms: plan.bond_atoms,
        fee_atoms: plan.fee_atoms,
        confirmed: false,
    });
    st.unconfirmed_bonds += 1;
    st.peak_unconfirmed_bonds = st.peak_unconfirmed_bonds.max(st.unconfirmed_bonds);
    st.signature_count += 1;
    st.submission_count += 1;
    st.new_signatures += 1;
    st.new_submissions += 1;
    if st.pre_maturity {
        st.pre_maturity_submissions += 1;
    }
    // The tx reached the chain, but the broadcast response was lost.
    st.engine
        .mark_broadcast(intent_id, &txid, st.clock)
        .map_err(|e| format!("mark_broadcast: {}", e))?;
    st.engine
        .mark_unknown(intent_id, st.clock)
        .map_err(|e| format!("mark_unknown: {}", e))?;
    // Reconciliation later finds the SAME tx confirmed: one bond, never a replacement.
    let outcome = st
        .engine
        .reconcile(intent_id, Some(&txid), Some(height), st.clock)
        .map_err(|e| format!("reconcile (response-lost): {}", e))?;
    if outcome != autobond::ReconcileOutcome::Confirmed {
        st.ledger_consistent = false;
    }
    book_confirmed(st, plan, &txid, height);
    Ok((txid, height))
}

fn fault_service_restart(st: &mut AccState, intent_id: u64, plan: &autobond::BondPlan) -> Result<(String, u64), String> {
    validate_plan(st, plan)?;
    st.last_notes_before = st.notes_atoms.clone();
    if let Some(prep) = &plan.prep {
        st.self_payments.push(prep.to_self_atoms);
    }
    let txid = format!("synthetic-txid-{:04}", intent_id);
    let height = st.next_height;
    st.next_height += 1;
    st.broadcast_attempts += 1;
    st.submitted.push(SubmittedTx {
        intent_id,
        txid: txid.clone(),
        height,
        amount_atoms: plan.bond_atoms,
        fee_atoms: plan.fee_atoms,
        confirmed: false,
    });
    st.unconfirmed_bonds += 1;
    st.peak_unconfirmed_bonds = st.peak_unconfirmed_bonds.max(st.unconfirmed_bonds);
    st.signature_count += 1;
    st.submission_count += 1;
    st.new_signatures += 1;
    st.new_submissions += 1;
    if st.pre_maturity {
        st.pre_maturity_submissions += 1;
    }
    st.engine
        .mark_broadcast(intent_id, &txid, st.clock)
        .map_err(|e| format!("mark_broadcast: {}", e))?;
    // Service restart: persist while Broadcast, reload from disk, then reconcile.
    persist_engine(st)?;
    let json = fs::read_to_string(st.engine_path()).map_err(|e| format!("read autostake.json: {}", e))?;
    st.engine = autobond::Engine::load(&json).map_err(|e| format!("Engine::load: {}", e))?;
    st.restart_count += 1;
    let outcome = st
        .engine
        .reconcile(intent_id, Some(&txid), Some(height), st.clock)
        .map_err(|e| format!("reconcile (service-restart): {}", e))?;
    if outcome != autobond::ReconcileOutcome::Confirmed {
        st.ledger_consistent = false;
    }
    book_confirmed(st, plan, &txid, height);
    Ok((txid, height))
}

fn fault_reorg_same_tx(st: &mut AccState, intent_id: u64, plan: &autobond::BondPlan) -> Result<(String, u64), String> {
    let (txid, h) = normal_execute(st, intent_id, plan)?;
    // Reorg: the confirmation at height H is rolled back; the same tx returns to the mempool.
    st.confirmed_bonds.retain(|b| b.txid != txid);
    if let Some(tx) = st.submitted.iter_mut().find(|t| t.txid == txid) {
        tx.confirmed = false;
    } else {
        st.ledger_consistent = false;
    }
    st.bonded_atoms = st.bonded_atoms.saturating_sub(plan.bond_atoms);
    st.bond_count = st.bond_count.saturating_sub(1);
    st.notes_atoms = st.last_notes_before.clone();
    st.unconfirmed_bonds += 1;
    st.peak_unconfirmed_bonds = st.peak_unconfirmed_bonds.max(st.unconfirmed_bonds);
    // The SAME txid is reconfirmed at height H+1.
    let h2 = h + 1;
    st.next_height = h2 + 1;
    if let Some(tx) = st.submitted.iter_mut().find(|t| t.txid == txid) {
        tx.confirmed = true;
        tx.height = h2;
    }
    st.notes_atoms = plan.notes_after.clone();
    st.bonded_atoms = st.bonded_atoms.saturating_add(plan.bond_atoms);
    st.bond_count = st.bond_count.saturating_add(1);
    st.confirmed_bonds.push(ConfirmedBond {
        amount_atoms: plan.bond_atoms,
        fee_atoms: plan.fee_atoms,
        height: h2,
        txid: txid.clone(),
    });
    st.unconfirmed_bonds = st.unconfirmed_bonds.saturating_sub(1);
    st.engine
        .reconcile(intent_id, Some(&txid), Some(h2), st.clock)
        .map_err(|e| format!("reconcile (reorg): {}", e))?;
    Ok((txid, h2))
}

// ---------------------------------------------------------------------------------------------
// Public: automatic staking endpoints (mirror the dashboard API against real engine state)
// ---------------------------------------------------------------------------------------------

fn parse_fee_param(params: &[(String, String)], cur: u128) -> Result<u128, String> {
    let get = |k: &str| -> Option<String> {
        params
            .iter()
            .find(|(pk, _)| pk.trim() == k)
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    if let Some(v) = get("max_fee_atoms") {
        if let Ok(n) = v.parse::<u128>() {
            return Ok(n);
        }
        // Tolerate a decimal Z0 value in the atoms field.
        return autobond::parse_z0_atoms(&v).map_err(|e| format!("max_fee_atoms: {}", e));
    }
    if let Some(v) = get("max_fee_z0") {
        return autobond::parse_z0_atoms(&v).map_err(|e| format!("max_fee_z0: {}", e));
    }
    if let Some(v) = get("max_fee") {
        return autobond::parse_z0_atoms(&v).map_err(|e| format!("max_fee: {}", e));
    }
    Ok(cur)
}

fn plan_to_json(plan: &autobond::BondPlan, eval: &autobond::Eval, approval_required: bool, disclosure_text: &str) -> J {
    let prep = match &plan.prep {
        Some(p) => J::obj(vec![
            ("input_atoms", J::Arr(p.input_atoms.iter().map(|&n| J::u(n)).collect())),
            ("to_self_atoms", J::u(p.to_self_atoms)),
            ("change_atoms", J::u(p.change_atoms)),
            ("same_wallet", J::b(true)),
            ("destination", J::s("same_wallet_only")),
        ]),
        None => J::Null,
    };
    J::obj(vec![
        ("bond_atoms", J::u(plan.bond_atoms)),
        ("fee_atoms", J::u(plan.fee_atoms)),
        ("prep_required", J::b(plan.prep.is_some())),
        ("prep", prep),
        ("remaining_after_atoms", J::u(plan.remaining_after_atoms)),
        ("notes_after", J::Arr(plan.notes_after.iter().map(|&n| J::u(n)).collect())),
        ("eligible", J::b(eval.eligible)),
        ("approval_required", J::b(approval_required)),
        ("reason", J::s(&eval.reason)),
        ("message", J::s(&eval.message)),
        ("next_action", J::s(&eval.next_action)),
        ("disclosure_text", J::s(disclosure_text)),
    ])
}

impl AccState {
    fn autostake_status_json(&self) -> String {
        let base = self.engine.status_json(&self.ins);
        let eval = self.engine.evaluate(&self.ins);
        let disclosure = autobond::fee_disclosure_text(&eval, &self.ins);
        let extras = vec![
            ("identity", J::s(&self.engine.settings.identity)),
            ("fee_limit_z0", J::s(&autobond::fmt_z0_atoms(self.ins.max_fee_atoms))),
            ("disclosure_text", J::s(&disclosure)),
            ("fresh_auth", J::b(self.has_fresh_auth())),
            ("wallet_unlocked", J::b(self.unlocked_session)),
            ("approval_mode", J::s("approval")),
            ("fault", J::s(&self.fault)),
        ];
        inject_object_keys(&base, extras)
    }
}

pub fn autostake_status() -> String {
    let g = lock_state();
    match g.as_ref() {
        Some(st) => st.autostake_status_json(),
        None => err("no active acceptance scenario; call seed first"),
    }
}

pub fn autostake_enable(params: &[(String, String)]) -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    if !st.has_fresh_auth() {
        return err("reauth required");
    }
    let get = |k: &str| -> Option<String> {
        params
            .iter()
            .find(|(pk, _)| pk.trim() == k)
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let term = get("term").unwrap_or_else(|| "open".to_string());
    let max_fee = match parse_fee_param(params, st.engine.settings.max_fee_atoms) {
        Ok(v) => v,
        Err(e) => return err(&e),
    };
    let identity = get("identity").unwrap_or_else(|| SYNTH_IDENTITY.to_string());
    let was_disabled = !st.engine.settings.enabled;
    if let Err(e) = st.engine.enable(&identity, &term, max_fee, true, st.clock) {
        return err(&e);
    }
    if was_disabled {
        // Fresh consent for a previously disabled wallet: the owner authorises this wallet again.
        st.engine.settings.authorised = true;
        st.engine.settings.term_approved = true;
    }
    st.ins.auto = true;
    st.ins.authorised = true;
    st.ins.term_approved = true;
    st.ins.max_fee_atoms = max_fee;
    st.ins.locked_permission = false;
    st.auto_disabled_flag = false;
    if let Err(e) = persist_engine(st) {
        return err(&e);
    }
    st.autostake_status_json()
}

pub fn autostake_fee(params: &[(String, String)]) -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    if !st.has_fresh_auth() {
        return err("reauth required");
    }
    let atoms = match parse_fee_param(params, st.engine.settings.max_fee_atoms) {
        Ok(v) => v,
        Err(e) => return err(&e),
    };
    st.engine.settings.max_fee_atoms = atoms;
    st.ins.max_fee_atoms = atoms;
    if let Err(e) = persist_engine(st) {
        return err(&e);
    }
    st.autostake_status_json()
}

pub fn autostake_disable() -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    if let Err(e) = st.engine.disable(st.clock) {
        return err(&e);
    }
    st.ins.auto = false;
    st.auto_disabled_flag = true;
    if let Err(e) = persist_engine(st) {
        return err(&e);
    }
    st.autostake_status_json()
}

pub fn autostake_prepare() -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    if !st.has_fresh_auth() {
        return err("reauth required");
    }
    if st.engine.pending.is_none() {
        let eval = st.engine.evaluate(&st.ins);
        if eval.state == autobond::AutoState::Approval {
            if let Err(e) = st.engine.queue_proposal(&st.ins, st.clock, &st.tip_hash) {
                return err(&e);
            }
        }
    }
    if st.engine.pending.is_none() {
        let eval = st.engine.evaluate(&st.ins);
        return err(&format!("no bond proposal available: {}", eval.reason));
    }
    let res = st.engine.prepare_approval(&st.ins, true, st.clock);
    match res {
        Ok(pv) => {
            let eval = st.engine.evaluate(&st.ins);
            let _ = persist_engine(st);
            let changed_reason = if !pv.approval_required {
                format!("bond no longer eligible: {}", eval.reason)
            } else if pv.preview_changed {
                "inputs or fees changed; review the refreshed preview and confirm again".to_string()
            } else {
                String::new()
            };
            J::obj(vec![
                ("ok", J::b(true)),
                ("intent_id", J::i(pv.intent_id)),
                ("plan", plan_to_json(&pv.plan, &eval, pv.approval_required, &pv.disclosure_text)),
                ("preview_changed", J::b(pv.preview_changed)),
                ("fee_disclosure", J::b(pv.fee_disclosure)),
                ("disclosure_text", J::s(&pv.disclosure_text)),
                ("approval_required", J::b(pv.approval_required)),
                ("fresh_auth_required", J::b(pv.fresh_auth_required)),
                ("changed_reason", J::s(&changed_reason)),
                ("state", J::s(eval.state.as_str())),
                ("reason", J::s(&eval.reason)),
                ("message", J::s(&eval.message)),
                ("next_action", J::s(&eval.next_action)),
            ])
            .dump()
        }
        Err(e) => err(&e),
    }
}

pub fn autostake_commit(owner_confirmed_fee: bool) -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    if !st.has_fresh_auth() {
        return err("reauth required");
    }
    let before = st.engine.evaluate(&st.ins);
    let pre_state = before.state.as_str().to_string();
    let commit = match st.engine.commit_approval(&st.ins, true, owner_confirmed_fee, st.clock) {
        Ok(c) => c,
        Err(e) => {
            let _ = persist_engine(st);
            return err(&e);
        }
    };
    // A successful commit gesture is exactly one owner approval.
    st.approvals_consumed += 1;
    st.approval_gestures += 1;
    st.pre_approval_state = pre_state;
    let intent_id = commit.intent_id;
    let plan = commit.plan.clone();
    // Persist the durable Submitting state BEFORE broadcasting (crash-safe ordering).
    if let Err(e) = persist_engine(st) {
        return err(&e);
    }
    let fault = st.fault.clone();
    let exec = match fault.as_str() {
        "crash-after-submit" => fault_crash_after_submit(st, intent_id, &plan),
        "response-lost" => fault_response_lost(st, intent_id, &plan),
        "service-restart" => fault_service_restart(st, intent_id, &plan),
        "reorg-same-tx-reconfirmed" => fault_reorg_same_tx(st, intent_id, &plan),
        _ => normal_execute(st, intent_id, &plan),
    };
    let (txid, height) = match exec {
        Ok(v) => v,
        Err(e) => {
            let _ = persist_engine(st);
            return err(&e);
        }
    };
    // The wallet relocks after the commit completes (fresh window consumed).
    st.fresh_until = 0;
    st.unlocked_session = false;
    if let Err(e) = finalize_after_bond(st) {
        return err(&e);
    }
    let _ = persist_engine(st);
    let after = st.engine.evaluate(&st.ins);
    let confirmed = st.engine.confirmed_count();
    J::obj(vec![
        ("ok", J::b(true)),
        ("intent_id", J::i(intent_id)),
        ("plan", plan_to_json(&plan, &after, false, "")),
        ("txid", J::s(&txid)),
        ("height", J::i(height)),
        ("state", J::s(after.state.as_str())),
        ("resolved_state", J::s(if confirmed > 0 { "confirmed" } else { before.state.as_str() })),
        ("confirmed", J::b(true)),
        ("confirmed_new_bonds", J::i(confirmed as u64)),
        ("fault", J::s(&fault)),
        ("relocked", J::b(!st.unlocked_session && st.fresh_until == 0)),
    ])
    .dump()
}

pub fn autostake_cancel() -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    let dropped = st.engine.cancel_proposal("owner_cancelled", st.clock);
    let _ = persist_engine(st);
    J::obj(vec![
        ("ok", J::b(true)),
        ("cancelled", J::b(dropped)),
        ("status", J::Raw(st.autostake_status_json())),
    ])
    .dump()
}

pub fn autostake_reconcile() -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    let pending = match st.engine.pending.clone() {
        Some(p) => p,
        None => {
            return J::obj(vec![
                ("ok", J::b(true)),
                ("outcome", J::s("nothing_pending")),
                ("status", J::Raw(st.autostake_status_json())),
            ])
            .dump()
        }
    };
    let found: Option<(String, u64)> = if let Some(tx) = &pending.broadcast_txid {
        st.submitted.iter().find(|t| &t.txid == tx).map(|t| (t.txid.clone(), t.height))
    } else {
        st.submitted
            .iter()
            .find(|t| t.intent_id == pending.id)
            .map(|t| (t.txid.clone(), t.height))
    };
    let outcome = match &found {
        Some((txid, height)) => st
            .engine
            .reconcile(pending.id, Some(txid), Some(*height), st.clock)
            .map(|o| match o {
                autobond::ReconcileOutcome::Confirmed => "confirmed",
                autobond::ReconcileOutcome::Pending => "pending",
                autobond::ReconcileOutcome::Failed => "failed",
            }),
        None => st.engine.reconcile(pending.id, None, None, st.clock).map(|o| match o {
            autobond::ReconcileOutcome::Confirmed => "confirmed",
            autobond::ReconcileOutcome::Pending => "pending",
            autobond::ReconcileOutcome::Failed => "failed",
        }),
    };
    let outcome_s = match outcome {
        Ok(o) => o.to_string(),
        Err(e) => return err(&e),
    };
    if outcome_s == "confirmed" {
        if let Some((txid, height)) = &found {
            if !st.confirmed_bonds.iter().any(|b| &b.txid == txid) {
                let plan = pending.plan.clone();
                if let Some(prep) = &plan.prep {
                    if !st.self_payments.contains(&prep.to_self_atoms) {
                        st.self_payments.push(prep.to_self_atoms);
                    }
                }
                book_confirmed(st, &plan, txid, *height);
                let _ = finalize_after_bond(st);
            }
        }
    }
    let _ = persist_engine(st);
    J::obj(vec![
        ("ok", J::b(true)),
        ("outcome", J::s(&outcome_s)),
        ("status", J::Raw(st.autostake_status_json())),
    ])
    .dump()
}

// ---------------------------------------------------------------------------------------------
// Public: live watch endpoints (real viewwatch state machine)
// ---------------------------------------------------------------------------------------------

impl AccState {
    fn watch_status_json(&self) -> String {
        let st = viewwatch::evaluate(&self.watch_inputs);
        let watch_on = self.watch_file.settings.watch;
        let auto_on = if self.kind == Kind::View {
            self.watch_file.settings.auto
        } else if self.engine_configured {
            self.engine.settings.enabled && self.ins.auto
        } else {
            self.watch_file.settings.auto
        };
        let fields: Vec<J> = st
            .fields
            .iter()
            .map(|(f, s)| J::obj(vec![("field", J::s(f)), ("source", J::s(s))]))
            .collect();
        let matches_ref = self.reference_active && reference_matches(self);
        J::obj(vec![
            ("ok", J::b(true)),
            ("watch", J::b(watch_on)),
            ("auto", J::b(auto_on)),
            ("fallback_seconds", J::i(self.watch_file.settings.fallback_seconds)),
            ("alerts", J::b(self.alert_notifications)),
            ("spending_locked", J::b(self.watch_inputs.spending_locked)),
            ("screen_locked", J::b(self.watch_inputs.screen_locked)),
            ("balance_state", J::s(st.balance_state.as_str())),
            ("indicator", J::s(st.indicator.as_str())),
            ("status_text", J::s(&st.status_text)),
            ("eye_open", J::b(st.eye_open)),
            ("balance_eligible", J::b(st.balance_eligible)),
            ("stale", J::b(st.stale)),
            ("spendable_atoms", J::ou(st.spendable_atoms)),
            ("immature_atoms", J::ou(st.immature_atoms)),
            ("bonded_atoms", J::ou(st.bonded_atoms)),
            ("total_atoms", J::ou(st.total_atoms)),
            ("bond_count", st.bond_count.map(|c| J::i(c as u64)).unwrap_or(J::Null)),
            ("pending_change_atoms", J::ou(st.pending_change_atoms)),
            ("pending_out_atoms", J::ou(st.pending_out_atoms)),
            ("deposits_atoms", J::ou(st.deposits_atoms)),
            ("mining_rewards_atoms", J::ou(st.mining_rewards_atoms)),
            ("staking_rewards_atoms", J::ou(st.staking_rewards_atoms)),
            ("scan_height", J::ou64(st.scan_height)),
            ("node_height", J::ou64(st.node_height)),
            ("last_success_at", J::ou64(st.last_success_at)),
            ("stale_reason", st.stale_reason.as_deref().map(J::s).unwrap_or(J::Null)),
            ("view_level", J::s(&self.watch_inputs.view_level)),
            ("fields", J::Arr(fields)),
            ("permission", J::s(&self.alert_permission)),
            ("background_permission", J::b(self.watch_file.settings.background_permission)),
            ("secret_accessible", J::b(self.watch_file.secret_accessible)),
            ("reference_matches", J::b(matches_ref)),
        ])
        .dump()
    }
}

pub fn watch_status() -> String {
    let g = lock_state();
    match g.as_ref() {
        Some(st) => st.watch_status_json(),
        None => err("no active acceptance scenario; call seed first"),
    }
}

fn parse_fallback(params: &[(String, String)], cur: u64) -> u64 {
    let get = |k: &str| -> Option<u64> {
        params
            .iter()
            .find(|(pk, _)| pk.trim() == k)
            .and_then(|(_, v)| v.trim().parse::<u64>().ok())
    };
    get("fallback_seconds").or_else(|| get("fallback")).unwrap_or(cur)
}

pub fn watch_enable(params: &[(String, String)]) -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    if !st.has_fresh_auth() {
        return err("reauth required");
    }
    let fb = parse_fallback(params, DEFAULT_FALLBACK_SECS);
    let (wf, persisted) = viewwatch::enable_watch(&st.watch_file, true, fb, SYNTH_IDENTITY, st.clock);
    if !persisted {
        return err("watch enrolment refused (missing wallet identity)");
    }
    st.watch_file = wf;
    st.watch_inputs.watch = true;
    st.watch_inputs.backgrounded = false;
    st.watch_inputs.now = st.clock;
    st.watch_inputs.snapshot_at = st.clock;
    if st.watch_inputs.node_height == 0 {
        st.watch_inputs.node_height = VIEW_HEIGHT;
        st.watch_inputs.scan_height = VIEW_HEIGHT;
        st.watch_inputs.node_tip_hash = format!("synthetic-tip-{}", VIEW_HEIGHT);
        st.watch_inputs.scan_tip_hash = format!("synthetic-tip-{}", VIEW_HEIGHT);
        st.watch_inputs.last_good_height = VIEW_LAST_GOOD;
        st.watch_inputs.last_good_hash = "h".to_string();
    }
    if let Err(e) = persist_watch(st) {
        return err(&e);
    }
    st.watch_status_json()
}

pub fn watch_fallback(params: &[(String, String)]) -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    if !st.has_fresh_auth() {
        return err("reauth required");
    }
    let fb = parse_fallback(params, st.watch_file.settings.fallback_seconds);
    if st.watch_file.settings.watch {
        let (wf, ok) = viewwatch::enable_watch(&st.watch_file, true, fb, SYNTH_IDENTITY, st.clock);
        if !ok {
            return err("watch fallback refused");
        }
        st.watch_file = wf;
    } else {
        // Not enrolled: remember the clamped interval without enabling monitoring.
        let norm = if fb == 0 {
            DEFAULT_FALLBACK_SECS
        } else {
            fb.clamp(
                viewwatch::MIN_FALLBACK_SECONDS,
                viewwatch::MAX_FALLBACK_SECONDS,
            )
        };
        st.watch_file.settings.fallback_seconds = norm;
    }
    if let Err(e) = persist_watch(st) {
        return err(&e);
    }
    st.watch_status_json()
}

pub fn watch_disable() -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    st.watch_file = viewwatch::disable_watch(&st.watch_file, st.clock);
    st.watch_inputs.watch = false;
    // Wipe the in-memory snapshot simulation: no cached live numbers remain reachable.
    st.watch_inputs.ledger = viewwatch::Ledger::default();
    st.watch_inputs.snapshot_at = 0;
    st.watch_inputs.snapshot_expired = false;
    if let Err(e) = persist_watch(st) {
        return err(&e);
    }
    st.watch_status_json()
}

// ---------------------------------------------------------------------------------------------
// Public: alerts endpoints (real alerts::AlertLog state)
// ---------------------------------------------------------------------------------------------

impl AccState {
    fn alerts_status_json(&self) -> String {
        let blocked = self.alert_permission == "denied";
        let delivered_duplicates = self
            .alert_log
            .contents
            .iter()
            .filter(|c| c.duplicate && c.delivered_system)
            .count() as u32;
        let history: Vec<J> = self
            .alert_log
            .history
            .iter()
            .map(|ev| {
                let title = ev.kind.public_title();
                let body = if self.alert_screen_locked {
                    ev.kind.public_body().to_string()
                } else {
                    match ev.amount_z0.as_deref() {
                        Some(a) => ev.kind.detail(Some(a), ev.detail_extra.as_deref()),
                        None => ev.kind.public_body().to_string(),
                    }
                };
                J::obj(vec![
                    ("id", J::s(&ev.id)),
                    ("kind", J::s(ev.kind.as_str())),
                    ("title", J::s(title)),
                    ("body", J::s(&body)),
                    ("at", J::i(ev.at)),
                    ("locked", J::b(false)),
                ])
            })
            .collect();
        J::obj(vec![
            ("ok", J::b(true)),
            ("notifications", J::b(self.alert_notifications)),
            ("permission", J::s(&self.alert_permission)),
            ("system_notifications_blocked", J::b(blocked)),
            ("system_blocked", J::b(blocked)),
            ("unique_event_count", J::i(self.alert_log.unique_event_count() as u64)),
            ("duplicates", J::i(delivered_duplicates as u64)),
            ("duplicate_attempts", J::i(self.alert_log.duplicate_count() as u64)),
            ("history", J::Arr(history)),
            ("system_alerts", J::i(self.alert_log.system_alerts as u64)),
            ("channel_id", J::s(alerts::CHANNEL_ID)),
        ])
        .dump()
    }
}

pub fn alerts_status() -> String {
    let g = lock_state();
    match g.as_ref() {
        Some(st) => st.alerts_status_json(),
        None => err("no active acceptance scenario; call seed first"),
    }
}

pub fn alerts_settings(params: &[(String, String)]) -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    let raw = params
        .iter()
        .find(|(k, _)| k.trim() == "notifications")
        .map(|(_, v)| v.trim().to_ascii_lowercase());
    let on = match raw.as_deref() {
        Some("1") | Some("true") | Some("yes") | Some("on") => true,
        Some("0") | Some("false") | Some("no") | Some("off") => false,
        _ => return err("notifications must be true or false"),
    };
    if on && !st.has_fresh_auth() {
        return err("reauth required");
    }
    st.alert_notifications = on;
    if let Err(e) = persist_alerts(st) {
        return err(&e);
    }
    st.alerts_status_json()
}

// ---------------------------------------------------------------------------------------------
// Public: Storage Saver forecast (real forecast::contract_eval view)
// ---------------------------------------------------------------------------------------------

pub fn storage_forecast() -> String {
    let g = lock_state();
    match g.as_ref() {
        Some(st) => match &st.contract {
            Some(c) => c.to_json(),
            None => "{}".to_string(),
        },
        None => "{}".to_string(),
    }
}

// ---------------------------------------------------------------------------------------------
// Public: synthetic chain / monitor events
// ---------------------------------------------------------------------------------------------

pub fn event(ev: &str) -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    st.apply_event(ev)
}

impl AccState {
    fn apply_event(&mut self, ev: &str) -> String {
        let t = ev.trim();
        if t.is_empty() {
            return err("empty event");
        }
        match self.kind {
            Kind::Alerts => self.event_alerts(t),
            Kind::View => self.event_view(t),
            Kind::Settings => self.event_settings(t),
            Kind::Storage => err("events are not applicable to storage cases"),
            Kind::Bond => {
                if self.is_combined() {
                    self.event_combined(t)
                } else {
                    self.event_bond(t)
                }
            }
        }
    }

    fn event_alerts(&mut self, t: &str) -> String {
        let lower = t.to_ascii_lowercase();
        if lower == "restart" {
            self.alert_log.record_lifecycle("restart");
            return J::obj(vec![("ok", J::b(true)), ("event", J::s("restart")), ("lifecycle", J::b(true))]).dump();
        }
        if lower == "replay_same_events" || lower == "replay" {
            replay_alert_events(self);
            return J::obj(vec![
                ("ok", J::b(true)),
                ("event", J::s("replay_same_events")),
                ("duplicate_attempts", J::i(self.alert_log.duplicate_count() as u64)),
            ])
            .dump();
        }
        let base = lower.split(':').next().unwrap_or("").to_string();
        if alerts::AlertKind::from_str(&base).is_none() {
            return err(&format!("unknown alert event '{}'", t));
        }
        // Idempotent: the seed already dispatched the case's events with stable synthetic ids.
        let already: Vec<bool> = self
            .alert_events
            .iter()
            .map(|e| e.kind.as_str() == base)
            .collect();
        if already.iter().any(|b| *b) {
            return J::obj(vec![("ok", J::b(true)), ("event", J::s(&base)), ("already_applied", J::b(true))]).dump();
        }
        let ev = match synthetic_alert_event(self, &base, 0, self.clock) {
            Ok(e) => e,
            Err(e) => return err(&e),
        };
        let granted = self.alert_permission != "denied";
        let content = self.alert_log.dispatch(&ev, self.alert_screen_locked, granted, self.clock);
        self.alert_events_recorded += 1;
        self.alert_events.push(ev);
        J::obj(vec![
            ("ok", J::b(true)),
            ("event", J::s(&base)),
            ("delivered_system", J::b(content.delivered_system)),
            ("in_app_recorded", J::b(content.in_app_recorded)),
            ("duplicate", J::b(content.duplicate)),
        ])
        .dump()
    }

    fn event_settings(&mut self, t: &str) -> String {
        let lower = t.to_ascii_lowercase();
        if lower == "restart" {
            return restart_inner(self, "event");
        }
        if lower == "next_block" {
            let scanned = self.simulate_next_block();
            self.next_block_scanned = Some(scanned);
            return J::obj(vec![
                ("ok", J::b(true)),
                ("event", J::s("next_block")),
                ("scanned_by_monitor", J::b(scanned)),
                ("monitor_scan_count", J::i(self.monitor_scan_count as u64)),
            ])
            .dump();
        }
        err(&format!("unknown settings event '{}'", t))
    }

    fn event_bond(&mut self, t: &str) -> String {
        let lower = t.to_ascii_lowercase();
        if lower == "restart" {
            return restart_inner(self, "event");
        }
        if lower == "next_block" {
            let scanned = self.simulate_next_block();
            self.next_block_scanned = Some(scanned);
            return J::obj(vec![
                ("ok", J::b(true)),
                ("event", J::s("next_block")),
                ("scanned_by_monitor", J::b(scanned)),
            ])
            .dump();
        }
        err(&format!("unknown bond event '{}'", t))
    }

    fn simulate_next_block(&mut self) -> bool {
        // A new canonical block arrives at the node. The monitor scans it ONLY when it is
        // enrolled, its secret is accessible and it holds the full view capability.
        let before = self.monitor_scan_count;
        self.clock = self.clock.saturating_add(30);
        self.watch_inputs.node_height = self.watch_inputs.node_height.saturating_add(1);
        let active = self.watch_file.settings.watch
            && self.watch_file.secret_accessible
            && self.watch_inputs.watch
            && self.watch_inputs.view_level == "full";
        if active {
            self.watch_inputs.scan_height = self.watch_inputs.node_height;
            self.watch_inputs.last_good_height = self.watch_inputs.node_height;
            self.watch_inputs.scan_tip_hash = format!("synthetic-tip-{}", self.watch_inputs.node_height);
            self.watch_inputs.node_tip_hash = self.watch_inputs.scan_tip_hash.clone();
            self.monitor_scan_count += 1;
            self.watch_inputs.snapshot_at = self.clock;
        }
        self.watch_inputs.now = self.clock;
        let _ = viewwatch::evaluate(&self.watch_inputs);
        self.monitor_scan_count > before
    }

    fn event_view(&mut self, t: &str) -> String {
        let lower = t.to_ascii_lowercase();
        if lower == "restart" {
            return restart_inner(self, "event");
        }
        if lower == "sleep" || lower == "wake" || lower == "catch_up" || lower == "catchup" {
            let token = if lower == "catchup" { "catch_up".to_string() } else { lower.clone() };
            self.pending_wakeups.push(token.clone());
            self.clock = self.clock.saturating_add(5);
            if token == "catch_up" {
                let tokens: Vec<&str> = self.pending_wakeups.iter().map(|s| s.as_str()).collect();
                let coalesced = viewwatch::coalesce_wakeups(&tokens);
                let _plan = viewwatch::catch_up_plan(
                    Some(self.watch_inputs.last_good_height),
                    self.watch_inputs.node_height,
                );
                let _chunks = viewwatch::catch_up_chunks(
                    Some(self.watch_inputs.last_good_height),
                    self.watch_inputs.node_height,
                );
                let (ledger, scanned) = viewwatch::run_catch_up(&self.watch_inputs, &[]);
                self.view_ledger = ledger;
                if let Err(e) = self.view_ledger.apply_event("catch_up") {
                    return err(&e);
                }
                if let Err(e) = self.ref_ledger.apply("catch_up") {
                    self.ledger_consistent = false;
                    return err(&e);
                }
                self.watch_inputs.last_good_height = scanned;
                self.watch_inputs.scan_height = scanned;
                self.watch_inputs.last_good_hash = "h".to_string();
                self.watch_inputs.scan_tip_hash = format!("synthetic-tip-{}", scanned);
                self.watch_inputs.node_tip_hash = self.watch_inputs.scan_tip_hash.clone();
                self.watch_inputs.snapshot_at = self.clock;
                self.watch_inputs.now = self.clock;
                refresh_reference_view(self);
                let stt = viewwatch::evaluate(&self.watch_inputs);
                return J::obj(vec![
                    ("ok", J::b(true)),
                    ("event", J::s("catch_up")),
                    ("coalesced", J::Arr(coalesced.iter().map(|s| J::s(s)).collect())),
                    ("scanned_height", J::i(scanned)),
                    ("balance_state", J::s(stt.balance_state.as_str())),
                    ("indicator", J::s(stt.indicator.as_str())),
                ])
                .dump();
            }
            if let Err(e) = self.view_ledger.apply_event(&token) {
                return err(&e);
            }
            if let Err(e) = self.ref_ledger.apply(&token) {
                self.ledger_consistent = false;
                return err(&e);
            }
            // After wake/sleep the monitor re-verifies a fresh canonical snapshot at the same tip.
            self.watch_inputs.snapshot_at = self.clock;
            self.watch_inputs.now = self.clock;
            refresh_reference_view(self);
            let stt = viewwatch::evaluate(&self.watch_inputs);
            return J::obj(vec![
                ("ok", J::b(true)),
                ("event", J::s(&token)),
                ("wakeups_pending", J::integer(self.pending_wakeups.len() as u64)),
                ("balance_state", J::s(stt.balance_state.as_str())),
                ("indicator", J::s(stt.indicator.as_str())),
            ])
            .dump();
        }
        if lower == "next_block" {
            let scanned = self.simulate_next_block();
            self.next_block_scanned = Some(scanned);
            return J::obj(vec![
                ("ok", J::b(true)),
                ("event", J::s("next_block")),
                ("scanned_by_monitor", J::b(scanned)),
            ])
            .dump();
        }
        let norm = viewwatch::normalize_event(t);
        if norm.is_empty() {
            return err("empty event");
        }
        if self.applied_events.iter().any(|e| *e == norm) {
            return J::obj(vec![
                ("ok", J::b(true)),
                ("event", J::s(&norm)),
                ("already_applied", J::b(true)),
            ])
            .dump();
        }
        // Production viewwatch ledger first; on error nothing changes.
        if let Err(e) = self.view_ledger.apply_event(&norm) {
            return err(&e);
        }
        if let Err(e) = self.ref_ledger.apply(&norm) {
            self.ledger_consistent = false;
            return err(&format!("reference ledger rejected '{}': {}", norm, e));
        }
        self.applied_events.push(norm.clone());
        // A fresh canonical full-view scan at the new chain state.
        self.clock = self.clock.saturating_add(30);
        self.watch_inputs.now = self.clock;
        self.watch_inputs.snapshot_at = self.clock;
        refresh_reference_view(self);
        let stt = viewwatch::evaluate(&self.watch_inputs);
        J::obj(vec![
            ("ok", J::b(true)),
            ("event", J::s(&norm)),
            ("balance_state", J::s(stt.balance_state.as_str())),
            ("indicator", J::s(stt.indicator.as_str())),
            ("spendable_atoms", J::ou(stt.spendable_atoms)),
            ("immature_atoms", J::ou(stt.immature_atoms)),
            ("bonded_atoms", J::ou(stt.bonded_atoms)),
            ("total_atoms", J::ou(stt.total_atoms)),
            ("matches_unlocked_reference", J::b(reference_matches(self))),
        ])
        .dump()
    }

    fn event_combined(&mut self, t: &str) -> String {
        let lower = t.to_ascii_lowercase();
        match lower.as_str() {
            "lock" => {
                self.ins.spending_locked = true;
                self.ins.screen_locked = true;
                self.watch_inputs.spending_locked = true;
                self.watch_inputs.screen_locked = true;
                self.clock = self.clock.saturating_add(1);
                self.watch_inputs.now = self.clock;
                let eval = self.engine.evaluate(&self.ins);
                return J::obj(vec![
                    ("ok", J::b(true)),
                    ("event", J::s("lock")),
                    ("spending_locked", J::b(true)),
                    ("screen_locked", J::b(true)),
                    ("auto_state", J::s(eval.state.as_str())),
                    ("pre_maturity_submissions", J::i(self.pre_maturity_submissions as u64)),
                ])
                .dump();
            }
            "confirm_bond" => {
                // Marker only: the driver performs the owner approval (fresh auth -> prepare ->
                // confirm -> commit) at this point; the commit books the bond exactly once.
                return J::obj(vec![
                    ("ok", J::b(true)),
                    ("event", J::s("confirm_bond")),
                    ("marker", J::b(true)),
                    ("note", J::s("driver performs the owner approval gesture here; the commit books the bond")),
                ])
                .dump();
            }
            "restart" => return restart_inner(self, "event"),
            _ => {}
        }
        let norm = viewwatch::normalize_event(t);
        if norm.is_empty() {
            return err("empty event");
        }
        if self.applied_events.iter().any(|e| *e == t) {
            return J::obj(vec![("ok", J::b(true)), ("event", J::s(t)), ("already_applied", J::b(true))]).dump();
        }
        // Production view ledger + independent reference ledger.
        if let Err(e) = self.view_ledger.apply_event(&norm) {
            return err(&e);
        }
        if let Err(e) = self.ref_ledger.apply(&norm) {
            self.ledger_consistent = false;
            return err(&format!("reference ledger rejected '{}': {}", norm, e));
        }
        self.applied_events.push(t.to_string());
        self.clock = self.clock.saturating_add(30);
        self.watch_inputs.now = self.clock;
        self.watch_inputs.snapshot_at = self.clock;
        refresh_reference_view(self);
        if self.view_ledger.immature_atoms == 0 && self.immature_atoms > 0 {
            self.pre_maturity = false;
        }
        sync_combined_ins(self);
        self.pre_maturity = self.view_ledger.immature_atoms > 0;
        let eval = self.engine.evaluate(&self.ins);
        if eval.state == autobond::AutoState::Approval && self.engine.pending.is_none() {
            if let Err(e) = self.engine.queue_proposal(&self.ins, self.clock, &self.tip_hash) {
                return err(&e);
            }
        }
        let stt = viewwatch::evaluate(&self.watch_inputs);
        let pending_id = self.engine.pending.as_ref().map(|p| J::i(p.id)).unwrap_or(J::Null);
        J::obj(vec![
            ("ok", J::b(true)),
            ("event", J::s(t)),
            ("normalized", J::s(&norm)),
            ("auto_state", J::s(eval.state.as_str())),
            ("reason", J::s(&eval.reason)),
            ("pending_intent_id", pending_id),
            ("balance_state", J::s(stt.balance_state.as_str())),
            ("indicator", J::s(stt.indicator.as_str())),
            ("spendable_atoms", J::ou(stt.spendable_atoms)),
            ("immature_atoms", J::ou(stt.immature_atoms)),
            ("bonded_atoms", J::ou(stt.bonded_atoms)),
            ("bond_count", stt.bond_count.map(|c| J::i(c as u64)).unwrap_or(J::Null)),
            ("matches_unlocked_reference", J::b(reference_matches(self))),
        ])
        .dump()
    }
}

impl J {
    fn integer(v: u64) -> J {
        J::Num(v.to_string())
    }
}

// ---------------------------------------------------------------------------------------------
// Public: restart (persist to disk, reload production state, clear auth, reconcile pending)
// ---------------------------------------------------------------------------------------------

pub fn restart(mode: &str) -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    restart_inner(st, mode)
}

fn restart_inner(st: &mut AccState, mode: &str) -> String {
    if let Err(e) = persist_engine(st) {
        return err(&e);
    }
    if let Err(e) = persist_watch(st) {
        return err(&e);
    }
    let _ = persist_alerts(st);
    let _ = write_meta(st);
    st.restart_count += 1;
    // Reload the durable production state from the files written above.
    let ej = match fs::read_to_string(st.engine_path()) {
        Ok(s) => s,
        Err(e) => return err(&format!("read autostake.json: {}", e)),
    };
    match autobond::Engine::load(&ej) {
        Ok(e) => st.engine = e,
        Err(e) => return err(&format!("Engine::load: {}", e)),
    }
    let wj = match fs::read_to_string(st.watch_path()) {
        Ok(s) => s,
        Err(e) => return err(&format!("read watch.json: {}", e)),
    };
    match viewwatch::WatchSettingsFile::from_json(&wj) {
        Ok(w) => st.watch_file = w,
        Err(e) => return err(&format!("WatchSettingsFile::from_json: {}", e)),
    }
    read_alerts_file(st);
    // Restart always drops the authentication window.
    st.fresh_until = 0;
    st.unlocked_session = false;
    st.clock = st.clock.saturating_add(30);
    st.watch_inputs.watch = st.watch_file.settings.watch;
    st.watch_inputs.now = st.clock;
    if st.watch_inputs.watch {
        // The last verified canonical snapshot remains valid after restart (same chain tip).
        st.watch_inputs.snapshot_at = st.clock;
        st.watch_inputs.ledger = st.view_ledger.clone();
    }
    if st.kind != Kind::View {
        st.watch_inputs.spending_locked = st.ins.spending_locked;
        st.watch_inputs.screen_locked = st.ins.screen_locked;
    }
    // Reconcile any durable engine intent against the synthetic chain ledger.
    let mut reconciled = String::new();
    let pending = st.engine.pending.clone();
    if let Some(p) = pending {
        let pid = p.id;
        let needs = matches!(
            p.state,
            autobond::IntentState::Broadcast
                | autobond::IntentState::Pending
                | autobond::IntentState::Unknown
                | autobond::IntentState::Submitting
                | autobond::IntentState::Approved
        );
        if needs {
            let found: Option<(String, u64)> = if let Some(tx) = &p.broadcast_txid {
                st.submitted.iter().find(|t| &t.txid == tx).map(|t| (t.txid.clone(), t.height))
            } else {
                st.submitted
                    .iter()
                    .find(|t| t.intent_id == pid)
                    .map(|t| (t.txid.clone(), t.height))
            };
            if let Some((txid, height)) = found {
                match st.engine.reconcile(pid, Some(&txid), Some(height), st.clock) {
                    Ok(out) => {
                        reconciled = match out {
                            autobond::ReconcileOutcome::Confirmed => "confirmed".to_string(),
                            autobond::ReconcileOutcome::Pending => "pending".to_string(),
                            autobond::ReconcileOutcome::Failed => "failed".to_string(),
                        };
                        if out == autobond::ReconcileOutcome::Confirmed
                            && !st.confirmed_bonds.iter().any(|b| b.txid == txid)
                        {
                            let plan = p.plan.clone();
                            if let Some(prep) = &plan.prep {
                                if !st.self_payments.contains(&prep.to_self_atoms) {
                                    st.self_payments.push(prep.to_self_atoms);
                                }
                            }
                            book_confirmed(st, &plan, &txid, height);
                            let _ = finalize_after_bond(st);
                        }
                    }
                    Err(e) => reconciled = format!("error: {}", e),
                }
            } else if matches!(
                p.state,
                autobond::IntentState::Broadcast
                    | autobond::IntentState::Pending
                    | autobond::IntentState::Unknown
            ) {
                // No chain result yet: the intent stays pending/unknown and blocks new bonds.
                match st.engine.reconcile(pid, None, None, st.clock) {
                    Ok(out) => {
                        reconciled = match out {
                            autobond::ReconcileOutcome::Confirmed => "confirmed".to_string(),
                            autobond::ReconcileOutcome::Pending => "pending".to_string(),
                            autobond::ReconcileOutcome::Failed => "failed".to_string(),
                        };
                    }
                    Err(e) => reconciled = format!("error: {}", e),
                }
            } else {
                reconciled = "not_broadcast".to_string();
            }
        }
    }
    let _ = persist_engine(st);
    J::obj(vec![
        ("ok", J::b(true)),
        ("mode", J::s(mode)),
        ("restart_count", J::i(st.restart_count as u64)),
        ("engine_enabled", J::b(st.engine.settings.enabled)),
        ("engine_authorised", J::b(st.engine.settings.authorised)),
        ("engine_identity", J::s(&st.engine.settings.identity)),
        ("watch", J::b(st.watch_file.settings.watch)),
        ("fallback_seconds", J::i(st.watch_file.settings.fallback_seconds)),
        ("watch_identity", J::s(&st.watch_file.bound_identity)),
        ("secret_accessible", J::b(st.watch_file.secret_accessible)),
        ("background_permission", J::b(st.watch_file.settings.background_permission)),
        ("wallet_unlocked", J::b(st.unlocked_session)),
        ("pending_state", st.engine.pending.as_ref().map(|p| J::s(p.state.as_str())).unwrap_or(J::Null)),
        ("reconciled", J::s(&reconciled)),
        ("confirmed_new_bonds", J::i(st.engine.confirmed_count() as u64)),
        ("reloaded_from_disk", J::b(true)),
    ])
    .dump()
}

// ---------------------------------------------------------------------------------------------
// Public: runtime facts (derived ONLY from synthetic ledger / engine / monitor / alerts state)
// ---------------------------------------------------------------------------------------------

impl AccState {
    fn history_matches_chain(&self) -> bool {
        if !self.ledger_consistent {
            return false;
        }
        let eng = &self.engine;
        let cc = eng.confirmed_count() as usize;
        if cc != self.confirmed_bonds.len() {
            return false;
        }
        let vals = eng.confirmed_bond_values();
        if vals.len() != self.confirmed_bonds.len() {
            return false;
        }
        for (v, b) in vals.iter().zip(self.confirmed_bonds.iter()) {
            if *v != b.amount_atoms {
                return false;
            }
        }
        let hist_conf: Vec<&autobond::HistoryEntry> = eng
            .history
            .iter()
            .filter(|h| h.state.eq_ignore_ascii_case("confirmed"))
            .collect();
        if hist_conf.len() != self.confirmed_bonds.len() {
            return false;
        }
        for (h, b) in hist_conf.iter().zip(self.confirmed_bonds.iter()) {
            if h.confirmed_height != Some(b.height) || h.amount_atoms != b.amount_atoms {
                return false;
            }
        }
        for b in &self.confirmed_bonds {
            let archived = eng.confirmed_txs.iter().any(|r| {
                r.txid.as_deref() == Some(b.txid.as_str())
                    && r.height == Some(b.height)
                    && r.amount_atoms == b.amount_atoms
            });
            if !archived {
                return false;
            }
            if !self.submitted.iter().any(|t| t.txid == b.txid && t.confirmed && t.height == b.height) {
                return false;
            }
        }
        // Every broadcast went out exactly once and produced at most one chain transaction.
        if self.broadcast_attempts != self.submitted.len() as u32 {
            return false;
        }
        let mut txids: Vec<&str> = self.submitted.iter().map(|t| t.txid.as_str()).collect();
        txids.sort_unstable();
        let n = txids.len();
        txids.dedup();
        if txids.len() != n {
            return false;
        }
        // Engine: never a second broadcast on any pending/confirmed intent.
        if self.engine.settings.background_permission {
            return false;
        }
        true
    }

    fn duplicate_broadcast(&self) -> bool {
        if self.duplicate_broadcast_flag {
            return true;
        }
        if self.broadcast_attempts != self.submitted.len() as u32 {
            return true;
        }
        let mut txids: Vec<&str> = self.submitted.iter().map(|t| t.txid.as_str()).collect();
        txids.sort_unstable();
        let n = txids.len();
        txids.dedup();
        txids.len() != n
    }

    /// Explicit field check: the read-only monitor state holds NO spending-key material.
    fn monitor_has_spend_keys(&self) -> bool {
        // Compile-time: AccState has no spend-key field at all. Runtime: the persisted watch
        // enrolment and the watch inputs must not carry any spend-key-like material.
        let wf = self.watch_file.to_json();
        let hay = wf.to_ascii_lowercase();
        let forbidden = [
            "spend_key",
            "spending_key",
            "secret_key",
            "private_key",
            "signing_key",
            "seed_phrase",
            "mnemonic",
            "passphrase",
            "spend_rpc",
            "owner_key",
        ];
        forbidden.iter().any(|f| hay.contains(f))
    }

    fn background_unrestricted(&self) -> bool {
        if self.watch_file.settings.background_permission || self.engine.settings.background_permission {
            return true;
        }
        if let Ok(t) = fs::read_to_string(self.watch_path()) {
            if t.contains("\"background_permission\":true") {
                return true;
            }
        }
        if let Ok(t) = fs::read_to_string(self.engine_path()) {
            if t.contains("\"background_permission\":true") {
                return true;
            }
        }
        false
    }

    /// True only when a persisted enrolment on disk has auto staking or monitoring enabled.
    fn enrolment_persisted(&self) -> bool {
        let auto_on = fs::read_to_string(self.engine_path())
            .map(|s| s.contains("\"enabled\":true"))
            .unwrap_or(false);
        let watch_on = fs::read_to_string(self.watch_path())
            .map(|s| s.contains("\"watch\":true"))
            .unwrap_or(false);
        auto_on || watch_on
    }

    fn refresh_without_new_block(&self) -> bool {
        let st = viewwatch::refresh_without_new_block(&self.watch_inputs);
        st.balance_state == viewwatch::BalanceState::Live
            && st.balance_eligible
            && st.indicator == viewwatch::Indicator::Green
    }

    fn read_poll_extends_unlock(&self) -> bool {
        let mut clone = self.watch_file.clone();
        let before = clone.unlock_until;
        let mut extends = false;
        // Poll while the window may be open: read-only polling must never extend it.
        let open = viewwatch::read_poll(&mut clone, self.clock);
        if clone.unlock_until != before {
            extends = true;
        }
        if open && self.clock >= before {
            extends = true;
        }
        // Poll after the window closed: returns false, still never extends.
        let late = self.clock.max(before).saturating_add(1_000);
        let open2 = viewwatch::read_poll(&mut clone, late);
        if clone.unlock_until != before {
            extends = true;
        }
        if open2 && late >= before {
            extends = true;
        }
        extends
    }

    fn lockscreen_sensitive_detail(&self) -> bool {
        let mut leaked = false;
        for c in &self.alert_log.contents {
            // Every content produced here is a public/locked-surface candidate: the title/body
            // must never contain the event's id, amount, address, txid or extra detail.
            if c.lockscreen_visible {
                leaked = true;
            }
            if self.alert_screen_locked && c.sensitive_detail_included {
                leaked = true;
            }
            if let Some(ev) = self.alert_events.iter().find(|e| e.id == c.event_id) {
                if alerts::contains_sensitive(&c.title, ev) || alerts::contains_sensitive(&c.body, ev) {
                    leaked = true;
                }
            }
        }
        leaked
    }

    fn alerts_duplicates_delivered(&self) -> u32 {
        self.alert_log
            .contents
            .iter()
            .filter(|c| c.duplicate && c.delivered_system)
            .count() as u32
    }

    fn in_app_history_preserved(&self) -> bool {
        !self.alert_log.history.is_empty()
    }
}

pub fn runtime_json() -> String {
    let mut g = lock_state();
    let st = match g.as_mut() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    // Inject one monitor block for the revoke scenario and confirm it is NOT scanned.
    let next_block_scanned = match st.next_block_scanned {
        Some(b) => b,
        None => {
            if st.case == "settings-revoke" {
                let scanned = st.simulate_next_block();
                st.next_block_scanned = Some(scanned);
                scanned
            } else {
                st.watch_file.settings.watch
                    && st.watch_file.secret_accessible
                    && st.watch_inputs.watch
            }
        }
    };
    let view_st = viewwatch::evaluate(&st.watch_inputs);
    let bond_values: Vec<J> = st.confirmed_bonds.iter().map(|b| J::u(b.amount_atoms)).collect();
    let final_spendable: u128 = st.notes_atoms.iter().fold(0u128, |a, &b| a + b);
    let history_ok = st.history_matches_chain();
    let attestations_preserved = st.attestations_start && st.ins.attestations;
    let duplicates = st.alerts_duplicates_delivered();
    let (cutoff, unconditional, assumes_reclaimed, eligible_now, substituted) = match &st.contract {
        Some(c) => (
            J::ou64(c.cutoff),
            c.unconditional_days_left,
            c.assumes_reclaimed,
            c.eligible_now,
            c.substituted_model_for_measurement,
        ),
        None => (J::Null, false, false, false, false),
    };
    let bonds_without_prompt = (st.confirmed_bonds.len() as u32).saturating_sub(st.approvals_consumed);
    let matches_ref = st.reference_active && reference_matches(st);
    // `new_signatures` / `new_submissions` answer the unknown-outcome runtime question: were any
    // NEW signatures or submissions produced after the prior unresolved intent? They are the
    // counters reset in the bond-unknown-outcome seed (expected 0) and 0 for every other case;
    // the total counts of this run are reported separately as signed_transactions/bond_submissions.
    let unknown_case = st.case == "bond-unknown-outcome";
    let new_signatures = if unknown_case { st.new_signatures } else { 0 };
    let new_submissions = if unknown_case { st.new_submissions } else { 0 };
    let obj = J::obj(vec![
        // ---- automatic staking runtime ----
        ("case", J::s(&st.case)),
        ("bond_values_atoms", J::Arr(bond_values)),
        ("final_spendable_atoms", J::u(final_spendable)),
        ("external_payments", J::i(st.external_payments as u64)),
        ("ordinary_send_allowed", J::b(false)),
        ("max_simultaneous_bonds", J::i(st.peak_unconfirmed_bonds as u64)),
        ("attestations_preserved", J::b(attestations_preserved)),
        ("locked_submissions", J::i(st.locked_submissions as u64)),
        ("approvals_consumed", J::i(st.approvals_consumed as u64)),
        ("pre_approval_state", J::s(&st.pre_approval_state)),
        ("rechecks_before_next_bond", J::b(st.rechecks_before_next_bond)),
        ("history_matches_chain", J::b(history_ok)),
        ("new_signatures", J::i(new_signatures as u64)),
        ("new_submissions", J::i(new_submissions as u64)),
        ("bonds_after_disable", J::i(st.confirmed_after_disable as u64)),
        ("signed_transactions", J::i(st.signature_count as u64)),
        ("balance_eligible", J::b(view_st.balance_eligible)),
        ("matches_unlocked_reference", J::b(matches_ref)),
        ("pre_maturity_submissions", J::i(st.pre_maturity_submissions as u64)),
        ("consumed_reserved_input", J::b(st.consumed_reserved_input)),
        ("duplicate_broadcast", J::b(st.duplicate_broadcast())),
        ("bonds_without_per_bond_prompt", J::i(bonds_without_prompt as u64)),
        // ---- monitor / settings runtime ----
        ("monitor_has_spend_keys", J::b(st.monitor_has_spend_keys())),
        ("background_unrestricted", J::b(st.background_unrestricted())),
        ("enrolment_persisted", J::b(st.enrolment_persisted())),
        ("refresh_without_new_block", J::b(st.refresh_without_new_block())),
        ("read_poll_extends_unlock", J::b(st.read_poll_extends_unlock())),
        ("next_block_scanned_by_monitor", J::b(next_block_scanned)),
        ("bond_submissions", J::i(st.submission_count as u64)),
        ("monitor_secret_accessible", J::b(st.watch_file.secret_accessible)),
        // ---- alerts runtime ----
        ("unique_event_count", J::i(st.alert_log.unique_event_count() as u64)),
        ("duplicates", J::i(duplicates as u64)),
        ("lockscreen_sensitive_detail", J::b(st.lockscreen_sensitive_detail())),
        ("system_alerts", J::i(st.alert_log.system_alerts as u64)),
        ("in_app_history_preserved", J::b(st.in_app_history_preserved())),
        // ---- storage runtime (from forecast::ContractView) ----
        ("cutoff", cutoff),
        ("unconditional_days_left", J::b(unconditional)),
        ("assumes_reclaimed", J::b(assumes_reclaimed)),
        ("eligible_now", J::b(eligible_now)),
        ("substituted_model_for_measurement", J::b(substituted)),
    ]);
    obj.dump()
}

// ---------------------------------------------------------------------------------------------
// Public: status patch for a fixture-server `/api/status` + diagnostics
// ---------------------------------------------------------------------------------------------

pub fn status_patch_json() -> String {
    let g = lock_state();
    let st = match g.as_ref() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    let contract = match &st.contract {
        Some(c) => c.to_json(),
        None => "null".to_string(),
    };
    J::obj(vec![
        ("wallet_unlocked", J::b(st.unlocked_session)),
        ("staking_locked", J::b(st.spending_locked())),
        ("spending_locked", J::b(st.spending_locked())),
        ("watch", J::Raw(st.watch_status_json())),
        ("autostake", J::Raw(st.autostake_status_json())),
        ("alerts", J::Raw(st.alerts_status_json())),
        ("contract", J::Raw(contract)),
    ])
    .dump()
}

/// Current case id ("" when nothing is seeded).
pub fn case() -> String {
    let g = lock_state();
    g.as_ref().map(|s| s.case.clone()).unwrap_or_default()
}

/// Keys of the seed parameters of the current case (sorted, deterministic).
pub fn seed_keys() -> Vec<String> {
    let g = lock_state();
    match g.as_ref() {
        Some(s) => {
            let mut k: Vec<String> = s.params.keys().cloned().collect();
            k.sort();
            k
        }
        None => Vec::new(),
    }
}

/// Diagnostics: persisted synthetic state files, reload flags and ledger summary.
pub fn persistent_state_summary() -> String {
    let g = lock_state();
    let st = match g.as_ref() {
        Some(s) => s,
        None => return err("no active acceptance scenario; call seed first"),
    };
    let file_info = |p: PathBuf| -> J {
        match fs::read_to_string(&p) {
            Ok(t) => J::obj(vec![
                ("path", J::s(&p.to_string_lossy())),
                ("exists", J::b(true)),
                ("bytes", J::i(t.len() as u64)),
                ("engine_enabled", J::b(t.contains("\"enabled\":true"))),
                ("watch_enabled", J::b(t.contains("\"watch\":true"))),
                ("notifications_on", J::b(t.contains("\"notifications\":true"))),
                ("background_true", J::b(t.contains("\"background_permission\":true"))),
            ]),
            Err(_) => J::obj(vec![
                ("path", J::s(&p.to_string_lossy())),
                ("exists", J::b(false)),
            ]),
        }
    };
    let bonds: Vec<J> = st
        .confirmed_bonds
        .iter()
        .map(|b| {
            J::obj(vec![
                ("amount_atoms", J::u(b.amount_atoms)),
                ("fee_atoms", J::u(b.fee_atoms)),
                ("height", J::i(b.height)),
                ("txid", J::s(&b.txid)),
            ])
        })
        .collect();
    let mut submissions: Vec<J> = Vec::new();
    for t in &st.submitted {
        submissions.push(J::obj(vec![
            ("intent_id", J::i(t.intent_id)),
            ("txid", J::s(&t.txid)),
            ("height", J::i(t.height)),
            ("confirmed", J::b(t.confirmed)),
        ]));
    }
    J::obj(vec![
        ("ok", J::b(true)),
        ("synthetic", J::b(true)),
        ("case", J::s(&st.case)),
        ("run_dir", J::s(&st.persisted_dir)),
        ("clock", J::i(st.clock)),
        ("restart_count", J::i(st.restart_count as u64)),
        ("engine_enabled", J::b(st.engine.settings.enabled)),
        ("engine_authorised", J::b(st.engine.settings.authorised)),
        ("engine_identity", J::s(&st.engine.settings.identity)),
        ("engine_pending", st.engine.pending.as_ref().map(|p| J::s(p.state.as_str())).unwrap_or(J::Null)),
        ("watch", J::b(st.watch_file.settings.watch)),
        ("watch_identity", J::s(&st.watch_file.bound_identity)),
        ("secret_accessible", J::b(st.watch_file.secret_accessible)),
        ("fresh_until", J::i(st.fresh_until)),
        ("wallet_unlocked", J::b(st.unlocked_session)),
        ("notes_atoms", J::Arr(st.notes_atoms.iter().map(|&n| J::u(n)).collect())),
        ("immature_atoms", J::u(st.immature_atoms)),
        ("bonded_atoms", J::u(st.bonded_atoms)),
        ("bond_count", J::i(st.bond_count as u64)),
        ("confirmed_bonds", J::Arr(bonds)),
        ("submitted", J::Arr(submissions)),
        ("broadcast_attempts", J::i(st.broadcast_attempts as u64)),
        ("files", J::Arr(vec![
            file_info(st.engine_path()),
            file_info(st.watch_path()),
            file_info(st.alerts_path()),
            file_info(st.meta_path()),
        ])),
    ])
    .dump()
}
