//! v3.2.0 "Live balances while locked" — read-only full-view balance policy and state machine.
//!
//! Pure std, no external crates and no crate-internal imports: this file compiles standalone
//! (`rustc --edition 2021 --test dashboard/src/viewwatch.rs`) and is included by the dashboard
//! backend (`mod viewwatch;`), the Android helper and the synthetic acceptance harness.
//!
//! Security contract:
//! * Watching is an authenticated opt-in (default off). Enabling requires owner authentication;
//!   a cancelled or failed authentication persists nothing.
//! * The monitor is read-only and uses the official FULL view key: exact spendable via the
//!   nullifier scan, immature, incoming/history. Bonds and staking rewards come from a separately
//!   verified read-only source and are never added to spendable. When the scanner reports that
//!   bond cache absent or stale (`bonds_known: false`) the bond-derived figures (and the total,
//!   which includes bonded) are withheld and labelled `unavailable`, never shown as zero; legacy
//!   snapshots without the flag keep them known. An incoming-only view is an upper bound and is
//!   always reported as Unavailable.
//! * Balances are eligible only when the view is Live: watching enabled, full view key readable,
//!   connected, canonical, fresh (within the snapshot age bound) and synced to the node tip.
//!   Stale / Unavailable / Cached statuses never expose fresh numbers.
//! * The eye (visibility of amounts) opens only when Live AND spending is unlocked AND the
//!   screen is unlocked AND the app is in the foreground.
//! * Read-only polling never extends the unlock window. Disabling or an identity mismatch fails
//!   closed and clears access to the stored view-key secret.
//!
//! Amounts are exact integer atoms (1 Z0 = 100_000_000 atoms); no floating point is used.
//! Ledger history counters (deposits, mining rewards, staking rewards) are never added to the
//! total again, and pending change / pending outgoing are kept separate from confirmed funds.

pub const UNIT_ATOMS: u128 = 100_000_000;
/// Default fallback polling interval / unlock window (seconds).
pub const DEFAULT_FALLBACK_SECONDS: u64 = 60;
/// Default freshness bound for a Live snapshot (seconds).
pub const DEFAULT_MAX_SNAPSHOT_AGE_SECS: u64 = 180;
pub const MIN_FALLBACK_SECONDS: u64 = 30;
pub const MAX_FALLBACK_SECONDS: u64 = 600;
/// Catch-up scans advance in bounded chunks so coalesced wakeups never skip a block.
pub const CATCH_UP_CHUNK: u64 = 256;
/// JSON schema versions written by [`WatchSettingsFile::to_json`] and [`WatchStatus::to_json`].
pub const SETTINGS_JSON_VERSION: u32 = 1;
pub const STATUS_JSON_VERSION: u32 = 1;

// ---------------------------------------------------------------------------------------------
// Exact integer atoms (same decimal rules as autobond: 8 fractional digits, no rounding)
// ---------------------------------------------------------------------------------------------

/// Parse a decimal Z0 string into exact integer atoms.
///
/// Accepts `"<digits>"` or `"<digits>.<1..=8 digits>"` after trimming surrounding whitespace.
/// Rejects signs, exponents, separators, empty parts, more than 8 fractional digits and
/// values that overflow `u128`. Never rounds.
pub fn parse_z0_atoms(s: &str) -> Result<u128, String> {
    let t = s.trim();
    if t.is_empty() {
        return Err("empty Z0 amount".into());
    }
    let (int_s, frac_s) = match t.find('.') {
        Some(i) => (&t[..i], Some(&t[i + 1..])),
        None => (t, None),
    };
    if int_s.is_empty() || !int_s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("invalid Z0 amount '{s}'"));
    }
    let mut atoms: u128 = 0;
    for b in int_s.bytes() {
        atoms = atoms
            .checked_mul(10)
            .and_then(|v| v.checked_add((b - b'0') as u128))
            .ok_or_else(|| format!("Z0 amount overflow '{s}'"))?;
    }
    atoms = atoms
        .checked_mul(UNIT_ATOMS)
        .ok_or_else(|| format!("Z0 amount overflow '{s}'"))?;
    if let Some(f) = frac_s {
        if f.is_empty() || f.len() > 8 || !f.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!(
                "invalid Z0 amount '{s}' (fraction must be 1 to 8 decimal digits)"
            ));
        }
        let mut scale: u128 = UNIT_ATOMS;
        let mut frac: u128 = 0;
        for b in f.bytes() {
            scale /= 10;
            frac += (b - b'0') as u128 * scale;
        }
        atoms = atoms
            .checked_add(frac)
            .ok_or_else(|| format!("Z0 amount overflow '{s}'"))?;
    }
    Ok(atoms)
}

/// Format exact integer atoms as a canonical decimal Z0 string: no trailing fractional zeros,
/// no decimal point when the amount is whole. Round-trips through [`parse_z0_atoms`].
pub fn fmt_z0_atoms(atoms: u128) -> String {
    let whole = atoms / UNIT_ATOMS;
    let frac = atoms % UNIT_ATOMS;
    if frac == 0 {
        return whole.to_string();
    }
    let f = format!("{:08}", frac);
    let trimmed = f.trim_end_matches('0');
    format!("{}.{}", whole, trimmed)
}

// ---------------------------------------------------------------------------------------------
// Status enums
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BalanceState {
    Live,
    Stale,
    Unavailable,
    Cached,
}

impl BalanceState {
    pub fn as_str(&self) -> &'static str {
        match self {
            BalanceState::Live => "live",
            BalanceState::Stale => "stale",
            BalanceState::Unavailable => "unavailable",
            BalanceState::Cached => "cached",
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            BalanceState::Live => "Live",
            BalanceState::Stale => "Stale",
            BalanceState::Unavailable => "Unavailable",
            BalanceState::Cached => "Cached",
        }
    }
    pub fn from_str(s: &str) -> Option<BalanceState> {
        match s.trim().to_ascii_lowercase().as_str() {
            "live" => Some(BalanceState::Live),
            "stale" => Some(BalanceState::Stale),
            "unavailable" => Some(BalanceState::Unavailable),
            "cached" => Some(BalanceState::Cached),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indicator {
    Green,
    Yellow,
    Red,
}

impl Indicator {
    pub fn as_str(&self) -> &'static str {
        match self {
            Indicator::Green => "green",
            Indicator::Yellow => "yellow",
            Indicator::Red => "red",
        }
    }
    pub fn text(&self) -> &'static str {
        match self {
            Indicator::Green => "Green — Live",
            Indicator::Yellow => "Yellow — Catching up or cached",
            Indicator::Red => "Red — Failed or disconnected",
        }
    }
    pub fn from_str(s: &str) -> Option<Indicator> {
        match s.trim().to_ascii_lowercase().as_str() {
            "green" => Some(Indicator::Green),
            "yellow" => Some(Indicator::Yellow),
            "red" => Some(Indicator::Red),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct WatchSettings {
    /// Opt-in; default off.
    pub watch: bool,
    /// Automatic staking enabled indicator (never enables locked signing by itself).
    pub auto: bool,
    /// Fallback polling interval in seconds: default 60, adjustable, min 30, max 600.
    pub fallback_seconds: u64,
    /// Optional alerts; default off.
    pub alerts: bool,
    /// Always false in approval mode: no unrestricted background monitoring permission.
    pub background_permission: bool,
}

impl Default for WatchSettings {
    fn default() -> Self {
        WatchSettings {
            watch: false,
            auto: false,
            fallback_seconds: DEFAULT_FALLBACK_SECONDS,
            alerts: false,
            background_permission: false,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Ledger (read-only full-view snapshot state)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Ledger {
    /// Confirmed spendable (unlocked subset), from the full-view-key nullifier scan.
    pub spendable_atoms: u128,
    /// Immature rewards / confirming outputs.
    pub immature_atoms: u128,
    /// Bonds, from a separately verified read-only bond source (never added to spendable).
    pub bonded_atoms: u128,
    pub bond_count: u32,
    /// Pending change: kept SEPARATE from confirmed spendable and from the total.
    pub pending_change_atoms: u128,
    /// Pending outgoing (not yet mined): separate, not spendable.
    pub pending_out_atoms: u128,
    /// History counter (never added to the total again).
    pub deposits_atoms: u128,
    /// History counter (never added to the total again).
    pub mining_rewards_atoms: u128,
    /// Separately verified read-only; the full view key cannot derive claim owners.
    pub staking_rewards_atoms: u128,
    pub mining_rewards_immature_atoms: u128,
    pub staking_rewards_immature_atoms: u128,
    pub note_count: u32,
}

/// Ledger field names with defined provenance (in `fields` vector order).
pub const FIELD_NAMES: [&str; 9] = [
    "spendable",
    "immature",
    "deposits",
    "mining_rewards",
    "bonded",
    "bond_count",
    "staking_rewards",
    "pending_change",
    "pending_out",
];

/// Event kinds returned by [`Ledger::apply_event`]. Kept for the three lifecycle events in the spec.
/// (`Other` is reserved for future normalized events; unknown strings are rejected, never `Other`.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Deposit,
    Debit,
    ImmatureReward,
    MatureReward,
    MatureAll,
    SelfPayment,
    BondConfirmed,
    TipRepeat,
    Rescan,
    Sleep,
    Wake,
    CatchUp,
    Lock,
    Other,
}

impl Ledger {
    /// Total confirmed balance in atoms: spendable + immature + bonded ONLY.
    /// History counters (deposits, mining/staking rewards) are never added again and pending
    /// change / pending outgoing are excluded.
    pub fn total_atoms(&self) -> u128 {
        self.spendable_atoms
            .saturating_add(self.immature_atoms)
            .saturating_add(self.bonded_atoms)
    }

    /// Provenance of a ledger field:
    /// * `"full_view"` — spendable, immature, deposits, mining_rewards (and the full-view
    ///   immature mining-reward subset);
    /// * `"read_only_verified"` — bonded, bond_count, staking_rewards (and the staking-reward
    ///   immature subset);
    /// * `"separate"` — pending_change, pending_out;
    /// * `"unavailable"` — anything else (including `"total"`, which is derived).
    ///
    /// Both the bare name (`"spendable"`) and the struct-style name (`"spendable_atoms"`) are
    /// accepted.
    pub fn source_of(field: &str) -> &'static str {
        match field {
            "spendable" | "spendable_atoms" | "immature" | "immature_atoms" | "deposits"
            | "deposits_atoms" | "mining_rewards" | "mining_rewards_atoms"
            | "mining_rewards_immature" | "mining_rewards_immature_atoms" => "full_view",
            "bonded" | "bonded_atoms" | "bond_count" | "staking_rewards"
            | "staking_rewards_atoms" | "staking_rewards_immature"
            | "staking_rewards_immature_atoms" => "read_only_verified",
            "pending_change" | "pending_change_atoms" | "pending_out" | "pending_out_atoms" => {
                "separate"
            }
            _ => "unavailable",
        }
    }

    /// Exact atom string (decimal digits) for a ledger field, or `None` when the field has no
    /// defined source (`Ledger::source_of(field) == "unavailable"`). `bond_count` is its count.
    pub fn fmt_field(&self, field: &str) -> Option<String> {
        match field {
            "spendable" | "spendable_atoms" => Some(self.spendable_atoms.to_string()),
            "immature" | "immature_atoms" => Some(self.immature_atoms.to_string()),
            "bonded" | "bonded_atoms" => Some(self.bonded_atoms.to_string()),
            "bond_count" => Some(self.bond_count.to_string()),
            "pending_change" | "pending_change_atoms" => Some(self.pending_change_atoms.to_string()),
            "pending_out" | "pending_out_atoms" => Some(self.pending_out_atoms.to_string()),
            "deposits" | "deposits_atoms" => Some(self.deposits_atoms.to_string()),
            "mining_rewards" | "mining_rewards_atoms" => Some(self.mining_rewards_atoms.to_string()),
            "staking_rewards" | "staking_rewards_atoms" => Some(self.staking_rewards_atoms.to_string()),
            "mining_rewards_immature" | "mining_rewards_immature_atoms" => {
                Some(self.mining_rewards_immature_atoms.to_string())
            }
            "staking_rewards_immature" | "staking_rewards_immature_atoms" => {
                Some(self.staking_rewards_immature_atoms.to_string())
            }
            _ => None,
        }
    }

    /// Apply one normalized read-only ledger event. Failed events leave the ledger unchanged.
    ///
    /// Accepted events (amounts are exact decimal Z0 strings):
    /// * `deposit:<z0>` — spendable += amount, deposits += amount (history counter).
    /// * `pre_signed_payment_confirmed:<z0>` — the full view sees the spend via its nullifier:
    ///   spendable -= amount; error when spendable is insufficient.
    /// * `immature_reward:<z0>` / `immature_reward:mining:<z0>` / `immature_reward:staking:<z0>`
    ///   — immature += amount (optionally attributed to the mining/staking split).
    /// * `mature_reward:<z0>` — immature -= amount, spendable += amount; error when immature is
    ///   insufficient.
    /// * `mature_all` — all immature matures into spendable.
    /// * `bond_confirmed:<z0>` — same-wallet bond: spendable -= amount, bonded += amount,
    ///   bond_count += 1; error when spendable is insufficient.
    /// * `prep_self_payment:<z0>` — note restructure only: no external payment, no ledger change,
    ///   no double count.
    /// * `repeat_tip`, `lock`, `rescan`, `sleep`, `wake`, `catch_up` — no ledger change.
    ///
    /// Unknown or malformed events (including unexpected arguments) return `Err`.
    pub fn apply_event(&mut self, ev: &str) -> Result<EventKind, String> {
        let t = ev.trim();
        if t.is_empty() {
            return Err("empty ledger event".into());
        }
        let (name, rest) = match t.find(':') {
            Some(i) => (&t[..i], Some(&t[i + 1..])),
            None => (t, None),
        };
        let amount_arg = |rest: Option<&str>| -> Result<u128, String> {
            match rest {
                Some(a) if !a.trim().is_empty() => {
                    parse_z0_atoms(a).map_err(|e| format!("event '{t}': {e}"))
                }
                _ => Err(format!("event '{t}': missing amount")),
            }
        };
        let no_arg = |rest: Option<&str>| -> Result<(), String> {
            match rest {
                None => Ok(()),
                Some(_) => Err(format!("event '{t}': unexpected argument")),
            }
        };
        match name {
            "deposit" => {
                let a = amount_arg(rest)?;
                self.spendable_atoms = self.spendable_atoms.saturating_add(a);
                self.deposits_atoms = self.deposits_atoms.saturating_add(a);
                self.note_count = self.note_count.saturating_add(1);
                Ok(EventKind::Deposit)
            }
            "pre_signed_payment_confirmed" => {
                let a = amount_arg(rest)?;
                if self.spendable_atoms < a {
                    return Err(format!(
                        "event '{t}': insufficient spendable (have {} atoms, need {} atoms)",
                        self.spendable_atoms, a
                    ));
                }
                self.spendable_atoms -= a;
                self.note_count = self.note_count.saturating_sub(1);
                Ok(EventKind::Debit)
            }
            "immature_reward" => {
                let r = rest.ok_or_else(|| format!("event '{t}': missing amount"))?;
                let (bucket, amt_s) = match r.find(':') {
                    Some(i) => (&r[..i], &r[i + 1..]),
                    None => ("", r),
                };
                let bucket = bucket.trim();
                if !matches!(bucket, "" | "mining" | "staking") {
                    return Err(format!("event '{t}': unknown immature_reward bucket '{bucket}'"));
                }
                let a = parse_z0_atoms(amt_s).map_err(|e| format!("event '{t}': {e}"))?;
                self.immature_atoms = self.immature_atoms.saturating_add(a);
                match bucket {
                    "mining" => {
                        self.mining_rewards_immature_atoms =
                            self.mining_rewards_immature_atoms.saturating_add(a);
                    }
                    "staking" => {
                        self.staking_rewards_immature_atoms =
                            self.staking_rewards_immature_atoms.saturating_add(a);
                    }
                    _ => {}
                }
                self.note_count = self.note_count.saturating_add(1);
                Ok(EventKind::ImmatureReward)
            }
            "mature_reward" => {
                let a = amount_arg(rest)?;
                if self.immature_atoms < a {
                    return Err(format!(
                        "event '{t}': insufficient immature atoms (have {}, need {})",
                        self.immature_atoms, a
                    ));
                }
                self.immature_atoms -= a;
                let mut rem = a;
                let take_m = rem.min(self.mining_rewards_immature_atoms);
                self.mining_rewards_immature_atoms -= take_m;
                rem -= take_m;
                let take_s = rem.min(self.staking_rewards_immature_atoms);
                self.staking_rewards_immature_atoms -= take_s;
                self.spendable_atoms = self.spendable_atoms.saturating_add(a);
                Ok(EventKind::MatureReward)
            }
            "mature_all" => {
                no_arg(rest)?;
                let a = self.immature_atoms;
                self.immature_atoms = 0;
                self.mining_rewards_immature_atoms = 0;
                self.staking_rewards_immature_atoms = 0;
                self.spendable_atoms = self.spendable_atoms.saturating_add(a);
                Ok(EventKind::MatureAll)
            }
            "bond_confirmed" => {
                let a = amount_arg(rest)?;
                if self.spendable_atoms < a {
                    return Err(format!(
                        "event '{t}': insufficient spendable for bond (have {} atoms, need {} atoms)",
                        self.spendable_atoms, a
                    ));
                }
                self.spendable_atoms -= a;
                self.bonded_atoms = self.bonded_atoms.saturating_add(a);
                self.bond_count = self.bond_count.saturating_add(1);
                self.note_count = self.note_count.saturating_sub(1);
                Ok(EventKind::BondConfirmed)
            }
            "prep_self_payment" => {
                let _a = amount_arg(rest)?;
                // Same-wallet restructure: spendable unchanged overall, no external payment.
                Ok(EventKind::SelfPayment)
            }
            "repeat_tip" => {
                no_arg(rest)?;
                Ok(EventKind::TipRepeat)
            }
            "lock" => {
                no_arg(rest)?;
                Ok(EventKind::Lock)
            }
            "rescan" => {
                no_arg(rest)?;
                Ok(EventKind::Rescan)
            }
            "sleep" => {
                no_arg(rest)?;
                Ok(EventKind::Sleep)
            }
            "wake" => {
                no_arg(rest)?;
                Ok(EventKind::Wake)
            }
            "catch_up" => {
                no_arg(rest)?;
                Ok(EventKind::CatchUp)
            }
            _ => Err(format!("unknown ledger event '{t}'")),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Inputs / status
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct WatchInputs {
    pub watch: bool,
    pub spending_locked: bool,
    pub screen_locked: bool,
    pub backgrounded: bool,
    pub node_height: u64,
    pub scan_height: u64,
    pub node_tip_hash: String,
    pub scan_tip_hash: String,
    /// The scan's block id is on the canonical chain.
    pub canonical: bool,
    pub connected: bool,
    /// `"full"` | `"incoming"` | `"unreadable"` (anything else is treated as unsupported).
    pub view_level: String,
    pub last_good_height: u64,
    pub last_good_hash: String,
    /// Unix time of the last successful canonical scan.
    pub snapshot_at: u64,
    pub now: u64,
    /// Freshness bound for Live; 0 means [`DEFAULT_MAX_SNAPSHOT_AGE_SECS`].
    pub max_age_secs: u64,
    pub snapshot_expired: bool,
    pub ledger: Ledger,
    pub lag_reason: String,
    /// Additive v3.2.0 bond provenance: true when the bonded / bond_count / staking_rewards
    /// figures come from a separately verified read-only bond cache. When false (the scanner
    /// reports the cache absent or stale) those figures are withheld (null) and labelled
    /// `unavailable` instead of being shown as zero. Legacy snapshots without the flag default
    /// to true.
    pub bonds_known: bool,
    /// Unix time of the separately verified bond cache (0 = not reported; display provenance).
    pub bond_cache_at: u64,
    /// Node height the bond cache was read at (0 = not reported; display provenance).
    pub bond_cache_height: u64,
}

impl Default for WatchInputs {
    fn default() -> Self {
        WatchInputs {
            watch: false,
            spending_locked: true,
            screen_locked: true,
            backgrounded: false,
            node_height: 0,
            scan_height: 0,
            node_tip_hash: String::new(),
            scan_tip_hash: String::new(),
            canonical: true,
            connected: true,
            view_level: "full".to_string(),
            last_good_height: 0,
            last_good_hash: String::new(),
            snapshot_at: 0,
            now: 0,
            max_age_secs: DEFAULT_MAX_SNAPSHOT_AGE_SECS,
            snapshot_expired: false,
            ledger: Ledger::default(),
            lag_reason: String::new(),
            bonds_known: true,
            bond_cache_at: 0,
            bond_cache_height: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WatchStatus {
    pub balance_state: BalanceState,
    pub indicator: Indicator,
    /// False while spending is locked, the screen is locked, the app is backgrounded,
    /// disconnected/unknown, or the state is not Live.
    pub eye_open: bool,
    pub status_text: String,
    /// True only for Live.
    pub balance_eligible: bool,
    /// True only for the Stale state (fresh numbers withheld, the snapshot is out of date).
    pub stale: bool,
    pub spendable_atoms: Option<u128>,
    pub immature_atoms: Option<u128>,
    pub bonded_atoms: Option<u128>,
    pub total_atoms: Option<u128>,
    pub bond_count: Option<u32>,
    pub pending_change_atoms: Option<u128>,
    pub pending_out_atoms: Option<u128>,
    pub deposits_atoms: Option<u128>,
    pub mining_rewards_atoms: Option<u128>,
    pub staking_rewards_atoms: Option<u128>,
    pub scan_height: Option<u64>,
    pub node_height: Option<u64>,
    pub last_success_at: Option<u64>,
    pub stale_reason: Option<String>,
    /// Field → source label (`full_view`, `read_only_verified`, `separate`, `unavailable`).
    pub fields: Vec<(&'static str, &'static str)>,
    /// Additive bond provenance (see [`WatchInputs::bonds_known`]): raw scanner flag; when false
    /// the bonded / bond_count / staking_rewards figures are withheld and their `fields` source
    /// is `unavailable`.
    pub bonds_known: bool,
    /// Unix time / height of the separately verified bond cache (0 = not reported).
    pub bond_cache_at: u64,
    pub bond_cache_height: u64,
}

/// Provenance of the bond-derived fields for a Live status: `read_only_verified` when the bond
/// cache was verified (`known`), `unavailable` when the scanner reported it absent/stale.
fn bond_field_source(known: bool) -> &'static str {
    if known {
        "read_only_verified"
    } else {
        "unavailable"
    }
}

fn live_fields() -> Vec<(&'static str, &'static str)> {
    live_fields_with_bonds(true)
}

/// Live field provenance with explicit bond provenance: the bonded, bond_count and
/// staking_rewards fields are `read_only_verified` only when the separately verified bond cache
/// is known; otherwise they are `unavailable` and their figures are withheld.
fn live_fields_with_bonds(bonds_known: bool) -> Vec<(&'static str, &'static str)> {
    let b = bond_field_source(bonds_known);
    vec![
        ("spendable", "full_view"),
        ("immature", "full_view"),
        ("deposits", "full_view"),
        ("mining_rewards", "full_view"),
        ("bonded", b),
        ("bond_count", b),
        ("staking_rewards", b),
        ("pending_change", "separate"),
        ("pending_out", "separate"),
    ]
}

fn unavailable_fields() -> Vec<(&'static str, &'static str)> {
    FIELD_NAMES.iter().map(|f| (*f, "unavailable")).collect()
}

/// Whether the eye (amount visibility) may open. True only when spending is unlocked, the
/// screen is unlocked, the app is not backgrounded AND the balance state is Live.
pub fn eye_open_allowed(
    spending_locked: bool,
    screen_locked: bool,
    backgrounded: bool,
    state: BalanceState,
) -> bool {
    !spending_locked && !screen_locked && !backgrounded && state == BalanceState::Live
}

fn blank_status(
    state: BalanceState,
    indicator: Indicator,
    status_text: String,
    ins: &WatchInputs,
) -> WatchStatus {
    WatchStatus {
        balance_state: state,
        indicator,
        eye_open: false,
        status_text,
        balance_eligible: false,
        stale: false,
        spendable_atoms: None,
        immature_atoms: None,
        bonded_atoms: None,
        total_atoms: None,
        bond_count: None,
        pending_change_atoms: None,
        pending_out_atoms: None,
        deposits_atoms: None,
        mining_rewards_atoms: None,
        staking_rewards_atoms: None,
        scan_height: None,
        node_height: None,
        last_success_at: if ins.snapshot_at > 0 {
            Some(ins.snapshot_at)
        } else {
            None
        },
        stale_reason: None,
        fields: unavailable_fields(),
        bonds_known: ins.bonds_known,
        bond_cache_at: ins.bond_cache_at,
        bond_cache_height: ins.bond_cache_height,
    }
}

fn stale_status(
    ins: &WatchInputs,
    indicator: Indicator,
    status_text: String,
    reason: &str,
) -> WatchStatus {
    let mut st = blank_status(BalanceState::Stale, indicator, status_text, ins);
    st.stale = true;
    st.stale_reason = Some(reason.to_string());
    st.scan_height = if ins.scan_height > 0 { Some(ins.scan_height) } else { None };
    st.node_height = if ins.node_height > 0 { Some(ins.node_height) } else { None };
    st
}

fn with_lag_reason(base: String, lag_reason: &str) -> String {
    let r = lag_reason.trim();
    if r.is_empty() {
        base
    } else {
        format!("{base} — {r}")
    }
}

/// Evaluate the visible live-balance status.
///
/// Precedence (first match wins):
/// 1. `!watch` → Cached / Yellow.
/// 2. `view_level == "incoming"` → Unavailable / Red (upper bound only, never exact).
/// 3. `view_level == "unreadable"` → Unavailable / Red.
/// 4. any other `view_level != "full"` → Unavailable / Red.
/// 5. `!connected` → Stale / Red ("Failed or disconnected").
/// 6. `!canonical` → Stale / Yellow (fork or orphaned scan).
/// 7. `snapshot_expired` or the snapshot is older than the freshness bound → Stale / Yellow.
/// 8. `scan_height != node_height` → Stale / Yellow (catching up / ahead).
/// 9. `scan_tip_hash != node_tip_hash` or `scan_height < last_good_height` → Stale / Yellow.
/// 10. Otherwise Live / Green (the only state that exposes numbers and is balance-eligible).
pub fn evaluate(ins: &WatchInputs) -> WatchStatus {
    if !ins.watch {
        let mut st = blank_status(
            BalanceState::Cached,
            Indicator::Yellow,
            "Cached — monitoring disabled".to_string(),
            ins,
        );
        st.stale_reason = Some("monitoring disabled".to_string());
        return st;
    }
    match ins.view_level.as_str() {
        "full" => {}
        "incoming" => {
            let mut st = blank_status(
                BalanceState::Unavailable,
                Indicator::Red,
                "Unavailable — incoming-only view cannot compute exact balances (upper bound only)"
                    .to_string(),
                ins,
            );
            st.stale_reason = Some("incoming-only view".to_string());
            return st;
        }
        "unreadable" => {
            let mut st = blank_status(
                BalanceState::Unavailable,
                Indicator::Red,
                "Unavailable — view data is corrupt or unreadable".to_string(),
                ins,
            );
            st.stale_reason = Some("view data unreadable".to_string());
            return st;
        }
        _ => {
            let mut st = blank_status(
                BalanceState::Unavailable,
                Indicator::Red,
                "Unavailable — full view key is required for exact balances".to_string(),
                ins,
            );
            st.stale_reason = Some("full view key required".to_string());
            return st;
        }
    }
    if !ins.connected {
        return stale_status(
            ins,
            Indicator::Red,
            "Failed or disconnected".to_string(),
            "disconnected",
        );
    }
    if !ins.canonical {
        return stale_status(
            ins,
            Indicator::Yellow,
            "Catching up — scan is on a forked or orphaned block (not on the canonical chain)"
                .to_string(),
            "fork/orphaned scan",
        );
    }
    let max_age = if ins.max_age_secs == 0 {
        DEFAULT_MAX_SNAPSHOT_AGE_SECS
    } else {
        ins.max_age_secs
    };
    let age_expired = ins.now > ins.snapshot_at && ins.now - ins.snapshot_at > max_age;
    if ins.snapshot_expired || age_expired {
        return stale_status(
            ins,
            Indicator::Yellow,
            "Catching up — snapshot expired; waiting for a fresh canonical full-view scan"
                .to_string(),
            "snapshot expired",
        );
    }
    if ins.scan_height != ins.node_height {
        let (text, reason) = if ins.scan_height < ins.node_height {
            let behind = ins.node_height - ins.scan_height;
            (
                format!(
                    "Catching up — scan is {} block{} behind the node (scan at {}, node at {})",
                    behind,
                    if behind == 1 { "" } else { "s" },
                    ins.scan_height,
                    ins.node_height
                ),
                "scan behind node",
            )
        } else {
            (
                format!(
                    "Catching up — scan at {} is ahead of the node at {}",
                    ins.scan_height, ins.node_height
                ),
                "scan ahead of node",
            )
        };
        return stale_status(
            ins,
            Indicator::Yellow,
            with_lag_reason(text, &ins.lag_reason),
            reason,
        );
    }
    if ins.scan_tip_hash != ins.node_tip_hash {
        return stale_status(
            ins,
            Indicator::Yellow,
            format!(
                "Catching up — scan tip hash does not match the node tip at height {}",
                ins.node_height
            ),
            "scan tip hash mismatch",
        );
    }
    if ins.scan_height < ins.last_good_height {
        return stale_status(
            ins,
            Indicator::Yellow,
            format!(
                "Catching up — scan at {} is below the last good height {}",
                ins.scan_height, ins.last_good_height
            ),
            "scan below last good height",
        );
    }
    let l = &ins.ledger;
    let last_success = if ins.snapshot_at > 0 { ins.snapshot_at } else { ins.now };
    // Bond provenance: the bonded / bond_count / staking_rewards figures come from the separately
    // verified bond cache. When the scanner reports that cache absent/stale (`bonds_known:false`)
    // those figures (and the total, which includes bonded) are withheld rather than shown as
    // zero; the full-view figures stay available.
    let bk = ins.bonds_known;
    WatchStatus {
        balance_state: BalanceState::Live,
        indicator: Indicator::Green,
        eye_open: eye_open_allowed(
            ins.spending_locked,
            ins.screen_locked,
            ins.backgrounded,
            BalanceState::Live,
        ),
        status_text: "Live — Green — synced node, fresh canonical full-view scan".to_string(),
        balance_eligible: true,
        stale: false,
        spendable_atoms: Some(l.spendable_atoms),
        immature_atoms: Some(l.immature_atoms),
        bonded_atoms: if bk { Some(l.bonded_atoms) } else { None },
        total_atoms: if bk { Some(l.total_atoms()) } else { None },
        bond_count: if bk { Some(l.bond_count) } else { None },
        pending_change_atoms: Some(l.pending_change_atoms),
        pending_out_atoms: Some(l.pending_out_atoms),
        deposits_atoms: Some(l.deposits_atoms),
        mining_rewards_atoms: Some(l.mining_rewards_atoms),
        staking_rewards_atoms: if bk { Some(l.staking_rewards_atoms) } else { None },
        scan_height: Some(ins.node_height),
        node_height: Some(ins.node_height),
        last_success_at: Some(last_success),
        stale_reason: None,
        fields: live_fields_with_bonds(bk),
        bonds_known: bk,
        bond_cache_at: ins.bond_cache_at,
        bond_cache_height: ins.bond_cache_height,
    }
}

impl WatchStatus {
    /// Honest bond provenance for the current status: `"verified_cache"` when a Live status
    /// exposes bond figures backed by the separately verified bond cache, `"unknown"` when the
    /// scanner reported the cache absent/stale (`bonds_known:false`, figures withheld), and
    /// `"unavailable"` whenever the state is not Live (no figures are exposed at all).
    pub fn bonds_source(&self) -> &'static str {
        if self.balance_state != BalanceState::Live {
            "unavailable"
        } else if self.bonds_known {
            "verified_cache"
        } else {
            "unknown"
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Event normalization and wakeup coalescing
// ---------------------------------------------------------------------------------------------

fn clean_event_name(part: &str) -> String {
    let mut o = String::new();
    let mut last_us = false;
    for c in part.trim().chars() {
        let c2 = if c == '-' || c.is_whitespace() {
            '_'
        } else {
            c.to_ascii_lowercase()
        };
        if c2 == '_' {
            if !last_us && !o.is_empty() {
                o.push('_');
                last_us = true;
            }
        } else {
            o.push(c2);
            last_us = false;
        }
    }
    while o.ends_with('_') {
        o.pop();
    }
    o
}

fn canonical_event_name(name: &str) -> String {
    let n = clean_event_name(name);
    match n.as_str() {
        "presigned_payment_confirmed" | "pre_signed_payment" | "presigned_payment" => {
            "pre_signed_payment_confirmed".to_string()
        }
        "self_payment" | "prep_self_payment" | "prepare_self_payment" | "self_payment_prep" => {
            "prep_self_payment".to_string()
        }
        "tip_repeat" | "repeat_tip" => "repeat_tip".to_string(),
        "mature_all_rewards" | "mature_all" => "mature_all".to_string(),
        "catchup" | "catch_up" => "catch_up".to_string(),
        "wake_up" | "resume" | "wake" => "wake".to_string(),
        "suspend" | "sleep" => "sleep".to_string(),
        "confirm_bond" => "bond_confirmed".to_string(),
        "reward_immature" | "immature_reward" => "immature_reward".to_string(),
        "reward_mature" | "mature_reward" => "mature_reward".to_string(),
        "deposit" => "deposit".to_string(),
        "bond_confirmed" => "bond_confirmed".to_string(),
        _ => n,
    }
}

/// Normalize a read-only ledger event string to its canonical form: trimmed, case-folded,
/// hyphen/space separators folded to `_`, known aliases mapped, and amounts re-formatted in
/// canonical decimal Z0 (`"deposit:25.00000000"` → `"deposit:25"`). Malformed or unknown events
/// are returned in a cleaned but still-invalid form so [`Ledger::apply_event`] rejects them.
pub fn normalize_event(ev: &str) -> String {
    let t = ev.trim();
    if t.is_empty() {
        return String::new();
    }
    let raw: Vec<&str> = t.split(':').map(|p| p.trim()).collect();
    let name = canonical_event_name(raw[0]);
    match name.as_str() {
        "deposit" | "pre_signed_payment_confirmed" | "mature_reward" | "bond_confirmed"
        | "prep_self_payment" => {
            if raw.len() == 2 {
                if let Ok(a) = parse_z0_atoms(raw[1]) {
                    return format!("{}:{}", name, fmt_z0_atoms(a));
                }
            }
        }
        "immature_reward" => {
            if raw.len() == 2 {
                if let Ok(a) = parse_z0_atoms(raw[1]) {
                    return format!("immature_reward:{}", fmt_z0_atoms(a));
                }
            } else if raw.len() == 3 {
                let bucket = clean_event_name(raw[1]);
                if bucket == "mining" || bucket == "staking" {
                    if let Ok(a) = parse_z0_atoms(raw[2]) {
                        return format!("immature_reward:{}:{}", bucket, fmt_z0_atoms(a));
                    }
                }
            }
        }
        _ => {}
    }
    if raw.len() == 1 {
        return name;
    }
    let mut o = name;
    for p in &raw[1..] {
        o.push(':');
        o.push_str(&p.to_ascii_lowercase().replace(' ', ""));
    }
    o
}

fn normalize_wakeup_token(ev: &str) -> String {
    let t = ev.trim();
    if t.is_empty() {
        return String::new();
    }
    match t.split_once(':') {
        Some((name, tail)) => {
            let n = canonical_event_name(name);
            let tail = tail.trim().to_ascii_lowercase();
            if tail.is_empty() {
                n
            } else {
                format!("{}:{}", n, tail)
            }
        }
        None => canonical_event_name(t),
    }
}

/// Coalesce a burst of wakeup/lifecycle triggers into an ordered, deduplicated sequence:
/// empty entries are dropped, names are normalized (`"wake_up"` → `"wake"`, `"catchup"` →
/// `"catch_up"`, …), and ADJACENT duplicates are collapsed. Non-adjacent repeats and triggers
/// with distinct payloads (for example `"catch_up:58301"` followed by `"catch_up:58302"`) are
/// kept in order so no block range is ever skipped.
pub fn coalesce_wakeups(events: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in events {
        let n = normalize_wakeup_token(e);
        if n.is_empty() {
            continue;
        }
        if out.last().map_or(false, |last| *last == n) {
            continue;
        }
        out.push(n);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Canonicality, reorg rollback and catch-up
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Checkpoint {
    pub height: u64,
    pub hash: String,
    pub ledger: Ledger,
}

#[derive(Clone, Debug)]
pub struct Rollback {
    pub rolled_back_to: Option<Checkpoint>,
    pub rolled_back_blocks: u64,
    pub reason: String,
}

/// Verify that the scan described by `ins` is a canonical full-view scan relative to the node
/// tip and the last persisted checkpoint. Fails closed on every inconsistency.
pub fn verify_canonical(ins: &WatchInputs, last: Option<&Checkpoint>) -> Result<(), String> {
    if ins.view_level != "full" {
        return Err("full view key is required for a canonical exact scan".to_string());
    }
    if !ins.connected {
        return Err("node is disconnected".to_string());
    }
    if !ins.canonical {
        return Err("fork/orphaned scan: scanned block is not on the canonical chain".to_string());
    }
    if ins.scan_height > ins.node_height {
        return Err(format!(
            "scan is ahead of the node (scan at {}, node at {})",
            ins.scan_height, ins.node_height
        ));
    }
    if ins.scan_tip_hash != ins.node_tip_hash {
        return Err(format!(
            "scan tip hash does not match the node tip at height {}",
            ins.node_height
        ));
    }
    if let Some(cp) = last {
        if ins.scan_height < cp.height {
            return Err(format!(
                "scan at {} is below the last good checkpoint at {}",
                ins.scan_height, cp.height
            ));
        }
        if ins.scan_height == cp.height && ins.scan_tip_hash != cp.hash {
            return Err(format!(
                "scan tip hash does not match the last good checkpoint at height {}",
                cp.height
            ));
        }
    }
    if ins.last_good_height > 0 {
        if ins.scan_height < ins.last_good_height {
            return Err(format!(
                "scan at {} is below last good height {}",
                ins.scan_height, ins.last_good_height
            ));
        }
        if ins.scan_height == ins.last_good_height
            && !ins.last_good_hash.is_empty()
            && ins.scan_tip_hash != ins.last_good_hash
        {
            return Err(format!(
                "scan tip hash does not match last good hash at height {}",
                ins.last_good_height
            ));
        }
    }
    Ok(())
}

/// Handle a reorganisation: walk back from the highest checkpoint and return the highest one
/// whose hash still matches the node's canonical chain (`canonical_hash_at(height)`). Only a
/// verified match is ever returned — the rollback never descends to an unverified checkpoint and
/// never goes below the last good checkpoint that is still canonical.
///
/// `rolled_back_blocks` counts the blocks above the surviving checkpoint (from the highest
/// checkpoint height); when no checkpoint matches, `rolled_back_to` is `None`, all
/// `rolled_back_blocks = highest checkpoint height` blocks are rolled back and a full rescan
/// from genesis is required. Catch-up afterwards starts at `rolled_back_to.height + 1`, so no
/// block is skipped.
pub fn rollback_on_reorg(
    checkpoints: &[Checkpoint],
    node_height: u64,
    canonical_hash_at: &dyn Fn(u64) -> Option<String>,
) -> Rollback {
    if checkpoints.is_empty() {
        return Rollback {
            rolled_back_to: None,
            rolled_back_blocks: 0,
            reason: "no checkpoints to verify".to_string(),
        };
    }
    let top = checkpoints.iter().map(|c| c.height).max().unwrap_or(0);
    let mut order: Vec<&Checkpoint> = checkpoints.iter().collect();
    // Stable sort: descending height, slice order kept for equal heights.
    order.sort_by(|a, b| b.height.cmp(&a.height));
    for cp in &order {
        if cp.hash.is_empty() || cp.height > node_height {
            continue;
        }
        if let Some(canonical) = canonical_hash_at(cp.height) {
            if canonical == cp.hash {
                let rolled = top.saturating_sub(cp.height);
                let reason = if rolled == 0 {
                    format!(
                        "no rollback needed: checkpoint at height {} is still canonical",
                        cp.height
                    )
                } else {
                    format!(
                        "reorg rolled back {} block(s) to the last good checkpoint at height {}",
                        rolled, cp.height
                    )
                };
                return Rollback {
                    rolled_back_to: Some((*cp).clone()),
                    rolled_back_blocks: rolled,
                    reason,
                };
            }
        }
    }
    Rollback {
        rolled_back_to: None,
        rolled_back_blocks: top,
        reason: "no checkpoint matches the node's canonical chain; full rescan required".to_string(),
    }
}

/// Catch-up plan: every height `last + 1 ..= node_height`, in order, with no gaps. An empty
/// vector means the scan is already at (or ahead of) the node. `None` starts at height 1.
pub fn catch_up_plan(last_checkpoint: Option<u64>, node_height: u64) -> Vec<u64> {
    let start = match last_checkpoint {
        Some(h) => match h.checked_add(1) {
            Some(s) => s,
            None => return Vec::new(),
        },
        None => 1,
    };
    if node_height < start {
        return Vec::new();
    }
    (start..=node_height).collect()
}

/// The same catch-up plan grouped into bounded chunks of at most [`CATCH_UP_CHUNK`] (256)
/// heights, so coalesced wakeups process the backlog without skipping any block.
pub fn catch_up_chunks(last_checkpoint: Option<u64>, node_height: u64) -> Vec<Vec<u64>> {
    let plan = catch_up_plan(last_checkpoint, node_height);
    plan.chunks(CATCH_UP_CHUNK as usize).map(|c| c.to_vec()).collect()
}

/// Replay every event at heights `(last_good_height + 1)..=node_height` in height order (events
/// at the same height in slice order) starting from `ins.ledger`. Events at or below
/// `last_good_height` and above `node_height` are ignored. Each height is applied atomically:
/// if any event at a height is rejected, the ledger rolls back to the state after the previous
/// height and the returned scanned height stays there (fail closed, no partial height).
/// Returns `(ledger, scanned_height)`.
pub fn run_catch_up(ins: &WatchInputs, events_by_height: &[(u64, &str)]) -> (Ledger, u64) {
    let mut ledger = ins.ledger.clone();
    let mut scanned = ins.last_good_height;
    if ins.node_height <= ins.last_good_height {
        return (ledger, scanned);
    }
    for h in (ins.last_good_height + 1)..=ins.node_height {
        let mut next = ledger.clone();
        let mut ok = true;
        for (eh, ev) in events_by_height {
            if *eh != h {
                continue;
            }
            if next.apply_event(ev).is_err() {
                ok = false;
                break;
            }
        }
        if !ok {
            return (ledger, scanned);
        }
        ledger = next;
        scanned = h;
    }
    (ledger, scanned)
}

// ---------------------------------------------------------------------------------------------
// Settings opt-in / revoke
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct WatchSettingsFile {
    pub settings: WatchSettings,
    pub bound_identity: String,
    pub enrolled_at: u64,
    pub secret_accessible: bool,
    pub unlock_until: u64,
}

impl Default for WatchSettingsFile {
    fn default() -> Self {
        WatchSettingsFile {
            settings: WatchSettings::default(),
            bound_identity: String::new(),
            enrolled_at: 0,
            secret_accessible: false,
            unlock_until: 0,
        }
    }
}

fn normalize_fallback(v: u64) -> u64 {
    if v == 0 {
        DEFAULT_FALLBACK_SECONDS
    } else {
        v.clamp(MIN_FALLBACK_SECONDS, MAX_FALLBACK_SECONDS)
    }
}

fn fail_closed_settings(mut f: WatchSettingsFile) -> WatchSettingsFile {
    f.settings.watch = false;
    f.settings.alerts = false;
    f.settings.background_permission = false;
    f.secret_accessible = false;
    f.unlock_until = 0;
    f
}

/// Enable live-balance monitoring. Requires owner authentication: when `owner_auth_ok` is
/// false the current settings are returned unchanged and `persisted` is false (nothing saved).
///
/// On success: `watch = true`, the fallback interval is clamped to 30..=600 seconds (0 means the
/// default 60), the view-key secret becomes accessible, the unlock window is
/// `now + fallback_seconds`, the enrolment is bound to `identity` (a missing identity is refused
/// fail-closed) and `background_permission` stays false. `auto`, `alerts` and `enrolled_at` /
/// `bound_identity` semantics: `auto` and `alerts` are preserved from `cur`, `enrolled_at` is
/// set to `now`.
pub fn enable_watch(
    cur: &WatchSettingsFile,
    owner_auth_ok: bool,
    fallback_seconds: u64,
    identity: &str,
    now: u64,
) -> (WatchSettingsFile, bool) {
    if !owner_auth_ok {
        return (cur.clone(), false);
    }
    let id = identity.trim();
    if id.is_empty() {
        return (cur.clone(), false);
    }
    let fallback = normalize_fallback(fallback_seconds);
    let mut f = cur.clone();
    f.settings.watch = true;
    f.settings.fallback_seconds = fallback;
    f.settings.background_permission = false;
    f.bound_identity = id.to_string();
    f.enrolled_at = now;
    f.secret_accessible = true;
    f.unlock_until = now.saturating_add(fallback);
    (f, true)
}

/// Revoke live-balance monitoring: `watch = false`, `alerts = false`,
/// `secret_accessible = false` and the bound identity is cleared so a later enrolment can bind
/// the current wallet again (review fix: keeping a stale `bound_identity` made re-enrolment
/// after a wallet change impossible — `enable` refused for ever and "disable first" was a
/// no-op). `unlock_until`, `auto` and the fallback interval are left unchanged. Re-enabling
/// still requires fresh owner authentication. The monitor must not scan the next block.
pub fn disable_watch(cur: &WatchSettingsFile, _now: u64) -> WatchSettingsFile {
    let mut f = cur.clone();
    f.settings.watch = false;
    f.settings.alerts = false;
    f.settings.background_permission = false;
    f.secret_accessible = false;
    f.bound_identity = String::new();
    f
}

/// Bind (or re-check) the wallet identity this enrolment belongs to. A missing identity, or an
/// identity that does not match the already-bound one, fails closed: `watch = false`,
/// `alerts = false`, `secret_accessible = false` and the unlock window is closed. Matching (or
/// binding an unbound file) leaves the enrolment intact.
pub fn bind_identity(cur: &WatchSettingsFile, identity: &str) -> WatchSettingsFile {
    let id = identity.trim();
    let mut f = cur.clone();
    f.settings.background_permission = false;
    if id.is_empty() {
        return fail_closed_settings(f);
    }
    if f.bound_identity.trim().is_empty() {
        f.bound_identity = id.to_string();
        return f;
    }
    if f.bound_identity.trim() != id {
        return fail_closed_settings(f);
    }
    f
}

/// Read-only poll gate. Returns whether the unlock window is open (`now < unlock_until`).
/// Read-only polling NEVER extends `unlock_until`; once the window has closed the stored
/// view-key secret is marked inaccessible until the owner authenticates again.
pub fn read_poll(cur: &mut WatchSettingsFile, now: u64) -> bool {
    let open = now < cur.unlock_until;
    if !open {
        cur.secret_accessible = false;
    }
    open
}

/// A fresh canonical full-view scan at the SAME node tip (no new block required) is evaluated
/// with the normal rules; when the inputs describe a fresh, canonical, connected, synced scan
/// the result is Live / Green. This helper never fabricates freshness: callers pass the
/// refreshed snapshot inputs.
pub fn refresh_without_new_block(ins: &WatchInputs) -> WatchStatus {
    evaluate(ins)
}

// ---------------------------------------------------------------------------------------------
// Minimal JSON writer (own enum) for status / persistence
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum JW {
    Null,
    Bool(bool),
    U(u128),
    Str(String),
    Arr(Vec<JW>),
    Obj(Vec<(&'static str, JW)>),
}

fn json_esc(s: &str) -> String {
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

impl JW {
    fn opt_u128(v: Option<u128>) -> JW {
        v.map(JW::U).unwrap_or(JW::Null)
    }
    fn opt_u64(v: Option<u64>) -> JW {
        v.map(|x| JW::U(x as u128)).unwrap_or(JW::Null)
    }
    fn opt_u32(v: Option<u32>) -> JW {
        v.map(|x| JW::U(x as u128)).unwrap_or(JW::Null)
    }
    fn opt_str(v: &Option<String>) -> JW {
        v.as_ref().map(|s| JW::Str(s.clone())).unwrap_or(JW::Null)
    }
    pub fn to_json(&self) -> String {
        let mut o = String::new();
        self.write(&mut o);
        o
    }
    fn write(&self, o: &mut String) {
        match self {
            JW::Null => o.push_str("null"),
            JW::Bool(b) => o.push_str(if *b { "true" } else { "false" }),
            JW::U(n) => o.push_str(&n.to_string()),
            JW::Str(s) => {
                o.push('"');
                o.push_str(&json_esc(s));
                o.push('"');
            }
            JW::Arr(a) => {
                o.push('[');
                for (i, x) in a.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    x.write(o);
                }
                o.push(']');
            }
            JW::Obj(v) => {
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

/// Parsed JSON value (numbers keep their exact literal text so integers never pass through
/// floating point).
#[derive(Clone, Debug, PartialEq)]
pub enum JV {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<JV>),
    Obj(Vec<(String, JV)>),
}

impl WatchSettings {
    fn to_jw(&self) -> JW {
        JW::Obj(vec![
            ("watch", JW::Bool(self.watch)),
            ("auto", JW::Bool(self.auto)),
            ("fallback_seconds", JW::U(self.fallback_seconds as u128)),
            ("alerts", JW::Bool(self.alerts)),
            ("background_permission", JW::Bool(false)),
        ])
    }
}

impl WatchSettingsFile {
    /// Persisted JSON (exact integers; `background_permission` is always written false).
    pub fn to_json(&self) -> String {
        let obj = JW::Obj(vec![
            ("version", JW::U(SETTINGS_JSON_VERSION as u128)),
            ("settings", self.settings.to_jw()),
            ("bound_identity", JW::Str(self.bound_identity.clone())),
            ("enrolled_at", JW::U(self.enrolled_at as u128)),
            ("secret_accessible", JW::Bool(self.secret_accessible)),
            ("unlock_until", JW::U(self.unlock_until as u128)),
        ]);
        obj.to_json()
    }

    /// Parse a persisted settings file. Unknown keys are ignored; malformed JSON, wrong types,
    /// an unsupported version or inconsistent state fail with `Err`. Loaded state is
    /// normalized fail-closed: `background_permission` is forced false, the fallback interval is
    /// clamped, a disabled enrolment never keeps a secret accessible, and an enrolment without a
    /// bound identity (or without watching) is disabled.
    pub fn from_json(s: &str) -> Result<WatchSettingsFile, String> {
        let v = parse_json(s)?;
        let o = as_obj(&v, "WatchSettingsFile")?;
        if let Some(ver) = jget(o, "version") {
            if !matches!(ver, JV::Null) {
                let n = jv_u64(ver, "version")?;
                if n != SETTINGS_JSON_VERSION as u64 {
                    return Err(format!("unsupported settings version {n}"));
                }
            }
        }
        let mut settings = WatchSettings::default();
        match jget(o, "settings") {
            Some(JV::Obj(so)) => {
                if let Some(b) = opt_bool(so, "watch")? {
                    settings.watch = b;
                }
                if let Some(b) = opt_bool(so, "auto")? {
                    settings.auto = b;
                }
                if let Some(n) = opt_u64(so, "fallback_seconds")? {
                    settings.fallback_seconds = normalize_fallback(n);
                }
                if let Some(b) = opt_bool(so, "alerts")? {
                    settings.alerts = b;
                }
                // background_permission is always false in approval mode.
            }
            Some(JV::Null) | None => {}
            Some(_) => return Err("settings must be an object".to_string()),
        }
        let bound_identity = opt_str(o, "bound_identity")?.unwrap_or_default();
        let enrolled_at = opt_u64(o, "enrolled_at")?.unwrap_or(0);
        let secret_accessible = opt_bool(o, "secret_accessible")?.unwrap_or(false);
        let unlock_until = opt_u64(o, "unlock_until")?.unwrap_or(0);
        let mut f = WatchSettingsFile {
            settings,
            bound_identity,
            enrolled_at,
            secret_accessible,
            unlock_until,
        };
        f.settings.background_permission = false;
        if !f.settings.watch {
            f.settings.alerts = false;
            f.secret_accessible = false;
        }
        if f.bound_identity.trim().is_empty() {
            f.settings.watch = false;
            f.settings.alerts = false;
            f.secret_accessible = false;
        }
        Ok(f)
    }
}

impl WatchStatus {
    /// JSON for the dashboard status payload / persistence (atoms are exact JSON integers).
    pub fn to_json(&self) -> String {
        let fields = self
            .fields
            .iter()
            .map(|(f, s)| JW::Arr(vec![JW::Str((*f).to_string()), JW::Str((*s).to_string())]))
            .collect();
        let obj = JW::Obj(vec![
            ("version", JW::U(STATUS_JSON_VERSION as u128)),
            ("balance_state", JW::Str(self.balance_state.as_str().to_string())),
            ("indicator", JW::Str(self.indicator.as_str().to_string())),
            ("eye_open", JW::Bool(self.eye_open)),
            ("status_text", JW::Str(self.status_text.clone())),
            ("balance_eligible", JW::Bool(self.balance_eligible)),
            ("stale", JW::Bool(self.stale)),
            ("spendable_atoms", JW::opt_u128(self.spendable_atoms)),
            ("immature_atoms", JW::opt_u128(self.immature_atoms)),
            ("bonded_atoms", JW::opt_u128(self.bonded_atoms)),
            ("total_atoms", JW::opt_u128(self.total_atoms)),
            ("bond_count", JW::opt_u32(self.bond_count)),
            ("pending_change_atoms", JW::opt_u128(self.pending_change_atoms)),
            ("pending_out_atoms", JW::opt_u128(self.pending_out_atoms)),
            ("deposits_atoms", JW::opt_u128(self.deposits_atoms)),
            ("mining_rewards_atoms", JW::opt_u128(self.mining_rewards_atoms)),
            ("staking_rewards_atoms", JW::opt_u128(self.staking_rewards_atoms)),
            ("scan_height", JW::opt_u64(self.scan_height)),
            ("node_height", JW::opt_u64(self.node_height)),
            ("last_success_at", JW::opt_u64(self.last_success_at)),
            ("stale_reason", JW::opt_str(&self.stale_reason)),
            ("fields", JW::Arr(fields)),
            // Additive bond provenance (optional for older readers; 0/absent is emitted null).
            ("bonds_known", JW::Bool(self.bonds_known)),
            ("bond_cache_at", JW::opt_u64((self.bond_cache_at > 0).then_some(self.bond_cache_at))),
            ("bond_cache_height", JW::opt_u64((self.bond_cache_height > 0).then_some(self.bond_cache_height))),
        ]);
        obj.to_json()
    }

    /// Parse a [`WatchStatus`] previously written by [`WatchStatus::to_json`]. Unknown keys are
    /// ignored; `balance_state`, `indicator` and `status_text` are required and validated.
    /// Missing optional fields default to the safe values for the state (`stale` defaults to
    /// `state == Stale`; `fields` defaults to the live provenance for Live, unavailable
    /// otherwise).
    pub fn from_json(s: &str) -> Result<WatchStatus, String> {
        let v = parse_json(s)?;
        let o = as_obj(&v, "WatchStatus")?;
        let state_s = req_str(o, "balance_state")?;
        let balance_state = BalanceState::from_str(&state_s)
            .ok_or_else(|| format!("unknown balance_state '{state_s}'"))?;
        let ind_s = req_str(o, "indicator")?;
        let indicator =
            Indicator::from_str(&ind_s).ok_or_else(|| format!("unknown indicator '{ind_s}'"))?;
        let status_text = req_str(o, "status_text")?;
        let eye_open = opt_bool(o, "eye_open")?.unwrap_or(false);
        let balance_eligible = opt_bool(o, "balance_eligible")?.unwrap_or(false);
        let stale = opt_bool(o, "stale")?.unwrap_or(balance_state == BalanceState::Stale);
        // Additive bond provenance: a serialized Live status without the flag is a legacy
        // (pre-provenance) Live status and therefore had known bonds; non-Live states never
        // expose bond figures, so false is the safe default there.
        let bonds_known = opt_bool(o, "bonds_known")?.unwrap_or(balance_state == BalanceState::Live);
        let bond_cache_at = opt_u64(o, "bond_cache_at")?.unwrap_or(0);
        let bond_cache_height = opt_u64(o, "bond_cache_height")?.unwrap_or(0);
        let fields = match jget(o, "fields") {
            None | Some(JV::Null) => {
                if balance_state == BalanceState::Live {
                    live_fields_with_bonds(bonds_known)
                } else {
                    unavailable_fields()
                }
            }
            Some(JV::Arr(items)) => {
                let mut out = Vec::with_capacity(items.len());
                for it in items {
                    let pair = match it {
                        JV::Arr(p) if p.len() == 2 => p,
                        _ => return Err("fields entries must be [name, source] pairs".to_string()),
                    };
                    let fname = match &pair[0] {
                        JV::Str(x) => x.as_str(),
                        _ => return Err("fields entry name must be a string".to_string()),
                    };
                    let fsrc = match &pair[1] {
                        JV::Str(x) => x.as_str(),
                        _ => return Err("fields entry source must be a string".to_string()),
                    };
                    let sf = static_field(fname)
                        .ok_or_else(|| format!("unknown provenance field '{fname}'"))?;
                    let ss = static_source(fsrc)
                        .ok_or_else(|| format!("unknown provenance source '{fsrc}'"))?;
                    out.push((sf, ss));
                }
                out
            }
            Some(_) => return Err("fields must be an array".to_string()),
        };
        Ok(WatchStatus {
            balance_state,
            indicator,
            eye_open,
            status_text,
            balance_eligible,
            stale,
            spendable_atoms: opt_u128(o, "spendable_atoms")?,
            immature_atoms: opt_u128(o, "immature_atoms")?,
            bonded_atoms: opt_u128(o, "bonded_atoms")?,
            total_atoms: opt_u128(o, "total_atoms")?,
            bond_count: opt_u32(o, "bond_count")?,
            pending_change_atoms: opt_u128(o, "pending_change_atoms")?,
            pending_out_atoms: opt_u128(o, "pending_out_atoms")?,
            deposits_atoms: opt_u128(o, "deposits_atoms")?,
            mining_rewards_atoms: opt_u128(o, "mining_rewards_atoms")?,
            staking_rewards_atoms: opt_u128(o, "staking_rewards_atoms")?,
            scan_height: opt_u64(o, "scan_height")?,
            node_height: opt_u64(o, "node_height")?,
            last_success_at: opt_u64(o, "last_success_at")?,
            stale_reason: opt_str(o, "stale_reason")?,
            fields,
            bonds_known,
            bond_cache_at,
            bond_cache_height,
        })
    }
}

/// Free-function aliases for callers that prefer not to use the inherent methods.
pub fn settings_file_to_json(f: &WatchSettingsFile) -> String {
    f.to_json()
}
pub fn settings_file_from_json(s: &str) -> Result<WatchSettingsFile, String> {
    WatchSettingsFile::from_json(s)
}
pub fn status_to_json(st: &WatchStatus) -> String {
    st.to_json()
}
pub fn status_from_json(s: &str) -> Result<WatchStatus, String> {
    WatchStatus::from_json(s)
}

fn static_field(name: &str) -> Option<&'static str> {
    FIELD_NAMES.iter().copied().find(|f| *f == name)
}

fn static_source(s: &str) -> Option<&'static str> {
    match s {
        "full_view" => Some("full_view"),
        "read_only_verified" => Some("read_only_verified"),
        "separate" => Some("separate"),
        "unavailable" => Some("unavailable"),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// Minimal JSON parser (own, for load)
// ---------------------------------------------------------------------------------------------

const MAX_JSON_DEPTH: usize = 64;

fn parse_json(s: &str) -> Result<JV, String> {
    let c: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    let v = jp_value(&c, &mut i, 0)?;
    jp_ws(&c, &mut i);
    if i != c.len() {
        return Err(format!("unexpected trailing data at character {}", i));
    }
    Ok(v)
}

fn jp_ws(c: &[char], i: &mut usize) {
    while *i < c.len() && matches!(c[*i], ' ' | '\t' | '\n' | '\r') {
        *i += 1;
    }
}

fn jp_value(c: &[char], i: &mut usize, depth: usize) -> Result<JV, String> {
    if depth > MAX_JSON_DEPTH {
        return Err("JSON nesting too deep".to_string());
    }
    jp_ws(c, i);
    match c.get(*i).copied() {
        Some('{') => jp_object(c, i, depth + 1),
        Some('[') => jp_array(c, i, depth + 1),
        Some('"') => Ok(JV::Str(jp_string(c, i)?)),
        Some('t') => {
            jp_lit(c, i, "true")?;
            Ok(JV::Bool(true))
        }
        Some('f') => {
            jp_lit(c, i, "false")?;
            Ok(JV::Bool(false))
        }
        Some('n') => {
            jp_lit(c, i, "null")?;
            Ok(JV::Null)
        }
        Some(ch) if ch == '-' || ch.is_ascii_digit() => jp_number(c, i),
        Some(ch) => Err(format!("unexpected character '{}' at {}", ch, *i)),
        None => Err("unexpected end of JSON".to_string()),
    }
}

fn jp_lit(c: &[char], i: &mut usize, lit: &str) -> Result<(), String> {
    for expected in lit.chars() {
        if c.get(*i).copied() != Some(expected) {
            return Err(format!("invalid JSON literal (expected '{lit}')"));
        }
        *i += 1;
    }
    Ok(())
}

fn jp_number(c: &[char], i: &mut usize) -> Result<JV, String> {
    let start = *i;
    if c.get(*i) == Some(&'-') {
        *i += 1;
    }
    let ds = *i;
    while *i < c.len() && c[*i].is_ascii_digit() {
        *i += 1;
    }
    if *i == ds {
        return Err(format!("invalid JSON number at character {}", start));
    }
    if c.get(*i) == Some(&'.') {
        *i += 1;
        let fs = *i;
        while *i < c.len() && c[*i].is_ascii_digit() {
            *i += 1;
        }
        if *i == fs {
            return Err(format!("invalid JSON number at character {}", start));
        }
    }
    if matches!(c.get(*i), Some('e') | Some('E')) {
        *i += 1;
        if matches!(c.get(*i), Some('+') | Some('-')) {
            *i += 1;
        }
        let es = *i;
        while *i < c.len() && c[*i].is_ascii_digit() {
            *i += 1;
        }
        if *i == es {
            return Err(format!("invalid JSON number at character {}", start));
        }
    }
    Ok(JV::Num(c[start..*i].iter().collect()))
}

fn jp_hex4(c: &[char], i: &mut usize) -> Result<u16, String> {
    let mut v: u16 = 0;
    for _ in 0..4 {
        let ch = *c.get(*i).ok_or_else(|| "truncated unicode escape".to_string())?;
        *i += 1;
        let d = ch
            .to_digit(16)
            .ok_or_else(|| "invalid unicode escape".to_string())? as u16;
        v = (v << 4) | d;
    }
    Ok(v)
}

fn jp_string(c: &[char], i: &mut usize) -> Result<String, String> {
    // Caller checked c[*i] == '"'.
    *i += 1;
    let mut o = String::new();
    loop {
        let ch = *c.get(*i).ok_or_else(|| "unterminated JSON string".to_string())?;
        *i += 1;
        match ch {
            '"' => return Ok(o),
            '\\' => {
                let e = *c
                    .get(*i)
                    .ok_or_else(|| "unterminated JSON escape".to_string())?;
                *i += 1;
                match e {
                    '"' => o.push('"'),
                    '\\' => o.push('\\'),
                    '/' => o.push('/'),
                    'b' => o.push('\u{0008}'),
                    'f' => o.push('\u{000C}'),
                    'n' => o.push('\n'),
                    'r' => o.push('\r'),
                    't' => o.push('\t'),
                    'u' => {
                        let h = jp_hex4(c, i)?;
                        if (0xD800..=0xDBFF).contains(&h) {
                            if c.get(*i) == Some(&'\\') && c.get(*i + 1) == Some(&'u') {
                                *i += 2;
                                let l = jp_hex4(c, i)?;
                                if !(0xDC00..=0xDFFF).contains(&l) {
                                    return Err("invalid low surrogate in unicode escape".to_string());
                                }
                                let cp = 0x10000
                                    + (((h - 0xD800) as u32) << 10)
                                    + (l - 0xDC00) as u32;
                                o.push(
                                    char::from_u32(cp)
                                        .ok_or_else(|| "invalid unicode code point".to_string())?,
                                );
                            } else {
                                return Err("unpaired high surrogate in unicode escape".to_string());
                            }
                        } else if (0xDC00..=0xDFFF).contains(&h) {
                            return Err("unpaired low surrogate in unicode escape".to_string());
                        } else {
                            o.push(
                                char::from_u32(h as u32)
                                    .ok_or_else(|| "invalid unicode escape".to_string())?,
                            );
                        }
                    }
                    other => return Err(format!("invalid JSON escape '\\{other}'")),
                }
            }
            ctrl if (ctrl as u32) < 0x20 => {
                return Err("control character in JSON string".to_string());
            }
            other => o.push(other),
        }
    }
}

fn jp_object(c: &[char], i: &mut usize, depth: usize) -> Result<JV, String> {
    // Caller checked c[*i] == '{'.
    *i += 1;
    let mut out: Vec<(String, JV)> = Vec::new();
    jp_ws(c, i);
    if c.get(*i) == Some(&'}') {
        *i += 1;
        return Ok(JV::Obj(out));
    }
    loop {
        jp_ws(c, i);
        if c.get(*i) != Some(&'"') {
            return Err(format!("expected object key at character {}", *i));
        }
        let key = jp_string(c, i)?;
        jp_ws(c, i);
        if c.get(*i) != Some(&':') {
            return Err(format!("expected ':' at character {}", *i));
        }
        *i += 1;
        let val = jp_value(c, i, depth)?;
        out.push((key, val));
        jp_ws(c, i);
        match c.get(*i) {
            Some(',') => {
                *i += 1;
            }
            Some('}') => {
                *i += 1;
                return Ok(JV::Obj(out));
            }
            _ => return Err(format!("expected ',' or '}}' at character {}", *i)),
        }
    }
}

fn jp_array(c: &[char], i: &mut usize, depth: usize) -> Result<JV, String> {
    // Caller checked c[*i] == '['.
    *i += 1;
    let mut out: Vec<JV> = Vec::new();
    jp_ws(c, i);
    if c.get(*i) == Some(&']') {
        *i += 1;
        return Ok(JV::Arr(out));
    }
    loop {
        let val = jp_value(c, i, depth)?;
        out.push(val);
        jp_ws(c, i);
        match c.get(*i) {
            Some(',') => {
                *i += 1;
            }
            Some(']') => {
                *i += 1;
                return Ok(JV::Arr(out));
            }
            _ => return Err(format!("expected ',' or ']' at character {}", *i)),
        }
    }
}

fn as_obj<'a>(v: &'a JV, what: &str) -> Result<&'a [(String, JV)], String> {
    match v {
        JV::Obj(o) => Ok(o),
        _ => Err(format!("{what} must be a JSON object")),
    }
}

fn jget<'a>(o: &'a [(String, JV)], key: &str) -> Option<&'a JV> {
    o.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn jv_u128(v: &JV, what: &str) -> Result<u128, String> {
    match v {
        JV::Num(s) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => s
            .parse::<u128>()
            .map_err(|_| format!("{what}: integer out of range")),
        _ => Err(format!("{what}: expected a non-negative integer")),
    }
}

fn jv_u64(v: &JV, what: &str) -> Result<u64, String> {
    let n = jv_u128(v, what)?;
    u64::try_from(n).map_err(|_| format!("{what}: integer out of range"))
}

fn jv_u32(v: &JV, what: &str) -> Result<u32, String> {
    let n = jv_u128(v, what)?;
    u32::try_from(n).map_err(|_| format!("{what}: integer out of range"))
}

fn req_str(o: &[(String, JV)], key: &str) -> Result<String, String> {
    match jget(o, key) {
        Some(JV::Str(s)) => Ok(s.clone()),
        Some(_) => Err(format!("{key} must be a string")),
        None => Err(format!("missing required field '{key}'")),
    }
}

fn opt_str(o: &[(String, JV)], key: &str) -> Result<Option<String>, String> {
    match jget(o, key) {
        None | Some(JV::Null) => Ok(None),
        Some(JV::Str(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("{key} must be a string or null")),
    }
}

fn opt_bool(o: &[(String, JV)], key: &str) -> Result<Option<bool>, String> {
    match jget(o, key) {
        None | Some(JV::Null) => Ok(None),
        Some(JV::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("{key} must be a boolean or null")),
    }
}

fn opt_u128(o: &[(String, JV)], key: &str) -> Result<Option<u128>, String> {
    match jget(o, key) {
        None | Some(JV::Null) => Ok(None),
        Some(v) => Ok(Some(jv_u128(v, key)?)),
    }
}

fn opt_u64(o: &[(String, JV)], key: &str) -> Result<Option<u64>, String> {
    match jget(o, key) {
        None | Some(JV::Null) => Ok(None),
        Some(v) => Ok(Some(jv_u64(v, key)?)),
    }
}

fn opt_u32(o: &[(String, JV)], key: &str) -> Result<Option<u32>, String> {
    match jget(o, key) {
        None | Some(JV::Null) => Ok(None),
        Some(v) => Ok(Some(jv_u32(v, key)?)),
    }
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn z0(s: &str) -> u128 {
        parse_z0_atoms(s).unwrap()
    }

    /// Synthetic base fixture: watching, locked, synced at 58301, full view key.
    fn base_inputs() -> WatchInputs {
        WatchInputs {
            watch: true,
            spending_locked: true,
            screen_locked: true,
            backgrounded: false,
            node_height: 58_301,
            scan_height: 58_301,
            node_tip_hash: String::new(),
            scan_tip_hash: String::new(),
            canonical: true,
            connected: true,
            view_level: "full".to_string(),
            last_good_height: 58_300,
            last_good_hash: String::new(),
            snapshot_at: 0,
            now: 0,
            max_age_secs: DEFAULT_MAX_SNAPSHOT_AGE_SECS,
            snapshot_expired: false,
            ledger: Ledger::default(),
            lag_reason: String::new(),
            bonds_known: true,
            bond_cache_at: 0,
            bond_cache_height: 0,
        }
    }

    /// Synthetic ledger: 43.2980 Z0 spendable, 1300 Z0 bonded over 13 bonds.
    fn ledger_432980() -> Ledger {
        Ledger {
            spendable_atoms: 4_329_800_000,
            bonded_atoms: 130_000_000_000,
            bond_count: 13,
            ..Ledger::default()
        }
    }

    fn apply_all(l: &mut Ledger, evs: &[&str]) -> Vec<EventKind> {
        let mut out = Vec::new();
        for e in evs {
            out.push(l.apply_event(e).unwrap_or_else(|err| panic!("event {e}: {err}")));
        }
        out
    }

    // ---- 1. exact integer atoms -------------------------------------------------------------

    #[test]
    fn atoms_parse_and_format_exact() {
        assert_eq!(UNIT_ATOMS, 100_000_000);
        assert_eq!(DEFAULT_FALLBACK_SECONDS, 60);
        assert_eq!(DEFAULT_MAX_SNAPSHOT_AGE_SECS, 180);

        assert_eq!(z0("43.2980"), 4_329_800_000);
        assert_eq!(z0("25"), 2_500_000_000);
        assert_eq!(z0("12"), 1_200_000_000);
        assert_eq!(z0("3"), 300_000_000);
        assert_eq!(z0("153.0563"), 15_305_630_000);
        assert_eq!(z0("100"), 10_000_000_000);
        assert_eq!(z0("1300"), 130_000_000_000);
        assert_eq!(z0("0"), 0);
        assert_eq!(z0("0.00000001"), 1);
        assert_eq!(z0("1.00000000"), UNIT_ATOMS);
        assert_eq!(z0(" 7.5 "), 750_000_000);
        assert_eq!(z0("0.5"), 50_000_000);

        assert_eq!(fmt_z0_atoms(4_329_800_000), "43.298");
        assert_eq!(fmt_z0_atoms(2_500_000_000), "25");
        assert_eq!(fmt_z0_atoms(0), "0");
        assert_eq!(fmt_z0_atoms(1), "0.00000001");
        assert_eq!(fmt_z0_atoms(750_000_000), "7.5");
        assert_eq!(fmt_z0_atoms(19_635_430_000), "196.3543");
        assert_eq!(fmt_z0_atoms(15_305_630_000), "153.0563");

        for s in ["0", "0.00000001", "43.2980", "153.0563", "1300", "123456.78901234"] {
            let a = parse_z0_atoms(s).unwrap();
            let f = fmt_z0_atoms(a);
            assert_eq!(parse_z0_atoms(&f).unwrap(), a, "round trip {s} -> {f}");
        }
        // u128::MAX exact round trip
        let max = fmt_z0_atoms(u128::MAX);
        assert_eq!(parse_z0_atoms(&max).unwrap(), u128::MAX);
        assert!(max.starts_with("3402823669209384634633746074317.68211455"));

        for bad in [
            "",
            "   ",
            "-1",
            "+1",
            "1.",
            ".5",
            "1.123456789",
            "1,000",
            "1e8",
            "abc",
            "1 0",
            "1.2.3",
            "0x10",
            "1.-2",
        ] {
            assert!(parse_z0_atoms(bad).is_err(), "must reject '{bad}'");
        }
        assert!(parse_z0_atoms("400000000000000000000000000000000").is_err());
        assert!(parse_z0_atoms("3402823669209384634633746074318").is_err());
    }

    // ---- 2. enums ---------------------------------------------------------------------------

    #[test]
    fn enum_strings_and_labels() {
        assert_eq!(BalanceState::Live.as_str(), "live");
        assert_eq!(BalanceState::Stale.as_str(), "stale");
        assert_eq!(BalanceState::Unavailable.as_str(), "unavailable");
        assert_eq!(BalanceState::Cached.as_str(), "cached");
        assert_eq!(BalanceState::Live.label(), "Live");
        assert_eq!(BalanceState::Stale.label(), "Stale");
        assert_eq!(BalanceState::Unavailable.label(), "Unavailable");
        assert_eq!(BalanceState::Cached.label(), "Cached");
        assert_eq!(BalanceState::from_str("live"), Some(BalanceState::Live));
        assert_eq!(BalanceState::from_str("STALE"), Some(BalanceState::Stale));
        assert_eq!(BalanceState::from_str("nope"), None);

        assert_eq!(Indicator::Green.as_str(), "green");
        assert_eq!(Indicator::Yellow.as_str(), "yellow");
        assert_eq!(Indicator::Red.as_str(), "red");
        assert!(Indicator::Green.text().starts_with("Green — Live"));
        assert!(Indicator::Yellow.text().starts_with("Yellow — Catching up or cached"));
        assert!(Indicator::Red.text().starts_with("Red — Failed or disconnected"));
        assert_eq!(Indicator::from_str("green"), Some(Indicator::Green));
        assert_eq!(Indicator::from_str("RED"), Some(Indicator::Red));
        assert_eq!(Indicator::from_str("blue"), None);
    }

    // ---- 3. the nine view fixtures ----------------------------------------------------------

    #[test]
    fn fixture_fresh_is_live_green() {
        let st = evaluate(&base_inputs());
        assert_eq!(st.balance_state, BalanceState::Live);
        assert_eq!(st.indicator, Indicator::Green);
        assert!(st.balance_eligible);
        assert!(!st.eye_open);
        assert!(!st.stale);
        assert!(st.status_text.contains("Live"));
        assert!(st.status_text.contains("Green"));
        assert_eq!(st.scan_height, Some(58_301));
        assert_eq!(st.node_height, Some(58_301));
        assert_eq!(st.stale_reason, None);
        assert_eq!(st.spendable_atoms, Some(0));
        assert!(st.fields.iter().all(|(_, s)| *s != "unavailable"));
    }

    #[test]
    fn fixture_lag_is_stale_yellow() {
        let mut i = base_inputs();
        i.scan_height = 58_300;
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Stale);
        assert_eq!(st.indicator, Indicator::Yellow);
        assert!(!st.balance_eligible);
        assert!(!st.eye_open);
        assert!(st.stale);
        assert!(st.status_text.contains("Catching up"));
        assert!(st.status_text.contains("1 block behind the node"));
        assert!(st.status_text.contains("58300"));
        assert!(st.status_text.contains("58301"));
        assert!(st.stale_reason.as_deref().unwrap().contains("behind"));
        assert_eq!(st.spendable_atoms, None);
        assert_eq!(st.total_atoms, None);
        assert_eq!(st.bond_count, None);
        assert!(st.fields.iter().all(|(_, s)| *s == "unavailable"));
    }

    #[test]
    fn fixture_lag_ahead_and_multiple_blocks() {
        let mut i = base_inputs();
        i.scan_height = 58_305;
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Stale);
        assert_eq!(st.indicator, Indicator::Yellow);
        assert!(st.status_text.contains("ahead"));

        let mut i2 = base_inputs();
        i2.scan_height = 58_298;
        i2.lag_reason = "index rebuilding".into();
        let st2 = evaluate(&i2);
        assert_eq!(st2.balance_state, BalanceState::Stale);
        assert!(st2.status_text.contains("3 blocks behind"));
        assert!(st2.status_text.contains("index rebuilding"));
    }

    #[test]
    fn fixture_fork_is_stale_yellow() {
        let mut i = base_inputs();
        i.canonical = false;
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Stale);
        assert_eq!(st.indicator, Indicator::Yellow);
        assert!(!st.balance_eligible);
        assert!(!st.eye_open);
        assert!(st.stale);
        assert!(st.stale_reason.as_deref().unwrap().contains("fork"));
        assert!(st.status_text.contains("forked") || st.status_text.contains("orphaned"));
        assert_eq!(st.spendable_atoms, None);
    }

    #[test]
    fn fixture_offline_is_stale_red() {
        let mut i = base_inputs();
        i.connected = false;
        i.ledger = ledger_432980();
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Stale);
        assert_eq!(st.indicator, Indicator::Red);
        assert!(!st.balance_eligible);
        assert!(!st.eye_open);
        assert!(st.stale);
        assert_eq!(st.status_text, "Failed or disconnected");
        assert_eq!(st.stale_reason.as_deref(), Some("disconnected"));
        assert_eq!(st.spendable_atoms, None);
        assert_eq!(st.bonded_atoms, None);
        assert_eq!(st.total_atoms, None);
        assert_eq!(st.bond_count, None);
    }

    #[test]
    fn fixture_expired_is_stale_yellow() {
        let mut i = base_inputs();
        i.snapshot_expired = true;
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Stale);
        assert_eq!(st.indicator, Indicator::Yellow);
        assert!(!st.balance_eligible);
        assert!(st.stale);
        assert!(st.stale_reason.as_deref().unwrap().contains("expired"));
        assert!(st.status_text.contains("expired"));
        assert_eq!(st.spendable_atoms, None);
    }

    #[test]
    fn fixture_incoming_only_is_unavailable_red() {
        let mut i = base_inputs();
        i.view_level = "incoming".into();
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Unavailable);
        assert_eq!(st.indicator, Indicator::Red);
        assert!(!st.balance_eligible);
        assert!(!st.eye_open);
        assert!(!st.stale);
        assert!(st.status_text.contains("Unavailable"));
        assert!(st.status_text.contains("incoming"));
        assert!(st.status_text.contains("upper bound"));
        assert_eq!(st.stale_reason.as_deref(), Some("incoming-only view"));
        assert_eq!(st.spendable_atoms, None);
        assert!(st.fields.iter().all(|(_, s)| *s == "unavailable"));
    }

    #[test]
    fn fixture_corrupt_is_unavailable_red() {
        let mut i = base_inputs();
        i.view_level = "unreadable".into();
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Unavailable);
        assert_eq!(st.indicator, Indicator::Red);
        assert!(!st.balance_eligible);
        assert!(!st.eye_open);
        assert!(st.status_text.contains("Unavailable"));
        assert!(st.status_text.contains("unreadable"));
        assert_eq!(st.spendable_atoms, None);
    }

    #[test]
    fn fixture_disabled_is_cached_yellow() {
        let mut i = base_inputs();
        i.watch = false;
        i.ledger = ledger_432980();
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Cached);
        assert_eq!(st.indicator, Indicator::Yellow);
        assert!(!st.balance_eligible);
        assert!(!st.eye_open);
        assert_eq!(st.status_text, "Cached — monitoring disabled");
        assert_eq!(st.spendable_atoms, None);
        assert_eq!(st.bonded_atoms, None);
        assert_eq!(st.total_atoms, None);
        assert_eq!(st.scan_height, None);
        assert_eq!(st.node_height, None);
        assert!(st.fields.iter().all(|(_, s)| *s == "unavailable"));
    }

    #[test]
    fn fixture_resume_is_live_green() {
        let evs = ["sleep", "wake", "catch_up"];
        let plan = coalesce_wakeups(&evs);
        assert_eq!(plan, vec!["sleep", "wake", "catch_up"]);
        let i = base_inputs();
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Live);
        assert_eq!(st.indicator, Indicator::Green);
        assert!(st.balance_eligible);
        assert!(!st.eye_open);
        assert!(st.status_text.contains("Live"));
        assert!(st.status_text.contains("Green"));
    }

    #[test]
    fn precedence_watch_off_beats_view_errors() {
        let mut i = base_inputs();
        i.watch = false;
        i.view_level = "incoming".into();
        i.connected = false;
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Cached);
        assert_eq!(st.indicator, Indicator::Yellow);

        i.view_level = "full".into();
        i.connected = true;
        i.canonical = false;
        i.snapshot_expired = true;
        i.scan_height = 0;
        i.scan_tip_hash = "x".into();
        let st2 = evaluate(&i);
        assert_eq!(st2.balance_state, BalanceState::Cached);
    }

    #[test]
    fn precedence_incoming_beats_offline_and_watch_on() {
        let mut i = base_inputs();
        i.view_level = "incoming".into();
        i.connected = false;
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Unavailable);
        assert_eq!(st.indicator, Indicator::Red);
    }

    #[test]
    fn unknown_view_level_is_unavailable() {
        for lvl in ["", "partial", "FULL", "watch-only"] {
            let mut i = base_inputs();
            i.view_level = lvl.into();
            let st = evaluate(&i);
            assert_eq!(st.balance_state, BalanceState::Unavailable, "view '{lvl}'");
            assert_eq!(st.indicator, Indicator::Red);
            assert!(!st.balance_eligible);
            assert!(st.status_text.contains("full view key"));
        }
    }

    #[test]
    fn precedence_offline_beats_fork_and_expiry() {
        let mut i = base_inputs();
        i.connected = false;
        i.canonical = false;
        i.snapshot_expired = true;
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Stale);
        assert_eq!(st.indicator, Indicator::Red);
        assert_eq!(st.status_text, "Failed or disconnected");
    }

    #[test]
    fn precedence_fork_beats_expiry_and_lag() {
        let mut i = base_inputs();
        i.canonical = false;
        i.snapshot_expired = true;
        i.scan_height = 58_000;
        let st = evaluate(&i);
        assert_eq!(st.indicator, Indicator::Yellow);
        assert!(st.stale_reason.as_deref().unwrap().contains("fork"));
    }

    #[test]
    fn precedence_expiry_beats_lag() {
        let mut i = base_inputs();
        i.now = 5_000;
        i.snapshot_at = 4_000;
        i.scan_height = 58_000;
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Stale);
        assert_eq!(st.indicator, Indicator::Yellow);
        assert_eq!(st.stale_reason.as_deref(), Some("snapshot expired"));
    }

    // ---- 4. freshness bound -----------------------------------------------------------------

    #[test]
    fn freshness_bound_edges() {
        let mut i = base_inputs();
        i.snapshot_at = 1_000;
        i.now = 1_180; // exactly max_age -> still fresh
        assert_eq!(evaluate(&i).balance_state, BalanceState::Live);
        i.now = 1_181; // one second over -> stale
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Stale);
        assert_eq!(st.indicator, Indicator::Yellow);
        assert!(st.stale);
        assert_eq!(st.last_success_at, Some(1_000));
        // clock skew: now < snapshot_at is not expired
        i.now = 999;
        assert_eq!(evaluate(&i).balance_state, BalanceState::Live);
        // configurable bound
        i.now = 1_240;
        i.max_age_secs = 300;
        assert_eq!(evaluate(&i).balance_state, BalanceState::Live);
        // max_age 0 means the default 180
        i.max_age_secs = 0;
        assert_eq!(evaluate(&i).balance_state, BalanceState::Stale);
        i.now = 1_180;
        assert_eq!(evaluate(&i).balance_state, BalanceState::Live);
        // no snapshot timestamp at all, now beyond the bound -> expired (fail closed)
        let mut j = base_inputs();
        j.snapshot_at = 0;
        j.now = 181;
        assert_eq!(evaluate(&j).balance_state, BalanceState::Stale);
        j.now = 180;
        assert_eq!(evaluate(&j).balance_state, BalanceState::Live);
    }

    // ---- 5. hash / last-good rules ----------------------------------------------------------

    #[test]
    fn tip_hash_and_last_good_rules() {
        let mut i = base_inputs();
        i.node_tip_hash = "hashA".into();
        i.scan_tip_hash = "hashB".into();
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Stale);
        assert_eq!(st.indicator, Indicator::Yellow);
        assert!(st.stale_reason.as_deref().unwrap().contains("hash"));

        i.scan_tip_hash = "hashA".into();
        assert_eq!(evaluate(&i).balance_state, BalanceState::Live);

        // one hash missing is a mismatch (fail closed)
        i.scan_tip_hash = String::new();
        assert_eq!(evaluate(&i).balance_state, BalanceState::Stale);

        let mut j = base_inputs();
        j.last_good_height = 58_302;
        let stj = evaluate(&j);
        assert_eq!(stj.balance_state, BalanceState::Stale);
        assert_eq!(stj.indicator, Indicator::Yellow);
        assert!(stj.stale_reason.as_deref().unwrap().contains("last good"));
        j.last_good_height = 58_301;
        assert_eq!(evaluate(&j).balance_state, BalanceState::Live);
    }

    // ---- 6. Live exposure & provenance ------------------------------------------------------

    #[test]
    fn live_exposes_ledger_and_provenance() {
        let mut i = base_inputs();
        i.ledger = Ledger {
            spendable_atoms: 9_635_430_000,
            immature_atoms: 0,
            bonded_atoms: 140_000_000_000,
            bond_count: 14,
            pending_change_atoms: 777,
            pending_out_atoms: 888,
            deposits_atoms: 2_500_000_000,
            mining_rewards_atoms: 300_000_000,
            staking_rewards_atoms: 400_000_000,
            mining_rewards_immature_atoms: 0,
            staking_rewards_immature_atoms: 0,
            note_count: 4,
        };
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Live);
        assert_eq!(st.spendable_atoms, Some(9_635_430_000));
        assert_eq!(st.immature_atoms, Some(0));
        assert_eq!(st.bonded_atoms, Some(140_000_000_000));
        assert_eq!(st.total_atoms, Some(149_635_430_000));
        assert_eq!(st.bond_count, Some(14));
        assert_eq!(st.pending_change_atoms, Some(777));
        assert_eq!(st.pending_out_atoms, Some(888));
        assert_eq!(st.deposits_atoms, Some(2_500_000_000));
        assert_eq!(st.mining_rewards_atoms, Some(300_000_000));
        assert_eq!(st.staking_rewards_atoms, Some(400_000_000));
        assert_eq!(st.fields, live_fields());
        let find = |name: &str| st.fields.iter().find(|(f, _)| *f == name).map(|(_, s)| *s);
        assert_eq!(find("spendable"), Some("full_view"));
        assert_eq!(find("immature"), Some("full_view"));
        assert_eq!(find("deposits"), Some("full_view"));
        assert_eq!(find("mining_rewards"), Some("full_view"));
        assert_eq!(find("bonded"), Some("read_only_verified"));
        assert_eq!(find("bond_count"), Some("read_only_verified"));
        assert_eq!(find("staking_rewards"), Some("read_only_verified"));
        assert_eq!(find("pending_change"), Some("separate"));
        assert_eq!(find("pending_out"), Some("separate"));
        assert_eq!(st.fields.len(), 9);
        // total is only spendable + immature + bonded (pending change/out and history excluded)
        assert_eq!(st.total_atoms, Some(9_635_430_000 + 140_000_000_000));
    }

    // ---- 7. eye rules -----------------------------------------------------------------------

    #[test]
    fn eye_open_rules() {
        assert!(eye_open_allowed(false, false, false, BalanceState::Live));
        assert!(!eye_open_allowed(true, false, false, BalanceState::Live));
        assert!(!eye_open_allowed(false, true, false, BalanceState::Live));
        assert!(!eye_open_allowed(false, false, true, BalanceState::Live));
        assert!(!eye_open_allowed(false, false, false, BalanceState::Stale));
        assert!(!eye_open_allowed(false, false, false, BalanceState::Unavailable));
        assert!(!eye_open_allowed(false, false, false, BalanceState::Cached));
        assert!(!eye_open_allowed(true, true, true, BalanceState::Stale));

        // Live but spending locked
        let mut i = base_inputs();
        i.screen_locked = false;
        i.spending_locked = true;
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Live);
        assert!(!st.eye_open);

        // Live but screen locked
        i.spending_locked = false;
        i.screen_locked = true;
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Live);
        assert!(!st.eye_open);

        // Live but backgrounded
        i.screen_locked = false;
        i.backgrounded = true;
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Live);
        assert!(!st.eye_open);

        // Unlocked, foreground, Live -> eye open
        i.backgrounded = false;
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Live);
        assert_eq!(st.indicator, Indicator::Green);
        assert!(st.balance_eligible);
        assert!(st.eye_open);

        // Unlocked but stale -> eye closed
        i.scan_height = 58_300;
        let st = evaluate(&i);
        assert_eq!(st.balance_state, BalanceState::Stale);
        assert!(!st.eye_open);
    }

    // ---- 8. ledger events -------------------------------------------------------------------

    #[test]
    fn ledger_deposit_and_debit() {
        let mut l = ledger_432980();
        assert_eq!(l.total_atoms(), 134_329_800_000); // 43.298 + 1300

        // deposit 25 on a clean 43.2980 ledger
        let mut d = Ledger { spendable_atoms: z0("43.2980"), ..Ledger::default() };
        assert_eq!(d.apply_event("deposit:25"), Ok(EventKind::Deposit));
        assert_eq!(d.spendable_atoms, 6_829_800_000);
        assert_eq!(fmt_z0_atoms(d.spendable_atoms), "68.298");
        assert_eq!(d.deposits_atoms, 2_500_000_000);
        assert_eq!(d.total_atoms(), 6_829_800_000, "deposit history is not added to the total again");

        // debit 12 from 43.2980 -> 31.2980
        let mut b = Ledger { spendable_atoms: z0("43.2980"), ..Ledger::default() };
        assert_eq!(b.apply_event("pre_signed_payment_confirmed:12"), Ok(EventKind::Debit));
        assert_eq!(b.spendable_atoms, 3_129_800_000);
        assert_eq!(fmt_z0_atoms(b.spendable_atoms), "31.298");
        assert_eq!(b.bonded_atoms, 0);
        assert_eq!(b.total_atoms(), 3_129_800_000);

        // insufficient debit errors and leaves the ledger unchanged
        let before = b.clone();
        assert!(b.apply_event("pre_signed_payment_confirmed:31.29800001").is_err());
        assert_eq!(b, before);
        assert!(b.apply_event("pre_signed_payment_confirmed:12").is_ok());
        assert_eq!(b.spendable_atoms, 1_929_800_000);

        // deposit then debit: 43.2980 + 25 - 12 = 56.2980
        let mut s = Ledger { spendable_atoms: z0("43.2980"), ..Ledger::default() };
        apply_all(&mut s, &["deposit:25", "pre_signed_payment_confirmed:12"]);
        assert_eq!(s.spendable_atoms, 5_629_800_000);
        assert_eq!(fmt_z0_atoms(s.spendable_atoms), "56.298");
        assert_eq!(s.deposits_atoms, 2_500_000_000);

        // contract view-deposit: 43.2980 + 25 with 1300 bonded
        let mut c = ledger_432980();
        apply_all(&mut c, &["deposit:25"]);
        assert_eq!(c.spendable_atoms, 6_829_800_000);
        assert_eq!(c.bonded_atoms, 130_000_000_000);
        assert_eq!(c.total_atoms(), 136_829_800_000);

        // contract view-debit: 43.2980 - 12 with 1300 bonded
        let mut v = ledger_432980();
        apply_all(&mut v, &["pre_signed_payment_confirmed:12"]);
        assert_eq!(v.spendable_atoms, 3_129_800_000);
        assert_eq!(v.total_atoms(), 133_129_800_000);

        let _ = l.apply_event("deposit:25");
        assert_eq!(l.spendable_atoms, 6_829_800_000);
    }

    #[test]
    fn ledger_immature_reward_and_maturity() {
        let mut l = Ledger { spendable_atoms: z0("43.2980"), ..Ledger::default() };
        assert_eq!(l.apply_event("immature_reward:3"), Ok(EventKind::ImmatureReward));
        assert_eq!(l.immature_atoms, 300_000_000);
        assert_eq!(l.spendable_atoms, 4_329_800_000);
        assert_eq!(l.total_atoms(), 4_629_800_000);
        assert_eq!(l.apply_event("mature_reward:3"), Ok(EventKind::MatureReward));
        assert_eq!(l.immature_atoms, 0);
        assert_eq!(l.spendable_atoms, 4_629_800_000);
        assert_eq!(fmt_z0_atoms(l.spendable_atoms), "46.298");
        assert_eq!(l.total_atoms(), 4_629_800_000);

        // contract view-reward: 43.2980 + immature 3 with 1300 bonded
        let mut r = ledger_432980();
        apply_all(&mut r, &["immature_reward:3"]);
        assert_eq!(r.spendable_atoms, 4_329_800_000);
        assert_eq!(r.immature_atoms, 300_000_000);
        assert_eq!(r.bonded_atoms, 130_000_000_000);
        assert_eq!(r.total_atoms(), 134_629_800_000);

        // contract view-maturity: 43.2980, initial immature 3, mature 3
        let mut m = Ledger { spendable_atoms: z0("43.2980"), immature_atoms: z0("3"), bonded_atoms: 130_000_000_000, bond_count: 13, ..Ledger::default() };
        apply_all(&mut m, &["mature_reward:3"]);
        assert_eq!(m.spendable_atoms, 4_629_800_000);
        assert_eq!(m.immature_atoms, 0);
        assert_eq!(m.bonded_atoms, 130_000_000_000);
        assert_eq!(m.total_atoms(), 134_629_800_000);

        // immature 153.0563 -> mature_all -> 196.3543
        let mut a = ledger_432980();
        apply_all(&mut a, &["immature_reward:153.0563", "mature_all"]);
        assert_eq!(a.immature_atoms, 0);
        assert_eq!(a.spendable_atoms, 19_635_430_000);
        assert_eq!(fmt_z0_atoms(a.spendable_atoms), "196.3543");
        assert_eq!(a.total_atoms(), 149_635_430_000);

        // mature_all on empty immature is a no-op
        let mut z = Ledger { spendable_atoms: 5, ..Ledger::default() };
        assert_eq!(z.apply_event("mature_all"), Ok(EventKind::MatureAll));
        assert_eq!(z.spendable_atoms, 5);
        assert_eq!(z.immature_atoms, 0);

        // insufficient immature errors and leaves the ledger unchanged
        let mut e = Ledger { immature_atoms: 100, ..Ledger::default() };
        let before = e.clone();
        assert!(e.apply_event("mature_reward:2").is_err());
        assert_eq!(e, before);
        assert!(e.apply_event("mature_reward:0.00000001").is_ok());
        assert_eq!(e.immature_atoms, 99);
        assert_eq!(e.spendable_atoms, 1);
    }

    #[test]
    fn ledger_immature_reward_split_buckets() {
        let mut l = Ledger::default();
        assert_eq!(l.apply_event("immature_reward:mining:2"), Ok(EventKind::ImmatureReward));
        assert_eq!(l.apply_event("immature_reward:staking:1"), Ok(EventKind::ImmatureReward));
        assert_eq!(l.immature_atoms, 300_000_000);
        assert_eq!(l.mining_rewards_immature_atoms, 200_000_000);
        assert_eq!(l.staking_rewards_immature_atoms, 100_000_000);
        assert_eq!(l.spendable_atoms, 0);
        // mature 2 draws from mining first
        assert_eq!(l.apply_event("mature_reward:2"), Ok(EventKind::MatureReward));
        assert_eq!(l.immature_atoms, 100_000_000);
        assert_eq!(l.mining_rewards_immature_atoms, 0);
        assert_eq!(l.staking_rewards_immature_atoms, 100_000_000);
        assert_eq!(l.spendable_atoms, 200_000_000);
        // mature_all clears every bucket
        assert_eq!(l.apply_event("mature_all"), Ok(EventKind::MatureAll));
        assert_eq!(l.immature_atoms, 0);
        assert_eq!(l.mining_rewards_immature_atoms, 0);
        assert_eq!(l.staking_rewards_immature_atoms, 0);
        assert_eq!(l.spendable_atoms, 300_000_000);
        assert_eq!(l.total_atoms(), 300_000_000);
        // unknown bucket is rejected without mutating
        let before = l.clone();
        assert!(l.apply_event("immature_reward:bonus:1").is_err());
        assert_eq!(l, before);
    }

    #[test]
    fn ledger_bond_confirmed_and_locked_combined_flow() {
        // 196.3543 spendable, 1300 bonded / 13 bonds -> bond 100
        let mut l = Ledger {
            spendable_atoms: z0("196.3543"),
            bonded_atoms: 130_000_000_000,
            bond_count: 13,
            ..Ledger::default()
        };
        assert_eq!(l.apply_event("bond_confirmed:100"), Ok(EventKind::BondConfirmed));
        assert_eq!(l.spendable_atoms, 9_635_430_000);
        assert_eq!(fmt_z0_atoms(l.spendable_atoms), "96.3543");
        assert_eq!(l.bonded_atoms, 140_000_000_000);
        assert_eq!(l.bond_count, 14);
        assert_eq!(l.total_atoms(), 149_635_430_000);
        assert_eq!(l.deposits_atoms, 0, "a bond is not a deposit");
        assert_eq!(l.mining_rewards_atoms, 0);

        // insufficient bond errors and leaves the ledger unchanged
        let before = l.clone();
        assert!(l.apply_event("bond_confirmed:96.35430001").is_err());
        assert_eq!(l, before);

        // full contract combined-locked-maturity sequence
        let mut c = ledger_432980();
        c.immature_atoms = z0("153.0563");
        let kinds = apply_all(
            &mut c,
            &[
                "lock",
                "mature_all",
                "repeat_tip",
                "bond_confirmed:100",
                "sleep",
                "wake",
                "rescan",
            ],
        );
        assert_eq!(
            kinds,
            vec![
                EventKind::Lock,
                EventKind::MatureAll,
                EventKind::TipRepeat,
                EventKind::BondConfirmed,
                EventKind::Sleep,
                EventKind::Wake,
                EventKind::Rescan,
            ]
        );
        assert_eq!(c.spendable_atoms, 9_635_430_000);
        assert_eq!(c.immature_atoms, 0);
        assert_eq!(c.bonded_atoms, 140_000_000_000);
        assert_eq!(c.bond_count, 14);
        assert_eq!(c.total_atoms(), 149_635_430_000);
        assert_eq!(c.spendable_atoms + c.immature_atoms + c.bonded_atoms, 149_635_430_000);
    }

    #[test]
    fn ledger_pending_and_history_not_double_counted() {
        let mut l = Ledger {
            spendable_atoms: z0("10"),
            immature_atoms: z0("2"),
            bonded_atoms: z0("100"),
            bond_count: 1,
            pending_change_atoms: z0("5"),
            pending_out_atoms: z0("7"),
            deposits_atoms: z0("50"),
            mining_rewards_atoms: z0("3"),
            staking_rewards_atoms: z0("4"),
            ..Ledger::default()
        };
        assert_eq!(l.total_atoms(), z0("112"));
        let before = l.clone();
        apply_all(&mut l, &["deposit:1"]);
        // deposit adds 1 spendable and 1 history, not 2 to the total
        assert_eq!(l.spendable_atoms, z0("11"));
        assert_eq!(l.deposits_atoms, z0("51"));
        assert_eq!(l.total_atoms(), z0("113"));
        assert_eq!(l.pending_change_atoms, z0("5"));
        assert_eq!(l.pending_out_atoms, z0("7"));
        assert_eq!(l.mining_rewards_atoms, z0("3"));
        assert_eq!(l.staking_rewards_atoms, z0("4"));
        assert_ne!(l, before);

        // rewards counters and immature subset are not added twice
        apply_all(&mut l, &["immature_reward:mining:1", "mature_all"]);
        assert_eq!(l.spendable_atoms, z0("14"));
        assert_eq!(l.immature_atoms, 0);
        assert_eq!(l.total_atoms(), z0("114"));
        assert_eq!(l.mining_rewards_immature_atoms, 0);
    }

    #[test]
    fn ledger_self_payment_and_lifecycle_no_change() {
        let mut l = ledger_432980();
        apply_all(&mut l, &["immature_reward:1"]);
        let before = l.clone();
        apply_all(
            &mut l,
            &[
                "prep_self_payment:100",
                "repeat_tip",
                "lock",
                "rescan",
                "sleep",
                "wake",
                "catch_up",
            ],
        );
        assert_eq!(l, before, "self-payment prep and lifecycle events never move funds");
        assert_eq!(l.spendable_atoms, before.spendable_atoms);
        assert_eq!(l.deposits_atoms, 0);
        assert_eq!(l.bond_count, 13);
        assert_eq!(l.apply_event("prep_self_payment:1000"), Ok(EventKind::SelfPayment));
        assert_eq!(l, before);
    }

    #[test]
    fn ledger_rejects_unknown_and_malformed_events_atomically() {
        let mut l = ledger_432980();
        let before = l.clone();
        for bad in [
            "",
            "   ",
            "bogus",
            "deposit",
            "deposit:",
            "deposit:-5",
            "deposit:1.123456789",
            "deposit:abc",
            "deposit:1:2",
            "pre_signed_payment_confirmed",
            "mature_reward",
            "mature_all:1",
            "bond_confirmed",
            "lock:1",
            "rescan:x",
            "wake:",
            "catch_up:1",
            "prep_self_payment",
            "other",
            "unknown:1",
        ] {
            assert!(l.apply_event(bad).is_err(), "must reject '{bad}'");
            assert_eq!(l, before, "rejected event '{bad}' must not mutate the ledger");
        }
        // zero-amount events are valid no-ops
        assert_eq!(l.apply_event("deposit:0"), Ok(EventKind::Deposit));
        assert_eq!(l.spendable_atoms, before.spendable_atoms);
        assert_eq!(l.apply_event("bond_confirmed:0"), Ok(EventKind::BondConfirmed));
        assert_eq!(l.bond_count, 14);
    }

    // ---- 9. sources and fmt_field -----------------------------------------------------------

    #[test]
    fn ledger_sources_and_fmt_field() {
        assert_eq!(Ledger::source_of("spendable"), "full_view");
        assert_eq!(Ledger::source_of("spendable_atoms"), "full_view");
        assert_eq!(Ledger::source_of("immature"), "full_view");
        assert_eq!(Ledger::source_of("deposits"), "full_view");
        assert_eq!(Ledger::source_of("mining_rewards"), "full_view");
        assert_eq!(Ledger::source_of("bonded"), "read_only_verified");
        assert_eq!(Ledger::source_of("bond_count"), "read_only_verified");
        assert_eq!(Ledger::source_of("staking_rewards"), "read_only_verified");
        assert_eq!(Ledger::source_of("pending_change"), "separate");
        assert_eq!(Ledger::source_of("pending_out"), "separate");
        assert_eq!(Ledger::source_of("total"), "unavailable");
        assert_eq!(Ledger::source_of("note_count"), "unavailable");
        assert_eq!(Ledger::source_of("anything_else"), "unavailable");
        for f in FIELD_NAMES {
            assert_ne!(Ledger::source_of(f), "unavailable", "field {f}");
        }

        let l = Ledger {
            spendable_atoms: 9_635_430_000,
            immature_atoms: 0,
            bonded_atoms: 140_000_000_000,
            bond_count: 14,
            pending_change_atoms: 123,
            pending_out_atoms: 456,
            deposits_atoms: 2_500_000_000,
            mining_rewards_atoms: 300_000_000,
            staking_rewards_atoms: 400_000_000,
            mining_rewards_immature_atoms: 11,
            staking_rewards_immature_atoms: 22,
            note_count: 9,
        };
        assert_eq!(l.fmt_field("spendable").as_deref(), Some("9635430000"));
        assert_eq!(l.fmt_field("spendable_atoms").as_deref(), Some("9635430000"));
        assert_eq!(l.fmt_field("immature").as_deref(), Some("0"));
        assert_eq!(l.fmt_field("bonded").as_deref(), Some("140000000000"));
        assert_eq!(l.fmt_field("bond_count").as_deref(), Some("14"));
        assert_eq!(l.fmt_field("pending_change").as_deref(), Some("123"));
        assert_eq!(l.fmt_field("pending_out").as_deref(), Some("456"));
        assert_eq!(l.fmt_field("deposits").as_deref(), Some("2500000000"));
        assert_eq!(l.fmt_field("mining_rewards").as_deref(), Some("300000000"));
        assert_eq!(l.fmt_field("staking_rewards").as_deref(), Some("400000000"));
        assert_eq!(l.fmt_field("mining_rewards_immature").as_deref(), Some("11"));
        assert_eq!(l.fmt_field("staking_rewards_immature").as_deref(), Some("22"));
        assert_eq!(l.fmt_field("total"), None);
        assert_eq!(l.fmt_field("note_count"), None);
        assert_eq!(l.fmt_field("bogus"), None);
        for (name, _) in live_fields() {
            assert!(l.fmt_field(name).is_some(), "live field {name} formats");
        }
    }

    // ---- 10. normalization & wakeups --------------------------------------------------------

    #[test]
    fn normalize_event_canonical_forms() {
        assert_eq!(normalize_event("  deposit : 25.00000000 "), "deposit:25");
        assert_eq!(normalize_event("DEPOSIT:43.2980"), "deposit:43.298");
        assert_eq!(normalize_event("pre-signed payment confirmed: 12"), "pre_signed_payment_confirmed:12");
        assert_eq!(normalize_event("pre_signed_payment_confirmed:12.00000000"), "pre_signed_payment_confirmed:12");
        assert_eq!(normalize_event("immature-reward:mining:3.50000000"), "immature_reward:mining:3.5");
        assert_eq!(normalize_event("immature_reward:staking:2"), "immature_reward:staking:2");
        assert_eq!(normalize_event("immature_reward:3.0"), "immature_reward:3");
        assert_eq!(normalize_event("mature_reward:3"), "mature_reward:3");
        assert_eq!(normalize_event("mature-all"), "mature_all");
        assert_eq!(normalize_event("bond_confirmed:100.00000000"), "bond_confirmed:100");
        assert_eq!(normalize_event("confirm_bond"), "bond_confirmed");
        assert_eq!(normalize_event("self-payment:100"), "prep_self_payment:100");
        assert_eq!(normalize_event("repeat-tip"), "repeat_tip");
        assert_eq!(normalize_event("Wake_Up"), "wake");
        assert_eq!(normalize_event("catchup"), "catch_up");
        assert_eq!(normalize_event("  LOCK  "), "lock");
        assert_eq!(normalize_event(""), "");
        // normalized events are accepted by the ledger
        let mut l = Ledger::default();
        assert!(l.apply_event(&normalize_event(" Deposit : 25.00000000 ")).is_ok());
        assert_eq!(l.spendable_atoms, 2_500_000_000);
        // malformed amounts stay rejected after normalization
        let bad = normalize_event("deposit:1.123456789");
        assert!(l.apply_event(&bad).is_err());
        let unknown = normalize_event("frobnicate:1");
        assert_eq!(unknown, "frobnicate:1");
        assert!(l.apply_event(&unknown).is_err());
    }

    #[test]
    fn coalesce_wakeups_orders_and_dedupes_without_skipping() {
        assert_eq!(
            coalesce_wakeups(&["sleep", "wake", "catch_up"]),
            vec!["sleep", "wake", "catch_up"]
        );
        assert_eq!(
            coalesce_wakeups(&["wake", "wake", "wake", "catch_up", "catch_up"]),
            vec!["wake", "catch_up"]
        );
        assert_eq!(
            coalesce_wakeups(&[" sleep ", "", "  ", "wake", "wake_up", "resume", "catchup"]),
            vec!["sleep", "wake", "catch_up"]
        );
        // non-adjacent repeats are preserved in order
        assert_eq!(
            coalesce_wakeups(&["wake", "catch_up", "wake"]),
            vec!["wake", "catch_up", "wake"]
        );
        // distinct payloads are never merged (no blocks skipped)
        assert_eq!(
            coalesce_wakeups(&["catch_up:58301", "catch_up:58301", "catch_up:58302", "catch_up:58303"]),
            vec!["catch_up:58301", "catch_up:58302", "catch_up:58303"]
        );
        assert!(coalesce_wakeups(&[]).is_empty());
        assert!(coalesce_wakeups(&["", "  "]).is_empty());
    }

    // ---- 11. canonical verification ---------------------------------------------------------

    #[test]
    fn verify_canonical_cases() {
        let mut i = base_inputs();
        i.node_tip_hash = "tipA".into();
        i.scan_tip_hash = "tipA".into();
        assert_eq!(verify_canonical(&i, None), Ok(()));
        let cp_ok = Checkpoint { height: 58_300, hash: "cp58300".into(), ledger: Ledger::default() };
        assert_eq!(verify_canonical(&i, Some(&cp_ok)), Ok(()));

        // incoming view is never a canonical exact scan
        let mut bad = i.clone();
        bad.view_level = "incoming".into();
        assert!(verify_canonical(&bad, None).is_err());

        let mut off = i.clone();
        off.connected = false;
        assert!(verify_canonical(&off, None).is_err());

        let mut fork = i.clone();
        fork.canonical = false;
        let err = verify_canonical(&fork, None).unwrap_err();
        assert!(err.contains("fork") || err.contains("orphaned"));

        let mut ahead = i.clone();
        ahead.scan_height = 58_302;
        assert!(verify_canonical(&ahead, None).is_err());

        let mut hashmm = i.clone();
        hashmm.scan_tip_hash = "tipB".into();
        assert!(verify_canonical(&hashmm, None).is_err());

        let mut behind_cp = i.clone();
        behind_cp.node_height = 58_300;
        behind_cp.scan_height = 58_300;
        behind_cp.scan_tip_hash = "tip0".into();
        behind_cp.node_tip_hash = "tip0".into();
        let cp_high = Checkpoint { height: 58_301, hash: "tipA".into(), ledger: Ledger::default() };
        assert!(verify_canonical(&behind_cp, Some(&cp_high)).is_err());
        let cp_at_58300 = Checkpoint { height: 58_300, hash: "tip0".into(), ledger: Ledger::default() };
        assert_eq!(verify_canonical(&behind_cp, Some(&cp_at_58300)), Ok(()));
        // same height as the checkpoint but a different hash is rejected
        assert!(verify_canonical(&behind_cp, Some(&cp_ok)).is_err());

        // same height as checkpoint but different hash
        let cp_same = Checkpoint { height: 58_301, hash: "other".into(), ledger: Ledger::default() };
        assert!(verify_canonical(&i, Some(&cp_same)).is_err());
        let cp_same_ok = Checkpoint { height: 58_301, hash: "tipA".into(), ledger: Ledger::default() };
        assert_eq!(verify_canonical(&i, Some(&cp_same_ok)), Ok(()));

        // below last good height
        let mut below = i.clone();
        below.last_good_height = 58_302;
        assert!(verify_canonical(&below, None).is_err());
        // last good hash mismatch at the same height
        let mut lg = i.clone();
        lg.last_good_height = 58_301;
        lg.last_good_hash = "oldhash".into();
        assert!(verify_canonical(&lg, None).is_err());
        lg.last_good_hash = "tipA".into();
        assert_eq!(verify_canonical(&lg, None), Ok(()));
    }

    // ---- 12. rollback on reorg --------------------------------------------------------------

    fn cp(height: u64, hash: &str, spendable: u128) -> Checkpoint {
        Checkpoint {
            height,
            hash: hash.to_string(),
            ledger: Ledger { spendable_atoms: spendable, ..Ledger::default() },
        }
    }

    #[test]
    fn rollback_on_reorg_cases() {
        let cps = vec![
            cp(58_300, "hA", 100),
            cp(58_301, "hB", 200),
            cp(58_302, "hC", 300),
        ];

        // no reorg: highest checkpoint still canonical
        let rb = rollback_on_reorg(&cps, 58_302, &|h| match h {
            58_300 => Some("hA".into()),
            58_301 => Some("hB".into()),
            58_302 => Some("hC".into()),
            _ => None,
        });
        assert_eq!(rb.rolled_back_blocks, 0);
        assert_eq!(rb.rolled_back_to.as_ref().unwrap().height, 58_302);
        assert_eq!(rb.rolled_back_to.as_ref().unwrap().ledger.spendable_atoms, 300);

        // one-block reorg at the top: 58302 replaced, 58301 still canonical
        let rb1 = rollback_on_reorg(&cps, 58_303, &|h| match h {
            58_300 => Some("hA".into()),
            58_301 => Some("hB".into()),
            58_302 => Some("hX".into()),
            58_303 => Some("hY".into()),
            _ => None,
        });
        assert_eq!(rb1.rolled_back_blocks, 1);
        let to1 = rb1.rolled_back_to.as_ref().unwrap();
        assert_eq!(to1.height, 58_301);
        assert_eq!(to1.hash, "hB");
        assert_eq!(to1.ledger.spendable_atoms, 200);
        assert!(rb1.reason.contains("reorg"));

        // two-block reorg: only 58300 still canonical
        let rb2 = rollback_on_reorg(&cps, 58_304, &|h| match h {
            58_300 => Some("hA".into()),
            58_301 => Some("hX".into()),
            58_302 => Some("hY".into()),
            _ => None,
        });
        assert_eq!(rb2.rolled_back_blocks, 2);
        assert_eq!(rb2.rolled_back_to.as_ref().unwrap().height, 58_300);
        assert_eq!(rb2.rolled_back_to.as_ref().unwrap().ledger.spendable_atoms, 100);

        // deep reorg: no checkpoint matches -> every block from the top checkpoint is rolled back
        let rb3 = rollback_on_reorg(&cps, 58_305, &|_| Some("hZ".into()));
        assert!(rb3.rolled_back_to.is_none());
        assert_eq!(rb3.rolled_back_blocks, 58_302);
        assert!(rb3.reason.contains("rescan"));

        // canonical lookup unavailable everywhere (None) -> fail closed, no checkpoint trusted
        let rb4 = rollback_on_reorg(&cps, 58_302, &|_| None);
        assert!(rb4.rolled_back_to.is_none());
        assert_eq!(rb4.rolled_back_blocks, 58_302);

        // node height shrank below the top checkpoint: 58302 cannot be canonical
        let rb5 = rollback_on_reorg(&cps, 58_301, &|h| match h {
            58_300 => Some("hA".into()),
            58_301 => Some("hB".into()),
            _ => Some("hC".into()), // even if a stale lookup claims hC, above node_height is ignored
        });
        assert_eq!(rb5.rolled_back_blocks, 1);
        assert_eq!(rb5.rolled_back_to.as_ref().unwrap().height, 58_301);

        // empty checkpoint list
        let rb6 = rollback_on_reorg(&[], 58_302, &|_| None);
        assert!(rb6.rolled_back_to.is_none());
        assert_eq!(rb6.rolled_back_blocks, 0);

        // unsorted checkpoints still pick the highest matching height
        let unsorted = vec![cp(58_300, "hA", 100), cp(58_302, "hC", 300), cp(58_301, "hB", 200)];
        let rb7 = rollback_on_reorg(&unsorted, 58_302, &|h| match h {
            58_300 => Some("hA".into()),
            58_301 => Some("hB".into()),
            58_302 => Some("hX".into()),
            _ => None,
        });
        assert_eq!(rb7.rolled_back_to.as_ref().unwrap().height, 58_301);
        assert_eq!(rb7.rolled_back_blocks, 1);

        // checkpoints never roll below the verified checkpoint: after rollback to 58301
        // the catch-up plan starts at 58302 (no skipped block)
        let plan = catch_up_plan(Some(rb1.rolled_back_to.as_ref().unwrap().height), 58_304);
        assert_eq!(plan, vec![58_302, 58_303, 58_304]);
    }

    // ---- 13. catch-up plans & chunks --------------------------------------------------------

    #[test]
    fn catch_up_plan_and_chunks() {
        assert_eq!(catch_up_plan(Some(58_300), 58_301), vec![58_301]);
        assert!(catch_up_plan(Some(58_301), 58_301).is_empty());
        assert!(catch_up_plan(Some(58_300), 58_300).is_empty());
        assert!(catch_up_plan(Some(58_302), 58_301).is_empty());
        assert!(catch_up_plan(Some(u64::MAX), u64::MAX).is_empty());
        assert_eq!(catch_up_plan(None, 3), vec![1, 2, 3]);
        assert!(catch_up_plan(None, 0).is_empty());

        // multi-block plan: every height exactly once, no gaps
        let plan = catch_up_plan(Some(100), 58_301);
        assert_eq!(plan.len(), 58_201);
        assert_eq!(plan[0], 101);
        assert_eq!(*plan.last().unwrap(), 58_301);
        assert!(plan.windows(2).all(|w| w[1] == w[0] + 1));

        // chunking: bounded 256-block chunks, contiguous, nothing skipped
        assert_eq!(CATCH_UP_CHUNK, 256);
        let chunks = catch_up_chunks(Some(100), 58_301);
        assert_eq!(chunks.len(), 228);
        assert!(chunks.iter().all(|c| c.len() <= 256 && !c.is_empty()));
        assert_eq!(chunks[0].len(), 256);
        assert_eq!(chunks[0][0], 101);
        assert_eq!(*chunks[0].last().unwrap(), 356);
        assert_eq!(chunks.last().unwrap().len(), 89);
        assert_eq!(*chunks.last().unwrap().last().unwrap(), 58_301);
        let mut flat: Vec<u64> = Vec::new();
        for c in &chunks {
            flat.extend_from_slice(c);
        }
        assert_eq!(flat, plan);
        for w in flat.windows(2) {
            assert_eq!(w[1], w[0] + 1, "catch-up never skips a block");
        }

        // exact chunk boundary
        let c256 = catch_up_chunks(Some(0), 256);
        assert_eq!(c256.len(), 1);
        assert_eq!(c256[0].len(), 256);
        assert_eq!(c256[0][0], 1);
        let c257 = catch_up_chunks(Some(0), 257);
        assert_eq!(c257.len(), 2);
        assert_eq!(c257[0].last(), Some(&256));
        assert_eq!(c257[1], vec![257]);
    }

    // ---- 14. run_catch_up -------------------------------------------------------------------

    #[test]
    fn run_catch_up_applies_only_in_range_in_order() {
        let mut ins = base_inputs();
        ins.last_good_height = 100;
        ins.node_height = 103;
        ins.ledger = Ledger { spendable_atoms: z0("43.2980"), ..Ledger::default() };
        let events: &[(u64, &str)] = &[
            (99, "deposit:999"),
            (100, "deposit:1"),
            (101, "deposit:2"),
            (101, "immature_reward:1"),
            (103, "deposit:5"),
            (104, "deposit:1000"),
            (102, "deposit:0.5"),
        ];
        let (l, h) = run_catch_up(&ins, events);
        assert_eq!(h, 103);
        assert_eq!(l.spendable_atoms, z0("43.2980") + z0("2") + z0("0.5") + z0("5"));
        assert_eq!(fmt_z0_atoms(l.spendable_atoms), "50.798");
        assert_eq!(l.immature_atoms, z0("1"));
        assert_eq!(l.deposits_atoms, z0("2") + z0("0.5") + z0("5"));
        // the input ledger is untouched
        assert_eq!(ins.ledger.spendable_atoms, z0("43.2980"));
    }

    #[test]
    fn run_catch_up_fail_closed_and_noop_cases() {
        let mut ins = base_inputs();
        ins.last_good_height = 100;
        ins.node_height = 103;
        ins.ledger = Ledger { spendable_atoms: z0("43.2980"), ..Ledger::default() };

        // invalid event at height 102 stops catch-up at 101 (after 101 fully applied)
        let events: &[(u64, &str)] = &[
            (101, "deposit:2"),
            (102, "bogus_event"),
            (103, "deposit:5"),
        ];
        let (l, h) = run_catch_up(&ins, events);
        assert_eq!(h, 101);
        assert_eq!(l.spendable_atoms, z0("45.298"));
        assert_eq!(l.deposits_atoms, z0("2"));

        // a height is atomic: a failing second event at 101 discards the first event too
        let events2: &[(u64, &str)] = &[
            (101, "deposit:2"),
            (101, "pre_signed_payment_confirmed:1000"),
            (102, "deposit:5"),
        ];
        let (l2, h2) = run_catch_up(&ins, events2);
        assert_eq!(h2, 100);
        assert_eq!(l2.spendable_atoms, z0("43.2980"));
        assert_eq!(l2.deposits_atoms, 0);

        // already at the node tip: nothing applied
        let mut same = ins.clone();
        same.node_height = 100;
        let (l3, h3) = run_catch_up(&same, &[(101, "deposit:5")]);
        assert_eq!(h3, 100);
        assert_eq!(l3.spendable_atoms, z0("43.2980"));

        // no events within range: every height scanned, ledger unchanged
        let (l4, h4) = run_catch_up(&ins, &[]);
        assert_eq!(h4, 103);
        assert_eq!(l4, ins.ledger);

        // node behind the last good height: no mutation, scanned stays at last good
        let mut behind = ins.clone();
        behind.node_height = 99;
        let (l5, h5) = run_catch_up(&behind, &[(99, "deposit:5")]);
        assert_eq!(h5, 100);
        assert_eq!(l5, behind.ledger);
    }

    // ---- 15. settings opt-in / revoke -------------------------------------------------------

    fn fresh_file() -> WatchSettingsFile {
        WatchSettingsFile::default()
    }

    fn enabled_file(now: u64, fallback: u64) -> WatchSettingsFile {
        let mut cur = fresh_file();
        cur.settings.auto = true;
        let (f, ok) = enable_watch(&cur, true, fallback, "wallet:synth-1", now);
        assert!(ok);
        f
    }

    #[test]
    fn settings_defaults_are_off() {
        let s = WatchSettings::default();
        assert!(!s.watch);
        assert!(!s.auto);
        assert_eq!(s.fallback_seconds, 60);
        assert!(!s.alerts);
        assert!(!s.background_permission);
        let f = fresh_file();
        assert!(!f.settings.watch);
        assert!(!f.secret_accessible);
        assert_eq!(f.unlock_until, 0);
        assert_eq!(f.bound_identity, "");
        // default inputs evaluate to Cached
        let st = evaluate(&WatchInputs::default());
        assert_eq!(st.balance_state, BalanceState::Cached);
        assert_eq!(st.indicator, Indicator::Yellow);
        assert!(!st.eye_open);
    }

    #[test]
    fn enable_watch_requires_owner_auth_and_persists_nothing_on_cancel() {
        let mut cur = fresh_file();
        cur.settings.auto = true;
        let (out, persisted) = enable_watch(&cur, false, 120, "wallet:synth-1", 1_000);
        assert!(!persisted);
        assert_eq!(out.settings, cur.settings, "cancelled enable leaves settings unchanged");
        assert!(!out.settings.watch);
        assert_eq!(out.settings.fallback_seconds, 60, "cancelled enable does not apply the interval");
        assert!(!out.secret_accessible);
        assert_eq!(out.bound_identity, "");
        assert_eq!(out.unlock_until, 0);

        // empty identity is refused fail-closed
        let (out2, persisted2) = enable_watch(&cur, true, 60, "   ", 1_000);
        assert!(!persisted2);
        assert_eq!(out2, cur);
    }

    #[test]
    fn enable_watch_success_and_fallback_bounds() {
        let mut cur = fresh_file();
        cur.settings.auto = true;
        let (f, ok) = enable_watch(&cur, true, 120, "  wallet:synth-1  ", 1_000);
        assert!(ok);
        assert!(f.settings.watch);
        assert!(f.settings.auto, "auto indicator is preserved, not enabled by enable_watch");
        assert!(!f.settings.alerts);
        assert!(!f.settings.background_permission);
        assert_eq!(f.settings.fallback_seconds, 120);
        assert_eq!(f.bound_identity, "wallet:synth-1");
        assert_eq!(f.enrolled_at, 1_000);
        assert!(f.secret_accessible);
        assert_eq!(f.unlock_until, 1_120);

        // clamp min / max, 0 -> default 60
        let (a, _) = enable_watch(&cur, true, 10, "wallet:synth-1", 1_000);
        assert_eq!(a.settings.fallback_seconds, 30);
        assert_eq!(a.unlock_until, 1_030);
        let (b, _) = enable_watch(&cur, true, 900, "wallet:synth-1", 1_000);
        assert_eq!(b.settings.fallback_seconds, 600);
        assert_eq!(b.unlock_until, 1_600);
        let (c, _) = enable_watch(&cur, true, 0, "wallet:synth-1", 1_000);
        assert_eq!(c.settings.fallback_seconds, 60);
        assert_eq!(c.unlock_until, 1_060);
        let (d, _) = enable_watch(&cur, true, 30, "wallet:synth-1", 1_000);
        assert_eq!(d.settings.fallback_seconds, 30);
        let (e, _) = enable_watch(&cur, true, 600, "wallet:synth-1", 1_000);
        assert_eq!(e.settings.fallback_seconds, 600);
        assert!(!e.settings.background_permission);
    }

    #[test]
    fn disable_watch_revokes_secret_and_keeps_unlock_value() {
        let mut f = enabled_file(1_000, 60);
        f.settings.alerts = true;
        let d = disable_watch(&f, 1_010);
        assert!(!d.settings.watch);
        assert!(!d.settings.alerts);
        assert!(!d.secret_accessible);
        assert_eq!(d.unlock_until, 1_060, "unlock_until is unchanged by disable");
        assert_eq!(d.settings.fallback_seconds, 60);
        assert!(d.settings.auto, "disabling watch does not change automatic staking");
        assert_eq!(d.bound_identity, "", "disable clears the stale binding so a changed wallet can be enrolled again");
        assert!(!d.settings.background_permission);
        // re-enabling after revoke requires a fresh owner auth
        let (again, persisted) = enable_watch(&d, false, 60, "wallet:synth-1", 2_000);
        assert!(!persisted);
        assert!(!again.settings.watch);
        assert!(!again.secret_accessible);
        let (again2, persisted2) = enable_watch(&d, true, 60, "wallet:synth-1", 2_000);
        assert!(persisted2);
        assert!(again2.settings.watch);
        assert!(again2.secret_accessible);
        assert_eq!(again2.unlock_until, 2_060);
    }

    #[test]
    fn bind_identity_matches_or_fails_closed() {
        let f = enabled_file(1_000, 60);
        assert!(f.settings.watch && f.secret_accessible);

        // matching identity (trimmed) keeps the enrolment
        let same = bind_identity(&f, "  wallet:synth-1 ");
        assert!(same.settings.watch);
        assert!(same.secret_accessible);
        assert_eq!(same.bound_identity, "wallet:synth-1");
        assert_eq!(same.unlock_until, f.unlock_until);

        // mismatching identity fails closed
        let other = bind_identity(&f, "wallet:other");
        assert!(!other.settings.watch);
        assert!(!other.secret_accessible);
        assert!(!other.settings.alerts);
        assert_eq!(other.unlock_until, 0);
        assert!(!other.settings.background_permission);

        // missing identity fails closed
        let missing = bind_identity(&f, "   ");
        assert!(!missing.settings.watch);
        assert!(!missing.secret_accessible);
        assert_eq!(missing.unlock_until, 0);

        // binding an unbound file records the identity and keeps the enrolment
        let mut unbound = enabled_file(1_000, 60);
        unbound.bound_identity = String::new();
        let bound = bind_identity(&unbound, "wallet:synth-1");
        assert_eq!(bound.bound_identity, "wallet:synth-1");
        assert!(bound.settings.watch);
        assert!(bound.secret_accessible);
        // an empty identity on an unbound file fails closed
        let bound_empty = bind_identity(&unbound, "");
        assert!(!bound_empty.settings.watch);
        assert!(!bound_empty.secret_accessible);
    }

    #[test]
    fn read_poll_never_extends_unlock() {
        let (mut f, ok) = enable_watch(&fresh_file(), true, 60, "wallet:synth-1", 1_000);
        assert!(ok);
        assert_eq!(f.unlock_until, 1_060);
        assert!(f.secret_accessible);

        assert!(read_poll(&mut f, 1_000));
        assert!(read_poll(&mut f, 1_030));
        assert!(read_poll(&mut f, 1_059));
        assert_eq!(f.unlock_until, 1_060, "read polling must never extend unlock_until");
        assert!(f.secret_accessible);
        // repeated polling does not move the deadline
        for t in [1_001u64, 1_010, 1_020, 1_050] {
            assert!(read_poll(&mut f, t));
            assert_eq!(f.unlock_until, 1_060);
        }
        // at the deadline the window is closed and stays closed
        assert!(!read_poll(&mut f, 1_060));
        assert_eq!(f.unlock_until, 1_060);
        assert!(!f.secret_accessible, "secret access closes when the unlock window expires");
        assert!(!read_poll(&mut f, 1_061));
        assert!(!read_poll(&mut f, 1_070));
        assert_eq!(f.unlock_until, 1_060);
        // the watch flag itself is untouched by poll expiry
        assert!(f.settings.watch);
    }

    #[test]
    fn refresh_without_new_block_stays_live() {
        let mut i = base_inputs();
        i.snapshot_at = 2_000;
        i.now = 2_000;
        let st = refresh_without_new_block(&i);
        assert_eq!(st.balance_state, BalanceState::Live);
        assert_eq!(st.indicator, Indicator::Green);
        assert!(st.balance_eligible);
        assert!(!st.eye_open);
        assert_eq!(st.scan_height, Some(58_301));
        assert_eq!(st.node_height, Some(58_301));
        assert!(!st.stale);

        // same tip, age exactly at the bound: still fresh
        i.now = 2_180;
        let st2 = refresh_without_new_block(&i);
        assert_eq!(st2.balance_state, BalanceState::Live);
        assert_eq!(st2.indicator, Indicator::Green);

        // past the bound: stale until a refreshed snapshot arrives at the SAME tip
        i.now = 2_181;
        let st3 = refresh_without_new_block(&i);
        assert_eq!(st3.balance_state, BalanceState::Stale);
        assert_eq!(st3.indicator, Indicator::Yellow);
        i.snapshot_at = i.now;
        let st4 = refresh_without_new_block(&i);
        assert_eq!(st4.balance_state, BalanceState::Live);
        assert_eq!(st4.indicator, Indicator::Green);
        assert_eq!(st4.scan_height, Some(58_301), "no new block was needed");
        assert_eq!(st4.last_success_at, Some(2_181));
    }

    // ---- 16. JSON round-trips ---------------------------------------------------------------

    #[test]
    fn settings_file_json_round_trip() {
        let f = enabled_file(1_000, 120);
        assert!(f.settings.watch);
        let js = f.to_json();
        assert!(js.contains("\"watch\":true"));
        assert!(js.contains("\"fallback_seconds\":120"));
        assert!(js.contains("\"background_permission\":false"));
        assert!(js.contains("\"secret_accessible\":true"));
        assert!(js.contains("\"unlock_until\":1120"));
        let back = WatchSettingsFile::from_json(&js).unwrap();
        assert_eq!(back, f);
        assert!(back.settings.watch);
        assert!(back.settings.auto);
        assert_eq!(back.settings.fallback_seconds, 120);
        assert_eq!(back.bound_identity, "wallet:synth-1");
        assert_eq!(back.enrolled_at, 1_000);
        assert!(back.secret_accessible);
        assert_eq!(back.unlock_until, 1_120);

        // disabled file round-trips
        let d = disable_watch(&f, 1_010);
        let back_d = WatchSettingsFile::from_json(&d.to_json()).unwrap();
        assert_eq!(back_d, d);
        assert!(!back_d.settings.watch);
        assert!(!back_d.secret_accessible);
        assert_eq!(back_d.unlock_until, 1_120);

        // fresh default file round-trips
        let def = fresh_file();
        assert_eq!(WatchSettingsFile::from_json(&def.to_json()).unwrap(), def);

        // free-function aliases and whitespace tolerance
        let pretty = format!("  {}\n", settings_file_to_json(&f));
        assert_eq!(settings_file_from_json(&pretty).unwrap(), f);

        // special characters in identity and status text survive escaping
        let mut weird = f.clone();
        weird.bound_identity = "wallet:\"synth\"\\1\n— ü ✓".into();
        assert_eq!(WatchSettingsFile::from_json(&weird.to_json()).unwrap(), weird);
    }

    #[test]
    fn settings_file_json_fails_closed_on_bad_input() {
        assert!(WatchSettingsFile::from_json("").is_err());
        assert!(WatchSettingsFile::from_json("{").is_err());
        assert!(WatchSettingsFile::from_json("[]").is_err());
        assert!(WatchSettingsFile::from_json("{\"version\":2}").is_err());
        assert!(WatchSettingsFile::from_json("{\"settings\":{\"watch\":\"yes\"}}").is_err());
        assert!(WatchSettingsFile::from_json("{\"unlock_until\":-1}").is_err());
        assert!(WatchSettingsFile::from_json("{\"unlock_until\":1.5}").is_err());
        assert!(WatchSettingsFile::from_json("{\"enrolled_at\":1e3}").is_err());
        assert!(WatchSettingsFile::from_json("{\"bound_identity\":7}").is_err());
        assert!(WatchSettingsFile::from_json("{\"settings\":[]}").is_err());
        assert!(WatchSettingsFile::from_json("{\"version\":1} trailing").is_err());

        // background_permission is always forced false on load
        let lifted = WatchSettingsFile::from_json(
            "{\"settings\":{\"watch\":true,\"background_permission\":true},\"bound_identity\":\"wallet:synth-1\",\"secret_accessible\":true,\"unlock_until\":50}",
        )
        .unwrap();
        assert!(!lifted.settings.background_permission);
        assert!(lifted.settings.watch);
        assert!(lifted.secret_accessible);

        // watch=true without a bound identity fails closed
        let orphan = WatchSettingsFile::from_json(
            "{\"settings\":{\"watch\":true,\"alerts\":true},\"secret_accessible\":true,\"unlock_until\":50}",
        )
        .unwrap();
        assert!(!orphan.settings.watch);
        assert!(!orphan.settings.alerts);
        assert!(!orphan.secret_accessible);

        // watch=false never keeps a secret accessible
        let ghost = WatchSettingsFile::from_json(
            "{\"settings\":{\"watch\":false},\"bound_identity\":\"wallet:synth-1\",\"secret_accessible\":true}",
        )
        .unwrap();
        assert!(!ghost.secret_accessible);
        assert!(!ghost.settings.watch);

        // fallback interval is clamped on load
        let clamped = WatchSettingsFile::from_json("{\"settings\":{\"fallback_seconds\":5}}").unwrap();
        assert_eq!(clamped.settings.fallback_seconds, 30);
        let clamped_hi = WatchSettingsFile::from_json("{\"settings\":{\"fallback_seconds\":9999}}").unwrap();
        assert_eq!(clamped_hi.settings.fallback_seconds, 600);
    }

    #[test]
    fn status_json_round_trip_all_states() {
        // Live with full ledger
        let mut i = base_inputs();
        i.screen_locked = false;
        i.spending_locked = false;
        i.now = 5_000;
        i.snapshot_at = 4_950;
        i.ledger = Ledger {
            spendable_atoms: 9_635_430_000,
            immature_atoms: 0,
            bonded_atoms: 140_000_000_000,
            bond_count: 14,
            pending_change_atoms: 5,
            pending_out_atoms: 6,
            deposits_atoms: 2_500_000_000,
            mining_rewards_atoms: 300_000_000,
            staking_rewards_atoms: 400_000_000,
            mining_rewards_immature_atoms: 7,
            staking_rewards_immature_atoms: 8,
            note_count: 3,
        };
        let live = evaluate(&i);
        assert!(live.eye_open);
        let live_js = live.to_json();
        assert!(live_js.contains("\"balance_state\":\"live\""));
        assert!(live_js.contains("\"indicator\":\"green\""));
        assert!(live_js.contains("\"spendable_atoms\":9635430000"));
        assert!(live_js.contains("\"total_atoms\":149635430000"));
        assert!(live_js.contains("\"bond_count\":14"));
        assert!(live_js.contains("\"eye_open\":true"));
        assert!(live_js.contains("[\"spendable\",\"full_view\"]"));
        let live_back = WatchStatus::from_json(&live_js).unwrap();
        assert_eq!(live_back, live);
        assert_eq!(live_back.total_atoms, Some(149_635_430_000));
        assert_eq!(live_back.fields, live_fields());
        assert_eq!(status_from_json(&status_to_json(&live)).unwrap(), live);

        // Stale (lag), Stale (offline), Unavailable, Cached all round-trip
        let mut lag = base_inputs();
        lag.scan_height = 58_300;
        let stale = evaluate(&lag);
        assert_eq!(stale.stale, true);
        let stale_back = WatchStatus::from_json(&stale.to_json()).unwrap();
        assert_eq!(stale_back, stale);
        assert!(stale_back.to_json().contains("\"spendable_atoms\":null"));
        assert!(stale_back.to_json().contains("\"stale\":true"));
        assert!(stale_back.to_json().contains("\"stale_reason\":\"scan behind node\""));

        let mut off = base_inputs();
        off.connected = false;
        let offline = evaluate(&off);
        assert_eq!(WatchStatus::from_json(&offline.to_json()).unwrap(), offline);

        let mut inc = base_inputs();
        inc.view_level = "incoming".into();
        let unavail = evaluate(&inc);
        assert_eq!(WatchStatus::from_json(&unavail.to_json()).unwrap(), unavail);

        let mut dis = base_inputs();
        dis.watch = false;
        let cached = evaluate(&dis);
        let cached_back = WatchStatus::from_json(&cached.to_json()).unwrap();
        assert_eq!(cached_back, cached);
        assert_eq!(cached_back.balance_state, BalanceState::Cached);
        assert!(cached_back.to_json().contains("\"status_text\":\"Cached — monitoring disabled\""));
    }

    #[test]
    fn status_json_escaping_and_errors() {
        let mut st = evaluate(&base_inputs());
        st.status_text = "Live \"quoted\" \\ back\nline\ttab — ✓ \u{0001}".to_string();
        st.stale_reason = Some("reason with \"quotes\" and \\slash".to_string());
        let js = st.to_json();
        assert!(js.contains("\\\"quoted\\\""));
        assert!(js.contains("\\n"));
        assert!(js.contains("\\u0001"));
        let back = WatchStatus::from_json(&js).unwrap();
        assert_eq!(back, st);
        assert_eq!(back.status_text, st.status_text);
        assert_eq!(back.stale_reason, st.stale_reason);

        // hand-written minimal status: optional fields default safely
        let min = WatchStatus::from_json(
            "{\"balance_state\":\"stale\",\"indicator\":\"yellow\",\"status_text\":\"Catching up\"}",
        )
        .unwrap();
        assert_eq!(min.balance_state, BalanceState::Stale);
        assert!(min.stale);
        assert!(!min.balance_eligible);
        assert_eq!(min.spendable_atoms, None);
        assert!(min.fields.iter().all(|(_, s)| *s == "unavailable"));

        // errors
        assert!(WatchStatus::from_json("").is_err());
        assert!(WatchStatus::from_json("null").is_err());
        assert!(WatchStatus::from_json("{\"balance_state\":\"live\"}").is_err());
        assert!(WatchStatus::from_json(
            "{\"balance_state\":\"bogus\",\"indicator\":\"green\",\"status_text\":\"x\"}"
        )
        .is_err());
        assert!(WatchStatus::from_json(
            "{\"balance_state\":\"live\",\"indicator\":\"purple\",\"status_text\":\"x\"}"
        )
        .is_err());
        assert!(WatchStatus::from_json(
            "{\"balance_state\":\"live\",\"indicator\":\"green\",\"status_text\":\"x\",\"spendable_atoms\":1.5}"
        )
        .is_err());
        assert!(WatchStatus::from_json(
            "{\"balance_state\":\"live\",\"indicator\":\"green\",\"status_text\":\"x\",\"spendable_atoms\":\"5\"}"
        )
        .is_err());
        assert!(WatchStatus::from_json(
            "{\"balance_state\":\"live\",\"indicator\":\"green\",\"status_text\":\"x\",\"bond_count\":4294967296}"
        )
        .is_err());
        assert!(WatchStatus::from_json(
            "{\"balance_state\":\"live\",\"indicator\":\"green\",\"status_text\":\"x\",\"fields\":[[\"bogus\",\"full_view\"]]}"
        )
        .is_err());
        assert!(WatchStatus::from_json(
            "{\"balance_state\":\"live\",\"indicator\":\"green\",\"status_text\":\"x\",\"fields\":[[\"spendable\",\"magic\"]]}"
        )
        .is_err());
        assert!(WatchStatus::from_json(
            "{\"balance_state\":\"live\",\"indicator\":\"green\",\"status_text\":\"x\",\"fields\":[1,2]}"
        )
        .is_err());
        assert!(WatchStatus::from_json(
            "{\"balance_state\":\"live\",\"indicator\":\"green\",\"status_text\":\"x\",\"eye_open\":\"yes\"}"
        )
        .is_err());
        assert!(WatchStatus::from_json("{\"balance_state\":\"live\",\"indicator\":\"green\",\"status_text\":\"x\"} {}").is_err());
        // deep nesting is rejected without overflowing the stack
        let deep = "[".repeat(200) + &"]".repeat(200);
        assert!(WatchStatus::from_json(&deep).is_err());

        // unicode escape decoding (including a surrogate pair)
        let uni = WatchStatus::from_json(
            "{\"balance_state\":\"live\",\"indicator\":\"green\",\"status_text\":\"\\u2014 \\ud83d\\ude00\"}",
        )
        .unwrap();
        assert_eq!(uni.status_text, "— 😀");
    }

    #[test]
    fn status_json_u128_round_trip_max() {
        let mut st = evaluate(&base_inputs());
        st.spendable_atoms = Some(u128::MAX);
        st.total_atoms = Some(u128::MAX);
        let back = WatchStatus::from_json(&st.to_json()).unwrap();
        assert_eq!(back.spendable_atoms, Some(u128::MAX));
        assert_eq!(back.total_atoms, Some(u128::MAX));
        assert_eq!(back, st);
        // out-of-range integer for u128 is rejected
        let big = format!(
            "{{\"balance_state\":\"live\",\"indicator\":\"green\",\"status_text\":\"x\",\"spendable_atoms\":{}}}",
            "9".repeat(40)
        );
        assert!(WatchStatus::from_json(&big).is_err());
    }

    #[test]
    fn bonds_provenance_unknown_withholds_bond_figures_and_stays_live() {
        // Live with a verified bond cache: every figure exposed, bonds labelled read_only_verified.
        let mut known = base_inputs();
        known.now = 5_000;
        known.snapshot_at = 4_950;
        known.ledger = Ledger {
            spendable_atoms: 9_635_430_000,
            immature_atoms: 12,
            bonded_atoms: 140_000_000_000,
            bond_count: 14,
            staking_rewards_atoms: 400_000_000,
            deposits_atoms: 2_500_000_000,
            mining_rewards_atoms: 300_000_000,
            note_count: 4,
            ..Ledger::default()
        };
        known.bonds_known = true;
        known.bond_cache_at = 4_900;
        known.bond_cache_height = 58_300;
        let st = evaluate(&known);
        assert_eq!(st.balance_state, BalanceState::Live);
        assert_eq!(st.bonds_source(), "verified_cache");
        assert!(st.bonds_known);
        assert_eq!(st.bond_cache_at, 4_900);
        assert_eq!(st.bond_cache_height, 58_300);
        assert_eq!(st.bonded_atoms, Some(140_000_000_000));
        assert_eq!(st.bond_count, Some(14));
        assert_eq!(st.staking_rewards_atoms, Some(400_000_000));
        assert_eq!(st.total_atoms, Some(9_635_430_000 + 12 + 140_000_000_000));
        assert_eq!(st.fields, live_fields());
        let js = st.to_json();
        assert!(js.contains("\"bonds_known\":true"), "{js}");
        assert!(js.contains("\"bond_cache_at\":4900"), "{js}");
        assert!(js.contains("\"bond_cache_height\":58300"), "{js}");
        assert_eq!(WatchStatus::from_json(&js).unwrap(), st, "provenance round-trips");

        // Scanner reports the bond cache absent/stale (`bonds_known:false`): the full-view
        // figures stay exposed, the bond-derived figures (and the total) are withheld and their
        // provenance is `unavailable` instead of claiming read_only_verified zeros.
        let mut unknown = known.clone();
        unknown.bonds_known = false;
        unknown.bond_cache_at = 0;
        unknown.bond_cache_height = 0;
        let st = evaluate(&unknown);
        assert_eq!(st.balance_state, BalanceState::Live, "a missing bond cache does not hide the live full-view balance");
        assert_eq!(st.indicator, Indicator::Green);
        assert_eq!(st.bonds_source(), "unknown");
        assert!(!st.bonds_known);
        assert_eq!(st.spendable_atoms, Some(9_635_430_000));
        assert_eq!(st.immature_atoms, Some(12));
        assert_eq!(st.deposits_atoms, Some(2_500_000_000));
        assert_eq!(st.mining_rewards_atoms, Some(300_000_000));
        assert_eq!(st.bonded_atoms, None, "unknown bonds are never shown as zero");
        assert_eq!(st.bond_count, None);
        assert_eq!(st.staking_rewards_atoms, None);
        assert_eq!(st.total_atoms, None, "the total includes bonded and is withheld too");
        let find = |name: &str| st.fields.iter().find(|(f, _)| *f == name).map(|(_, s)| *s);
        assert_eq!(find("spendable"), Some("full_view"));
        assert_eq!(find("immature"), Some("full_view"));
        assert_eq!(find("deposits"), Some("full_view"));
        assert_eq!(find("mining_rewards"), Some("full_view"));
        assert_eq!(find("bonded"), Some("unavailable"));
        assert_eq!(find("bond_count"), Some("unavailable"));
        assert_eq!(find("staking_rewards"), Some("unavailable"));
        assert_eq!(find("pending_change"), Some("separate"));
        assert_eq!(find("pending_out"), Some("separate"));
        assert_eq!(st.fields.len(), 9);
        let js = st.to_json();
        assert!(js.contains("\"bonds_known\":false"), "{js}");
        assert!(js.contains("\"bonded_atoms\":null"), "{js}");
        assert!(js.contains("\"bond_cache_at\":null"), "{js}");
        assert!(js.contains("[\"bonded\",\"unavailable\"]"), "{js}");
        assert_eq!(WatchStatus::from_json(&js).unwrap(), st, "unknown provenance round-trips");

        // Non-Live states never expose bond figures: the source is always unavailable.
        let mut stale = known.clone();
        stale.scan_height = 58_300;
        let st = evaluate(&stale);
        assert_eq!(st.balance_state, BalanceState::Stale);
        assert_eq!(st.bonds_source(), "unavailable");
        assert_eq!(st.bonded_atoms, None);
        let mut stale_unknown = unknown.clone();
        stale_unknown.scan_height = 58_300;
        assert_eq!(evaluate(&stale_unknown).bonds_source(), "unavailable");

        // Legacy serialized Live status without the provenance keys: treated as known and the
        // missing fields default to the live provenance for known bonds.
        let legacy = "{\"balance_state\":\"live\",\"indicator\":\"green\",\"status_text\":\"x\",\"spendable_atoms\":5}";
        let back = WatchStatus::from_json(legacy).unwrap();
        assert!(back.bonds_known);
        assert_eq!(back.bond_cache_at, 0);
        assert_eq!(back.bond_cache_height, 0);
        assert_eq!(back.fields, live_fields());
        // Unknown provenance in a serialized Live status without a fields list: provenance is
        // derived from bonds_known, never claiming read_only_verified.
        let legacy_unknown = "{\"balance_state\":\"live\",\"indicator\":\"green\",\"status_text\":\"x\",\"bonds_known\":false}";
        let back = WatchStatus::from_json(legacy_unknown).unwrap();
        assert!(!back.bonds_known);
        assert_eq!(back.bonds_source(), "unknown");
        assert!(back.fields.iter().find(|(f, _)| *f == "bonded").map(|(_, s)| *s) == Some("unavailable"));
        assert!(back.fields.iter().find(|(f, _)| *f == "spendable").map(|(_, s)| *s) == Some("full_view"));
    }
}
