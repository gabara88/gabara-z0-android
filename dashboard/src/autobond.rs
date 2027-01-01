//! autobond.rs - v3.2.0 "Automatic Staking" engine, APPROVAL-MODE fallback.
//!
//! Pure std only: no external crates and no crate-internal imports, so the file compiles
//! standalone (`rustc --edition 2021 --test dashboard/src/autobond.rs`) and can be included
//! with `mod autobond;` / `#[path = "..."] mod autobond;`.
//!
//! Security model (owner-confirmed approval mode):
//!   * Unattended bond-only signing while spending is locked cannot be enforced by the native
//!     wallet today: there is no bond-only key/capability and z0-wallet-rpc has no scoped bond
//!     method. This engine therefore NEVER signs, never submits and never holds owner keys.
//!   * While locked and eligible it creates ONE durable pending proposal, shows
//!     "Approval required" and notifies the owner (notification is the caller's job).
//!   * After the owner completes fresh authentication the preview is refreshed. If anything that
//!     affects the transaction changed, the proposal digest changes and a NEW fresh approval is
//!     required. After confirmation the caller executes the fixed bond plan through the normal
//!     signer (bond + optional same-wallet preparation) and reports the outcome back here.
//!   * A queued proposal is NEVER counted as a bond. Only `mark_confirmed` / `reconcile` (which
//!     require a confirmed chain result) add a Confirmed history entry.
//!   * This engine never creates ordinary sends, never changes beneficiaries or limits, and the
//!     only optional payment it can plan is a same-wallet self-payment that prepares an exact
//!     100 Z0 + fee note. There is no external destination anywhere in this module.
//!   * All amounts are exact integer atoms (1 Z0 = 100,000,000 atoms). No floats are used for
//!     money anywhere: parsing, formatting and planning are exact integer arithmetic.
//!   * `locked_permission == true` (a separately authorised bond-only capability) is NOT
//!     implemented; if it is requested the engine fails closed (Paused, "locked_capability_unavailable").
//!   * `background_permission` is always false and is never persisted or reported as true.

// ---------------------------------------------------------------------------------------------
// Exact integer atoms
// ---------------------------------------------------------------------------------------------

pub const UNIT_ATOMS: u128 = 100_000_000;
pub const BOND_ATOMS: u128 = 100 * UNIT_ATOMS;
pub const THRESHOLD_ATOMS: u128 = 110 * UNIT_ATOMS;
pub const MIN_REMAINDER_AFTER_NONZERO_FEE_ATOMS: u128 = 10 * UNIT_ATOMS;

/// Maximum number of wallet notes a same-wallet preparation payment may consume.
pub const MAX_PREP_INPUTS: usize = 4;
/// Upper bound on the number of notes examined when searching for a preparation subset.
pub const MAX_PREP_CANDIDATES: usize = 1024;
/// Persisted state format version.
pub const STATE_VERSION: u64 = 1;

/// Parse an exact Z0 decimal string into integer atoms.
///
/// Accepted: digits with an optional single fractional part of 1..=8 digits ("110", "0.5",
/// "109.99999999", "110.00000000"). Rejected: empty, sign, whitespace, exponent, commas,
/// more than 8 decimals, a bare "." / ".5" / "5.". Rounding never happens.
pub fn parse_z0_atoms(s: &str) -> Result<u128, String> {
    if s.is_empty() {
        return Err("empty Z0 amount".to_string());
    }
    let bytes = s.as_bytes();
    let mut dot: Option<usize> = None;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'.' {
            if dot.is_some() {
                return Err("invalid Z0 amount: more than one decimal point".to_string());
            }
            dot = Some(i);
        } else if !b.is_ascii_digit() {
            return Err("invalid Z0 amount: only digits and one decimal point are allowed".to_string());
        }
    }
    let (int_part, frac_part) = match dot {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (s, ""),
    };
    if int_part.is_empty() {
        return Err("invalid Z0 amount: missing integer digits".to_string());
    }
    if dot.is_some() && frac_part.is_empty() {
        return Err("invalid Z0 amount: missing fractional digits".to_string());
    }
    if frac_part.len() > 8 {
        return Err("invalid Z0 amount: more than 8 decimal places".to_string());
    }
    let trimmed = int_part.trim_start_matches('0');
    let whole: u128 = if trimmed.is_empty() {
        0
    } else {
        trimmed
            .parse::<u128>()
            .map_err(|_| "invalid Z0 amount: value is too large".to_string())?
    };
    let mut frac: u128 = 0;
    for &b in frac_part.as_bytes() {
        frac = frac * 10 + (b - b'0') as u128;
    }
    for _ in frac_part.len()..8 {
        frac *= 10;
    }
    whole
        .checked_mul(UNIT_ATOMS)
        .and_then(|w| w.checked_add(frac))
        .ok_or_else(|| "invalid Z0 amount: value is too large".to_string())
}

/// Exact decimal Z0 string, trimming trailing fractional zeros ("110" stays "110").
pub fn fmt_z0_atoms(a: u128) -> String {
    let whole = a / UNIT_ATOMS;
    let frac = a % UNIT_ATOMS;
    if frac == 0 {
        return whole.to_string();
    }
    let mut f = format!("{:08}", frac);
    while f.ends_with('0') {
        f.pop();
    }
    format!("{}.{}", whole, f)
}

/// Exact decimal Z0 string with a fixed 8-digit fractional part ("110.00000000").
pub fn fmt_z0_atoms_8(a: u128) -> String {
    format!("{}.{:08}", a / UNIT_ATOMS, a % UNIT_ATOMS)
}

// ---------------------------------------------------------------------------------------------
// States
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoState {
    Off,
    Waiting,
    Paused,
    Approval,
    Pending,
    Confirmed,
    Failed,
}

impl AutoState {
    pub fn as_str(&self) -> &'static str {
        match self {
            AutoState::Off => "off",
            AutoState::Waiting => "waiting",
            AutoState::Paused => "paused",
            AutoState::Approval => "approval",
            AutoState::Pending => "pending",
            AutoState::Confirmed => "confirmed",
            AutoState::Failed => "failed",
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            AutoState::Off => "Off",
            AutoState::Waiting => "Waiting",
            AutoState::Paused => "Paused",
            AutoState::Approval => "Approval required",
            AutoState::Pending => "Pending",
            AutoState::Confirmed => "Confirmed",
            AutoState::Failed => "Failed",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Settings / inputs
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Settings {
    pub enabled: bool,
    /// Owner authorisation valid for THIS wallet identity (set only by `enable`, cleared by
    /// `disable`, identity mismatch or failed closed loads).
    pub authorised: bool,
    /// Approved staking term (default "open").
    pub term: String,
    pub term_approved: bool,
    /// Owner-approved fee limit in atoms. Default 0 = no fee allowed until the owner chooses one.
    pub max_fee_atoms: u128,
    /// MUST remain false in approval mode: there is no enforceable locked bond-only capability.
    pub background_permission: bool,
    /// Wallet identity fingerprint the authorisation is bound to; empty = fresh (unbound).
    pub identity: String,
    pub authorised_at: u64,
    /// Fee amount the owner explicitly acknowledged (audit record, set on a confirmed disclosure).
    pub fee_ack_atoms: u128,
    pub fee_ack_remainder_atoms: Option<u128>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: false,
            authorised: false,
            term: "open".to_string(),
            term_approved: false,
            max_fee_atoms: 0,
            background_permission: false,
            identity: String::new(),
            authorised_at: 0,
            fee_ack_atoms: 0,
            fee_ack_remainder_atoms: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BondInputs {
    /// Setting enabled (seed; authoritative switch is `Settings::enabled`).
    pub auto: bool,
    /// Separately authorised bond-only capability. NOT implemented: true fails closed (Paused).
    pub locked_permission: bool,
    pub authorised: bool,
    pub screen_locked: bool,
    pub spending_locked: bool,
    /// Fresh confirmed scan / chain view.
    pub fresh: bool,
    pub online: bool,
    /// Chain tip / hash matches the confirmed scan.
    pub tip_matches: bool,
    /// Confirmed spendable atoms. Already excludes pending spend and reservations once.
    pub free_spendable_atoms: u128,
    pub immature_atoms: u128,
    pub bonded_atoms: u128,
    /// Reserved by pending spend. DISCLOSURE ONLY: already excluded from `free_spendable_atoms`.
    pub pending_reserved_atoms: u128,
    /// Estimated TOTAL fee (preparation + consolidation + bond creation) in atoms.
    pub fee_atoms: u128,
    pub max_fee_atoms: u128,
    pub attestations: bool,
    /// An exact note of 100 Z0 + fee already exists.
    pub prepared_note: bool,
    /// Owner permits same-wallet self-preparation (never an external payment).
    pub preparation_permitted: bool,
    pub notes_atoms: Vec<u128>,
    pub term_approved: bool,
    pub recovery_pending: bool,
    /// A durable earlier intent has an unresolved broadcast outcome.
    pub prior_intent_unknown: bool,
    /// v3.2.0 Phase 3: the validated machine-readable stake plan terms (patch 11 plan JSON).
    /// When present the engine plans, digests and compares the FULL approval-relevant plan
    /// (bond fee, preparing payment inputs/fee/floor/change, merges, total fee, remaining notes,
    /// plan digest, chain, tip, identity) instead of only the bond fee and note amounts.
    /// `None` keeps the legacy note-based planning used by older tests/states; a legacy plan
    /// can never be committed from a route that requires a validated plan.
    pub approval: Option<ApprovalTerms>,
}

impl Default for BondInputs {
    fn default() -> Self {
        BondInputs {
            auto: false,
            locked_permission: false,
            authorised: true,
            screen_locked: true,
            spending_locked: true,
            fresh: true,
            online: true,
            tip_matches: true,
            free_spendable_atoms: 0,
            immature_atoms: 0,
            bonded_atoms: 0,
            pending_reserved_atoms: 0,
            fee_atoms: 0,
            max_fee_atoms: 0,
            attestations: true,
            prepared_note: false,
            preparation_permitted: false,
            notes_atoms: Vec::new(),
            term_approved: true,
            recovery_pending: false,
            prior_intent_unknown: false,
            approval: None,
        }
    }
}

/// Full approval-relevant terms of a validated CLI stake plan. Every field is exact integer
/// atoms (no floats). Built only from a plan that passed the strict plan-JSON validation.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ApprovalTerms {
    /// Chain name the plan was computed for (`plan.chain`); must equal the wallet network.
    pub chain: String,
    /// Bond creation fee (`--fee`, per bond), atoms.
    pub bond_fee_atoms: u128,
    /// Sender fee per preparing/merge payment (`--send-fee`), atoms.
    pub send_fee_atoms: u128,
    /// A new same-wallet preparing payment is needed for the bond.
    pub prep_required: bool,
    /// Number of input notes of the preparing payment.
    pub prep_input_count: usize,
    /// Atom amounts of the preparing payment's input notes (plan order).
    pub prep_input_atoms: Vec<u128>,
    /// FNV-1a-128 hex over the preparing payment's input notes (commitment or "-" and amount).
    pub prep_inputs_hash: String,
    /// The exact note amount sent to this wallet (`100 Z0 + bond fee`).
    pub prep_to_self_atoms: u128,
    /// Chain fee floor of the preparing payment's shape (0 when no new payment).
    pub prep_fee_floor_atoms: u128,
    /// Statement fee of the preparing payment: send fee + fee floor (0 when no new payment).
    pub prep_payment_fee_atoms: u128,
    /// Change the preparing payment returns to this wallet.
    pub prep_change_atoms: u128,
    /// Number of consolidation merge payments predicted before the preparing payment.
    pub merge_count: usize,
    /// Total input notes of all predicted merges.
    pub merge_input_count: usize,
    /// Total fees of the predicted merges (send fee + floor of each).
    pub merge_fee_atoms: u128,
    /// Total chain fee floors of the predicted merges.
    pub merge_fee_floor_atoms: u128,
    /// Total atoms of all merge inputs.
    pub merge_input_total_atoms: u128,
    /// All fees of the plan: bond fee + preparing payment fee + merge fees.
    pub total_fee_atoms: u128,
    /// Unspent, unlocked notes after the plan (atoms, ascending).
    pub notes_after_atoms: Vec<u128>,
    /// Sum of `notes_after_atoms`.
    pub remaining_after_atoms: u128,
    /// SHA3-256 hex of the CLI plan (`plan_digest`).
    pub plan_digest: String,
    /// Owner-approved fee limit (`settings.max_fee_atoms`) the plan was validated against.
    pub fee_limit_atoms: u128,
    /// Chain tip height when the CLI planned the preview.
    pub tip_height: u64,
    /// Witness reference height the plan reported for a creation built now.
    pub reference_height: Option<u64>,
}

impl ApprovalTerms {
    /// Whether the terms are internally consistent. Never trusts a caller: every arithmetic
    /// relation the CLI plan guarantees is re-checked here before a plan can be committed.
    pub fn wellformed(&self, ins: &BondInputs) -> bool {
        if self.chain.trim().is_empty() || self.chain.len() > 32 {
            return false;
        }
        if self.plan_digest.len() != 64 || !self.plan_digest.bytes().all(|c| c.is_ascii_hexdigit()) {
            return false;
        }
        if self.prep_inputs_hash.len() != 32 || !self.prep_inputs_hash.bytes().all(|c| c.is_ascii_hexdigit()) {
            return false;
        }
        let Some(need) = BOND_ATOMS.checked_add(self.bond_fee_atoms) else { return false };
        if need != self.prep_to_self_atoms {
            return false;
        }
        let Some(payment_fee) = self.send_fee_atoms.checked_add(self.prep_fee_floor_atoms) else { return false };
        if payment_fee != self.prep_payment_fee_atoms {
            return false;
        }
        // Each merge pays send_fee + its chain floor.
        let Some(merge_expect) = self.send_fee_atoms.checked_mul(self.merge_count as u128).and_then(|x| x.checked_add(self.merge_fee_floor_atoms)) else { return false };
        if merge_expect != self.merge_fee_atoms {
            return false;
        }
        let prep_fee_part = if self.prep_required { self.prep_payment_fee_atoms } else { 0 };
        let Some(total) = self.bond_fee_atoms.checked_add(prep_fee_part).and_then(|x| x.checked_add(self.merge_fee_atoms)) else { return false };
        if total != self.total_fee_atoms || total != ins.fee_atoms {
            return false;
        }
        if self.prep_required {
            if self.prep_input_count == 0 || self.prep_input_count > MAX_PREP_INPUTS {
                return false;
            }
            if self.prep_input_atoms.len() != self.prep_input_count {
                return false;
            }
            let mut sum: u128 = 0;
            for &a in &self.prep_input_atoms {
                if a == 0 {
                    return false;
                }
                let Some(s) = sum.checked_add(a) else { return false };
                sum = s;
            }
            let Some(parts) = self.prep_to_self_atoms.checked_add(self.prep_payment_fee_atoms).and_then(|x| x.checked_add(self.prep_change_atoms)) else { return false };
            if sum != parts {
                return false;
            }
        } else {
            // Exact prepared note: no new payment, no change, no merge.
            if self.prep_payment_fee_atoms != 0 || self.prep_fee_floor_atoms != 0 || self.prep_change_atoms != 0 {
                return false;
            }
            if self.merge_count != 0 || self.merge_fee_atoms != 0 || self.merge_fee_floor_atoms != 0 {
                return false;
            }
            if self.prep_input_count != 1 || self.prep_input_atoms != vec![need] {
                return false;
            }
        }
        if self.notes_after_atoms.len() > 4096 {
            return false;
        }
        let mut sum: u128 = 0;
        let mut prev: u128 = 0;
        for (i, &n) in self.notes_after_atoms.iter().enumerate() {
            if n == 0 || (i > 0 && n < prev) {
                return false;
            }
            prev = n;
            let Some(s) = sum.checked_add(n) else { return false };
            sum = s;
        }
        sum == self.remaining_after_atoms
    }
}

/// What a stake result recorded about the preparing or merge payments it submitted.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RecordedPayment {
    pub id: String,
    /// `"stake_preparation"` or `"consolidation"`.
    pub kind: String,
    pub amount_atoms: u128,
    pub fee_atoms: u128,
    pub change_atoms: u128,
    pub reference_height: u64,
    pub valid_until_height: u64,
    pub unconfirmed: bool,
}

/// What a stake result recorded about a created bond.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RecordedBond {
    pub index: Option<u64>,
    /// Stake-pool id (submitbond answer, or the expected stake id when the answer was lost).
    pub id: String,
    pub commitment: String,
    pub reference_height: u64,
    pub amount_atoms: u128,
    pub fee_atoms: u128,
    pub unconfirmed: bool,
}

/// Durable summary of the stake result JSON the watcher/reconcile read for an intent.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct OutcomeRecord {
    pub ok: bool,
    pub phase: String,
    pub submitted: bool,
    pub complete: bool,
    pub error: Option<String>,
    pub plan_digest: Option<String>,
    pub fees_paid_atoms: u128,
    pub bonds: Vec<RecordedBond>,
    pub prep_payments: Vec<RecordedPayment>,
    pub merges: Vec<RecordedPayment>,
    /// Creation deadline of an unconfirmed bond (`reference_height + payment_window + 1`).
    pub bond_deadline_height: Option<u64>,
    /// Prep payment finality learned from the public node RPC (`gettxstatus`).
    pub prep_final: bool,
    pub prep_final_height: Option<u64>,
    pub prep_checked_at: u64,
    pub recorded_at: u64,
    /// `"watcher"`, `"reconcile"`, `"dismiss"` or `"prepare"`.
    pub source: String,
    /// Node-reported conflict surfaced by reconcile (e.g. several new 100 Z0 bonds).
    pub conflict: Option<String>,
}

/// Verified evidence the dismiss route computed for an unresolved intent.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DismissEvidence {
    /// `"dismissed"` (money may have moved / outcome unknown) or `"failed"` (provably no money moved).
    pub state: String,
    /// Route-computed reason/evidence summary (no secrets).
    pub note: String,
    pub prep_payment_ids: Vec<String>,
    pub merge_payment_ids: Vec<String>,
    pub prep_fee_atoms: u128,
    pub merge_fee_atoms: u128,
    pub prep_to_self_atoms: u128,
    pub fees_paid_atoms: u128,
    pub recorded_bond_index: Option<u64>,
    pub recorded_bond_commitment: Option<String>,
    pub recorded_bond_id: Option<String>,
    /// Baseline of exact 100 Z0 bond indices in the fresh cached bonds list (at dismissal).
    pub baseline_known: bool,
    pub baseline_idx: Vec<u64>,
    /// Owner chose to stop automatic staking after this dismissal.
    pub stop_after_prep: bool,
}

/// A dismissed / provably-failed intent kept so a late matching bond is surfaced (never
/// silently double counted) by reconcile.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DismissedIntent {
    pub intent_id: u64,
    pub at: u64,
    /// `"dismissed"` or `"failed"`.
    pub state: String,
    pub baseline_known: bool,
    pub baseline_idx: Vec<u64>,
    pub recorded_bond_index: Option<u64>,
    pub recorded_bond_commitment: Option<String>,
    pub recorded_bond_id: Option<String>,
    pub fee_atoms: u128,
    pub prep_fee_atoms: u128,
    pub prep_payment_ids: Vec<String>,
    /// Set when reconcile surfaced a late bond: (index, height, matched_by_recorded_index, at).
    pub late_bond: Option<LateBond>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LateBond {
    pub index: u64,
    pub height: Option<u64>,
    pub matched: bool,
    pub at: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Eval {
    pub state: AutoState,
    /// Machine code: ok / disabled / below_threshold / offline / stale / tip_mismatch / recovery /
    /// unknown_outcome / pending / fee_exceeds_limit / remainder_disclosure / preparation_required /
    /// insufficient_for_fee / not_authorised / term_not_approved / approval_required /
    /// locked_capability_unavailable.
    pub reason: String,
    pub message: String,
    pub next_action: String,
    /// settings.enabled && ins.auto (the visible automatic-staking switch).
    pub auto: bool,
    /// Policy preconditions pass and a bond is warranted (still requires owner approval).
    pub eligible: bool,
    /// BOND_ATOMS when eligible, otherwise 0.
    pub bond_atoms: u128,
    pub fee_atoms: u128,
    pub total_fee_atoms: u128,
    /// free_spendable - 100 Z0 - fee when eligible.
    pub remaining_after_atoms: Option<u128>,
    pub prep_required: bool,
    /// 100 Z0 + fee (same-wallet self payment) when prep_required, else 0.
    pub prep_self_payment_atoms: u128,
    pub fee_exceeds_limit: bool,
    pub remainder_below_ten: bool,
    /// Nonzero fee reducing the remainder below 10 Z0, or fee over the approved limit.
    pub disclosure_required: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SelfPayment {
    pub input_atoms: Vec<u128>,
    /// Value of the exact note sent to the SAME wallet (100 Z0 + fee).
    pub to_self_atoms: u128,
    /// Leftover returned to the SAME wallet as change.
    pub change_atoms: u128,
    // ---- additive Phase 3 approval fields (legacy note-based plans: zero/empty) ----
    /// Statement fee of the preparing payment (`send_fee + fee floor`).
    pub fee_atoms: u128,
    /// Chain fee floor of the preparing payment's shape.
    pub fee_floor_atoms: u128,
    /// Number of consolidation merge payments predicted before this preparing payment.
    pub merge_count: usize,
    /// Total fees of the predicted merges.
    pub merge_fee_atoms: u128,
    /// Total atoms of all merge inputs.
    pub merge_input_total_atoms: u128,
    /// FNV-1a-128 hex over the input notes (commitment or "-" and amount).
    pub inputs_hash: String,
}

impl SelfPayment {
    fn legacy(input_atoms: Vec<u128>, to_self_atoms: u128, change_atoms: u128) -> SelfPayment {
        SelfPayment { input_atoms, to_self_atoms, change_atoms, fee_atoms: 0, fee_floor_atoms: 0, merge_count: 0, merge_fee_atoms: 0, merge_input_total_atoms: 0, inputs_hash: String::new() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BondPlan {
    pub bond_atoms: u128,
    /// Bond creation fee (legacy plans: the only fee).
    pub fee_atoms: u128,
    pub prep: Option<SelfPayment>,
    pub remaining_after_atoms: u128,
    pub notes_after: Vec<u128>,
    // ---- additive Phase 3 approval fields (legacy plans: defaults) ----
    /// All fees of the plan: bond fee + preparing payment fee + merge fees.
    pub total_fee_atoms: u128,
    /// A new same-wallet preparing payment is needed.
    pub prep_required: bool,
    /// CLI plan digest (SHA3-256 hex); empty for legacy plans.
    pub plan_digest: String,
    /// Chain name the plan was computed for.
    pub chain: String,
    /// Full approval terms (None for legacy note-based plans).
    pub approval: Option<ApprovalTerms>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntentState {
    Proposed,
    Approved,
    Submitting,
    Broadcast,
    Pending,
    Confirmed,
    Failed,
    Unknown,
    Cancelled,
    Stopped,
    /// The same-wallet preparing payment (or merge) was submitted but no bond creation is
    /// recorded: "prep_paid_bond_missing". Never auto-creates another bond or preparation
    /// payment; only a matching new bond confirms it, verified evidence dismisses it.
    PrepPaid,
}

impl IntentState {
    pub fn as_str(&self) -> &'static str {
        match self {
            IntentState::Proposed => "proposed",
            IntentState::Approved => "approved",
            IntentState::Submitting => "submitting",
            IntentState::Broadcast => "broadcast",
            IntentState::Pending => "pending",
            IntentState::Confirmed => "confirmed",
            IntentState::Failed => "failed",
            IntentState::Unknown => "unknown",
            IntentState::Cancelled => "cancelled",
            IntentState::Stopped => "stopped",
            IntentState::PrepPaid => "prep_paid",
        }
    }
    pub fn parse(s: &str) -> Option<IntentState> {
        match s {
            "proposed" => Some(IntentState::Proposed),
            "approved" => Some(IntentState::Approved),
            "submitting" => Some(IntentState::Submitting),
            "broadcast" => Some(IntentState::Broadcast),
            "pending" => Some(IntentState::Pending),
            "confirmed" => Some(IntentState::Confirmed),
            "failed" => Some(IntentState::Failed),
            "unknown" => Some(IntentState::Unknown),
            "cancelled" => Some(IntentState::Cancelled),
            "stopped" => Some(IntentState::Stopped),
            "prep_paid" | "prep_paid_bond_missing" => Some(IntentState::PrepPaid),
            _ => None,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            IntentState::Proposed => "Approval required",
            IntentState::Approved => "Approved",
            IntentState::Submitting => "Submitting",
            IntentState::Broadcast => "Broadcast - awaiting confirmation",
            IntentState::Pending => "Pending confirmation",
            IntentState::Confirmed => "Confirmed",
            IntentState::Failed => "Failed",
            IntentState::Unknown => "Outcome unknown - reconcile",
            IntentState::Cancelled => "Cancelled",
            IntentState::Stopped => "Stopped",
            IntentState::PrepPaid => "Prepared payment paid - bond missing",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Intent {
    pub id: u64,
    pub created_at: u64,
    pub state: IntentState,
    /// Digest (hex FNV-1a 128) of the transaction-affecting inputs the proposal was based on.
    pub input_digest: String,
    pub plan: BondPlan,
    pub approved_at: Option<u64>,
    pub fresh_auth_at_approval: bool,
    pub preview_matches_original: bool,
    pub broadcast_txid: Option<String>,
    pub broadcast_at: Option<u64>,
    /// Number of broadcasts recorded for this intent. Never exceeds 1; replacements are refused.
    pub broadcast_count: u32,
    pub confirmed_at: Option<u64>,
    pub confirmed_height: Option<u64>,
    pub failure: Option<String>,
    pub next_action: String,
    /// Chain tip hash the proposal was prepared against (bound into the digest).
    pub tip_hash: String,
    // ---- additive Phase 3 approval fields ----
    /// Run id of the approved prepared preview (`intent:nonce`); empty for legacy intents.
    pub run_id: String,
    /// Durable summary of the stake result JSON (None for legacy intents or before a result).
    pub outcome: Option<OutcomeRecord>,
    /// Node-reported conflict kept on the intent (several new bonds, mismatching result index).
    pub conflict: Option<String>,
    /// When the intent entered PrepPaid (0 = never).
    pub prep_paid_at: u64,
}

#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub id: u64,
    pub at: u64,
    /// "confirmed" | "failed" | "stopped" | "dismissed" | "late_bond".
    pub state: String,
    pub amount_atoms: u128,
    pub fee_atoms: u128,
    pub prep_atoms: u128,
    pub confirmed_height: Option<u64>,
    pub next_action: String,
    pub note: String,
    // ---- additive Phase 3 approval fields ----
    /// Total fees paid (bond fee + preparing/merge payment fees).
    pub total_fee_atoms: u128,
    pub prep_fee_atoms: u128,
    pub merge_fee_atoms: u128,
    pub bond_index: Option<u64>,
    pub bond_id: Option<String>,
    pub bond_reference: Option<u64>,
    pub plan_digest: String,
    pub prep_payment_ids: Vec<String>,
    pub merge_payment_ids: Vec<String>,
}

impl HistoryEntry {
    #[allow(clippy::too_many_arguments)]
    pub fn new(id: u64, at: u64, state: &str, amount_atoms: u128, fee_atoms: u128, prep_atoms: u128, confirmed_height: Option<u64>, next_action: &str, note: String) -> HistoryEntry {
        HistoryEntry {
            id,
            at,
            state: state.to_string(),
            amount_atoms,
            fee_atoms,
            prep_atoms,
            confirmed_height,
            next_action: next_action.to_string(),
            note,
            total_fee_atoms: fee_atoms,
            prep_fee_atoms: 0,
            merge_fee_atoms: 0,
            bond_index: None,
            bond_id: None,
            bond_reference: None,
            plan_digest: String::new(),
            prep_payment_ids: Vec::new(),
            merge_payment_ids: Vec::new(),
        }
    }
}

/// Archive of confirmed bond transactions (intent id -> txid/height) so a reconfirmation after a
/// reorg is recognised as the SAME bond and a foreign txid is never adopted.
#[derive(Clone, Debug)]
pub struct ConfirmedTx {
    pub intent_id: u64,
    pub txid: Option<String>,
    pub height: Option<u64>,
    pub amount_atoms: u128,
}

// ---------------------------------------------------------------------------------------------
// JSON value (own tiny writer + parser; integer atoms only, never floats for money)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum J {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    pub(crate) fn u(v: u128) -> J {
        J::Num(v.to_string())
    }
    pub(crate) fn ou(v: Option<u128>) -> J {
        v.map(J::u).unwrap_or(J::Null)
    }
    pub(crate) fn u64(v: u64) -> J {
        J::Num(v.to_string())
    }
    pub(crate) fn ou64(v: Option<u64>) -> J {
        v.map(J::u64).unwrap_or(J::Null)
    }
    pub(crate) fn s(v: &str) -> J {
        J::Str(v.to_string())
    }
    pub(crate) fn os(v: &Option<String>) -> J {
        v.as_deref().map(J::s).unwrap_or(J::Null)
    }
    pub(crate) fn get(&self, key: &str) -> Option<&J> {
        if let J::Obj(v) = self {
            v.iter().rev().find(|(k, _)| k == key).map(|(_, x)| x)
        } else {
            None
        }
    }
    pub(crate) fn as_bool(&self) -> Option<bool> {
        if let J::Bool(b) = self {
            Some(*b)
        } else {
            None
        }
    }
    pub(crate) fn as_u128(&self) -> Option<u128> {
        if let J::Num(raw) = self {
            if !raw.is_empty() && raw.bytes().all(|c| c.is_ascii_digit()) {
                return raw.parse::<u128>().ok();
            }
        }
        None
    }
    pub(crate) fn as_u64(&self) -> Option<u64> {
        self.as_u128().and_then(|v| u64::try_from(v).ok())
    }
    pub(crate) fn as_str(&self) -> Option<&str> {
        if let J::Str(s) = self {
            Some(s.as_str())
        } else {
            None
        }
    }
    pub(crate) fn as_arr(&self) -> Option<&[J]> {
        if let J::Arr(a) = self {
            Some(a.as_slice())
        } else {
            None
        }
    }
    fn write(&self, o: &mut String) {
        match self {
            J::Null => o.push_str("null"),
            J::Bool(b) => o.push_str(if *b { "true" } else { "false" }),
            J::Num(raw) => o.push_str(raw),
            J::Str(s) => write_json_str(o, s),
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
                    write_json_str(o, k);
                    o.push(':');
                    x.write(o);
                }
                o.push('}');
            }
        }
    }
    pub(crate) fn dump(&self) -> String {
        let mut o = String::new();
        self.write(&mut o);
        o
    }
    /// Build an object from owned pairs (helper for the new approval JSON views).
    pub(crate) fn obj(v: Vec<(&str, J)>) -> J {
        J::Obj(v.into_iter().map(|(k, x)| (k.to_string(), x)).collect())
    }
}

fn write_json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

struct JsonParser<'a> {
    b: &'a [u8],
    i: usize,
    depth: usize,
}

pub(crate) fn parse_json(s: &str) -> Result<J, String> {
    let mut p = JsonParser { b: s.as_bytes(), i: 0, depth: 0 };
    p.skip_ws();
    let v = p.value()?;
    p.skip_ws();
    if p.i != p.b.len() {
        return Err(format!("trailing characters in JSON at byte {}", p.i));
    }
    Ok(v)
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn expect(&mut self, c: u8) -> Result<(), String> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("expected '{}' in JSON at byte {}", c as char, self.i))
        }
    }
    fn lit(&mut self, w: &[u8]) -> Result<(), String> {
        if self.b.len() >= self.i + w.len() && &self.b[self.i..self.i + w.len()] == w {
            self.i += w.len();
            Ok(())
        } else {
            Err(format!("invalid JSON literal at byte {}", self.i))
        }
    }
    fn value(&mut self) -> Result<J, String> {
        if self.depth > 96 {
            return Err("JSON nesting too deep".to_string());
        }
        self.skip_ws();
        match self.peek() {
            None => Err("unexpected end of JSON".to_string()),
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(J::Str(self.string()?)),
            Some(b't') => {
                self.lit(b"true")?;
                Ok(J::Bool(true))
            }
            Some(b'f') => {
                self.lit(b"false")?;
                Ok(J::Bool(false))
            }
            Some(b'n') => {
                self.lit(b"null")?;
                Ok(J::Null)
            }
            Some(c) if c == b'-' || c.is_ascii_digit() => self.number(),
            Some(c) => Err(format!("unexpected byte 0x{:02x} in JSON at {}", c, self.i)),
        }
    }
    fn object(&mut self) -> Result<J, String> {
        self.depth += 1;
        if let Err(e) = self.expect(b'{') {
            self.depth -= 1;
            return Err(e);
        }
        let mut out: Vec<(String, J)> = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            self.depth -= 1;
            return Ok(J::Obj(out));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                self.depth -= 1;
                return Err(format!("expected JSON object key at byte {}", self.i));
            }
            let k = match self.string() {
                Ok(k) => k,
                Err(e) => {
                    self.depth -= 1;
                    return Err(e);
                }
            };
            self.skip_ws();
            if let Err(e) = self.expect(b':') {
                self.depth -= 1;
                return Err(e);
            }
            let v = match self.value() {
                Ok(v) => v,
                Err(e) => {
                    self.depth -= 1;
                    return Err(e);
                }
            };
            if let Some(slot) = out.iter_mut().find(|(ek, _)| ek == &k) {
                slot.1 = v;
            } else {
                out.push((k, v));
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b'}') => {
                    self.i += 1;
                    self.depth -= 1;
                    return Ok(J::Obj(out));
                }
                _ => {
                    self.depth -= 1;
                    return Err(format!("expected ',' or '}}' in JSON at byte {}", self.i));
                }
            }
        }
    }
    fn array(&mut self) -> Result<J, String> {
        self.depth += 1;
        if let Err(e) = self.expect(b'[') {
            self.depth -= 1;
            return Err(e);
        }
        let mut out: Vec<J> = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            self.depth -= 1;
            return Ok(J::Arr(out));
        }
        loop {
            match self.value() {
                Ok(v) => out.push(v),
                Err(e) => {
                    self.depth -= 1;
                    return Err(e);
                }
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b']') => {
                    self.i += 1;
                    self.depth -= 1;
                    return Ok(J::Arr(out));
                }
                _ => {
                    self.depth -= 1;
                    return Err(format!("expected ',' or ']' in JSON at byte {}", self.i));
                }
            }
        }
    }
    fn hex4(&mut self) -> Result<u32, String> {
        if self.i + 4 > self.b.len() {
            return Err("truncated \\u escape".to_string());
        }
        let mut v: u32 = 0;
        for _ in 0..4 {
            let c = self.b[self.i];
            self.i += 1;
            let d = match c {
                b'0'..=b'9' => (c - b'0') as u32,
                b'a'..=b'f' => (c - b'a' + 10) as u32,
                b'A'..=b'F' => (c - b'A' + 10) as u32,
                _ => return Err("invalid \\u escape".to_string()),
            };
            v = v * 16 + d;
        }
        Ok(v)
    }
    fn string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let c = self.peek().ok_or_else(|| "unterminated JSON string".to_string())?;
            match c {
                b'"' => {
                    self.i += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.i += 1;
                    let e = self.peek().ok_or_else(|| "unterminated JSON escape".to_string())?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let u1 = self.hex4()?;
                            if (0xD800..=0xDBFF).contains(&u1) {
                                if self.peek() != Some(b'\\') {
                                    return Err("lone high surrogate in JSON string".to_string());
                                }
                                self.i += 1;
                                if self.peek() != Some(b'u') {
                                    return Err("bad surrogate pair in JSON string".to_string());
                                }
                                self.i += 1;
                                let u2 = self.hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&u2) {
                                    return Err("bad surrogate pair in JSON string".to_string());
                                }
                                let cp = 0x10000 + ((u1 - 0xD800) << 10) + (u2 - 0xDC00);
                                out.push(char::from_u32(cp).ok_or_else(|| "bad code point".to_string())?);
                            } else if (0xDC00..=0xDFFF).contains(&u1) {
                                return Err("lone low surrogate in JSON string".to_string());
                            } else {
                                out.push(char::from_u32(u1).ok_or_else(|| "bad code point".to_string())?);
                            }
                        }
                        _ => return Err(format!("invalid JSON escape at byte {}", self.i)),
                    }
                }
                0x00..=0x1F => return Err("unescaped control character in JSON string".to_string()),
                _ => {
                    let start = self.i;
                    let len = if c < 0x80 {
                        1
                    } else if c >> 5 == 0b110 {
                        2
                    } else if c >> 4 == 0b1110 {
                        3
                    } else if c >> 3 == 0b11110 {
                        4
                    } else {
                        return Err("invalid UTF-8 in JSON string".to_string());
                    };
                    if start + len > self.b.len() {
                        return Err("truncated UTF-8 in JSON string".to_string());
                    }
                    let chunk = std::str::from_utf8(&self.b[start..start + len])
                        .map_err(|_| "invalid UTF-8 in JSON string".to_string())?;
                    out.push_str(chunk);
                    self.i += len;
                }
            }
        }
    }
    fn number(&mut self) -> Result<J, String> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        let ds = self.i;
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.i += 1;
        }
        if self.i == ds {
            return Err(format!("invalid JSON number at byte {}", start));
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            let fs = self.i;
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
            if self.i == fs {
                return Err(format!("invalid JSON number fraction at byte {}", start));
            }
        }
        if matches!(self.peek(), Some(b'e') | Some(b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.i += 1;
            }
            let es = self.i;
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
            if self.i == es {
                return Err(format!("invalid JSON number exponent at byte {}", start));
            }
        }
        let raw = std::str::from_utf8(&self.b[start..self.i])
            .map_err(|_| "invalid JSON number encoding".to_string())?;
        Ok(J::Num(raw.to_string()))
    }
}

// ---------------------------------------------------------------------------------------------
// Deterministic input digest (FNV-1a 128, hex) and planning helpers
// ---------------------------------------------------------------------------------------------

const FNV1A_128_OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
const FNV1A_128_PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

pub(crate) fn fnv1a128_hex(bytes: &[u8]) -> String {
    let mut h = FNV1A_128_OFFSET;
    for &b in bytes {
        h ^= b as u128;
        h = h.wrapping_mul(FNV1A_128_PRIME);
    }
    format!("{:032x}", h)
}

fn is_confirmed_state(s: &str) -> bool {
    s.eq_ignore_ascii_case("confirmed")
}

fn norm_indices(mut v: Vec<usize>) -> Vec<usize> {
    v.sort_unstable();
    v
}

fn lex_less(a: &[usize], b: &[usize]) -> bool {
    for (x, y) in a.iter().zip(b.iter()) {
        if x != y {
            return x < y;
        }
    }
    a.len() < b.len()
}

fn ksum_rec(
    cand: &[(u128, usize)],
    k: usize,
    need: u128,
    start: usize,
    sum: u128,
    cur: &mut Vec<usize>,
    best: &mut Option<(u128, Vec<usize>)>,
) {
    let n = cand.len();
    let rem_slots = k - cur.len();
    if rem_slots == 0 {
        if sum >= need {
            let idxs = norm_indices(cur.clone());
            let better = match best {
                None => true,
                Some((bs, bi)) => sum < *bs || (sum == *bs && lex_less(&idxs, bi)),
            };
            if better {
                *best = Some((sum, idxs));
            }
        }
        return;
    }
    if start + rem_slots > n {
        return;
    }
    // Maximum completion available from indices start..n: the largest rem_slots notes.
    let mut mx: Option<u128> = Some(sum);
    for t in 0..rem_slots {
        mx = mx.and_then(|m| m.checked_add(cand[n - 1 - t].0));
    }
    match mx {
        Some(m) if m >= need => {}
        _ => return,
    }
    let last_start = n - rem_slots;
    for i in start..=last_start {
        let v = cand[i].0;
        let ns = match sum.checked_add(v) {
            Some(x) => x,
            None => continue,
        };
        if ns >= need {
            if rem_slots == 1 {
                let mut full = cur.clone();
                full.push(cand[i].1);
                let idxs = norm_indices(full);
                let better = match best {
                    None => true,
                    Some((bs, bi)) => ns < *bs || (ns == *bs && lex_less(&idxs, bi)),
                };
                if better {
                    *best = Some((ns, idxs));
                }
            }
            // With rem_slots > 1 a proper subset already meets `need`; smaller cardinalities were
            // searched first, so extending it can never be the chosen "smallest subset".
            continue;
        }
        cur.push(cand[i].1);
        ksum_rec(cand, k, need, i + 1, ns, cur, best);
        cur.pop();
    }
}

/// Find the smallest subset of at most `MAX_PREP_INPUTS` notes whose sum is >= `need`.
/// "Smallest" = fewest inputs, then least total value, then lowest original note indices.
/// Returns (sorted original indices, exact sum).
fn find_prep_subset(notes: &[u128], need: u128) -> Option<(Vec<usize>, u128)> {
    let n = notes.len();
    if n == 0 {
        return None;
    }
    let mut cand: Vec<(u128, usize)> = notes.iter().cloned().enumerate().map(|(i, v)| (v, i)).collect();
    cand.sort_unstable();
    if cand.len() > MAX_PREP_CANDIDATES {
        // Only the largest notes can help reach `need` within 4 inputs.
        cand = cand.split_off(cand.len() - MAX_PREP_CANDIDATES);
    }
    if cand.iter().any(|&(v, _)| v >= need) {
        // One note is enough: pick the smallest such note (fewest inputs, least value).
        let (v, idx) = *cand.iter().find(|&&(v, _)| v >= need).unwrap();
        return Some((vec![idx], v));
    }
    // Every candidate is below `need`; try 2, 3 then 4 inputs.
    for k in 2..=MAX_PREP_INPUTS.min(cand.len()) {
        let mut best: Option<(u128, Vec<usize>)> = None;
        let mut cur: Vec<usize> = Vec::with_capacity(k);
        ksum_rec(&cand, k, need, 0, 0, &mut cur, &mut best);
        if let Some((sum, idxs)) = best {
            return Some((idxs, sum));
        }
    }
    None
}

/// Plan a same-wallet self-preparation payment: inputs -> (100 Z0 + fee) note to self + change.
fn prep_payment(notes: &[u128], need: u128) -> Option<SelfPayment> {
    let (idxs, sum) = find_prep_subset(notes, need)?;
    let input_atoms: Vec<u128> = idxs.iter().map(|&i| notes[i]).collect();
    Some(SelfPayment::legacy(input_atoms, need, sum.checked_sub(need)?))
}

/// Committable plan for the given inputs (prep=None when no preparation is needed,
/// Some(..) when a same-wallet preparation payment is planned). Returns None when the inputs
/// cannot support a plan.
///
/// When `ins.approval` holds validated CLI plan terms, the plan is built from those terms
/// (bond creation fee, preparing payment inputs/fee/floor/change, merges, total fee, remaining
/// notes, plan digest and chain) so the intent stores and compares the FULL approved plan.
fn plan_for(ins: &BondInputs) -> Option<BondPlan> {
    if let Some(t) = &ins.approval {
        return plan_from_approval(ins, t);
    }
    let fee = ins.fee_atoms;
    let need = BOND_ATOMS.checked_add(fee)?;
    let rem = ins.free_spendable_atoms.checked_sub(need)?;
    if ins.prepared_note {
        let mut notes = ins.notes_atoms.clone();
        notes.sort_unstable();
        let mut notes_after: Vec<u128> = Vec::with_capacity(notes.len());
        let mut consumed = false;
        if let Some(pos) = notes.iter().position(|&n| n == need) {
            for (i, &n) in notes.iter().enumerate() {
                if i != pos {
                    notes_after.push(n);
                }
            }
            consumed = true;
        } else if let Some(pos) = notes.iter().position(|&n| n > need) {
            for (i, &n) in notes.iter().enumerate() {
                if i == pos {
                    let c = n - need;
                    if c > 0 {
                        notes_after.push(c);
                    }
                } else {
                    notes_after.push(n);
                }
            }
            notes_after.sort_unstable();
            consumed = true;
        }
        if !consumed {
            // The caller's note list does not itemise the prepared note; keep it as disclosed.
            notes_after = notes;
        }
        Some(BondPlan {
            bond_atoms: BOND_ATOMS,
            fee_atoms: fee,
            prep: None,
            remaining_after_atoms: rem,
            notes_after,
            total_fee_atoms: fee,
            prep_required: false,
            plan_digest: String::new(),
            chain: String::new(),
            approval: None,
        })
    } else {
        if !ins.preparation_permitted {
            return None;
        }
        let prep = prep_payment(&ins.notes_atoms, need)?;
        let mut notes_after: Vec<u128> = Vec::new();
        let mut consumed = vec![false; ins.notes_atoms.len()];
        for &amt in &prep.input_atoms {
            // Mark one occurrence of each selected input value as consumed.
            if let Some(pos) = ins.notes_atoms.iter().enumerate().position(|(i, &n)| !consumed[i] && n == amt) {
                consumed[pos] = true;
            }
        }
        for (i, &n) in ins.notes_atoms.iter().enumerate() {
            if !consumed[i] {
                notes_after.push(n);
            }
        }
        if prep.change_atoms > 0 {
            notes_after.push(prep.change_atoms);
        }
        notes_after.sort_unstable();
        Some(BondPlan {
            bond_atoms: BOND_ATOMS,
            fee_atoms: fee,
            prep: Some(prep),
            remaining_after_atoms: rem,
            notes_after,
            total_fee_atoms: fee,
            prep_required: true,
            plan_digest: String::new(),
            chain: String::new(),
            approval: None,
        })
    }
}

/// Plan built from validated CLI plan terms (`ins.approval`). Every relation is re-checked
/// here; any inconsistency yields None (not committable).
fn plan_from_approval(ins: &BondInputs, t: &ApprovalTerms) -> Option<BondPlan> {
    if !t.wellformed(ins) {
        return None;
    }
    if !(ins.prepared_note == !t.prep_required && ins.preparation_permitted == t.prep_required) {
        return None;
    }
    let prep = if t.prep_required {
        Some(SelfPayment {
            input_atoms: t.prep_input_atoms.clone(),
            to_self_atoms: t.prep_to_self_atoms,
            change_atoms: t.prep_change_atoms,
            fee_atoms: t.prep_payment_fee_atoms,
            fee_floor_atoms: t.prep_fee_floor_atoms,
            merge_count: t.merge_count,
            merge_fee_atoms: t.merge_fee_atoms,
            merge_input_total_atoms: t.merge_input_total_atoms,
            inputs_hash: t.prep_inputs_hash.clone(),
        })
    } else {
        None
    };
    Some(BondPlan {
        bond_atoms: BOND_ATOMS,
        fee_atoms: t.bond_fee_atoms,
        prep,
        remaining_after_atoms: t.remaining_after_atoms,
        notes_after: t.notes_after_atoms.clone(),
        total_fee_atoms: t.total_fee_atoms,
        prep_required: t.prep_required,
        plan_digest: t.plan_digest.clone(),
        chain: t.chain.clone(),
        approval: Some(t.clone()),
    })
}

/// Display-only placeholder plan for cases where no committable plan exists (e.g. preparation
/// is required but not permitted). Never committable; commit_approval always re-checks policy.
fn display_plan(ins: &BondInputs) -> BondPlan {
    let mut notes = ins.notes_atoms.clone();
    notes.sort_unstable();
    let rem = ins.free_spendable_atoms.saturating_sub(BOND_ATOMS.saturating_add(ins.fee_atoms));
    BondPlan {
        bond_atoms: BOND_ATOMS,
        fee_atoms: ins.fee_atoms,
        prep: None,
        remaining_after_atoms: rem,
        notes_after: notes,
        total_fee_atoms: ins.fee_atoms,
        prep_required: false,
        plan_digest: String::new(),
        chain: String::new(),
        approval: None,
    }
}

/// Canonical digest (32 hex chars) over every field that affects the transaction or its approval.
/// Bound into the proposal: free spendable, total fee, fee limit, sorted notes, prepared-note
/// flag, same-wallet preparation plan, bond amount, approved term, wallet identity and tip hash.
pub fn compute_input_digest(ins: &BondInputs, tip_hash: &str, term: &str, identity: &str) -> String {
    let mut notes = ins.notes_atoms.clone();
    notes.sort_unstable();
    let mut s = String::new();
    s.push_str("autobond-input-digest-v1");
    s.push_str(";free=");
    s.push_str(&ins.free_spendable_atoms.to_string());
    s.push_str(";fee=");
    s.push_str(&ins.fee_atoms.to_string());
    s.push_str(";max_fee=");
    s.push_str(&ins.max_fee_atoms.to_string());
    s.push_str(";bond=");
    s.push_str(&BOND_ATOMS.to_string());
    s.push_str(";prepared_note=");
    s.push_str(if ins.prepared_note { "1" } else { "0" });
    s.push_str(";notes=[");
    for (i, n) in notes.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&n.to_string());
    }
    s.push(']');
    s.push_str(";prep=");
    if ins.prepared_note {
        s.push_str("none");
    } else if ins.preparation_permitted {
        match BOND_ATOMS
            .checked_add(ins.fee_atoms)
            .and_then(|need| prep_payment(&ins.notes_atoms, need))
        {
            Some(prep) => {
                let mut inputs = prep.input_atoms.clone();
                inputs.sort_unstable();
                s.push_str(&prep.to_self_atoms.to_string());
                s.push(':');
                s.push_str(&prep.change_atoms.to_string());
                s.push(':');
                for (i, n) in inputs.iter().enumerate() {
                    if i > 0 {
                        s.push(',');
                    }
                    s.push_str(&n.to_string());
                }
                s.push(':');
                s.push_str(&prep.input_atoms.len().to_string());
            }
            None => s.push_str("impossible"),
        }
    } else {
        s.push_str("not_permitted");
    }
    s.push_str(";term=");
    s.push_str(&term.len().to_string());
    s.push(':');
    s.push_str(term);
    s.push_str(";identity=");
    s.push_str(&identity.len().to_string());
    s.push(':');
    s.push_str(identity);
    s.push_str(";tip=");
    s.push_str(&tip_hash.len().to_string());
    s.push(':');
    s.push_str(tip_hash);
    // Phase 3: when validated CLI plan terms are present, bind the FULL approval-relevant plan
    // into the digest (any change to any of these fields changes the digest and the commit
    // refuses with "inputs changed"). Legacy inputs (approval = None) hash exactly as before.
    if let Some(t) = &ins.approval {
        s.push_str(";approval=v1");
        s.push_str(";chain=");
        s.push_str(&t.chain.len().to_string());
        s.push(':');
        s.push_str(&t.chain);
        s.push_str(&format!(
            ";bond_fee={};send_fee={};prep_required={};prep_count={};prep_to_self={};prep_floor={};prep_fee={};prep_change={};merge_count={};merge_inputs={};merge_fee={};merge_floor={};merge_input_total={};total_fee={};remaining={};tip_height={};ref_height={};fee_limit={};plan_digest=",
            t.bond_fee_atoms,
            t.send_fee_atoms,
            if t.prep_required { "1" } else { "0" },
            t.prep_input_count,
            t.prep_to_self_atoms,
            t.prep_fee_floor_atoms,
            t.prep_payment_fee_atoms,
            t.prep_change_atoms,
            t.merge_count,
            t.merge_input_count,
            t.merge_fee_atoms,
            t.merge_fee_floor_atoms,
            t.merge_input_total_atoms,
            t.total_fee_atoms,
            t.remaining_after_atoms,
            t.tip_height,
            t.reference_height.map(|h| h.to_string()).unwrap_or_else(|| "null".to_string()),
            t.fee_limit_atoms
        ));
        s.push_str(&t.plan_digest.len().to_string());
        s.push(':');
        s.push_str(&t.plan_digest);
        s.push_str(";prep_inputs_hash=");
        s.push_str(&t.prep_inputs_hash.len().to_string());
        s.push(':');
        s.push_str(&t.prep_inputs_hash);
        s.push_str(";prep_input_atoms=[");
        for (i, n) in t.prep_input_atoms.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&n.to_string());
        }
        s.push(']');
        s.push_str(";notes_after=[");
        for (i, n) in t.notes_after_atoms.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&n.to_string());
        }
        s.push(']');
        s.push_str(";has_approval=1");
    }
    fnv1a128_hex(s.as_bytes())
}

/// Human disclosure text for a fee that exceeds the approved limit and/or reduces the remainder
/// below 10 Z0. Empty when no disclosure is required.
pub fn fee_disclosure_text(eval: &Eval, ins: &BondInputs) -> String {
    if !eval.disclosure_required {
        return String::new();
    }
    let fee = fmt_z0_atoms(ins.fee_atoms);
    let max_fee = fmt_z0_atoms(ins.max_fee_atoms);
    let rem_txt = eval
        .remaining_after_atoms
        .map(fmt_z0_atoms)
        .unwrap_or_else(|| "less than 0".to_string());
    match (eval.fee_exceeds_limit, eval.remainder_below_ten) {
        (true, true) => format!(
            "The estimated fee of {} Z0 exceeds the approved fee limit of {} Z0 and would leave {} Z0 after the 100 Z0 bond, less than the 10 Z0 minimum remainder. Confirm the fee and the reduced remainder to approve this bond.",
            fee, max_fee, rem_txt
        ),
        (true, false) => format!(
            "The estimated fee of {} Z0 exceeds the approved fee limit of {} Z0. Confirm the fee to approve this bond.",
            fee, max_fee
        ),
        (false, true) => format!(
            "A fee of {} Z0 would leave {} Z0 after the 100 Z0 bond, less than the 10 Z0 minimum remainder. Confirm the fee and the reduced remainder to approve this bond.",
            fee, rem_txt
        ),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------------------------------------
// Approval preview / commit / events
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ApprovalPreview {
    pub intent_id: u64,
    pub plan: BondPlan,
    pub preview_changed: bool,
    pub fee_disclosure: bool,
    pub disclosure_text: String,
    pub approval_required: bool,
    pub fresh_auth_required: bool,
}

/// Work the caller must execute through the NORMAL signer (bond + optional same-wallet
/// preparation) after an owner approval. The engine never signs or submits by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub intent_id: u64,
    pub plan: BondPlan,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineEvent {
    StopAfterPrep { auto_disabled: bool },
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReconcileOutcome {
    Confirmed,
    Pending,
    Failed,
}

// ---------------------------------------------------------------------------------------------
// Engine
// ---------------------------------------------------------------------------------------------

pub struct Engine {
    pub settings: Settings,
    /// At most ONE active proposal / submission.
    pub pending: Option<Intent>,
    pub history: Vec<HistoryEntry>,
    pub next_id: u64,
    pub seen_manual_conflict: bool,
    /// Durable archive of confirmed bond transactions (reorg / reconfirmation safety).
    pub confirmed_txs: Vec<ConfirmedTx>,
    /// Dismissed / provably-failed intents (late bonds are surfaced against them by reconcile).
    pub dismissed: Vec<DismissedIntent>,
}

impl Default for Engine {
    fn default() -> Self {
        Engine::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        Engine {
            settings: Settings::default(),
            pending: None,
            history: Vec::new(),
            next_id: 1,
            seen_manual_conflict: false,
            confirmed_txs: Vec::new(),
            dismissed: Vec::new(),
        }
    }

    // ----- evaluation (pure) ----------------------------------------------------------------

    fn base_eval(&self, ins: &BondInputs) -> Eval {
        Eval {
            state: AutoState::Off,
            reason: String::new(),
            message: String::new(),
            next_action: String::new(),
            auto: self.settings.enabled && ins.auto,
            eligible: false,
            bond_atoms: 0,
            fee_atoms: ins.fee_atoms,
            total_fee_atoms: ins.fee_atoms,
            remaining_after_atoms: None,
            prep_required: false,
            prep_self_payment_atoms: 0,
            fee_exceeds_limit: false,
            remainder_below_ten: false,
            disclosure_required: false,
        }
    }

    /// Pure evaluation of the policy. No state change. See module docs for the precedence.
    pub fn evaluate(&self, ins: &BondInputs) -> Eval {
        let base = self.base_eval(ins);

        // Rule 1: an in-flight or unresolved durable intent blocks everything (no parallel bonds,
        // no new signatures).
        if let Some(p) = &self.pending {
            match p.state {
                IntentState::Approved | IntentState::Submitting => {
                    return settle(base, AutoState::Pending, "pending",
                        "An approved 100 Z0 bond is awaiting execution and broadcast.",
                        "Submit the approved bond plan and record the broadcast");
                }
                IntentState::Broadcast => {
                    return settle(base, AutoState::Pending, "pending",
                        "A 100 Z0 bond transaction has been broadcast and is awaiting confirmation.",
                        "Wait for confirmation, then rescan and re-evaluate");
                }
                IntentState::Pending => {
                    return settle(base, AutoState::Pending, "pending",
                        "A 100 Z0 bond transaction is unresolved and awaiting confirmation.",
                        "Wait for confirmation or reconcile; do not create another bond");
                }
                IntentState::Unknown => {
                    return settle(base, AutoState::Pending, "unknown_outcome",
                        "The broadcast outcome of the previous 100 Z0 bond is unknown. No new bond can be created until it is reconciled.",
                        "Reconcile the previous bond transaction; no new bond or replacement will be created");
                }
                IntentState::PrepPaid => {
                    return settle(base, AutoState::Pending, "prep_paid_bond_missing",
                        "The same-wallet preparing payment was submitted but no 100 Z0 bond is recorded yet. No new bond or preparing payment is created automatically.",
                        "Wait for the bond to confirm, reconcile against the bonds list, or dismiss with verified evidence");
                }
                _ => {}
            }
        }
        if ins.prior_intent_unknown {
            return settle(base, AutoState::Pending, "unknown_outcome",
                "A previous bond broadcast outcome is unknown. No new bond can be created until it is reconciled.",
                "Reconcile the previous bond transaction; no new bond or replacement will be created");
        }

        // Rule 2: recovery pauses automatic staking.
        if ins.recovery_pending {
            return settle(base, AutoState::Paused, "recovery",
                "Recovery is pending; automatic staking is paused.",
                "Complete recovery first");
        }

        // Rule 3: off.
        if !ins.auto || !self.settings.enabled {
            return settle(base, AutoState::Off, "disabled",
                "Automatic staking is off for this wallet.",
                "None");
        }

        // A stopped (never broadcast) intent must be cleared before anything new is proposed.
        if let Some(p) = &self.pending {
            if p.state == IntentState::Stopped {
                return settle(base, AutoState::Pending, "pending",
                    "A stopped bond intent was never broadcast and must be cleared before a new bond can be proposed.",
                    "Clear the stopped intent");
            }
        }

        // Locked bond-only capability requested: not implemented in this build -> fail closed.
        if ins.locked_permission {
            return settle(base, AutoState::Paused, "locked_capability_unavailable",
                "Locked bond-only signing is not available in this build; unattended automatic staking is paused.",
                "Use per-bond owner approval");
        }

        // Rule 4: connectivity / scan freshness pauses.
        if !ins.online {
            return settle(base, AutoState::Paused, "offline",
                "The node is offline; automatic staking is paused.",
                "Wait for the node to reconnect");
        }
        if !ins.fresh {
            return settle(base, AutoState::Paused, "stale",
                "The confirmed balance scan is stale; automatic staking is paused.",
                "Wait for a fresh confirmed scan");
        }
        if !ins.tip_matches {
            return settle(base, AutoState::Paused, "tip_mismatch",
                "The chain tip does not match the confirmed scan (possible reorg); automatic staking is paused.",
                "Wait for the wallet to resync");
        }

        // Rule 5: threshold on CONFIRMED SPENDABLE only. Immature, bonded and pending-reserved
        // funds are never spendable, and pending_reserved is already excluded from free_spendable
        // so it is never subtracted a second time.
        if ins.free_spendable_atoms < THRESHOLD_ATOMS {
            return settle(base, AutoState::Waiting, "below_threshold",
                "Waiting for confirmed spendable funds to reach 110 Z0.",
                "Wait for more confirmed funds");
        }

        // Rule 6: threshold reached -> plan with fee = ins.fee_atoms (total) and max = ins.max_fee_atoms.
        let free = ins.free_spendable_atoms;
        let fee = ins.fee_atoms;
        let max_fee = ins.max_fee_atoms;
        let mut e = base;
        let need = BOND_ATOMS.checked_add(fee);
        let (rem, prep_required, prep_self, prep_possible) = if let Some(t) = &ins.approval {
            // Phase 3: validated CLI plan terms. `fee` is the plan's TOTAL fee (bond fee +
            // preparing payment fee + merge fees); remaining and preparation details come from
            // the plan, not from a note-sum heuristic.
            let wellformed = t.wellformed(ins);
            let possible = if t.prep_required {
                ins.preparation_permitted && ins.prepared_note == false && wellformed
            } else {
                ins.prepared_note && wellformed
            };
            (Some(t.remaining_after_atoms), t.prep_required, if t.prep_required { t.prep_to_self_atoms } else { 0 }, possible)
        } else {
            let rem = need.and_then(|n| free.checked_sub(n));
            let prep_possible = if ins.prepared_note {
                true
            } else if ins.preparation_permitted {
                need.and_then(|n| prep_payment(&ins.notes_atoms, n)).is_some()
            } else {
                false
            };
            (rem, !ins.prepared_note, if !ins.prepared_note { BOND_ATOMS.saturating_add(fee) } else { 0 }, prep_possible)
        };
        let fee_exceeds_limit = fee > max_fee;
        let remainder_below_ten =
            fee > 0 && rem.map_or(true, |r| r < MIN_REMAINDER_AFTER_NONZERO_FEE_ATOMS);
        e.fee_exceeds_limit = fee_exceeds_limit;
        e.remainder_below_ten = remainder_below_ten;
        e.disclosure_required = fee_exceeds_limit || remainder_below_ten;

        // Note / preparation analysis. The bond is ALWAYS exactly 100 Z0; a fee is never absorbed
        // by changing the denomination.
        e.prep_required = prep_required;
        e.prep_self_payment_atoms = prep_self;

        let eff_authorised = ins.authorised && self.settings.authorised;
        let eff_term_approved = ins.term_approved && self.settings.term_approved;

        if !eff_authorised {
            return settle(e, AutoState::Approval, "not_authorised",
                "Automatic staking authorisation has been revoked or is missing; owner re-authorisation is required.",
                "Re-authorise automatic staking");
        }
        if !eff_term_approved {
            return settle(e, AutoState::Approval, "term_not_approved",
                "The staking term is not approved by the owner.",
                "Approve the staking term");
        }
        if fee_exceeds_limit {
            let eligible = prep_possible && rem.is_some();
            if eligible {
                e.eligible = true;
                e.bond_atoms = BOND_ATOMS;
                e.remaining_after_atoms = rem;
            }
            e.state = AutoState::Approval;
            e.reason = "fee_exceeds_limit".to_string();
            e.message = format!(
                "The estimated fee of {} Z0 exceeds the approved fee limit of {} Z0; owner confirmation of the fee is required.",
                fmt_z0_atoms(fee), fmt_z0_atoms(max_fee)
            );
            e.next_action = "Review and approve the fee and the 100 Z0 bond".to_string();
            return e;
        }
        if !prep_possible {
            e.state = AutoState::Approval;
            e.reason = "preparation_required".to_string();
            e.message = if !ins.preparation_permitted {
                "No single note of 100 Z0 + fee is available and same-wallet note preparation is not permitted.".to_string()
            } else {
                "Confirmed notes cannot form a 100 Z0 + fee note within 4 inputs.".to_string()
            };
            e.next_action = "Approve same-wallet note preparation".to_string();
            return e;
        }
        let r = match rem {
            Some(r) => r,
            None => {
                return settle(e, AutoState::Approval, "insufficient_for_fee",
                    "Confirmed spendable funds do not cover the 100 Z0 bond plus the fee.",
                    "Wait for more confirmed funds");
            }
        };
        e.eligible = true;
        e.bond_atoms = BOND_ATOMS;
        e.remaining_after_atoms = Some(r);
        if remainder_below_ten {
            e.state = AutoState::Approval;
            e.reason = "remainder_disclosure".to_string();
            e.message = if free == THRESHOLD_ATOMS {
                "At exactly 110 Z0 with a nonzero fee, less than 10 Z0 would remain.".to_string()
            } else {
                format!(
                    "A fee of {} Z0 would leave {} Z0 after the 100 Z0 bond, less than the 10 Z0 minimum remainder.",
                    fmt_z0_atoms(fee), fmt_z0_atoms(r)
                )
            };
            e.next_action = "Review and approve the fee and the 100 Z0 bond".to_string();
            return e;
        }
        // Rule 6 authority: in approval mode a bond ALWAYS requires a per-bond owner approval.
        // This holds while spending is locked (no locked bond-only capability exists) and also
        // while the owner happens to hold an unlocked spending session.
        e.state = AutoState::Approval;
        e.reason = "approval_required".to_string();
        e.message = "Approval required: review and approve the 100 Z0 bond.".to_string();
        e.next_action = "Review and approve the 100 Z0 bond".to_string();
        e
    }

    /// Fee / notes / preparation planning. Returns the committable plan, or Err(eval) explaining
    /// why no committable plan exists. Never alters state.
    pub fn plan(&self, ins: &BondInputs) -> Result<BondPlan, Eval> {
        let eval = self.evaluate(ins);
        if eval.state == AutoState::Approval && eval.eligible {
            if let Some(pl) = plan_for(ins) {
                return Ok(pl);
            }
        }
        Err(eval)
    }

    fn digest_for_tip(&self, ins: &BondInputs, tip_hash: &str) -> String {
        compute_input_digest(ins, tip_hash, &self.settings.term, &self.settings.identity)
    }

    // ----- owner authorisation / enable / disable / identity --------------------------------

    /// Enable automatic staking after the caller verified owner authentication.
    /// Sets enabled/authorised/term/max_fee/identity; background_permission stays false.
    pub fn enable(
        &mut self,
        identity: &str,
        term: &str,
        max_fee_atoms: u128,
        term_approved: bool,
        now: u64,
    ) -> Result<(), String> {
        let identity = identity.trim();
        let term = term.trim();
        let term_norm = if term.is_empty() { "open".to_string() } else { term.to_string() };
        if term_norm.len() > 32 || !term_norm.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return Err("invalid staking term".to_string());
        }
        if identity.len() > 256 || identity.chars().any(|c| c.is_control()) {
            return Err("invalid wallet identity".to_string());
        }
        let identity_changed = !self.settings.identity.is_empty() && self.settings.identity != identity;
        if identity_changed {
            if let Some(p) = &self.pending {
                match p.state {
                    IntentState::Approved
                    | IntentState::Submitting
                    | IntentState::Broadcast
                    | IntentState::Pending
                    | IntentState::Unknown
                    | IntentState::PrepPaid => {
                        return Err("cannot change wallet identity while a bond intent is in flight".to_string());
                    }
                    _ => {}
                }
            }
            // A not-yet-approved proposal belongs to the previous identity: cancel it (no signature).
            if let Some(p) = &self.pending {
                if p.state == IntentState::Proposed {
                    self.pending = None;
                }
            }
        }
        self.settings.enabled = true;
        self.settings.authorised = true;
        self.settings.term = term_norm;
        self.settings.term_approved = term_approved;
        if max_fee_atoms != self.settings.max_fee_atoms || identity_changed {
            self.settings.fee_ack_atoms = 0;
            self.settings.fee_ack_remainder_atoms = None;
        }
        self.settings.max_fee_atoms = max_fee_atoms;
        self.settings.identity = identity.to_string();
        self.settings.authorised_at = now;
        self.settings.background_permission = false;
        Ok(())
    }

    /// Disable automatic staking (owner revoke / opt-out).
    /// * enabled=false and authorisation cleared; background_permission stays false.
    /// * A Proposed proposal is cancelled without any signature.
    /// * An approved-but-not-broadcast intent is stopped (never executed, no signature).
    /// * A Broadcast / Pending / Unknown intent is NOT dropped: it stays for reconciliation and
    ///   blocks new proposals.
    pub fn disable(&mut self, now: u64) -> Result<(), String> {
        let _ = now;
        self.settings.enabled = false;
        self.settings.authorised = false;
        self.settings.term_approved = false;
        self.settings.background_permission = false;
        match self.pending.as_mut() {
            Some(p) => match p.state {
                IntentState::Proposed => {
                    self.pending = None;
                }
                IntentState::Approved | IntentState::Submitting => {
                    p.state = IntentState::Stopped;
                    p.next_action = "Automatic staking disabled before broadcast; this intent will not be executed".to_string();
                }
                IntentState::Broadcast | IntentState::Pending | IntentState::Unknown => {
                    p.next_action = "Automatic staking disabled; reconcile the existing broadcast only. No new bond will be created".to_string();
                }
                IntentState::PrepPaid => {
                    p.next_action = "Automatic staking disabled; the preparing payment was submitted. Reconcile or dismiss with verified evidence; no new bond or preparation payment will be created automatically".to_string();
                }
                _ => {}
            },
            None => {}
        }
        Ok(())
    }

    /// Bind the wallet identity fingerprint to a fresh authorisation, or fail closed on mismatch.
    /// * identity empty and enabled -> bind, return true.
    /// * identity already bound and equal -> true.
    /// * identity bound and different -> disable, clear authorisation, cancel a Proposed
    ///   proposal, keep any in-flight intent for reconciliation, return false.
    pub fn bind_identity(&mut self, identity: &str) -> bool {
        let id = identity.trim();
        if id.is_empty() {
            return false;
        }
        if self.settings.identity.is_empty() {
            if self.settings.enabled {
                self.settings.identity = id.to_string();
                return true;
            }
            return false;
        }
        if self.settings.identity == id {
            return true;
        }
        self.settings.enabled = false;
        self.settings.authorised = false;
        self.settings.term_approved = false;
        self.settings.background_permission = false;
        if let Some(p) = &self.pending {
            if p.state == IntentState::Proposed {
                self.pending = None;
            }
        }
        false
    }

    // ----- proposal / approval flow ---------------------------------------------------------

    /// Create ONE durable pending proposal when the policy warrants a bond (state Approval).
    /// Idempotent: concurrent or repeated callers get the same single pending proposal and never a
    /// second one. NEVER signs or submits. Returns evaluate() for the given inputs.
    pub fn queue_proposal(&mut self, ins: &BondInputs, now: u64, tip_hash: &str) -> Result<Eval, String> {
        let eval = self.evaluate(ins);
        if self.pending.is_some() {
            return Ok(eval);
        }
        if eval.state != AutoState::Approval {
            return Ok(eval);
        }
        let plan = plan_for(ins).unwrap_or_else(|| display_plan(ins));
        let digest = self.digest_for_tip(ins, tip_hash);
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        self.pending = Some(Intent {
            id,
            created_at: now,
            state: IntentState::Proposed,
            input_digest: digest,
            plan,
            approved_at: None,
            fresh_auth_at_approval: false,
            preview_matches_original: false,
            broadcast_txid: None,
            broadcast_at: None,
            broadcast_count: 0,
            confirmed_at: None,
            confirmed_height: None,
            failure: None,
            next_action: eval.next_action.clone(),
            tip_hash: tip_hash.to_string(),
            run_id: String::new(),
            outcome: None,
            conflict: None,
            prep_paid_at: 0,
        });
        Ok(self.evaluate(ins))
    }

    /// Refresh the approval preview after fresh owner authentication.
    /// * fresh_auth_ok=false -> Err("reauth required"), nothing changes.
    /// * Inputs changed (digest differs) -> pending plan replaced, approved_at cleared,
    ///   preview_matches_original=false, preview_changed=true, approval_required=true.
    /// * Inputs identical -> preview_changed=false, preview_matches_original=true.
    /// * Refreshed inputs no longer warrant a bond -> preview_changed=true,
    ///   approval_required=false; the pending proposal stays Proposed and commit refuses.
    pub fn prepare_approval(
        &mut self,
        refreshed: &BondInputs,
        fresh_auth_ok: bool,
        now: u64,
    ) -> Result<ApprovalPreview, String> {
        let _ = now;
        let (intent_id, tip_hash, cur_digest) = {
            let p = self.pending.as_ref().ok_or_else(|| "no pending proposal".to_string())?;
            match p.state {
                IntentState::Proposed => {}
                IntentState::Approved | IntentState::Submitting => {
                    return Err("proposal already approved; it cannot be re-prepared".to_string());
                }
                other => {
                    return Err(format!("proposal is {}; it cannot be re-prepared", other.as_str()));
                }
            }
            (p.id, p.tip_hash.clone(), p.input_digest.clone())
        };
        if !fresh_auth_ok {
            return Err("reauth required".to_string());
        }
        let eval = self.evaluate(refreshed);
        let new_digest = self.digest_for_tip(refreshed, &tip_hash);
        let built = plan_for(refreshed);
        let committable = eval.state == AutoState::Approval && eval.eligible && built.is_some();
        let (plan, preview_changed, approval_required) = if committable {
            let pl = built.unwrap();
            let changed = new_digest != cur_digest;
            (pl, changed, true)
        } else {
            let pl = built.unwrap_or_else(|| display_plan(refreshed));
            (pl, true, false)
        };
        if !committable && eval.reason == "below_threshold" {
            self.seen_manual_conflict = true;
        }
        let fee_disclosure = eval.disclosure_required && committable;
        let disclosure = fee_disclosure_text(&eval, refreshed);
        let next_action = eval.next_action.clone();
        let p = self.pending.as_mut().unwrap();
        p.plan = plan.clone();
        p.input_digest = new_digest;
        p.approved_at = None;
        p.preview_matches_original = committable && !preview_changed;
        p.next_action = next_action;
        Ok(ApprovalPreview {
            intent_id,
            plan,
            preview_changed,
            fee_disclosure,
            disclosure_text: disclosure,
            approval_required,
            fresh_auth_required: preview_changed,
        })
    }

    /// Commit the owner's approval. This is the ONLY place an approval is counted, and it only
    /// records state Approved -> Submitting and returns the fixed plan. The caller executes the
    /// plan through the normal signer and reports mark_broadcast / mark_unknown / mark_confirmed.
    pub fn commit_approval(
        &mut self,
        refreshed: &BondInputs,
        fresh_auth_ok: bool,
        owner_confirmed_fee: bool,
        now: u64,
    ) -> Result<Commit, String> {
        {
            let p = self.pending.as_ref().ok_or_else(|| "no pending proposal".to_string())?;
            match p.state {
                IntentState::Proposed => {}
                IntentState::Approved | IntentState::Submitting => {
                    return Err("proposal already approved; execute the pending action instead".to_string());
                }
                other => {
                    return Err(format!("proposal is {} and cannot be approved", other.as_str()));
                }
            }
        }
        if !fresh_auth_ok {
            return Err("reauth required".to_string());
        }
        let eval = self.evaluate(refreshed);
        if eval.state != AutoState::Approval || !eval.eligible {
            let reason = eval.reason.clone();
            if reason == "below_threshold" {
                self.seen_manual_conflict = true;
            }
            // Refuse and drop the reservation: no signature, no input consumed, no bond recorded.
            self.cancel_proposal(&reason, now);
            return Err(format!("bond no longer eligible: {}; proposal cancelled without signing", reason));
        }
        let digest = self.digest_for_tip(refreshed, &self.pending.as_ref().unwrap().tip_hash);
        if self.pending.as_ref().map(|p| p.input_digest.as_str()) != Some(digest.as_str()) {
            return Err("inputs changed; fresh approval required".to_string());
        }
        let plan = match plan_for(refreshed) {
            Some(pl) => pl,
            None => return Err("bond not committable: plan unavailable".to_string()),
        };
        // Phase 3: the full approved plan must equal the plan stored at prepare time (defence in
        // depth beside the digest check: bond fee, preparing payment inputs/fee/floor/change,
        // merges, total fee, remaining notes, plan digest and chain).
        if refreshed.approval.is_some() {
            let stored = &self.pending.as_ref().unwrap().plan;
            if stored.approval.is_none() || stored != &plan {
                return Err("inputs changed; fresh approval required".to_string());
            }
            // The owner-approved fee limit is a hard cap for validated plans: a plan whose total
            // fee exceeds it is refused (owner_confirmed_fee never overrides the cap).
            if let Some(t) = &refreshed.approval {
                if t.total_fee_atoms > refreshed.max_fee_atoms || t.total_fee_atoms > t.fee_limit_atoms {
                    return Err(format!(
                        "fee cap exceeded: the plan's total fee is {} atoms, above the approved fee limit of {} atoms; raise the fee limit with fresh authentication and prepare again",
                        t.total_fee_atoms, refreshed.max_fee_atoms
                    ));
                }
            }
        }
        if eval.disclosure_required && !owner_confirmed_fee {
            let text = fee_disclosure_text(&eval, refreshed);
            return Err(format!("fee disclosure not confirmed by owner: {}", text));
        }
        if eval.prep_required {
            if !refreshed.preparation_permitted || plan.prep.is_none() {
                return Err("preparation_required: same-wallet preparation is not permitted".to_string());
            }
        }
        // Defence in depth: the denomination never changes to absorb a fee.
        if plan.bond_atoms != BOND_ATOMS {
            return Err("bond denomination must be exactly 100 Z0".to_string());
        }
        // With validated plan terms the remainder is the plan's own predicted remaining notes
        // (free notes after the run: notes_after sum), not free - bond - fee; the bond creation
        // fee is the plan's `--fee`, not the total fee.
        let (rem, fee_for_remainder) = match &refreshed.approval {
            Some(t) => {
                let _need = BOND_ATOMS.checked_add(t.bond_fee_atoms).ok_or_else(|| "fee overflow".to_string())?;
                (t.remaining_after_atoms, plan.total_fee_atoms)
            }
            None => {
                let need = BOND_ATOMS.checked_add(plan.fee_atoms).ok_or_else(|| "fee overflow".to_string())?;
                let rem = refreshed
                    .free_spendable_atoms
                    .checked_sub(need)
                    .ok_or_else(|| "insufficient funds for bond plus fee".to_string())?;
                (rem, plan.fee_atoms)
            }
        };
        if rem != plan.remaining_after_atoms {
            return Err("plan remainder mismatch".to_string());
        }
        if plan.remaining_after_atoms < MIN_REMAINDER_AFTER_NONZERO_FEE_ATOMS && fee_for_remainder > 0 && !owner_confirmed_fee {
            return Err("fee leaves less than 10 Z0; owner confirmation of fee and remainder required".to_string());
        }
        let intent_id = self.pending.as_ref().unwrap().id;
        let (fee, disclosed) = (plan.fee_atoms, eval.disclosure_required);
        {
            let p = self.pending.as_mut().unwrap();
            p.plan = plan.clone();
            // Approved -> Submitting in one step; the caller persists and executes through the
            // normal signer before broadcasting.
            p.state = IntentState::Submitting;
            p.approved_at = Some(now);
            p.fresh_auth_at_approval = true;
            p.failure = None;
            p.next_action = "Submit the approved 100 Z0 bond through the normal signer, then record the broadcast".to_string();
        }
        if disclosed {
            self.settings.fee_ack_atoms = fee;
            self.settings.fee_ack_remainder_atoms = Some(rem);
        }
        Ok(Commit { intent_id, plan })
    }

    /// Report the result of a same-wallet preparation self-payment (only when the approved plan
    /// included one). The bond itself is NEVER signed here.
    /// * owner_reauthorised=false -> stop: auto disabled, intent Stopped, history entry appended.
    /// * owner_reauthorised=true -> intent returns to Proposed with prep=None and a new digest;
    ///   a fresh prepare/commit (fresh auth) is required before the bond can be submitted.
    pub fn handle_prep_confirmed(
        &mut self,
        intent_id: u64,
        ins: &BondInputs,
        owner_reauthorised: bool,
        now: u64,
    ) -> Result<EngineEvent, String> {
        let (state, had_prep, to_self, fee) = {
            let p = self.pending.as_ref().ok_or_else(|| "no pending bond intent".to_string())?;
            if p.id != intent_id {
                return Err(format!(
                    "intent id {} does not match pending intent {}",
                    intent_id, p.id
                ));
            }
            (
                p.state,
                p.plan.prep.is_some(),
                p.plan.prep.as_ref().map(|x| x.to_self_atoms).unwrap_or(0),
                p.plan.fee_atoms,
            )
        };
        match state {
            IntentState::Proposed | IntentState::Approved | IntentState::Submitting => {}
            other => {
                return Err(format!(
                    "cannot record a preparation confirmation from state {}",
                    other.as_str()
                ));
            }
        }
        if !owner_reauthorised {
            // Stop after preparation. Fail-closed toward disabling auto: no bond is created and no
            // signature is produced without a fresh fresh-auth approval.
            self.settings.enabled = false;
            self.settings.background_permission = false;
            let _ = self.pending.take();
            let entry = HistoryEntry::new(
                intent_id,
                now,
                "stopped",
                0,
                fee,
                if had_prep { to_self } else { 0 },
                None,
                "None",
                "Automatic staking stopped after the same-wallet preparation payment was confirmed; no bond was created.".to_string(),
            );
            self.push_history(entry);
            return Ok(EngineEvent::StopAfterPrep { auto_disabled: true });
        }
        // Owner re-authorised: the bond needs a NEW prepare/commit on the updated inputs.
        if !had_prep {
            return Err("no preparation payment pending for this intent".to_string());
        }
        if !matches!(state, IntentState::Approved | IntentState::Submitting) {
            return Err("proposal has not been approved; nothing to continue".to_string());
        }
        let (tip, old_plan) = {
            let p = self.pending.as_ref().unwrap();
            (p.tip_hash.clone(), p.plan.clone())
        };
        // Effective inputs after the self-payment confirmed: the prepared note (100 Z0 + fee) now
        // exists, plus the leftover notes and the change.
        let mut eff = ins.clone();
        if !eff.prepared_note {
            let mut notes: Vec<u128> = old_plan.notes_after.clone();
            notes.push(
                old_plan
                    .prep
                    .as_ref()
                    .map(|x| x.to_self_atoms)
                    .unwrap_or_else(|| BOND_ATOMS.saturating_add(old_plan.fee_atoms)),
            );
            notes.sort_unstable();
            eff.notes_atoms = notes;
            eff.prepared_note = true;
        }
        let new_plan = plan_for(&eff)
            .ok_or_else(|| "refreshed inputs do not support the remaining 100 Z0 bond after preparation".to_string())?;
        let new_digest = self.digest_for_tip(&eff, &tip);
        let p = self.pending.as_mut().unwrap();
        p.plan = new_plan;
        p.input_digest = new_digest;
        p.state = IntentState::Proposed;
        p.approved_at = None;
        p.fresh_auth_at_approval = false;
        p.preview_matches_original = false;
        p.next_action = "Fresh owner approval is required for the 100 Z0 bond after preparation was confirmed".to_string();
        Ok(EngineEvent::Nothing)
    }

    // ----- broadcast / confirmation / failure / reconciliation -------------------------------

    /// Record the single broadcast of the approved transaction.
    /// Idempotent for the same txid; a different txid is refused (never a replacement).
    pub fn mark_broadcast(&mut self, intent_id: u64, txid: &str, now: u64) -> Result<(), String> {
        let txid = txid.trim();
        if txid.is_empty() {
            return Err("txid required".to_string());
        }
        let p = self.pending.as_mut().ok_or_else(|| "no pending bond intent".to_string())?;
        if p.id != intent_id {
            return Err(format!("intent id {} does not match pending intent {}", intent_id, p.id));
        }
        match p.state {
            IntentState::Broadcast => {
                if p.broadcast_txid.as_deref() == Some(txid) {
                    return Ok(()); // idempotent retry of the SAME transaction
                }
                Err("a different transaction was already broadcast for this intent; replacements are never allowed".to_string())
            }
            IntentState::Approved | IntentState::Submitting => {
                if p.broadcast_count >= 1 {
                    return Err("this intent already records a broadcast; replacements are never allowed".to_string());
                }
                p.state = IntentState::Broadcast;
                p.broadcast_txid = Some(txid.to_string());
                p.broadcast_at = Some(now);
                p.broadcast_count = 1;
                p.next_action = "Wait for confirmation, then rescan and re-evaluate automatic staking".to_string();
                Ok(())
            }
            other => Err(format!("cannot record a broadcast from state {}", other.as_str())),
        }
    }

    /// The broadcast outcome was lost. Never allows a new signature or a replacement transaction.
    pub fn mark_unknown(&mut self, intent_id: u64, now: u64) -> Result<(), String> {
        let _ = now;
        let p = self.pending.as_mut().ok_or_else(|| "no pending bond intent".to_string())?;
        if p.id != intent_id {
            return Err(format!("intent id {} does not match pending intent {}", intent_id, p.id));
        }
        match p.state {
            IntentState::Unknown => Ok(()),
            IntentState::Approved
            | IntentState::Submitting
            | IntentState::Broadcast
            | IntentState::Pending => {
                p.state = IntentState::Unknown;
                p.next_action = "Reconcile the previous bond transaction; no new bond or replacement will be created".to_string();
                Ok(())
            }
            other => Err(format!("cannot mark unknown from state {}", other.as_str())),
        }
    }

    /// Record that the stake run reported a bond creation (accepted or answer lost/unconfirmed).
    /// Allowed from Approved / Submitting / Broadcast / Pending / Unknown / PrepPaid; the intent
    /// moves to Pending (confirmation is decided only by reconcile against the confirmed bonds
    /// list). Never signs, never replaces: `broadcast_count` is set to exactly one.
    pub fn record_bond_submitted(&mut self, intent_id: u64, mut record: OutcomeRecord, now: u64) -> Result<IntentState, String> {
        record.recorded_at = now;
        let p = self.pending.as_mut().ok_or_else(|| "no pending bond intent".to_string())?;
        if p.id != intent_id {
            return Err(format!("intent id {} does not match pending intent {}", intent_id, p.id));
        }
        match p.state {
            IntentState::Proposed | IntentState::Confirmed | IntentState::Failed | IntentState::Cancelled | IntentState::Stopped => {
                return Err(format!("cannot record a submitted bond from state {}", p.state.as_str()));
            }
            _ => {}
        }
        if record.bonds.is_empty() {
            return Err("a submitted bond outcome must record the bond".to_string());
        }
        if record.conflict.is_none() {
            record.conflict = p.conflict.clone();
        }
        if let Some(b) = record.bonds.first() {
            if p.broadcast_txid.is_none() && !b.id.is_empty() {
                p.broadcast_txid = Some(b.id.clone());
            }
        }
        if p.broadcast_at.is_none() {
            p.broadcast_at = Some(now);
        }
        p.broadcast_count = 1;
        p.state = IntentState::Pending;
        p.outcome = Some(record);
        p.failure = None;
        p.next_action = "Bond creation recorded; wait for the confirmed bonds list to show the new 100 Z0 bond (reconcile confirms; never create a replacement)".to_string();
        Ok(p.state)
    }

    /// Record the "prep paid, bond missing" outcome: same-wallet preparing/merge payments were
    /// submitted but no bond creation is recorded. Durable state PrepPaid. Never auto-creates
    /// another bond or preparation payment; only a matching bond confirms it or verified
    /// evidence dismisses it.
    pub fn mark_prep_paid(&mut self, intent_id: u64, mut record: OutcomeRecord, now: u64) -> Result<IntentState, String> {
        record.recorded_at = now;
        let p = self.pending.as_mut().ok_or_else(|| "no pending bond intent".to_string())?;
        if p.id != intent_id {
            return Err(format!("intent id {} does not match pending intent {}", intent_id, p.id));
        }
        match p.state {
            IntentState::Submitting | IntentState::Broadcast | IntentState::Pending | IntentState::Unknown | IntentState::PrepPaid => {}
            other => return Err(format!("cannot record a paid preparation from state {}", other.as_str())),
        }
        if record.conflict.is_none() {
            record.conflict = p.conflict.clone();
        }
        p.state = IntentState::PrepPaid;
        if p.prep_paid_at == 0 {
            p.prep_paid_at = now;
        }
        p.outcome = Some(record);
        p.next_action = "The preparing payment was submitted but no bond is recorded: wait for the bond to confirm, reconcile against the bonds list, or dismiss with verified evidence. No new bond or preparation payment is created automatically".to_string();
        Ok(p.state)
    }

    /// Record the outcome of a stake result that could not be classified, keep/put the intent
    /// in Unknown, and keep the recorded payment/bond ids for disclosure and dismissal evidence.
    pub fn mark_unknown_with_outcome(&mut self, intent_id: u64, mut record: OutcomeRecord, now: u64) -> Result<IntentState, String> {
        record.recorded_at = now;
        let p = self.pending.as_mut().ok_or_else(|| "no pending bond intent".to_string())?;
        if p.id != intent_id {
            return Err(format!("intent id {} does not match pending intent {}", intent_id, p.id));
        }
        match p.state {
            IntentState::Approved | IntentState::Submitting | IntentState::Broadcast | IntentState::Pending | IntentState::Unknown => {
                p.state = IntentState::Unknown;
            }
            other => return Err(format!("cannot mark unknown from state {}", other.as_str())),
        }
        if record.conflict.is_none() {
            record.conflict = p.conflict.clone();
        }
        p.outcome = Some(record);
        p.next_action = "Outcome unknown: reconcile against the confirmed bonds list or dismiss with verified evidence; no new bond or replacement will be created".to_string();
        Ok(p.state)
    }

    /// Attach a node-observed conflict note to the pending intent (several new 100 Z0 bonds or a
    /// result/cache index mismatch). Never confirms a bond by itself.
    pub fn note_conflict(&mut self, intent_id: u64, conflict: &str, now: u64) -> bool {
        let _ = now;
        let Some(p) = self.pending.as_mut() else { return false };
        if p.id != intent_id {
            return false;
        }
        let c = conflict.trim().to_string();
        if c.is_empty() || p.conflict.as_deref() == Some(c.as_str()) {
            return false;
        }
        p.conflict = Some(c);
        if let Some(o) = p.outcome.as_mut() {
            o.conflict = p.conflict.clone();
        }
        p.next_action = "Manual review required: reconcile found a conflicting 100 Z0 bond set for this intent; no bond was confirmed automatically and no replacement will be created".to_string();
        self.seen_manual_conflict = true;
        true
    }

    /// Record prep payment finality learned from the public node RPC (`gettxstatus`).
    pub fn mark_prep_finality(&mut self, intent_id: u64, final_: bool, height: Option<u64>, now: u64) -> bool {
        let Some(p) = self.pending.as_mut() else { return false };
        if p.id != intent_id {
            return false;
        }
        let Some(o) = p.outcome.as_mut() else { return false };
        // Only a change of finality/height (or the first positive check) is a state change;
        // repeated checks at later times do not churn the persisted state.
        let changed = o.prep_final != final_ || o.prep_final_height != height || (final_ && o.prep_checked_at == 0);
        if !changed {
            return false;
        }
        o.prep_final = final_;
        o.prep_final_height = height;
        o.prep_checked_at = now;
        true
    }

    /// Record on-chain confirmation. Only once per intent; idempotent afterwards. Clears the
    /// pending slot and appends exactly one Confirmed history entry (the only way a bond counts).
    pub fn mark_confirmed(&mut self, intent_id: u64, height: u64, now: u64) -> Result<(), String> {
        self.mark_confirmed_bond(intent_id, height, None, now)
    }

    /// As [`Engine::mark_confirmed`], also recording the confirmed wallet bond index (from the
    /// fresh cached bonds list) in the history entry. Allowed from Submitting / Pending /
    /// Unknown / PrepPaid (and the legacy Broadcast / Approved states).
    pub fn mark_confirmed_bond(&mut self, intent_id: u64, height: u64, bond_index: Option<u64>, now: u64) -> Result<(), String> {
        if self.history.iter().any(|h| h.id == intent_id && is_confirmed_state(&h.state)) {
            // Already recorded once: a repeated confirmation is the same single bond.
            return Ok(());
        }
        {
            let p = match self.pending.as_ref() {
                Some(p) if p.id == intent_id => p,
                Some(p) => {
                    return Err(format!(
                        "intent id {} does not match pending intent {}",
                        intent_id, p.id
                    ));
                }
                None => return Err("no pending bond intent".to_string()),
            };
            match p.state {
                IntentState::Approved
                | IntentState::Submitting
                | IntentState::Broadcast
                | IntentState::Pending
                | IntentState::Unknown
                | IntentState::PrepPaid => {}
                other => {
                    return Err(format!("cannot confirm a bond from state {}", other.as_str()));
                }
            }
        }
        self.finalize_confirmed(intent_id, height, bond_index, now);
        Ok(())
    }

    fn finalize_confirmed(&mut self, intent_id: u64, height: u64, bond_index: Option<u64>, now: u64) -> bool {
        if let Some(h) = self.history.iter_mut().find(|h| h.id == intent_id && is_confirmed_state(&h.state)) {
            // Re-confirmation of the same single bond (e.g. after a reorg): update the height only.
            h.confirmed_height = Some(height);
            if let Some(r) = self.confirmed_txs.iter_mut().find(|r| r.intent_id == intent_id) {
                r.height = Some(height);
            }
            return false;
        }
        let taken = match self.pending.take() {
            Some(p) => p,
            None => return false,
        };
        if taken.id != intent_id {
            self.pending = Some(taken);
            return false;
        }
        let mut p = taken;
        p.state = IntentState::Confirmed;
        p.confirmed_at = Some(now);
        p.confirmed_height = Some(height);
        // A confirmed transaction was broadcast exactly once.
        if p.broadcast_count == 0 {
            p.broadcast_count = 1;
        }
        if p.broadcast_at.is_none() {
            p.broadcast_at = Some(now);
        }
        let prep_atoms = p.plan.prep.as_ref().map(|x| x.to_self_atoms).unwrap_or(0);
        let amount = p.plan.bond_atoms;
        let total_fee = p.plan.total_fee_atoms;
        let prep_fee = p.plan.approval.as_ref().map(|a| if a.prep_required { a.prep_payment_fee_atoms } else { 0 }).unwrap_or(0);
        let merge_fee = p.plan.approval.as_ref().map(|a| a.merge_fee_atoms).unwrap_or(0);
        let (prep_ids, merge_ids, rec_bond) = match &p.outcome {
            Some(o) => (
                o.prep_payments.iter().map(|x| x.id.clone()).collect::<Vec<_>>(),
                o.merges.iter().map(|x| x.id.clone()).collect::<Vec<_>>(),
                o.bonds.first().cloned(),
            ),
            None => (Vec::new(), Vec::new(), None),
        };
        let idx = bond_index.or_else(|| rec_bond.as_ref().and_then(|b| b.index)).or_else(|| p.outcome.as_ref().and_then(|o| o.bonds.iter().find_map(|b| b.index)));
        let bond_id = rec_bond.as_ref().map(|b| b.id.clone()).filter(|s| !s.is_empty());
        let bond_ref = rec_bond.as_ref().map(|b| b.reference_height);
        let extra = if prep_atoms > 0 || prep_fee > 0 || merge_fee > 0 || !prep_ids.is_empty() {
            let mut parts: Vec<String> = Vec::new();
            if prep_atoms > 0 {
                parts.push(format!("same-wallet preparation of {} Z0", fmt_z0_atoms(prep_atoms)));
            }
            if prep_fee > 0 {
                parts.push(format!("preparation fee {} Z0", fmt_z0_atoms(prep_fee)));
            }
            if merge_fee > 0 {
                parts.push(format!("merge fees {} Z0", fmt_z0_atoms(merge_fee)));
            }
            if !prep_ids.is_empty() {
                parts.push(format!("preparing payment(s) {}", prep_ids.join(", ")));
            }
            if total_fee != prep_fee + merge_fee {
                parts.push(format!("bond fee {} Z0", fmt_z0_atoms(p.plan.fee_atoms)));
            }
            parts.push(format!("total fee {} Z0", fmt_z0_atoms(total_fee)));
            format!(" ({})", parts.join(", "))
        } else if total_fee > 0 {
            format!(" (fee {} Z0)", fmt_z0_atoms(total_fee))
        } else {
            String::new()
        };
        let note = format!("Bond of {} Z0 confirmed at height {}{}.", fmt_z0_atoms(amount), height, extra);
        let txid = p.broadcast_txid.clone().or_else(|| bond_id.clone());
        let plan_digest = p.plan.plan_digest.clone();
        let mut entry = HistoryEntry::new(intent_id, now, "confirmed", amount, total_fee, prep_atoms, Some(height), "Rescan and re-evaluate automatic staking", note);
        entry.total_fee_atoms = total_fee;
        entry.prep_fee_atoms = prep_fee;
        entry.merge_fee_atoms = merge_fee;
        entry.bond_index = idx;
        entry.bond_id = bond_id;
        entry.bond_reference = bond_ref;
        entry.plan_digest = plan_digest;
        entry.prep_payment_ids = prep_ids;
        entry.merge_payment_ids = merge_ids;
        self.push_history(entry);
        self.confirmed_txs.push(ConfirmedTx {
            intent_id,
            txid,
            height: Some(height),
            amount_atoms: amount,
        });
        true
    }

    /// Record a failure. Clears the pending slot ONLY when the caller guarantees the transaction
    /// was never broadcast; from Broadcast / Pending / Unknown / PrepPaid it refuses and keeps
    /// the intent.
    pub fn mark_failed(&mut self, intent_id: u64, reason: &str, now: u64) -> Result<(), String> {
        if self.history.iter().any(|h| h.id == intent_id && h.state.eq_ignore_ascii_case("failed")) {
            return Ok(());
        }
        if self.history.iter().any(|h| h.id == intent_id && is_confirmed_state(&h.state)) {
            return Err("intent already confirmed; it cannot be marked failed".to_string());
        }
        {
            let p = match self.pending.as_ref() {
                Some(p) if p.id == intent_id => p,
                Some(p) => {
                    return Err(format!(
                        "intent id {} does not match pending intent {}",
                        intent_id, p.id
                    ));
                }
                None => return Err("no pending bond intent".to_string()),
            };
            match p.state {
                IntentState::Broadcast | IntentState::Pending | IntentState::Unknown => {
                    return Err(format!(
                        "cannot mark failed from state {}: the transaction may have been broadcast; reconcile instead",
                        p.state.as_str()
                    ));
                }
                IntentState::PrepPaid => {
                    return Err("cannot mark failed from state prep_paid: the preparing payment was submitted; reconcile or dismiss with verified evidence".to_string());
                }
                IntentState::Confirmed => return Err("intent already confirmed".to_string()),
                _ => {}
            }
        }
        let p = match self.pending.take() {
            Some(p) => p,
            None => return Err("no pending bond intent".to_string()),
        };
        let reason_txt = if reason.trim().is_empty() {
            "unspecified failure".to_string()
        } else {
            reason.trim().to_string()
        };
        let amount = p.plan.bond_atoms;
        // A failure means no bond was created and (for a validated plan) nothing was paid: the
        // legacy note-based plans keep their historical disclosure fields.
        let (fee, total_fee, prep_atoms) = if p.plan.approval.is_some() {
            (0, 0, 0)
        } else {
            (p.plan.fee_atoms, p.plan.total_fee_atoms, p.plan.prep.as_ref().map(|x| x.to_self_atoms).unwrap_or(0))
        };
        let plan_digest = p.plan.plan_digest.clone();
        let mut entry = HistoryEntry::new(intent_id, now, "failed", amount, fee, prep_atoms, None, "Review the failure and re-authenticate to propose a new bond", format!("Bond not created: {}", reason_txt));
        entry.total_fee_atoms = total_fee;
        entry.plan_digest = plan_digest;
        if let Some(o) = &p.outcome {
            entry.prep_payment_ids = o.prep_payments.iter().map(|x| x.id.clone()).collect();
            entry.merge_payment_ids = o.merges.iter().map(|x| x.id.clone()).collect();
            entry.prep_fee_atoms = o.prep_payments.iter().map(|x| x.fee_atoms).fold(0u128, u128::saturating_add);
            entry.merge_fee_atoms = o.merges.iter().map(|x| x.fee_atoms).fold(0u128, u128::saturating_add);
        }
        self.push_history(entry);
        Ok(())
    }

    /// Owner dismiss of an unresolved intent backed by VERIFIED evidence computed by the route:
    ///   (i) the fresh cached bonds list (at >= approval, baseline known) shows ZERO new 100 Z0
    ///       indices, AND (ii) either the stake result says submitted:false / no bond, or the
    ///       unconfirmed creation deadline passed at the node tip with no matching bond.
    /// Only allowed from Unknown or PrepPaid (never Submitting / Broadcast / Pending / Proposed /
    /// Failed). Appends a durable "dismissed" or "failed" history entry disclosing the preparing
    /// payment ids and fees, clears the pending slot, archives the intent so a late matching bond
    /// is surfaced by reconcile (never double counted), and leaves automatic staking unchanged
    /// unless `stop_after_prep` (stop-after-prep disables automatic staking).
    pub fn dismiss(&mut self, intent_id: u64, evidence: DismissEvidence, now: u64) -> Result<String, String> {
        let state = evidence.state.trim().to_ascii_lowercase();
        if state != "dismissed" && state != "failed" {
            return Err("dismiss evidence state must be dismissed or failed".to_string());
        }
        let p = match self.pending.as_ref() {
            Some(p) if p.id == intent_id => p,
            Some(p) => return Err(format!("intent id {} does not match pending intent {}", intent_id, p.id)),
            None => return Err("no pending bond intent".to_string()),
        };
        match p.state {
            IntentState::Unknown | IntentState::PrepPaid => {}
            other => {
                return Err(format!(
                    "cannot dismiss an intent in state {}: only an unknown or prep_paid intention can be dismissed with verified evidence",
                    other.as_str()
                ));
            }
        }
        if !evidence.baseline_known {
            return Err("dismiss refused: the bonds baseline at approval is not known".to_string());
        }
        // Structural evidence checks: a "failed" (no money moved) dismissal must disclose no
        // preparing/merge payments; a "dismissed" one must not claim a bond was created.
        if state == "failed" {
            if !evidence.prep_payment_ids.is_empty() || !evidence.merge_payment_ids.is_empty() || evidence.fees_paid_atoms != 0 || evidence.prep_fee_atoms != 0 || evidence.merge_fee_atoms != 0 || evidence.recorded_bond_index.is_some() {
                return Err("dismiss refused: failing payments were recorded for this intent; only a dismissed entry may disclose them".to_string());
            }
        } else if evidence.prep_fee_atoms.saturating_add(evidence.merge_fee_atoms) != evidence.fees_paid_atoms {
            return Err("dismiss refused: disclosed preparing/merge fees do not match the fees paid".to_string());
        }
        let p = self.pending.take().ok_or_else(|| "no pending bond intent".to_string())?;
        let plan_total = p.plan.total_fee_atoms;
        let plan_digest = p.plan.plan_digest.clone();
        let prep_atoms = p.plan.prep.as_ref().map(|x| x.to_self_atoms).unwrap_or(0);
        let note = if evidence.note.trim().is_empty() {
            format!("Intent dismissed by the owner with verified evidence (state {}).", state)
        } else {
            format!("{} (state {}, fees paid {} Z0; same-wallet preparation funds return to this wallet minus burned fees)", evidence.note.trim(), state, fmt_z0_atoms(evidence.fees_paid_atoms))
        };
        let next_action = if evidence.stop_after_prep {
            "Automatic staking stopped after the preparation; re-enable and re-authenticate to propose a new bond".to_string()
        } else {
            "Review history; re-authenticate to prepare a new bond if required".to_string()
        };
        let mut entry = HistoryEntry::new(intent_id, now, &state, 0, evidence.fees_paid_atoms, if evidence.prep_to_self_atoms > 0 { evidence.prep_to_self_atoms } else { prep_atoms }, None, &next_action, note);
        entry.total_fee_atoms = evidence.fees_paid_atoms;
        entry.prep_fee_atoms = evidence.prep_fee_atoms;
        entry.merge_fee_atoms = evidence.merge_fee_atoms;
        entry.bond_index = None;
        entry.plan_digest = plan_digest;
        entry.prep_payment_ids = evidence.prep_payment_ids.clone();
        entry.merge_payment_ids = evidence.merge_payment_ids.clone();
        // `amount_atoms` stays 0: a dismissed/failed entry never claims a bond was created.
        let _ = plan_total;
        self.push_history(entry);
        self.dismissed.push(DismissedIntent {
            intent_id,
            at: now,
            state: state.clone(),
            baseline_known: evidence.baseline_known,
            baseline_idx: evidence.baseline_idx.clone(),
            recorded_bond_index: evidence.recorded_bond_index,
            recorded_bond_commitment: evidence.recorded_bond_commitment.clone(),
            recorded_bond_id: evidence.recorded_bond_id.clone(),
            fee_atoms: evidence.fees_paid_atoms,
            prep_fee_atoms: evidence.prep_fee_atoms,
            prep_payment_ids: evidence.prep_payment_ids.clone(),
            late_bond: None,
        });
        if evidence.stop_after_prep {
            // Stop-after-prep: automatic staking is disabled (fail closed); no signature.
            self.settings.enabled = false;
            self.settings.authorised = false;
            self.settings.term_approved = false;
            self.settings.background_permission = false;
        }
        Ok(state)
    }

    /// Reconcile a dismissed/archived intent whose recorded bond index now appears in the fresh
    /// cached bonds list: records the bond ONCE (confirmed history entry + archive) instead of
    /// silently double counting it under a later intent.
    pub fn archive_late_bond(&mut self, intent_id: u64, index: u64, height: Option<u64>, now: u64) -> Result<(), String> {
        let pos = self.dismissed.iter().position(|d| d.intent_id == intent_id).ok_or_else(|| format!("no dismissed intent {}", intent_id))?;
        if self.dismissed[pos].late_bond.is_some() {
            return Err("the late bond of this dismissed intent was already surfaced".to_string());
        }
        if self.history.iter().any(|h| h.id == intent_id && is_confirmed_state(&h.state)) {
            return Err("this intent already has a confirmed bond".to_string());
        }
        let d = self.dismissed[pos].clone();
        let plan_digest = self.pending.as_ref().map(|p| p.plan.plan_digest.clone()).unwrap_or_default();
        let _ = plan_digest;
        let note = format!(
            "Late bond #{} ({}) appeared after intent {} was dismissed as '{}'; recorded once for this intent (previously disclosed fees {} Z0). Review the bond list.",
            index,
            if height.is_some() { format!("height {}", height.unwrap_or(0)) } else { "height unknown".to_string() },
            intent_id,
            d.state,
            fmt_z0_atoms(d.fee_atoms)
        );
        let mut entry = HistoryEntry::new(intent_id, now, "confirmed", BOND_ATOMS, d.fee_atoms, 0, height, "Rescan and re-evaluate automatic staking", note);
        entry.total_fee_atoms = d.fee_atoms;
        entry.prep_fee_atoms = d.prep_fee_atoms;
        entry.bond_index = Some(index);
        entry.bond_id = d.recorded_bond_id.clone();
        entry.prep_payment_ids = d.prep_payment_ids.clone();
        self.push_history(entry);
        self.confirmed_txs.push(ConfirmedTx { intent_id, txid: d.recorded_bond_id.clone(), height, amount_atoms: BOND_ATOMS });
        self.dismissed[pos].late_bond = Some(LateBond { index, height, matched: true, at: now });
        Ok(())
    }

    /// Surface an unattributed new 100 Z0 bond that appeared after a dismissal whose result
    /// recorded no bond index: a "late_bond" history entry (NOT counted as a confirmed bond).
    pub fn archive_late_bond_unattributed(&mut self, intent_id: u64, index: u64, height: Option<u64>, now: u64) -> Result<(), String> {
        let pos = self.dismissed.iter().position(|d| d.intent_id == intent_id).ok_or_else(|| format!("no dismissed intent {}", intent_id))?;
        if self.dismissed[pos].late_bond.is_some() {
            return Err("a late bond of this dismissed intent was already surfaced".to_string());
        }
        let d = self.dismissed[pos].clone();
        let note = format!(
            "A new 100 Z0 bond #{} appeared after intent {} was dismissed as '{}'; the intent recorded no bond index, so this bond was NOT attributed or counted. Review the bond list manually.",
            index, intent_id, d.state
        );
        let entry = HistoryEntry::new(intent_id, now, "late_bond", 0, 0, 0, height, "Review the bond list manually", note);
        self.push_history(entry);
        self.dismissed[pos].late_bond = Some(LateBond { index, height, matched: false, at: now });
        Ok(())
    }

    /// Reconcile a durable intent against the chain.
    /// * Same txid confirmed (also after a reorg / reconfirmation at another height) -> Confirmed
    ///   once; the height is updated but the bond is never counted twice.
    /// * No confirmation found -> the intent stays Pending (or remains Unknown) and no new
    ///   signature / proposal / replacement is ever produced.
    /// * A different txid than the one we broadcast -> Err (a foreign transaction is never adopted).
    pub fn reconcile(
        &mut self,
        intent_id: u64,
        found_txid: Option<&str>,
        confirmed_height: Option<u64>,
        now: u64,
    ) -> Result<ReconcileOutcome, String> {
        let found: Option<String> = found_txid.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let pending_match: Option<(IntentState, Option<String>)> = match &self.pending {
            Some(p) if p.id == intent_id => Some((p.state, p.broadcast_txid.clone())),
            _ => None,
        };
        if let Some((state, our_txid)) = pending_match {
            match state {
                IntentState::Proposed => {
                    return Err("proposal was never approved; nothing to reconcile".to_string());
                }
                IntentState::Failed => {
                    return Err("intent is marked failed; nothing to reconcile".to_string());
                }
                IntentState::Stopped => {
                    return Err("intent was stopped before broadcast; nothing to reconcile".to_string());
                }
                IntentState::PrepPaid => {
                    return Err("the preparing payment was submitted but no bond was broadcast; a matching bond confirms it and only verified evidence dismisses it".to_string());
                }
                IntentState::Confirmed => { /* fall through to the archive path */ }
                _ => {
                    if let (Some(ft), Some(bt)) = (found.as_deref(), our_txid.as_deref()) {
                        if ft != bt {
                            return Err(format!(
                                "reported transaction {} does not match our broadcast {}; a foreign transaction is never adopted",
                                ft, bt
                            ));
                        }
                    }
                    match (found.as_deref(), confirmed_height) {
                        (Some(ft), Some(h)) => {
                            if let Some(p) = self.pending.as_mut() {
                                if p.broadcast_txid.is_none() {
                                    p.broadcast_txid = Some(ft.to_string());
                                }
                                if p.broadcast_at.is_none() {
                                    p.broadcast_at = Some(now);
                                }
                                if p.broadcast_count == 0 {
                                    p.broadcast_count = 1;
                                }
                            }
                            self.finalize_confirmed(intent_id, h, None, now);
                            return Ok(ReconcileOutcome::Confirmed);
                        }
                        (maybe_tx, _) => {
                            if let Some(p) = self.pending.as_mut() {
                                if let Some(ft) = maybe_tx {
                                    if p.broadcast_txid.is_none() {
                                        p.broadcast_txid = Some(ft.to_string());
                                    }
                                    if p.broadcast_at.is_none() {
                                        p.broadcast_at = Some(now);
                                    }
                                    if p.broadcast_count == 0 {
                                        p.broadcast_count = 1;
                                    }
                                }
                                p.state = IntentState::Pending;
                                p.next_action = "Outcome unresolved: reconcile the same transaction later; never create a replacement transaction".to_string();
                            }
                            return Ok(ReconcileOutcome::Pending);
                        }
                    }
                }
            }
        }
        // No active pending for this intent: consult the confirmed archive and history.
        if let Some(pos) = self.history.iter().position(|h| h.id == intent_id && is_confirmed_state(&h.state)) {
            let rec_txid = self
                .confirmed_txs
                .iter()
                .find(|r| r.intent_id == intent_id)
                .and_then(|r| r.txid.clone());
            if let Some(ft) = found.as_deref() {
                if let Some(bt) = rec_txid.as_deref() {
                    if bt != ft {
                        return Err(format!(
                            "reported transaction {} does not match confirmed transaction {}; a foreign transaction is never adopted",
                            ft, bt
                        ));
                    }
                } else if let Some(r) = self.confirmed_txs.iter_mut().find(|r| r.intent_id == intent_id) {
                    r.txid = Some(ft.to_string());
                }
            }
            match confirmed_height {
                Some(h2) => {
                    self.history[pos].confirmed_height = Some(h2);
                    if let Some(r) = self.confirmed_txs.iter_mut().find(|r| r.intent_id == intent_id) {
                        r.height = Some(h2);
                    }
                    return Ok(ReconcileOutcome::Confirmed);
                }
                None => {
                    if found.is_none() {
                        return Ok(ReconcileOutcome::Confirmed);
                    }
                    // The same transaction was seen again but is not confirmed at this observation
                    // (e.g. rolled back by a reorg): it is still the same single bond awaiting
                    // reconfirmation; nothing is un-counted and no replacement is created.
                    return Ok(ReconcileOutcome::Pending);
                }
            }
        }
        if let Some(h) = self.history.iter().find(|h| h.id == intent_id) {
            return match h.state.as_str() {
                "failed" => {
                    if found.is_some() || confirmed_height.is_some() {
                        Err("intent was recorded as failed (provably not broadcast) but a transaction was reported; manual review required".to_string())
                    } else {
                        Ok(ReconcileOutcome::Failed)
                    }
                }
                "stopped" | "cancelled" => {
                    if found.is_some() || confirmed_height.is_some() {
                        Err("intent was stopped before broadcast but a transaction was reported; manual review required".to_string())
                    } else {
                        Ok(ReconcileOutcome::Failed)
                    }
                }
                _ => Err("intent cannot be reconciled".to_string()),
            };
        }
        Err(format!("unknown intent id {}", intent_id))
    }

    // ----- helpers / views -------------------------------------------------------------------

    fn push_history(&mut self, entry: HistoryEntry) {
        self.history.push(entry);
    }

    /// Number of CONFIRMED bonds (never counts a queued or approved proposal).
    pub fn confirmed_count(&self) -> u32 {
        self.history.iter().filter(|h| is_confirmed_state(&h.state)).count() as u32
    }

    pub fn confirmed_bond_values(&self) -> Vec<u128> {
        self.history
            .iter()
            .filter(|h| is_confirmed_state(&h.state))
            .map(|h| h.amount_atoms)
            .collect()
    }

    /// Work the caller must execute through the normal signer, available only while the intent is
    /// Approved/Submitting. The caller persists the engine state before broadcasting.
    pub fn pending_action(&self) -> Option<Commit> {
        match &self.pending {
            Some(p) if matches!(p.state, IntentState::Approved | IntentState::Submitting) => {
                Some(Commit { intent_id: p.id, plan: p.plan.clone() })
            }
            _ => None,
        }
    }

    /// Cancel / drop a reservation that was never broadcast (Proposed or Stopped). Returns true
    /// when a pending proposal was dropped. Broadcast/Pending/Unknown intents are never dropped
    /// here (they must be reconciled). No signature is produced and no input is consumed.
    pub fn cancel_proposal(&mut self, reason: &str, now: u64) -> bool {
        let _ = now;
        match &self.pending {
            Some(p) if matches!(p.state, IntentState::Proposed | IntentState::Stopped) => {
                if reason == "below_threshold" {
                    self.seen_manual_conflict = true;
                }
                self.pending = None;
                true
            }
            _ => false,
        }
    }

    /// Refresh the chain tip hash a Proposed intent was prepared against. Returns true when the
    /// tip changed and the approval preview must be refreshed (the digest will then differ).
    pub fn refresh_tip_hash(&mut self, tip_hash: &str) -> bool {
        if let Some(p) = self.pending.as_mut() {
            if p.state == IntentState::Proposed && p.tip_hash != tip_hash {
                p.tip_hash = tip_hash.to_string();
                p.preview_matches_original = false;
                return true;
            }
        }
        false
    }

    pub fn history_json(&self) -> String {
        J::Arr(self.history.iter().map(history_to_j).collect()).dump()
    }

    /// Full production API JSON. Every value is derived from the engine state and `evaluate(ins)`.
    pub fn status_json(&self, ins: &BondInputs) -> String {
        let e = self.evaluate(ins);
        let eff_authorised = ins.authorised && self.settings.authorised;
        let eff_term = ins.term_approved && self.settings.term_approved;
        let obj = J::Obj(vec![
            ("auto".to_string(), J::Bool(e.auto)),
            ("auto_state".to_string(), J::s(e.state.as_str())),
            ("state_label".to_string(), J::s(e.state.label())),
            ("reason".to_string(), J::s(&e.reason)),
            ("message".to_string(), J::s(&e.message)),
            ("next_action".to_string(), J::s(&e.next_action)),
            ("spending_locked".to_string(), J::Bool(ins.spending_locked)),
            ("threshold_atoms".to_string(), J::u(THRESHOLD_ATOMS)),
            ("bond_atoms".to_string(), J::u(BOND_ATOMS)),
            ("confirmed_new_bonds".to_string(), J::u64(self.confirmed_count() as u64)),
            (
                "confirmed_bond_values_atoms".to_string(),
                J::Arr(self.confirmed_bond_values().into_iter().map(J::u).collect()),
            ),
            ("history".to_string(), J::Arr(self.history.iter().map(history_to_j).collect())),
            (
                "pending".to_string(),
                self.pending.as_ref().map(intent_to_j).unwrap_or(J::Null),
            ),
            ("approval_required".to_string(), J::Bool(e.state == AutoState::Approval)),
            ("fee_atoms".to_string(), J::u(e.fee_atoms)),
            ("max_fee_atoms".to_string(), J::u(ins.max_fee_atoms)),
            ("remaining_after_atoms".to_string(), J::ou(e.remaining_after_atoms)),
            ("prep_required".to_string(), J::Bool(e.prep_required)),
            ("prep_self_payment_atoms".to_string(), J::u(e.prep_self_payment_atoms)),
            ("authorised".to_string(), J::Bool(eff_authorised)),
            ("term_approved".to_string(), J::Bool(eff_term)),
            // Approval mode has no background (locked) permission and no locked bond-only
            // capability; both are always reported false, even if memory was tampered with.
            ("background_permission".to_string(), J::Bool(false)),
            ("locked_capability".to_string(), J::Bool(false)),
            // Additional informative keys (additive; all derived from the same evaluation).
            ("eligible".to_string(), J::Bool(e.eligible)),
            ("fee_exceeds_limit".to_string(), J::Bool(e.fee_exceeds_limit)),
            ("remainder_below_ten".to_string(), J::Bool(e.remainder_below_ten)),
            ("disclosure_required".to_string(), J::Bool(e.disclosure_required)),
            ("total_fee_atoms".to_string(), J::u(e.total_fee_atoms)),
            ("term".to_string(), J::s(&self.settings.term)),
            ("identity_bound".to_string(), J::Bool(!self.settings.identity.trim().is_empty())),
            ("seen_manual_conflict".to_string(), J::Bool(self.seen_manual_conflict)),
            // ---- additive Phase 3 approval fields ----
            ("prep_paid_bond_missing".to_string(), J::Bool(self.pending.as_ref().is_some_and(|p| p.state == IntentState::PrepPaid))),
            ("pending_state".to_string(), J::s(self.pending.as_ref().map(|p| p.state.as_str()).unwrap_or("none"))),
            ("dismissable".to_string(), J::Bool(self.pending.as_ref().is_some_and(|p| matches!(p.state, IntentState::Unknown | IntentState::PrepPaid)))),
            ("conflict".to_string(), J::os(&self.pending.as_ref().and_then(|p| p.conflict.clone()))),
            ("dismissed_count".to_string(), J::u64(self.dismissed.len() as u64)),
        ]);
        obj.dump()
    }

    // ----- persistence -----------------------------------------------------------------------

    /// Serialise the durable engine state. `background_permission` is never written as true, and
    /// an authorisation without a bound identity is written as disabled (fail closed on restore).
    pub fn to_json(&self) -> String {
        let en = self.settings.enabled
            && self.settings.authorised
            && !self.settings.identity.trim().is_empty();
        let au = self.settings.authorised && en;
        let settings = J::Obj(vec![
            ("enabled".to_string(), J::Bool(en)),
            ("authorised".to_string(), J::Bool(au)),
            ("term".to_string(), J::s(&self.settings.term)),
            ("term_approved".to_string(), J::Bool(self.settings.term_approved)),
            ("max_fee_atoms".to_string(), J::u(self.settings.max_fee_atoms)),
            ("background_permission".to_string(), J::Bool(false)),
            ("identity".to_string(), J::s(&self.settings.identity)),
            ("authorised_at".to_string(), J::u64(self.settings.authorised_at)),
            ("fee_ack_atoms".to_string(), J::u(self.settings.fee_ack_atoms)),
            (
                "fee_ack_remainder_atoms".to_string(),
                J::ou(self.settings.fee_ack_remainder_atoms),
            ),
        ]);
        let root = J::Obj(vec![
            ("version".to_string(), J::u64(STATE_VERSION)),
            ("settings".to_string(), settings),
            (
                "pending".to_string(),
                self.pending.as_ref().map(intent_to_j).unwrap_or(J::Null),
            ),
            ("history".to_string(), J::Arr(self.history.iter().map(history_to_j).collect())),
            ("next_id".to_string(), J::u64(self.next_id)),
            ("seen_manual_conflict".to_string(), J::Bool(self.seen_manual_conflict)),
            (
                "confirmed_txs".to_string(),
                J::Arr(self.confirmed_txs.iter().map(confirmed_tx_to_j).collect()),
            ),
            (
                "dismissed".to_string(),
                J::Arr(self.dismissed.iter().map(dismissed_to_j).collect()),
            ),
        ]);
        root.dump()
    }

    /// Load durable state. Tolerant of missing optional keys (v1), fail-closed on anything that
    /// could weaken the approval-mode guarantees:
    /// * background_permission is always forced false;
    /// * enabled without authorised, or enabled without a bound identity, loads as disabled;
    /// * a confirmed transaction in the archive without a history record is restored as Confirmed
    ///   so the same bond can never be counted twice or repeated;
    /// * an intent id that is already confirmed can never be active again.
    pub fn load(json: &str) -> Result<Self, String> {
        let root = parse_json(json)?;
        if !matches!(root, J::Obj(_)) {
            return Err("autobond state root must be a JSON object".to_string());
        }
        let mut s = Settings::default();
        if let Some(so) = root.get("settings") {
            if matches!(so, J::Obj(_)) {
                if let Some(v) = so.get("enabled").and_then(J::as_bool) {
                    s.enabled = v;
                }
                if let Some(v) = so.get("authorised").and_then(J::as_bool) {
                    s.authorised = v;
                }
                if let Some(v) = so.get("term").and_then(J::as_str) {
                    let t = v.trim();
                    s.term = if t.is_empty() { "open".to_string() } else { t.to_string() };
                }
                if let Some(v) = so.get("term_approved").and_then(J::as_bool) {
                    s.term_approved = v;
                }
                if let Some(v) = so.get("max_fee_atoms").and_then(J::as_u128) {
                    s.max_fee_atoms = v;
                }
                // background_permission is never restored as true.
                if let Some(v) = so.get("identity").and_then(J::as_str) {
                    s.identity = v.trim().to_string();
                }
                if let Some(v) = so.get("authorised_at").and_then(J::as_u64) {
                    s.authorised_at = v;
                }
                if let Some(v) = so.get("fee_ack_atoms").and_then(J::as_u128) {
                    s.fee_ack_atoms = v;
                }
                if let Some(v) = so.get("fee_ack_remainder_atoms").and_then(J::as_u128) {
                    s.fee_ack_remainder_atoms = Some(v);
                }
            }
        }
        s.background_permission = false;
        if s.enabled {
            if !s.authorised {
                // enabled without authorisation -> disabled.
                s.enabled = false;
                s.term_approved = false;
            } else if s.identity.is_empty() {
                // Missing / corrupted identity binding -> fail closed.
                s.enabled = false;
                s.authorised = false;
                s.term_approved = false;
            }
        }
        if !s.enabled {
            s.authorised = false;
        }

        let mut parsed_pending = match root.get("pending") {
            None | Some(J::Null) => None,
            Some(po @ J::Obj(_)) => Some(parse_intent(po)?),
            Some(_) => return Err("pending must be an object or null".to_string()),
        };
        let mut extra_confirmed: Option<Intent> = None;
        match &parsed_pending {
            Some(p) if p.state == IntentState::Confirmed => {
                extra_confirmed = parsed_pending.take();
            }
            Some(p) if matches!(p.state, IntentState::Failed | IntentState::Cancelled) => {
                parsed_pending = None;
            }
            _ => {}
        }

        let mut history: Vec<HistoryEntry> = Vec::new();
        if let Some(J::Arr(items)) = root.get("history") {
            for it in items {
                if matches!(it, J::Obj(_)) {
                    history.push(parse_history_entry(it));
                }
            }
        }
        let mut confirmed_txs: Vec<ConfirmedTx> = Vec::new();
        if let Some(J::Arr(items)) = root.get("confirmed_txs") {
            for it in items {
                if matches!(it, J::Obj(_)) {
                    confirmed_txs.push(parse_confirmed_tx(it));
                }
            }
        }
        let mut dismissed: Vec<DismissedIntent> = Vec::new();
        if let Some(J::Arr(items)) = root.get("dismissed") {
            for it in items {
                if let Some(d) = parse_dismissed(it) {
                    dismissed.push(d);
                }
            }
        }
        if let Some(p) = extra_confirmed {
            let amount = if p.plan.bond_atoms == 0 { BOND_ATOMS } else { p.plan.bond_atoms };
            if !history.iter().any(|h| h.id == p.id && is_confirmed_state(&h.state)) {
                history.push(HistoryEntry::new(
                    p.id,
                    p.confirmed_at.unwrap_or(0),
                    "confirmed",
                    amount,
                    p.plan.total_fee_atoms,
                    p.plan.prep.as_ref().map(|x| x.to_self_atoms).unwrap_or(0),
                    p.confirmed_height,
                    "Rescan and re-evaluate automatic staking",
                    "Restored confirmed bond from the pending record.".to_string(),
                ));
            }
            if !confirmed_txs.iter().any(|r| r.intent_id == p.id) {
                confirmed_txs.push(ConfirmedTx {
                    intent_id: p.id,
                    txid: p.broadcast_txid.clone(),
                    height: p.confirmed_height,
                    amount_atoms: amount,
                });
            }
        }

        // Fail-closed consistency between the confirmed archive and history.
        for h in history.iter().filter(|h| is_confirmed_state(&h.state)) {
            if !confirmed_txs.iter().any(|r| r.intent_id == h.id) {
                confirmed_txs.push(ConfirmedTx {
                    intent_id: h.id,
                    txid: None,
                    height: h.confirmed_height,
                    amount_atoms: h.amount_atoms,
                });
            }
        }
        let archive_snapshot = confirmed_txs.clone();
        for r in archive_snapshot.iter() {
            if !history.iter().any(|h| h.id == r.intent_id && is_confirmed_state(&h.state)) {
                history.push(HistoryEntry::new(
                    r.intent_id,
                    0,
                    "confirmed",
                    if r.amount_atoms == 0 { BOND_ATOMS } else { r.amount_atoms },
                    0,
                    0,
                    r.height,
                    "Rescan and re-evaluate automatic staking",
                    "Restored confirmed bond from the transaction archive.".to_string(),
                ));
            }
        }
        // A confirmed intent id can never be active again.
        if let Some(p) = &parsed_pending {
            if history.iter().any(|h| h.id == p.id && is_confirmed_state(&h.state)) {
                parsed_pending = None;
            }
        }
        let mut next_id = root.get("next_id").and_then(J::as_u64).unwrap_or(1).max(1);
        let mut max_id = 0u64;
        if let Some(p) = &parsed_pending {
            max_id = max_id.max(p.id);
        }
        for h in &history {
            max_id = max_id.max(h.id);
        }
        for r in &confirmed_txs {
            max_id = max_id.max(r.intent_id);
        }
        for d in &dismissed {
            max_id = max_id.max(d.intent_id);
        }
        if next_id <= max_id {
            next_id = max_id.saturating_add(1);
        }
        Ok(Engine {
            settings: s,
            pending: parsed_pending,
            history,
            next_id,
            seen_manual_conflict: root.get("seen_manual_conflict").and_then(J::as_bool).unwrap_or(false),
            confirmed_txs,
            dismissed,
        })
    }
}

fn settle(mut e: Eval, state: AutoState, reason: &str, message: &str, next_action: &str) -> Eval {
    e.state = state;
    e.reason = reason.to_string();
    e.message = message.to_string();
    e.next_action = next_action.to_string();
    e.eligible = false;
    e.bond_atoms = 0;
    e.remaining_after_atoms = None;
    e.prep_required = false;
    e.prep_self_payment_atoms = 0;
    e.fee_exceeds_limit = false;
    e.remainder_below_ten = false;
    e.disclosure_required = false;
    e
}

// ---------------------------------------------------------------------------------------------
// JSON views of engine records
// ---------------------------------------------------------------------------------------------

fn approval_to_j(t: &ApprovalTerms) -> J {
    let mut v: Vec<(String, J)> = vec![
        ("chain".to_string(), J::s(&t.chain)),
        ("bond_fee_atoms".to_string(), J::u(t.bond_fee_atoms)),
        ("send_fee_atoms".to_string(), J::u(t.send_fee_atoms)),
        ("prep_required".to_string(), J::Bool(t.prep_required)),
        ("prep_input_count".to_string(), J::u64(t.prep_input_count as u64)),
        ("prep_input_atoms".to_string(), J::Arr(t.prep_input_atoms.iter().map(|&x| J::u(x)).collect())),
        ("prep_inputs_hash".to_string(), J::s(&t.prep_inputs_hash)),
        ("prep_to_self_atoms".to_string(), J::u(t.prep_to_self_atoms)),
        ("prep_fee_floor_atoms".to_string(), J::u(t.prep_fee_floor_atoms)),
        ("prep_payment_fee_atoms".to_string(), J::u(t.prep_payment_fee_atoms)),
        ("prep_change_atoms".to_string(), J::u(t.prep_change_atoms)),
        ("merge_count".to_string(), J::u64(t.merge_count as u64)),
        ("merge_input_count".to_string(), J::u64(t.merge_input_count as u64)),
        ("merge_fee_atoms".to_string(), J::u(t.merge_fee_atoms)),
        ("merge_fee_floor_atoms".to_string(), J::u(t.merge_fee_floor_atoms)),
        ("merge_input_total_atoms".to_string(), J::u(t.merge_input_total_atoms)),
        ("total_fee_atoms".to_string(), J::u(t.total_fee_atoms)),
        ("notes_after_atoms".to_string(), J::Arr(t.notes_after_atoms.iter().map(|&x| J::u(x)).collect())),
        ("remaining_after_atoms".to_string(), J::u(t.remaining_after_atoms)),
        ("plan_digest".to_string(), J::s(&t.plan_digest)),
        ("fee_limit_atoms".to_string(), J::u(t.fee_limit_atoms)),
        ("tip_height".to_string(), J::u64(t.tip_height)),
        ("reference_height".to_string(), J::ou64(t.reference_height)),
    ];
    let _ = &mut v;
    J::Obj(v)
}

fn parse_approval(j: &J) -> Option<ApprovalTerms> {
    if !matches!(j, J::Obj(_)) {
        return None;
    }
    let req_u = |k: &str| j.get(k).and_then(J::as_u128);
    let req_u64 = |k: &str| j.get(k).and_then(J::as_u64);
    let input_atoms = match j.get("prep_input_atoms") {
        Some(J::Arr(a)) => a.iter().map(J::as_u128).collect::<Option<Vec<u128>>>()?,
        _ => return None,
    };
    let notes_after = match j.get("notes_after_atoms") {
        Some(J::Arr(a)) => a.iter().map(J::as_u128).collect::<Option<Vec<u128>>>()?,
        _ => return None,
    };
    Some(ApprovalTerms {
        chain: j.get("chain").and_then(J::as_str).map(|s| s.to_string())?,
        bond_fee_atoms: req_u("bond_fee_atoms")?,
        send_fee_atoms: req_u("send_fee_atoms")?,
        prep_required: j.get("prep_required").and_then(J::as_bool)?,
        prep_input_count: req_u64("prep_input_count")? as usize,
        prep_input_atoms: input_atoms,
        prep_inputs_hash: j.get("prep_inputs_hash").and_then(J::as_str).map(|s| s.to_string())?,
        prep_to_self_atoms: req_u("prep_to_self_atoms")?,
        prep_fee_floor_atoms: req_u("prep_fee_floor_atoms")?,
        prep_payment_fee_atoms: req_u("prep_payment_fee_atoms")?,
        prep_change_atoms: req_u("prep_change_atoms")?,
        merge_count: req_u64("merge_count")? as usize,
        merge_input_count: req_u64("merge_input_count")? as usize,
        merge_fee_atoms: req_u("merge_fee_atoms")?,
        merge_fee_floor_atoms: req_u("merge_fee_floor_atoms")?,
        merge_input_total_atoms: req_u("merge_input_total_atoms")?,
        total_fee_atoms: req_u("total_fee_atoms")?,
        notes_after_atoms: notes_after,
        remaining_after_atoms: req_u("remaining_after_atoms")?,
        plan_digest: j.get("plan_digest").and_then(J::as_str).map(|s| s.to_string())?,
        fee_limit_atoms: req_u("fee_limit_atoms")?,
        tip_height: req_u64("tip_height")?,
        reference_height: if matches!(j.get("reference_height"), Some(J::Null) | None) { None } else { Some(req_u64("reference_height")?) },
    })
}

fn plan_to_j(pl: &BondPlan) -> J {
    J::Obj(vec![
        ("bond_atoms".to_string(), J::u(pl.bond_atoms)),
        ("fee_atoms".to_string(), J::u(pl.fee_atoms)),
        (
            "prep".to_string(),
            match &pl.prep {
                Some(p) => J::Obj(vec![
                    (
                        "input_atoms".to_string(),
                        J::Arr(p.input_atoms.iter().map(|&x| J::u(x)).collect()),
                    ),
                    ("to_self_atoms".to_string(), J::u(p.to_self_atoms)),
                    ("change_atoms".to_string(), J::u(p.change_atoms)),
                    ("destination".to_string(), J::s("same_wallet_only")),
                    ("fee_atoms".to_string(), J::u(p.fee_atoms)),
                    ("fee_floor_atoms".to_string(), J::u(p.fee_floor_atoms)),
                    ("merge_count".to_string(), J::u64(p.merge_count as u64)),
                    ("merge_fee_atoms".to_string(), J::u(p.merge_fee_atoms)),
                    ("merge_input_total_atoms".to_string(), J::u(p.merge_input_total_atoms)),
                    ("inputs_hash".to_string(), J::s(&p.inputs_hash)),
                ]),
                None => J::Null,
            },
        ),
        ("remaining_after_atoms".to_string(), J::u(pl.remaining_after_atoms)),
        (
            "notes_after".to_string(),
            J::Arr(pl.notes_after.iter().map(|&x| J::u(x)).collect()),
        ),
        ("total_fee_atoms".to_string(), J::u(pl.total_fee_atoms)),
        ("prep_required".to_string(), J::Bool(pl.prep_required)),
        ("plan_digest".to_string(), J::s(&pl.plan_digest)),
        ("chain".to_string(), J::s(&pl.chain)),
        ("approval".to_string(), match &pl.approval {
            Some(t) => approval_to_j(t),
            None => J::Null,
        }),
    ])
}

fn recorded_payment_to_j(p: &RecordedPayment) -> J {
    J::obj(vec![
        ("id", J::s(&p.id)),
        ("kind", J::s(&p.kind)),
        ("amount_atoms", J::u(p.amount_atoms)),
        ("fee_atoms", J::u(p.fee_atoms)),
        ("change_atoms", J::u(p.change_atoms)),
        ("reference_height", J::u64(p.reference_height)),
        ("valid_until_height", J::u64(p.valid_until_height)),
        ("unconfirmed", J::Bool(p.unconfirmed)),
    ])
}

fn recorded_bond_to_j(b: &RecordedBond) -> J {
    J::obj(vec![
        ("index", J::ou64(b.index)),
        ("id", J::s(&b.id)),
        ("commitment", J::s(&b.commitment)),
        ("reference_height", J::u64(b.reference_height)),
        ("amount_atoms", J::u(b.amount_atoms)),
        ("fee_atoms", J::u(b.fee_atoms)),
        ("unconfirmed", J::Bool(b.unconfirmed)),
    ])
}

pub(crate) fn outcome_to_j(o: &OutcomeRecord) -> J {
    J::obj(vec![
        ("ok", J::Bool(o.ok)),
        ("phase", J::s(&o.phase)),
        ("submitted", J::Bool(o.submitted)),
        ("complete", J::Bool(o.complete)),
        ("error", J::os(&o.error)),
        ("plan_digest", J::os(&o.plan_digest)),
        ("fees_paid_atoms", J::u(o.fees_paid_atoms)),
        ("bonds", J::Arr(o.bonds.iter().map(recorded_bond_to_j).collect())),
        ("prep_payments", J::Arr(o.prep_payments.iter().map(recorded_payment_to_j).collect())),
        ("merges", J::Arr(o.merges.iter().map(recorded_payment_to_j).collect())),
        ("bond_deadline_height", J::ou64(o.bond_deadline_height)),
        ("prep_final", J::Bool(o.prep_final)),
        ("prep_final_height", J::ou64(o.prep_final_height)),
        ("prep_checked_at", J::u64(o.prep_checked_at)),
        ("recorded_at", J::u64(o.recorded_at)),
        ("source", J::s(&o.source)),
        ("conflict", J::os(&o.conflict)),
    ])
}

fn parse_recorded_payment(j: &J) -> Option<RecordedPayment> {
    Some(RecordedPayment {
        id: j.get("id").and_then(J::as_str).map(|s| s.to_string())?,
        kind: j.get("kind").and_then(J::as_str).unwrap_or("").to_string(),
        amount_atoms: j.get("amount_atoms").and_then(J::as_u128)?,
        fee_atoms: j.get("fee_atoms").and_then(J::as_u128)?,
        change_atoms: j.get("change_atoms").and_then(J::as_u128).unwrap_or(0),
        reference_height: j.get("reference_height").and_then(J::as_u64).unwrap_or(0),
        valid_until_height: j.get("valid_until_height").and_then(J::as_u64).unwrap_or(0),
        unconfirmed: j.get("unconfirmed").and_then(J::as_bool).unwrap_or(false),
    })
}

fn parse_recorded_bond(j: &J) -> Option<RecordedBond> {
    let index = match j.get("index") {
        None | Some(J::Null) => None,
        Some(v) => Some(v.as_u64()?),
    };
    Some(RecordedBond {
        index,
        id: j.get("id").and_then(J::as_str).unwrap_or("").to_string(),
        commitment: j.get("commitment").and_then(J::as_str).unwrap_or("").to_string(),
        reference_height: j.get("reference_height").and_then(J::as_u64).unwrap_or(0),
        amount_atoms: j.get("amount_atoms").and_then(J::as_u128)?,
        fee_atoms: j.get("fee_atoms").and_then(J::as_u128).unwrap_or(0),
        unconfirmed: j.get("unconfirmed").and_then(J::as_bool).unwrap_or(false),
    })
}

fn parse_outcome(j: &J) -> Option<OutcomeRecord> {
    if !matches!(j, J::Obj(_)) {
        return None;
    }
    let arr_pay = |k: &str| -> Option<Vec<RecordedPayment>> {
        match j.get(k) {
            Some(J::Arr(a)) => a.iter().map(parse_recorded_payment).collect(),
            _ => Some(Vec::new()),
        }
    };
    let arr_bond = |k: &str| -> Option<Vec<RecordedBond>> {
        match j.get(k) {
            Some(J::Arr(a)) => a.iter().map(parse_recorded_bond).collect(),
            _ => Some(Vec::new()),
        }
    };
    Some(OutcomeRecord {
        ok: j.get("ok").and_then(J::as_bool)?,
        phase: j.get("phase").and_then(J::as_str).unwrap_or("").to_string(),
        submitted: j.get("submitted").and_then(J::as_bool).unwrap_or(false),
        complete: j.get("complete").and_then(J::as_bool).unwrap_or(false),
        error: j.get("error").and_then(J::as_str).map(|s| s.to_string()),
        plan_digest: j.get("plan_digest").and_then(J::as_str).map(|s| s.to_string()),
        fees_paid_atoms: j.get("fees_paid_atoms").and_then(J::as_u128).unwrap_or(0),
        bonds: arr_bond("bonds")?,
        prep_payments: arr_pay("prep_payments")?,
        merges: arr_pay("merges")?,
        bond_deadline_height: j.get("bond_deadline_height").and_then(J::as_u64),
        prep_final: j.get("prep_final").and_then(J::as_bool).unwrap_or(false),
        prep_final_height: j.get("prep_final_height").and_then(J::as_u64),
        prep_checked_at: j.get("prep_checked_at").and_then(J::as_u64).unwrap_or(0),
        recorded_at: j.get("recorded_at").and_then(J::as_u64).unwrap_or(0),
        source: j.get("source").and_then(J::as_str).unwrap_or("").to_string(),
        conflict: j.get("conflict").and_then(J::as_str).map(|s| s.to_string()),
    })
}

fn dismissed_to_j(d: &DismissedIntent) -> J {
    J::obj(vec![
        ("intent_id", J::u64(d.intent_id)),
        ("at", J::u64(d.at)),
        ("state", J::s(&d.state)),
        ("baseline_known", J::Bool(d.baseline_known)),
        ("baseline_idx", J::Arr(d.baseline_idx.iter().map(|&x| J::u64(x)).collect())),
        ("recorded_bond_index", J::ou64(d.recorded_bond_index)),
        ("recorded_bond_commitment", J::os(&d.recorded_bond_commitment)),
        ("recorded_bond_id", J::os(&d.recorded_bond_id)),
        ("fee_atoms", J::u(d.fee_atoms)),
        ("prep_fee_atoms", J::u(d.prep_fee_atoms)),
        ("prep_payment_ids", J::Arr(d.prep_payment_ids.iter().map(|s| J::s(s)).collect())),
        ("late_bond", match &d.late_bond {
            Some(l) => J::obj(vec![
                ("index", J::u64(l.index)),
                ("height", J::ou64(l.height)),
                ("matched", J::Bool(l.matched)),
                ("at", J::u64(l.at)),
            ]),
            None => J::Null,
        }),
    ])
}

fn parse_dismissed(j: &J) -> Option<DismissedIntent> {
    if !matches!(j, J::Obj(_)) {
        return None;
    }
    let baseline_idx = match j.get("baseline_idx") {
        Some(J::Arr(a)) => a.iter().map(J::as_u64).collect::<Option<Vec<u64>>>()?,
        _ => Vec::new(),
    };
    let prep_payment_ids = match j.get("prep_payment_ids") {
        Some(J::Arr(a)) => a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect(),
        _ => Vec::new(),
    };
    let late_bond = match j.get("late_bond") {
        Some(l @ J::Obj(_)) => Some(LateBond {
            index: l.get("index").and_then(J::as_u64)?,
            height: l.get("height").and_then(J::as_u64),
            matched: l.get("matched").and_then(J::as_bool).unwrap_or(false),
            at: l.get("at").and_then(J::as_u64).unwrap_or(0),
        }),
        _ => None,
    };
    Some(DismissedIntent {
        intent_id: j.get("intent_id").and_then(J::as_u64)?,
        at: j.get("at").and_then(J::as_u64).unwrap_or(0),
        state: j.get("state").and_then(J::as_str).unwrap_or("dismissed").to_string(),
        baseline_known: j.get("baseline_known").and_then(J::as_bool).unwrap_or(false),
        baseline_idx,
        recorded_bond_index: j.get("recorded_bond_index").and_then(J::as_u64),
        recorded_bond_commitment: j.get("recorded_bond_commitment").and_then(J::as_str).map(|s| s.to_string()),
        recorded_bond_id: j.get("recorded_bond_id").and_then(J::as_str).map(|s| s.to_string()),
        fee_atoms: j.get("fee_atoms").and_then(J::as_u128).unwrap_or(0),
        prep_fee_atoms: j.get("prep_fee_atoms").and_then(J::as_u128).unwrap_or(0),
        prep_payment_ids,
        late_bond,
    })
}

fn intent_to_j(it: &Intent) -> J {
    J::Obj(vec![
        ("id".to_string(), J::u64(it.id)),
        ("created_at".to_string(), J::u64(it.created_at)),
        ("state".to_string(), J::s(it.state.as_str())),
        ("label".to_string(), J::s(it.state.label())),
        ("input_digest".to_string(), J::s(&it.input_digest)),
        ("tip_hash".to_string(), J::s(&it.tip_hash)),
        ("plan".to_string(), plan_to_j(&it.plan)),
        ("approved_at".to_string(), J::ou64(it.approved_at)),
        ("fresh_auth_at_approval".to_string(), J::Bool(it.fresh_auth_at_approval)),
        ("preview_matches_original".to_string(), J::Bool(it.preview_matches_original)),
        ("broadcast_txid".to_string(), J::os(&it.broadcast_txid)),
        ("broadcast_at".to_string(), J::ou64(it.broadcast_at)),
        ("broadcast_count".to_string(), J::u64(it.broadcast_count as u64)),
        ("confirmed_at".to_string(), J::ou64(it.confirmed_at)),
        ("confirmed_height".to_string(), J::ou64(it.confirmed_height)),
        ("failure".to_string(), J::os(&it.failure)),
        ("next_action".to_string(), J::s(&it.next_action)),
        ("prep_included".to_string(), J::Bool(it.plan.prep.is_some())),
        (
            "prep_self_payment_atoms".to_string(),
            J::u(it.plan.prep.as_ref().map(|p| p.to_self_atoms).unwrap_or(0)),
        ),
        ("run_id".to_string(), J::s(&it.run_id)),
        ("outcome".to_string(), match &it.outcome {
            Some(o) => outcome_to_j(o),
            None => J::Null,
        }),
        ("conflict".to_string(), J::os(&it.conflict)),
        ("prep_paid_at".to_string(), J::u64(it.prep_paid_at)),
    ])
}

fn history_to_j(h: &HistoryEntry) -> J {
    J::Obj(vec![
        ("id".to_string(), J::u64(h.id)),
        ("at".to_string(), J::u64(h.at)),
        ("state".to_string(), J::s(&h.state)),
        ("amount_atoms".to_string(), J::u(h.amount_atoms)),
        ("fee_atoms".to_string(), J::u(h.fee_atoms)),
        ("prep_atoms".to_string(), J::u(h.prep_atoms)),
        ("confirmed_height".to_string(), J::ou64(h.confirmed_height)),
        ("next_action".to_string(), J::s(&h.next_action)),
        ("note".to_string(), J::s(&h.note)),
        ("total_fee_atoms".to_string(), J::u(h.total_fee_atoms)),
        ("prep_fee_atoms".to_string(), J::u(h.prep_fee_atoms)),
        ("merge_fee_atoms".to_string(), J::u(h.merge_fee_atoms)),
        ("bond_index".to_string(), J::ou64(h.bond_index)),
        ("bond_id".to_string(), J::os(&h.bond_id)),
        ("bond_reference".to_string(), J::ou64(h.bond_reference)),
        ("plan_digest".to_string(), J::s(&h.plan_digest)),
        ("prep_payment_ids".to_string(), J::Arr(h.prep_payment_ids.iter().map(|s| J::s(s)).collect())),
        ("merge_payment_ids".to_string(), J::Arr(h.merge_payment_ids.iter().map(|s| J::s(s)).collect())),
    ])
}

fn confirmed_tx_to_j(r: &ConfirmedTx) -> J {
    J::Obj(vec![
        ("intent_id".to_string(), J::u64(r.intent_id)),
        ("txid".to_string(), J::os(&r.txid)),
        ("height".to_string(), J::ou64(r.height)),
        ("amount_atoms".to_string(), J::u(r.amount_atoms)),
    ])
}

fn parse_plan(j: &J) -> BondPlan {
    let bond_atoms = j.get("bond_atoms").and_then(J::as_u128).unwrap_or(BOND_ATOMS);
    let fee_atoms = j.get("fee_atoms").and_then(J::as_u128).unwrap_or(0);
    let prep = match j.get("prep") {
        Some(pj @ J::Obj(_)) => {
            let input_atoms = pj
                .get("input_atoms")
                .and_then(J::as_arr)
                .map(|a| a.iter().filter_map(J::as_u128).collect::<Vec<u128>>())
                .unwrap_or_default();
            Some(SelfPayment {
                input_atoms,
                to_self_atoms: pj.get("to_self_atoms").and_then(J::as_u128).unwrap_or(0),
                change_atoms: pj.get("change_atoms").and_then(J::as_u128).unwrap_or(0),
                fee_atoms: pj.get("fee_atoms").and_then(J::as_u128).unwrap_or(0),
                fee_floor_atoms: pj.get("fee_floor_atoms").and_then(J::as_u128).unwrap_or(0),
                merge_count: pj.get("merge_count").and_then(J::as_u64).unwrap_or(0) as usize,
                merge_fee_atoms: pj.get("merge_fee_atoms").and_then(J::as_u128).unwrap_or(0),
                merge_input_total_atoms: pj.get("merge_input_total_atoms").and_then(J::as_u128).unwrap_or(0),
                inputs_hash: pj.get("inputs_hash").and_then(J::as_str).unwrap_or("").to_string(),
            })
        }
        _ => None,
    };
    let remaining_after_atoms = j.get("remaining_after_atoms").and_then(J::as_u128).unwrap_or(0);
    let notes_after = j
        .get("notes_after")
        .and_then(J::as_arr)
        .map(|a| a.iter().filter_map(J::as_u128).collect())
        .unwrap_or_default();
    let total_fee_atoms = j.get("total_fee_atoms").and_then(J::as_u128).unwrap_or(fee_atoms);
    let prep_required = j.get("prep_required").and_then(J::as_bool).unwrap_or(prep.is_some());
    let plan_digest = j.get("plan_digest").and_then(J::as_str).unwrap_or("").to_string();
    let chain = j.get("chain").and_then(J::as_str).unwrap_or("").to_string();
    // A legacy plan (no `approval` object) loads with approval = None: it can be displayed and
    // reconciled, but a route requiring validated plan terms can never commit it.
    let approval = j.get("approval").and_then(parse_approval);
    BondPlan { bond_atoms, fee_atoms, prep, remaining_after_atoms, notes_after, total_fee_atoms, prep_required, plan_digest, chain, approval }
}

fn parse_intent(j: &J) -> Result<Intent, String> {
    let id = j.get("id").and_then(J::as_u64).unwrap_or(0);
    let created_at = j.get("created_at").and_then(J::as_u64).unwrap_or(0);
    let state = match j.get("state") {
        Some(J::Str(s)) => IntentState::parse(s)
            .ok_or_else(|| format!("invalid pending intent state '{}'", s))?,
        Some(J::Null) | None => IntentState::Proposed,
        Some(_) => return Err("pending intent state must be a string".to_string()),
    };
    let input_digest = j.get("input_digest").and_then(J::as_str).unwrap_or("").to_string();
    let plan = match j.get("plan") {
        Some(p @ J::Obj(_)) => parse_plan(p),
        _ => BondPlan {
            bond_atoms: BOND_ATOMS,
            fee_atoms: 0,
            prep: None,
            remaining_after_atoms: 0,
            notes_after: Vec::new(),
            total_fee_atoms: 0,
            prep_required: false,
            plan_digest: String::new(),
            chain: String::new(),
            approval: None,
        },
    };
    let approved_at = j.get("approved_at").and_then(J::as_u64);
    let fresh_auth_at_approval = j.get("fresh_auth_at_approval").and_then(J::as_bool).unwrap_or(false);
    let preview_matches_original = j.get("preview_matches_original").and_then(J::as_bool).unwrap_or(false);
    let broadcast_txid = j
        .get("broadcast_txid")
        .and_then(J::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let broadcast_at = j.get("broadcast_at").and_then(J::as_u64);
    // broadcast_count never exceeds 1: replacements are never allowed.
    let broadcast_count = j.get("broadcast_count").and_then(J::as_u64).unwrap_or(0).min(1) as u32;
    let confirmed_at = j.get("confirmed_at").and_then(J::as_u64);
    let confirmed_height = j.get("confirmed_height").and_then(J::as_u64);
    let failure = j.get("failure").and_then(J::as_str).map(|s| s.to_string());
    let next_action = j.get("next_action").and_then(J::as_str).unwrap_or("").to_string();
    let tip_hash = j.get("tip_hash").and_then(J::as_str).unwrap_or("").to_string();
    let run_id = j.get("run_id").and_then(J::as_str).unwrap_or("").to_string();
    let outcome = j.get("outcome").and_then(parse_outcome);
    let conflict = j.get("conflict").and_then(J::as_str).map(|s| s.to_string());
    let prep_paid_at = j.get("prep_paid_at").and_then(J::as_u64).unwrap_or(0);
    Ok(Intent {
        id,
        created_at,
        state,
        input_digest,
        plan,
        approved_at,
        fresh_auth_at_approval,
        preview_matches_original,
        broadcast_txid,
        broadcast_at,
        broadcast_count,
        confirmed_at,
        confirmed_height,
        failure,
        next_action,
        tip_hash,
        run_id,
        outcome,
        conflict,
        prep_paid_at,
    })
}

fn parse_history_entry(j: &J) -> HistoryEntry {
    let fee_atoms = j.get("fee_atoms").and_then(J::as_u128).unwrap_or(0);
    let str_list = |k: &str| -> Vec<String> {
        match j.get(k) {
            Some(J::Arr(a)) => a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect(),
            _ => Vec::new(),
        }
    };
    HistoryEntry {
        id: j.get("id").and_then(J::as_u64).unwrap_or(0),
        at: j.get("at").and_then(J::as_u64).unwrap_or(0),
        state: j.get("state").and_then(J::as_str).unwrap_or("").to_string(),
        amount_atoms: j.get("amount_atoms").and_then(J::as_u128).unwrap_or(0),
        fee_atoms,
        prep_atoms: j.get("prep_atoms").and_then(J::as_u128).unwrap_or(0),
        confirmed_height: j.get("confirmed_height").and_then(J::as_u64),
        next_action: j.get("next_action").and_then(J::as_str).unwrap_or("").to_string(),
        note: j.get("note").and_then(J::as_str).unwrap_or("").to_string(),
        total_fee_atoms: j.get("total_fee_atoms").and_then(J::as_u128).unwrap_or(fee_atoms),
        prep_fee_atoms: j.get("prep_fee_atoms").and_then(J::as_u128).unwrap_or(0),
        merge_fee_atoms: j.get("merge_fee_atoms").and_then(J::as_u128).unwrap_or(0),
        bond_index: j.get("bond_index").and_then(J::as_u64),
        bond_id: j.get("bond_id").and_then(J::as_str).map(|s| s.to_string()),
        bond_reference: j.get("bond_reference").and_then(J::as_u64),
        plan_digest: j.get("plan_digest").and_then(J::as_str).unwrap_or("").to_string(),
        prep_payment_ids: str_list("prep_payment_ids"),
        merge_payment_ids: str_list("merge_payment_ids"),
    }
}

fn parse_confirmed_tx(j: &J) -> ConfirmedTx {
    ConfirmedTx {
        intent_id: j.get("intent_id").and_then(J::as_u64).unwrap_or(0),
        txid: j
            .get("txid")
            .and_then(J::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        height: j.get("height").and_then(J::as_u64),
        amount_atoms: j.get("amount_atoms").and_then(J::as_u128).unwrap_or(BOND_ATOMS),
    }
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::thread;

    fn atoms(z0: &str) -> u128 {
        parse_z0_atoms(z0).unwrap()
    }

    /// Fresh engine with an owner-authorised automatic staking setting (synthetic identity).
    fn enabled_engine() -> Engine {
        let mut e = Engine::new();
        e.enable("fp-synthetic-wallet-0001", "open", 0, true, 1_000).unwrap();
        e
    }

    /// Eligible inputs at zero fee with an exact prepared note.
    fn base(free: u128) -> BondInputs {
        BondInputs {
            auto: true,
            free_spendable_atoms: free,
            prepared_note: true,
            notes_atoms: vec![free],
            ..BondInputs::default()
        }
    }

    fn ins_fee(free: u128, fee: u128, max_fee: u128) -> BondInputs {
        BondInputs { fee_atoms: fee, max_fee_atoms: max_fee, ..base(free) }
    }

    fn prep_ins(free: u128, fee: u128, max_fee: u128, notes: &[u128]) -> BondInputs {
        BondInputs {
            fee_atoms: fee,
            max_fee_atoms: max_fee,
            prepared_note: false,
            preparation_permitted: true,
            notes_atoms: notes.to_vec(),
            ..base(free)
        }
    }

    /// queue -> prepare -> commit -> broadcast -> confirm.
    fn run_bond(e: &mut Engine, ins: &BondInputs, owner_confirmed_fee: bool, now: u64, txid: &str, height: u64) -> u64 {
        let ev = e.queue_proposal(ins, now, "tip-synthetic-0001").unwrap();
        assert_eq!(ev.state, AutoState::Approval, "queue must warrant approval, got {}", ev.reason);
        let id = e.pending.as_ref().unwrap().id;
        let pv = e.prepare_approval(ins, true, now).unwrap();
        assert!(pv.approval_required, "prepare must request approval");
        let c = e.commit_approval(ins, true, owner_confirmed_fee, now).unwrap();
        assert_eq!(c.intent_id, id);
        assert_eq!(c.plan.bond_atoms, BOND_ATOMS);
        let act = e.pending_action().expect("approved plan must be executable");
        assert_eq!(act.intent_id, id);
        e.mark_broadcast(id, txid, now).unwrap();
        assert_eq!(e.pending.as_ref().unwrap().broadcast_count, 1);
        e.mark_confirmed(id, height, now).unwrap();
        assert!(e.pending.is_none());
        id
    }

    fn jget<'a>(v: &'a J, k: &str) -> &'a J {
        v.get(k).unwrap_or_else(|| panic!("missing JSON key {}", k))
    }

    fn status(engine: &Engine, ins: &BondInputs) -> J {
        parse_json(&engine.status_json(ins)).unwrap()
    }

    // ----- 1. exact atom parsing / formatting ----------------------------------------------

    #[test]
    fn test_parse_format_exact_atoms() {
        assert_eq!(UNIT_ATOMS, 100_000_000);
        assert_eq!(BOND_ATOMS, 10_000_000_000);
        assert_eq!(THRESHOLD_ATOMS, 11_000_000_000);
        assert_eq!(MIN_REMAINDER_AFTER_NONZERO_FEE_ATOMS, 1_000_000_000);

        assert_eq!(parse_z0_atoms("109.99999999").unwrap(), 10_999_999_999);
        assert_eq!(parse_z0_atoms("109.99999999").unwrap() + 1, 11_000_000_000);
        assert_eq!(parse_z0_atoms("109.99999999").unwrap() + 1, THRESHOLD_ATOMS);
        assert_eq!(parse_z0_atoms("110").unwrap(), THRESHOLD_ATOMS);
        assert_eq!(parse_z0_atoms("100").unwrap(), BOND_ATOMS);
        assert_eq!(parse_z0_atoms("110.00000000").unwrap(), THRESHOLD_ATOMS);
        assert_eq!(parse_z0_atoms("109.9999").unwrap(), 10_999_990_000);
        assert_eq!(parse_z0_atoms("0").unwrap(), 0);
        assert_eq!(parse_z0_atoms("0.00000001").unwrap(), 1);
        assert_eq!(parse_z0_atoms("1.5").unwrap(), 150_000_000);
        assert_eq!(parse_z0_atoms("43.2980").unwrap(), 4_329_800_000);
        assert_eq!(parse_z0_atoms("153.0563").unwrap(), 15_305_630_000);
        assert_eq!(parse_z0_atoms("196.3543").unwrap(), 19_635_430_000);
        assert_eq!(parse_z0_atoms("96.3543").unwrap(), 9_635_430_000);
        assert_eq!(parse_z0_atoms("0.01").unwrap(), 1_000_000);
        assert_eq!(parse_z0_atoms("110.01").unwrap(), 11_001_000_000);
        assert_eq!(parse_z0_atoms("05").unwrap(), 5 * UNIT_ATOMS);

        // Rejections: never round, never accept sloppy input.
        assert!(parse_z0_atoms("").is_err());
        assert!(parse_z0_atoms("110.000000001").is_err()); // 9 decimals
        assert!(parse_z0_atoms("1.123456789").is_err());
        assert!(parse_z0_atoms("1.12345678").is_ok());
        assert!(parse_z0_atoms("-1").is_err());
        assert!(parse_z0_atoms("+1").is_err());
        assert!(parse_z0_atoms(" 1").is_err());
        assert!(parse_z0_atoms("1 ").is_err());
        assert!(parse_z0_atoms("1\n").is_err());
        assert!(parse_z0_atoms("1e2").is_err());
        assert!(parse_z0_atoms("1E2").is_err());
        assert!(parse_z0_atoms("1,5").is_err());
        assert!(parse_z0_atoms("1_000").is_err());
        assert!(parse_z0_atoms(".").is_err());
        assert!(parse_z0_atoms(".5").is_err());
        assert!(parse_z0_atoms("5.").is_err());
        assert!(parse_z0_atoms("1.2.3").is_err());
        assert!(parse_z0_atoms("abc").is_err());
        assert!(parse_z0_atoms("1 000").is_err());
        // The largest exact 8-decimal amount is u128::MAX atoms; one atom more overflows.
        assert_eq!(u128::MAX % UNIT_ATOMS, 68_211_455);
        assert_eq!(
            parse_z0_atoms("3402823669209384634633746074317.68211455").unwrap(),
            u128::MAX
        );
        assert!(parse_z0_atoms("3402823669209384634633746074317.68211456").is_err());
        assert!(parse_z0_atoms("3402823669209384634633746074318").is_err());
        assert!(parse_z0_atoms("99999999999999999999999999999999999999999999").is_err());

        // Formatting is exact and trims trailing zeros.
        assert_eq!(fmt_z0_atoms(110 * UNIT_ATOMS), "110");
        assert_eq!(fmt_z0_atoms(109_999_999_99), "109.99999999");
        assert_eq!(fmt_z0_atoms(1), "0.00000001");
        assert_eq!(fmt_z0_atoms(150_000_000), "1.5");
        assert_eq!(fmt_z0_atoms(0), "0");
        assert_eq!(fmt_z0_atoms(1_000_000_001), "10.00000001");
        assert_eq!(fmt_z0_atoms(4_329_800_000), "43.298");
        assert_eq!(fmt_z0_atoms(9_635_430_000), "96.3543");
        assert_eq!(fmt_z0_atoms_8(110 * UNIT_ATOMS), "110.00000000");
        assert_eq!(fmt_z0_atoms_8(1), "0.00000001");
        assert_eq!(fmt_z0_atoms_8(10_999_999_999), "109.99999999");
        assert_eq!(fmt_z0_atoms_8(0), "0.00000000");

        for v in [0u128, 1, 999, 4_329_800_000, 10_999_999_999, 11_000_000_000, 19_635_430_000, u128::MAX / UNIT_ATOMS * UNIT_ATOMS + 68_211_455] {
            assert_eq!(parse_z0_atoms(&fmt_z0_atoms(v)).unwrap(), v);
        }
        // Rounding never happens: 9-decimal values are rejected rather than rounded.
        assert!(parse_z0_atoms("109.999999995").is_err());
        assert!(parse_z0_atoms("0.000000001").is_err());
        assert_eq!(parse_z0_atoms("0.00000001").unwrap(), 1);
    }

    // ----- 2. states / labels / defaults ----------------------------------------------------

    #[test]
    fn test_states_labels_and_defaults() {
        assert_eq!(AutoState::Off.as_str(), "off");
        assert_eq!(AutoState::Waiting.as_str(), "waiting");
        assert_eq!(AutoState::Paused.as_str(), "paused");
        assert_eq!(AutoState::Approval.as_str(), "approval");
        assert_eq!(AutoState::Pending.as_str(), "pending");
        assert_eq!(AutoState::Confirmed.as_str(), "confirmed");
        assert_eq!(AutoState::Failed.as_str(), "failed");
        assert_eq!(AutoState::Off.label(), "Off");
        assert_eq!(AutoState::Waiting.label(), "Waiting");
        assert_eq!(AutoState::Paused.label(), "Paused");
        assert_eq!(AutoState::Approval.label(), "Approval required");
        assert_eq!(AutoState::Pending.label(), "Pending");
        assert_eq!(AutoState::Confirmed.label(), "Confirmed");
        assert_eq!(AutoState::Failed.label(), "Failed");

        assert_eq!(IntentState::Proposed.as_str(), "proposed");
        assert_eq!(IntentState::Approved.as_str(), "approved");
        assert_eq!(IntentState::Submitting.as_str(), "submitting");
        assert_eq!(IntentState::Broadcast.as_str(), "broadcast");
        assert_eq!(IntentState::Pending.as_str(), "pending");
        assert_eq!(IntentState::Confirmed.as_str(), "confirmed");
        assert_eq!(IntentState::Failed.as_str(), "failed");
        assert_eq!(IntentState::Unknown.as_str(), "unknown");
        assert_eq!(IntentState::Cancelled.as_str(), "cancelled");
        assert_eq!(IntentState::Stopped.as_str(), "stopped");
        for st in [
            IntentState::Proposed, IntentState::Approved, IntentState::Submitting, IntentState::Broadcast,
            IntentState::Pending, IntentState::Confirmed, IntentState::Failed, IntentState::Unknown,
            IntentState::Cancelled, IntentState::Stopped,
        ] {
            assert_eq!(IntentState::parse(st.as_str()), Some(st));
        }

        let s = Settings::default();
        assert!(!s.enabled);
        assert!(!s.authorised);
        assert_eq!(s.term, "open");
        assert!(!s.term_approved);
        assert_eq!(s.max_fee_atoms, 0);
        assert!(!s.background_permission);
        assert_eq!(s.identity, "");
        assert_eq!(s.authorised_at, 0);
        assert_eq!(s.fee_ack_atoms, 0);
        assert_eq!(s.fee_ack_remainder_atoms, None);

        let b = BondInputs::default();
        assert!(!b.auto);
        assert!(b.authorised);
        assert!(b.screen_locked);
        assert!(b.spending_locked);
        assert!(b.fresh);
        assert!(b.online);
        assert!(b.tip_matches);
        assert_eq!(b.free_spendable_atoms, 0);
        assert_eq!(b.fee_atoms, 0);
        assert_eq!(b.max_fee_atoms, 0);
        assert!(b.attestations);
        assert!(!b.prepared_note);
        assert!(!b.preparation_permitted);
        assert!(b.term_approved);
        assert!(!b.recovery_pending);
        assert!(!b.prior_intent_unknown);
        assert!(!b.locked_permission);

        let e = Engine::new();
        assert!(e.pending.is_none());
        assert!(e.history.is_empty());
        assert_eq!(e.next_id, 1);
        assert!(!e.seen_manual_conflict);
        assert_eq!(e.confirmed_count(), 0);
    }

    // ----- 3. acceptance bond cases ----------------------------------------------------------

    #[test]
    fn test_off_disabled() {
        let mut fresh = Engine::new();
        let ev = fresh.evaluate(&base(atoms("110")));
        assert_eq!(ev.state, AutoState::Off);
        assert_eq!(ev.reason, "disabled");
        assert!(!ev.auto);
        assert!(!ev.eligible);
        assert_eq!(ev.bond_atoms, 0);
        let q = fresh.queue_proposal(&base(atoms("110")), 10, "tip").unwrap();
        assert_eq!(q.state, AutoState::Off);
        assert!(fresh.pending.is_none());

        // Enabled engine but the caller's auto switch is off.
        let mut e = enabled_engine();
        let mut ins = base(atoms("110"));
        ins.auto = false;
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Off);
        assert_eq!(ev.reason, "disabled");
        assert!(!ev.auto);
        assert!(e.queue_proposal(&ins, 10, "tip").unwrap().state == AutoState::Off);
        assert!(e.pending.is_none());
        assert_eq!(e.confirmed_count(), 0);

        // Same inputs with auto=true give Approval.
        let ev = e.evaluate(&base(atoms("110")));
        assert_eq!(ev.state, AutoState::Approval);
        assert!(ev.auto);
    }

    #[test]
    fn test_waiting_below_threshold_exact() {
        let mut e = enabled_engine();
        for (s, atoms_v) in [("99", atoms("99")), ("109.9999", atoms("109.9999")), ("109.99999999", atoms("109.99999999"))] {
            let ins = base(atoms_v);
            let ev = e.evaluate(&ins);
            assert_eq!(ev.state, AutoState::Waiting, "{} must wait", s);
            assert_eq!(ev.reason, "below_threshold");
            assert!(!ev.eligible);
            assert_eq!(ev.bond_atoms, 0);
            assert_eq!(ev.remaining_after_atoms, None);
            assert!(ev.next_action.to_lowercase().contains("wait"));
            let q = e.queue_proposal(&ins, 10, "tip").unwrap();
            assert_eq!(q.state, AutoState::Waiting);
            assert!(e.pending.is_none(), "no proposal below threshold for {}", s);
            assert_eq!(e.confirmed_count(), 0);
        }
        // Exactly 110 Z0 and one atom more are at threshold.
        let ev = e.evaluate(&base(atoms("110")));
        assert_eq!(ev.state, AutoState::Approval);
        assert!(ev.eligible);
        let ev = e.evaluate(&base(atoms("109.99999999") + 1));
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.bond_atoms, BOND_ATOMS);
        assert_eq!(ev.remaining_after_atoms, Some(atoms("10")));
    }

    #[test]
    fn test_threshold_110_approval_then_confirm() {
        let mut e = enabled_engine();
        let ins = base(atoms("110"));
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "approval_required");
        assert_eq!(ev.state.label(), "Approval required");
        assert!(ev.eligible);
        assert_eq!(ev.bond_atoms, BOND_ATOMS);
        assert_eq!(ev.fee_atoms, 0);
        assert_eq!(ev.total_fee_atoms, 0);
        assert_eq!(ev.remaining_after_atoms, Some(atoms("10")));
        assert!(!ev.prep_required);
        assert!(!ev.disclosure_required);
        assert!(!ev.fee_exceeds_limit);
        assert!(!ev.remainder_below_ten);

        // Queueing never counts as a bond and never signs.
        let q = e.queue_proposal(&ins, 100, "tip-A").unwrap();
        assert_eq!(q.state, AutoState::Approval);
        assert_eq!(e.confirmed_count(), 0);
        assert_eq!(e.confirmed_bond_values(), Vec::<u128>::new());
        let pid = e.pending.as_ref().unwrap().id;
        assert_eq!(pid, 1);
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Proposed);
        assert_eq!(e.pending.as_ref().unwrap().approved_at, None);
        assert!(e.pending_action().is_none(), "a proposal is not an executable approval");
        assert_eq!(e.next_id, 2);

        // Idempotent queue: never a second proposal.
        let q2 = e.queue_proposal(&ins, 101, "tip-A").unwrap();
        assert_eq!(q2.state, AutoState::Approval);
        assert_eq!(e.pending.as_ref().unwrap().id, pid);
        assert_eq!(e.next_id, 2);
        assert_eq!(e.evaluate(&ins).state, AutoState::Approval, "a Proposed proposal still shows Approval");

        // Prepare requires fresh authentication.
        let err = e.prepare_approval(&ins, false, 102).unwrap_err();
        assert!(err.contains("reauth required"), "got {}", err);
        let pv = e.prepare_approval(&ins, true, 103).unwrap();
        assert_eq!(pv.intent_id, pid);
        assert!(!pv.preview_changed);
        assert!(pv.approval_required);
        assert!(!pv.fee_disclosure);
        assert_eq!(pv.disclosure_text, "");
        assert!(!pv.fresh_auth_required);
        assert_eq!(pv.plan.bond_atoms, BOND_ATOMS);
        assert_eq!(pv.plan.fee_atoms, 0);
        assert_eq!(pv.plan.prep, None);
        assert_eq!(pv.plan.remaining_after_atoms, atoms("10"));
        assert_eq!(pv.plan.notes_after, vec![atoms("10")]);
        assert!(e.pending.as_ref().unwrap().preview_matches_original);

        // Commit requires fresh auth.
        assert!(e.commit_approval(&ins, false, false, 104).unwrap_err().contains("reauth required"));
        assert!(e.pending_action().is_none());
        let c = e.commit_approval(&ins, true, false, 105).unwrap();
        assert_eq!(c.intent_id, pid);
        assert_eq!(c.plan.bond_atoms, BOND_ATOMS);
        assert_eq!(c.plan.fee_atoms, 0);
        assert_eq!(c.plan.remaining_after_atoms, atoms("10"));
        {
            let p = e.pending.as_ref().unwrap();
            assert_eq!(p.state, IntentState::Submitting);
            assert_eq!(p.approved_at, Some(105));
            assert!(p.fresh_auth_at_approval);
            assert_eq!(p.broadcast_count, 0);
        }
        // Committed but not yet confirmed: still zero bonds, evaluate shows Pending.
        assert_eq!(e.confirmed_count(), 0);
        let evp = e.evaluate(&ins);
        assert_eq!(evp.state, AutoState::Pending);
        assert_eq!(evp.reason, "pending");
        assert!(!evp.eligible);
        // A second commit is refused (approval counted once).
        assert!(e.commit_approval(&ins, true, false, 106).is_err());
        assert!(e.prepare_approval(&ins, true, 106).is_err());

        let act = e.pending_action().expect("Approved/Submitting intent must be executable");
        assert_eq!(act.intent_id, pid);
        assert_eq!(act.plan, c.plan);
        // Commit alone does not broadcast.
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Submitting);

        e.mark_broadcast(pid, "tx-synthetic-0001", 110).unwrap();
        {
            let p = e.pending.as_ref().unwrap();
            assert_eq!(p.state, IntentState::Broadcast);
            assert_eq!(p.broadcast_txid.as_deref(), Some("tx-synthetic-0001"));
            assert_eq!(p.broadcast_at, Some(110));
            assert_eq!(p.broadcast_count, 1);
        }
        assert!(e.pending_action().is_none());
        assert_eq!(e.confirmed_count(), 0);
        assert_eq!(e.evaluate(&ins).state, AutoState::Pending);

        // Idempotent re-record of the same txid; a different txid is refused (no replacement).
        e.mark_broadcast(pid, "tx-synthetic-0001", 111).unwrap();
        assert_eq!(e.pending.as_ref().unwrap().broadcast_count, 1);
        assert!(e.mark_broadcast(pid, "tx-synthetic-9999", 112).is_err());
        assert_eq!(e.pending.as_ref().unwrap().broadcast_txid.as_deref(), Some("tx-synthetic-0001"));
        assert_eq!(e.pending.as_ref().unwrap().broadcast_count, 1);

        // Confirm: exactly one Confirmed history entry, pending slot cleared.
        e.mark_confirmed(pid, 42, 120).unwrap();
        assert!(e.pending.is_none());
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.confirmed_bond_values(), vec![BOND_ATOMS]);
        assert_eq!(e.history.len(), 1);
        let h = &e.history[0];
        assert_eq!(h.id, pid);
        assert_eq!(h.at, 120);
        assert_eq!(h.state, "confirmed");
        assert_eq!(h.amount_atoms, BOND_ATOMS);
        assert_eq!(h.fee_atoms, 0);
        assert_eq!(h.prep_atoms, 0);
        assert_eq!(h.confirmed_height, Some(42));
        assert!(!h.next_action.is_empty());
        assert!(e.pending_action().is_none());

        // Idempotent confirm: never counted twice.
        e.mark_confirmed(pid, 42, 121).unwrap();
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.history.len(), 1);

        // Fresh scan after confirmation: 10 Z0 remains -> Waiting.
        let after = base(atoms("10"));
        let ev2 = e.evaluate(&after);
        assert_eq!(ev2.state, AutoState::Waiting);
        assert_eq!(ev2.reason, "below_threshold");
        let st = status(&e, &after);
        assert_eq!(jget(&st, "auto_state"), &J::s("waiting"));
        assert_eq!(jget(&st, "confirmed_new_bonds"), &J::u64(1));
    }

    #[test]
    fn test_one_fifty_single_bond() {
        let mut e = enabled_engine();
        let ins = base(atoms("150"));
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.remaining_after_atoms, Some(atoms("50")));
        let plan = e.plan(&ins).unwrap();
        assert_eq!(plan.bond_atoms, BOND_ATOMS);
        assert_eq!(plan.remaining_after_atoms, atoms("50"));
        assert_eq!(plan.notes_after, vec![atoms("50")]);
        let id = run_bond(&mut e, &ins, false, 200, "tx-150", 7);
        assert_eq!(id, 1);
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.confirmed_bond_values(), vec![BOND_ATOMS]);
        let after = base(atoms("50"));
        let ev2 = e.evaluate(&after);
        assert_eq!(ev2.state, AutoState::Waiting);
        assert_eq!(ev2.reason, "below_threshold");
        assert_eq!(e.history[0].confirmed_height, Some(7));
    }

    #[test]
    fn test_two_hundred_ten_two_sequential_approvals() {
        let mut e = enabled_engine();
        let mut free = atoms("210");
        let mut ids = Vec::new();
        for i in 0..2u64 {
            let ins = base(free);
            let ev = e.evaluate(&ins);
            assert_eq!(ev.state, AutoState::Approval);
            assert_eq!(ev.reason, "approval_required");
            assert_eq!(ev.remaining_after_atoms, Some(free - BOND_ATOMS));
            let id = run_bond(&mut e, &ins, false, 300 + i, &format!("tx-210-{}", i), 10 + i);
            ids.push(id);
            free -= BOND_ATOMS;
            assert_eq!(e.confirmed_count() as usize, (i + 1) as usize);
        }
        assert_eq!(free, atoms("10"));
        assert_eq!(ids, vec![1, 2]);
        assert_eq!(e.confirmed_bond_values(), vec![BOND_ATOMS, BOND_ATOMS]);
        let final_ev = e.evaluate(&base(free));
        assert_eq!(final_ev.state, AutoState::Waiting);
        assert_eq!(final_ev.reason, "below_threshold");
        assert_eq!(e.history.len(), 2);
    }

    #[test]
    fn test_five_hundred_ten_five_sequential_approvals() {
        let mut e = enabled_engine();
        let mut free = atoms("510");
        for i in 0..5u64 {
            let ins = base(free);
            let ev = e.evaluate(&ins);
            assert_eq!(ev.state, AutoState::Approval, "bond {} must be eligible", i + 1);
            assert!(ev.eligible);
            // At most one active proposal/submission at any time.
            assert!(e.pending.is_none());
            let _id = run_bond(&mut e, &ins, false, 400 + i, &format!("tx-510-{}", i), 20 + i);
            free -= BOND_ATOMS;
            assert_eq!(e.confirmed_count(), (i + 1) as u32);
            if free >= THRESHOLD_ATOMS {
                assert_eq!(e.evaluate(&base(free)).state, AutoState::Approval);
            }
        }
        assert_eq!(free, atoms("10"));
        assert_eq!(e.confirmed_count(), 5);
        assert_eq!(e.confirmed_bond_values(), vec![BOND_ATOMS; 5]);
        assert_eq!(e.evaluate(&base(free)).state, AutoState::Waiting);
        let st = status(&e, &base(free));
        assert_eq!(jget(&st, "confirmed_new_bonds"), &J::u64(5));
        assert_eq!(jget(&st, "confirmed_bond_values_atoms").as_arr().unwrap().len(), 5);
        assert_eq!(jget(&st, "history").as_arr().unwrap().len(), 5);
    }

    #[test]
    fn test_immature_bonded_pending_never_spendable() {
        let mut e = enabled_engine();
        // Combined locked-maturity fixture: 43.298 spendable + 153.0563 immature + 1300 bonded.
        let ins = BondInputs {
            free_spendable_atoms: atoms("43.2980"),
            immature_atoms: atoms("153.0563"),
            bonded_atoms: atoms("1300"),
            prepared_note: false,
            ..BondInputs::default()
        };
        let ins = BondInputs { auto: true, ..ins };
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Waiting);
        assert_eq!(ev.reason, "below_threshold");
        assert!(!ev.eligible);
        assert!(e.queue_proposal(&ins, 1, "tip").unwrap().state == AutoState::Waiting);
        assert!(e.pending.is_none());
        assert_eq!(e.confirmed_count(), 0);

        // Matured: 196.3543 spendable -> one bond -> 96.3543 spendable, 1400 bonded.
        let matured = BondInputs {
            auto: true,
            free_spendable_atoms: atoms("196.3543"),
            immature_atoms: 0,
            bonded_atoms: atoms("1300"),
            prepared_note: true,
            notes_atoms: vec![atoms("196.3543")],
            ..BondInputs::default()
        };
        let ev = e.evaluate(&matured);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.remaining_after_atoms, Some(atoms("96.3543")));
        run_bond(&mut e, &matured, false, 2, "tx-matured", 30);
        assert_eq!(e.confirmed_count(), 1);
        let final_spendable = atoms("196.3543") - BOND_ATOMS;
        assert_eq!(final_spendable, atoms("96.3543"));
        let after = BondInputs {
            auto: true,
            free_spendable_atoms: final_spendable,
            bonded_atoms: atoms("1400"),
            prepared_note: true,
            ..BondInputs::default()
        };
        assert_eq!(e.evaluate(&after).state, AutoState::Waiting);
        assert_eq!(final_spendable + atoms("1400"), atoms("1496.3543"));
    }

    #[test]
    fn test_pending_spend_not_double_subtracted() {
        let e = enabled_engine();
        // Pending spend already excluded once: 109 free + 1 reserved stays Waiting.
        let ins = BondInputs { pending_reserved_atoms: atoms("1"), ..base(atoms("109")) };
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Waiting);
        assert_eq!(ev.reason, "below_threshold");
        // 110 free + 5 reserved is NOT reduced a second time: still eligible with 10 Z0 remainder.
        let ins = BondInputs { pending_reserved_atoms: atoms("5"), ..base(atoms("110")) };
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Approval);
        assert!(ev.eligible);
        assert_eq!(ev.remaining_after_atoms, Some(atoms("10")));
        assert_eq!(e.plan(&ins).unwrap().remaining_after_atoms, atoms("10"));
        // Immature and bonded are ignored for the threshold as well.
        let ins = BondInputs {
            immature_atoms: atoms("1000"),
            bonded_atoms: atoms("5000"),
            pending_reserved_atoms: atoms("200"),
            ..base(atoms("109.99999999"))
        };
        assert_eq!(e.evaluate(&ins).state, AutoState::Waiting);
    }

    #[test]
    fn test_note_preparation_self_payment_same_wallet_only() {
        let mut e = enabled_engine();
        let ins = prep_ins(atoms("130"), 0, 0, &[atoms("80"), atoms("50")]);
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "approval_required");
        assert!(ev.eligible);
        assert!(ev.prep_required);
        assert_eq!(ev.prep_self_payment_atoms, BOND_ATOMS);
        assert_eq!(ev.remaining_after_atoms, Some(atoms("30")));

        let plan = e.plan(&ins).unwrap();
        assert_eq!(plan.bond_atoms, BOND_ATOMS);
        assert_eq!(plan.fee_atoms, 0);
        let prep = plan.prep.as_ref().expect("preparation self-payment must be planned");
        assert_eq!(prep.input_atoms, vec![atoms("80"), atoms("50")]);
        assert_eq!(prep.to_self_atoms, atoms("100"));
        assert_eq!(prep.change_atoms, atoms("30"));
        assert_eq!(prep.input_atoms.iter().sum::<u128>(), atoms("130"));
        assert_eq!(prep.to_self_atoms + prep.change_atoms, atoms("130"));
        assert_eq!(plan.remaining_after_atoms, atoms("30"));
        assert_eq!(plan.notes_after, vec![atoms("30")]);

        // Commit returns the plan with the same-wallet self-payment; destination is same-wallet only.
        let id = e.queue_proposal(&ins, 1, "tip").unwrap();
        assert_eq!(id.state, AutoState::Approval);
        let pid = e.pending.as_ref().unwrap().id;
        let pv = e.prepare_approval(&ins, true, 2).unwrap();
        assert_eq!(pv.plan.prep.as_ref().unwrap().to_self_atoms, atoms("100"));
        let c = e.commit_approval(&ins, true, false, 3).unwrap();
        let cp = c.plan.prep.as_ref().unwrap();
        assert_eq!(cp.to_self_atoms, atoms("100"));
        assert_eq!(cp.change_atoms, atoms("30"));
        e.mark_broadcast(pid, "tx-prep", 4).unwrap();
        e.mark_confirmed(pid, 9, 5).unwrap();
        assert_eq!(e.confirmed_count(), 1);
        // The self-payment note is the bond input; final spendable is the 30 Z0 change.
        let final_spendable = atoms("130") - BOND_ATOMS;
        assert_eq!(final_spendable, atoms("30"));
        assert_eq!(e.history[0].prep_atoms, atoms("100"));
        assert_eq!(e.history[0].amount_atoms, BOND_ATOMS);
        assert_eq!(e.evaluate(&prep_ins(final_spendable, 0, 0, &[atoms("30")])).state, AutoState::Waiting);

        // Subset selection: fewest inputs, then least sum that reaches 100 Z0.
        let ins = prep_ins(atoms("220"), 0, 0, &[atoms("60"), atoms("50"), atoms("80"), atoms("20"), atoms("10")]);
        let p = e.plan(&ins).unwrap();
        let prep = p.prep.as_ref().unwrap();
        assert_eq!(prep.input_atoms, vec![atoms("80"), atoms("20")]);
        assert_eq!(prep.to_self_atoms, atoms("100"));
        assert_eq!(prep.change_atoms, 0);
        assert_eq!(p.notes_after, vec![atoms("10"), atoms("50"), atoms("60")]);

        let ins = prep_ins(atoms("160"), 0, 0, &[atoms("30"), atoms("30"), atoms("30"), atoms("30"), atoms("40")]);
        let p = e.plan(&ins).unwrap();
        assert_eq!(p.prep.as_ref().unwrap().input_atoms, vec![atoms("30"), atoms("30"), atoms("40")]);
        assert_eq!(p.prep.as_ref().unwrap().change_atoms, 0);

        let ins = prep_ins(atoms("150"), 0, 0, &[atoms("10"), atoms("20"), atoms("30"), atoms("40"), atoms("50")]);
        let p = e.plan(&ins).unwrap();
        assert_eq!(p.prep.as_ref().unwrap().input_atoms, vec![atoms("10"), atoms("40"), atoms("50")]);
        assert_eq!(p.prep.as_ref().unwrap().change_atoms, 0);
        assert_eq!(p.notes_after, vec![atoms("20"), atoms("30")]);

        // Four inputs (the maximum): 25+25+25+25 = 100 exactly beats 30+25+25+25 = 105.
        let ins = prep_ins(atoms("130"), 0, 0, &[atoms("30"), atoms("25"), atoms("25"), atoms("25"), atoms("25")]);
        let p = e.plan(&ins).unwrap();
        let prep = p.prep.as_ref().unwrap();
        assert_eq!(prep.input_atoms, vec![atoms("25"), atoms("25"), atoms("25"), atoms("25")]);
        assert_eq!(prep.input_atoms.iter().sum::<u128>(), atoms("100"));
        assert_eq!(prep.change_atoms, 0);
        assert_eq!(p.notes_after, vec![atoms("30")]);
        assert_eq!(p.remaining_after_atoms, atoms("30"));

        // Four inputs with inevitable change: 24+25+25+31 = 105 is the smallest 4-subset >= 100.
        let ins = prep_ins(atoms("130"), 0, 0, &[atoms("31"), atoms("25"), atoms("25"), atoms("25"), atoms("24")]);
        let p = e.plan(&ins).unwrap();
        let prep = p.prep.as_ref().unwrap();
        assert_eq!(prep.input_atoms.len(), 4);
        assert_eq!(prep.input_atoms.iter().sum::<u128>(), atoms("105"));
        assert_eq!(prep.to_self_atoms, atoms("100"));
        assert_eq!(prep.change_atoms, atoms("5"));
        assert_eq!(p.notes_after, vec![atoms("5"), atoms("25")]);
        assert_eq!(p.remaining_after_atoms, atoms("30"));
        // Inputs listed in their original note order.
        assert_eq!(prep.input_atoms, vec![atoms("31"), atoms("25"), atoms("25"), atoms("24")]);
    }

    #[test]
    fn test_prep_impossible_within_four_inputs_or_not_permitted() {
        let mut e = enabled_engine();
        // No permission: approval only, never committable.
        let ins = BondInputs {
            auto: true,
            free_spendable_atoms: atoms("110"),
            prepared_note: false,
            preparation_permitted: false,
            notes_atoms: vec![atoms("60"), atoms("50")],
            ..BondInputs::default()
        };
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "preparation_required");
        assert!(!ev.eligible);
        assert!(ev.prep_required);
        assert_eq!(ev.prep_self_payment_atoms, BOND_ATOMS);
        assert!(e.plan(&ins).is_err());
        assert_eq!(e.plan(&ins).unwrap_err().reason, "preparation_required");

        let q = e.queue_proposal(&ins, 10, "tip").unwrap();
        assert_eq!(q.state, AutoState::Approval);
        let pid = e.pending.as_ref().unwrap().id;
        assert_eq!(e.pending.as_ref().unwrap().plan.bond_atoms, BOND_ATOMS, "display plan still shows the 100 Z0 bond");
        let pv = e.prepare_approval(&ins, true, 11).unwrap();
        assert!(pv.preview_changed);
        assert!(!pv.approval_required);
        assert_eq!(pv.plan.prep, None);
        assert!(e.commit_approval(&ins, true, true, 12).is_err());
        assert_eq!(e.confirmed_count(), 0);
        assert!(e.pending.is_none(), "refused commit cancels the reservation");
        assert!(e.pending_action().is_none());
        let _ = pid;

        // Permission granted but the notes cannot form 100 Z0 within 4 inputs.
        let ins = prep_ins(atoms("110"), 0, 0, &[atoms("22"), atoms("22"), atoms("22"), atoms("22"), atoms("22")]);
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "preparation_required");
        assert!(!ev.eligible);
        assert!(e.plan(&ins).is_err());
        assert!(e.queue_proposal(&ins, 13, "tip").unwrap().state == AutoState::Approval);
        assert!(e.commit_approval(&ins, true, true, 14).is_err());
        assert_eq!(e.confirmed_count(), 0);
        assert!(e.pending.is_none());

        // No notes at all with permission: still preparation required (never an external send).
        let ins = prep_ins(atoms("110"), 0, 0, &[]);
        assert_eq!(e.evaluate(&ins).reason, "preparation_required");
        assert!(!e.evaluate(&ins).eligible);
    }

    #[test]
    fn test_prep_with_fee_and_remainder_disclosure() {
        let mut e = Engine::new();
        e.enable("fp-synthetic-wallet-0001", "open", atoms("0.01"), true, 1_000).unwrap();
        // 80 + 50.01 = 130.01 -> note 100.01 to self + 30 change; remainder 30.
        let ins = prep_ins(atoms("130.01"), atoms("0.01"), atoms("0.01"), &[atoms("80"), atoms("50.01")]);
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "approval_required");
        assert!(ev.eligible);
        assert!(!ev.fee_exceeds_limit);
        assert!(!ev.remainder_below_ten);
        assert_eq!(ev.remaining_after_atoms, Some(atoms("30")));
        let p = e.plan(&ins).unwrap();
        let prep = p.prep.as_ref().unwrap();
        assert_eq!(prep.input_atoms, vec![atoms("80"), atoms("50.01")]);
        assert_eq!(prep.to_self_atoms, atoms("100.01"));
        assert_eq!(prep.change_atoms, atoms("30"));
        assert_eq!(p.remaining_after_atoms, atoms("30"));
        assert_eq!(p.notes_after, vec![atoms("30")]);
        run_bond(&mut e, &ins, false, 20, "tx-prep-fee", 12);
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.history[0].fee_atoms, atoms("0.01"));
        assert_eq!(e.history[0].prep_atoms, atoms("100.01"));
        assert_eq!(e.settings.fee_ack_atoms, 0, "no disclosure was needed, no fee acknowledgement recorded");

        // 60 + 50 = 110 with fee 0.01 -> change 9.99 < 10 Z0 -> remainder disclosure required.
        let ins2 = prep_ins(atoms("110"), atoms("0.01"), atoms("0.01"), &[atoms("60"), atoms("50")]);
        let ev = e.evaluate(&ins2);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "remainder_disclosure");
        assert!(ev.eligible);
        assert!(ev.disclosure_required);
        assert!(ev.remainder_below_ten);
        assert!(!ev.fee_exceeds_limit);
        assert_eq!(ev.remaining_after_atoms, Some(atoms("9.99")));
        assert!(ev.message.contains("less than 10 Z0") || ev.message.contains("less than the 10 Z0"));
        e.queue_proposal(&ins2, 30, "tip").unwrap();
        let pv = e.prepare_approval(&ins2, true, 31).unwrap();
        assert!(pv.fee_disclosure);
        assert!(pv.disclosure_text.contains("0.01") && pv.disclosure_text.contains("9.99"));
        let pid = e.pending.as_ref().unwrap().id;
        assert!(e.commit_approval(&ins2, true, false, 32).is_err());
        assert_eq!(e.pending.as_ref().map(|p| p.state), Some(IntentState::Proposed));
        e.commit_approval(&ins2, true, true, 33).unwrap();
        e.mark_broadcast(pid, "tx-prep-disc", 34).unwrap();
        e.mark_confirmed(pid, 13, 35).unwrap();
        assert_eq!(e.confirmed_count(), 2);
    }

    #[test]
    fn test_fee_over_policy_requires_owner_fee_confirmation() {
        let mut e = enabled_engine(); // max_fee 0
        let ins = ins_fee(atoms("110"), atoms("0.01"), 0);
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "fee_exceeds_limit");
        assert!(ev.fee_exceeds_limit);
        assert!(ev.remainder_below_ten);
        assert!(ev.disclosure_required);
        assert!(ev.eligible);
        assert_eq!(ev.remaining_after_atoms, Some(atoms("9.99")));
        assert_eq!(ev.bond_atoms, BOND_ATOMS);
        assert!(ev.message.contains("0.01"));
        let plan = e.plan(&ins).unwrap();
        assert_eq!(plan.bond_atoms, BOND_ATOMS, "denomination never absorbs the fee");
        assert_eq!(plan.fee_atoms, atoms("0.01"));
        assert_eq!(plan.remaining_after_atoms, atoms("9.99"));

        // Queueing stores a durable proposal that is not a bond and not an approval.
        let q = e.queue_proposal(&ins, 50, "tip").unwrap();
        assert_eq!(q.state, AutoState::Approval);
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Proposed);
        assert_eq!(e.confirmed_count(), 0);
        let pv = e.prepare_approval(&ins, true, 51).unwrap();
        assert!(!pv.preview_changed, "same inputs as queued keep the original preview");
        assert!(pv.approval_required);
        assert!(pv.fee_disclosure);
        assert_eq!(pv.plan.fee_atoms, atoms("0.01"));
        assert_eq!(pv.plan.remaining_after_atoms, atoms("9.99"));
        assert_eq!(pv.plan.bond_atoms, BOND_ATOMS);
        assert!(pv.fresh_auth_required == false);
    }

    #[test]
    fn test_fee_over_policy_commit_rules_and_ack() {
        let mut e = enabled_engine();
        let ins = ins_fee(atoms("110"), atoms("0.01"), 0);
        e.queue_proposal(&ins, 50, "tip").unwrap();
        let pid = e.pending.as_ref().unwrap().id;
        let pv = e.prepare_approval(&ins, true, 51).unwrap();
        assert!(!pv.preview_changed, "unchanged inputs keep the original preview");
        assert!(pv.approval_required);
        assert!(pv.fee_disclosure);
        assert!(pv.disclosure_text.contains("0.01"));
        assert!(pv.disclosure_text.contains("exceeds"));
        assert!(pv.disclosure_text.contains("9.99"));
        assert!(!pv.fresh_auth_required);

        // Without owner_confirmed_fee: refused, stays Proposed, zero submissions, zero bonds.
        let err = e.commit_approval(&ins, true, false, 52).unwrap_err();
        assert!(err.contains("fee disclosure not confirmed"), "got {}", err);
        assert_eq!(e.pending.as_ref().map(|p| p.state), Some(IntentState::Proposed));
        assert_eq!(e.pending.as_ref().unwrap().approved_at, None);
        assert!(e.pending_action().is_none());
        assert_eq!(e.confirmed_count(), 0);
        assert_eq!(e.evaluate(&ins).state, AutoState::Approval);
        assert_eq!(e.evaluate(&ins).reason, "fee_exceeds_limit");

        // With explicit owner fee confirmation: committed, then confirmed.
        let c = e.commit_approval(&ins, true, true, 53).unwrap();
        assert_eq!(c.intent_id, pid);
        assert_eq!(c.plan.bond_atoms, BOND_ATOMS);
        assert_eq!(c.plan.fee_atoms, atoms("0.01"));
        assert_eq!(c.plan.remaining_after_atoms, atoms("9.99"));
        assert_eq!(e.settings.fee_ack_atoms, atoms("0.01"));
        assert_eq!(e.settings.fee_ack_remainder_atoms, Some(atoms("9.99")));
        e.mark_broadcast(pid, "tx-fee-over", 54).unwrap();
        e.mark_confirmed(pid, 77, 55).unwrap();
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.confirmed_bond_values(), vec![BOND_ATOMS]);
        assert_eq!(e.history[0].fee_atoms, atoms("0.01"));
        assert_eq!(e.history[0].amount_atoms, BOND_ATOMS);
        let after = ins_fee(atoms("9.99"), 0, 0);
        assert_eq!(e.evaluate(&after).state, AutoState::Waiting);
    }

    #[test]
    fn test_fee_approved_within_limit_leaves_ten() {
        let mut e = Engine::new();
        e.enable("fp-synthetic-wallet-0001", "open", atoms("0.01"), true, 1_000).unwrap();
        let ins = ins_fee(atoms("110.01"), atoms("0.01"), atoms("0.01"));
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "approval_required");
        assert!(ev.eligible);
        assert!(!ev.fee_exceeds_limit);
        assert!(!ev.remainder_below_ten, "exactly 10 Z0 remains, not below 10");
        assert!(!ev.disclosure_required);
        assert_eq!(ev.remaining_after_atoms, Some(atoms("10")));
        let plan = e.plan(&ins).unwrap();
        assert_eq!(plan.bond_atoms, BOND_ATOMS);
        assert_eq!(plan.fee_atoms, atoms("0.01"));
        assert_eq!(plan.remaining_after_atoms, atoms("10"));
        assert_eq!(plan.notes_after, vec![atoms("10")]);
        e.queue_proposal(&ins, 60, "tip").unwrap();
        let pv = e.prepare_approval(&ins, true, 61).unwrap();
        assert!(!pv.fee_disclosure);
        assert!(pv.approval_required);
        // No disclosure -> owner_confirmed_fee not required.
        let c = e.commit_approval(&ins, true, false, 62).unwrap();
        assert_eq!(c.plan.fee_atoms, atoms("0.01"));
        let pid = c.intent_id;
        e.mark_broadcast(pid, "tx-fee-ok", 63).unwrap();
        e.mark_confirmed(pid, 78, 64).unwrap();
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.confirmed_bond_values(), vec![BOND_ATOMS]);
        assert_eq!(e.settings.fee_ack_atoms, 0);
        assert_eq!(e.evaluate(&base(atoms("10"))).state, AutoState::Waiting);
    }

    #[test]
    fn test_fee_inside_limit_but_remainder_below_ten_disclosure() {
        let mut e = Engine::new();
        e.enable("fp-synthetic-wallet-0001", "open", atoms("0.01"), true, 1_000).unwrap();
        let ins = ins_fee(atoms("110"), atoms("0.01"), atoms("0.01"));
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "remainder_disclosure");
        assert!(!ev.fee_exceeds_limit);
        assert!(ev.remainder_below_ten);
        assert!(ev.disclosure_required);
        assert!(ev.eligible);
        assert_eq!(ev.remaining_after_atoms, Some(atoms("9.99")));
        assert_eq!(
            ev.message,
            "At exactly 110 Z0 with a nonzero fee, less than 10 Z0 would remain."
        );
        assert_eq!(e.plan(&ins).unwrap().remaining_after_atoms, atoms("9.99"), "plan is formed but needs fee acknowledgement");
        e.queue_proposal(&ins, 70, "tip").unwrap();
        let pv = e.prepare_approval(&ins, true, 71).unwrap();
        assert!(pv.fee_disclosure);
        assert!(pv.disclosure_text.contains("0.01"));
        assert!(pv.disclosure_text.contains("9.99"));
        assert!(pv.disclosure_text.contains("less than the 10 Z0 minimum remainder"));
        assert!(e.commit_approval(&ins, true, false, 72).is_err());
        assert_eq!(e.pending.as_ref().map(|p| p.state), Some(IntentState::Proposed));
        let pid = e.pending.as_ref().unwrap().id;
        let c = e.commit_approval(&ins, true, true, 73).unwrap();
        assert_eq!(c.intent_id, pid);
        assert_eq!(c.plan.remaining_after_atoms, atoms("9.99"));
        e.mark_broadcast(pid, "tx-rem", 74).unwrap();
        e.mark_confirmed(pid, 79, 75).unwrap();
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.confirmed_bond_values(), vec![BOND_ATOMS]);
    }

    #[test]
    fn test_insufficient_for_fee_and_never_negative_remainder() {
        let mut e = Engine::new();
        e.enable("fp-synthetic-wallet-0001", "open", atoms("50"), true, 1_000).unwrap();
        // free 110 < 100 + 20 fee -> cannot plan, reason insufficient_for_fee.
        let ins = ins_fee(atoms("110"), atoms("20"), atoms("50"));
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "insufficient_for_fee");
        assert!(!ev.eligible);
        assert_eq!(ev.remaining_after_atoms, None);
        assert!(e.plan(&ins).is_err());
        assert_eq!(e.plan(&ins).unwrap_err().reason, "insufficient_for_fee");
        e.queue_proposal(&ins, 80, "tip").unwrap();
        let err = e.commit_approval(&ins, true, true, 81).unwrap_err();
        assert!(err.contains("insufficient_for_fee"));
        assert_eq!(e.confirmed_count(), 0);
        assert!(e.pending.is_none());

        // fee 20 exceeds max 0 AND leaves negative remainder: fee_exceeds_limit, still not eligible.
        let ins = ins_fee(atoms("110"), atoms("20"), 0);
        let ev = e.evaluate(&ins);
        assert_eq!(ev.reason, "fee_exceeds_limit");
        assert!(ev.fee_exceeds_limit);
        assert!(ev.disclosure_required);
        assert!(!ev.eligible);
        assert_eq!(ev.remaining_after_atoms, None);
        assert!(e.plan(&ins).is_err());
        e.queue_proposal(&ins, 82, "tip").unwrap();
        assert!(e.pending.is_some(), "proposal is queued for display/approval");
        assert!(e.commit_approval(&ins, true, true, 83).is_err());
        assert_eq!(e.confirmed_count(), 0);
        assert!(e.pending.is_none());

        // Fee so large it overflows bond+fee: no panic, not eligible.
        let ins = ins_fee(atoms("110"), u128::MAX, u128::MAX);
        let ev = e.evaluate(&ins);
        assert!(!ev.eligible);
        assert_eq!(ev.state, AutoState::Approval);
        assert!(ev.remaining_after_atoms.is_none());

        // Plan is always exactly 100 Z0 when fee is a bit over 10 and free is enough: 120 with fee 15 -> remaining 5.
        let ins = ins_fee(atoms("120"), atoms("15"), atoms("15"));
        let ev = e.evaluate(&ins);
        assert_eq!(ev.reason, "remainder_disclosure");
        assert!(ev.eligible);
        assert_eq!(ev.remaining_after_atoms, Some(atoms("5")));
        let pl = e.plan(&ins).unwrap();
        assert_eq!(pl.bond_atoms, BOND_ATOMS, "denomination never absorbs a fee");
        assert_eq!(pl.fee_atoms, atoms("15"));
        assert_eq!(pl.remaining_after_atoms, atoms("5"));
        assert_eq!(pl.bond_atoms + pl.fee_atoms + pl.remaining_after_atoms, atoms("120"));
    }

    #[test]
    fn test_paused_offline_stale_fork_and_recovery() {
        let mut e = enabled_engine();
        let ok = base(atoms("110"));
        for (field, reason) in [
            ("offline", "offline"),
            ("stale", "stale"),
            ("tip_mismatch", "tip_mismatch"),
        ] {
            let mut ins = ok.clone();
            match field {
                "offline" => ins.online = false,
                "stale" => ins.fresh = false,
                _ => ins.tip_matches = false,
            }
            let ev = e.evaluate(&ins);
            assert_eq!(ev.state, AutoState::Paused, "{} must pause", field);
            assert_eq!(ev.reason, reason);
            assert!(!ev.eligible);
            assert_eq!(ev.bond_atoms, 0);
            assert!(!ev.next_action.is_empty());
            let q = e.queue_proposal(&ins, 10, "tip").unwrap();
            assert_eq!(q.state, AutoState::Paused);
            assert!(e.pending.is_none(), "no proposal while paused ({})", field);
            assert_eq!(e.confirmed_count(), 0);
        }

        let rec = BondInputs { recovery_pending: true, ..ok.clone() };
        let ev = e.evaluate(&rec);
        assert_eq!(ev.state, AutoState::Paused);
        assert_eq!(ev.reason, "recovery");
        assert!(!ev.eligible);
        assert!(e.queue_proposal(&rec, 11, "tip").unwrap().state == AutoState::Paused);
        assert!(e.pending.is_none());

        // Recovery has priority over any other condition (except a durable unknown intent).
        let rec2 = BondInputs { recovery_pending: true, authorised: false, online: false, ..ok.clone() };
        assert_eq!(e.evaluate(&rec2).reason, "recovery");
        // Offline beats stale/tip.
        let mut both = ok.clone();
        both.online = false;
        both.fresh = false;
        both.tip_matches = false;
        assert_eq!(e.evaluate(&both).reason, "offline");
        assert_eq!(e.evaluate(&ok).state, AutoState::Approval, "control case is eligible");
    }

    #[test]
    fn test_no_locked_authority_and_unlocked_still_need_approval() {
        let mut e = enabled_engine();
        let ins = BondInputs {
            locked_permission: false,
            spending_locked: true,
            screen_locked: true,
            ..base(atoms("110"))
        };
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "approval_required");
        assert!(ev.eligible);
        assert_eq!(ev.state.label(), "Approval required");
        // Queued proposal is never auto-submitted while locked.
        e.queue_proposal(&ins, 10, "tip").unwrap();
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Proposed);
        assert!(e.pending_action().is_none(), "locked wallet must never get an executable auto-submit");
        assert_eq!(e.confirmed_count(), 0);

        // Even with an unlocked spending session, approval mode still requires per-bond owner approval.
        let unlocked = BondInputs { spending_locked: false, screen_locked: false, ..ins.clone() };
        let ev = e.evaluate(&unlocked);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "approval_required");
        assert!(ev.eligible);
        assert!(e.pending_action().is_none());

        // locked_permission=true is unsupported: fail closed, paused, never submitted.
        let mut e2 = enabled_engine();
        let locked_cap = BondInputs { locked_permission: true, ..base(atoms("500")) };
        let ev = e2.evaluate(&locked_cap);
        assert_eq!(ev.state, AutoState::Paused);
        assert_eq!(ev.reason, "locked_capability_unavailable");
        assert!(!ev.eligible);
        assert!(e2.queue_proposal(&locked_cap, 10, "tip").unwrap().state == AutoState::Paused);
        assert!(e2.pending.is_none());
        assert!(e2.pending_action().is_none());
        assert_eq!(e2.confirmed_count(), 0);
        let st = status(&e2, &locked_cap);
        assert_eq!(jget(&st, "locked_capability"), &J::Bool(false));
        assert_eq!(jget(&st, "background_permission"), &J::Bool(false));
    }

    #[test]
    fn test_revoked_and_term_not_approved() {
        let mut e = enabled_engine();
        let ins = BondInputs { authorised: false, ..base(atoms("110")) };
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "not_authorised");
        assert!(!ev.eligible);
        let q = e.queue_proposal(&ins, 10, "tip").unwrap();
        assert_eq!(q.state, AutoState::Approval);
        assert!(e.pending.is_some(), "proposal queued only");
        let pv = e.prepare_approval(&ins, true, 11).unwrap();
        assert!(!pv.approval_required);
        assert!(pv.preview_changed);
        assert!(e.commit_approval(&ins, true, true, 12).is_err());
        assert_eq!(e.confirmed_count(), 0);
        assert!(e.pending_action().is_none());
        assert!(e.pending.is_none());

        // No approved term via inputs.
        let e = enabled_engine();
        let ins = BondInputs { term_approved: false, ..base(atoms("110")) };
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "term_not_approved");
        assert!(!ev.eligible);
        assert_eq!(e.plan(&ins).unwrap_err().reason, "term_not_approved");

        // No approved term via settings (enable with term_approved=false).
        let mut e2 = Engine::new();
        e2.enable("fp-synthetic-wallet-0001", "30d", 0, false, 1_000).unwrap();
        let ev = e2.evaluate(&base(atoms("110")));
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "term_not_approved");
        assert!(!ev.eligible);
        assert!(e2.commit_approval(&base(atoms("110")), true, true, 5).is_err());

        // Authorisation cleared in settings while inputs claim authorised: still fail closed.
        let mut e3 = enabled_engine();
        e3.settings.authorised = false;
        assert_eq!(e3.evaluate(&base(atoms("110"))).reason, "not_authorised");
        assert_eq!(e3.evaluate(&base(atoms("110"))).state, AutoState::Approval);
    }

    #[test]
    fn test_unknown_outcome_prior_intent_blocks() {
        let mut e = enabled_engine();
        let ins = BondInputs { prior_intent_unknown: true, ..base(atoms("110")) };
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Pending);
        assert_eq!(ev.reason, "unknown_outcome");
        assert!(!ev.eligible);
        assert_eq!(ev.bond_atoms, 0);
        assert!(!ev.next_action.is_empty());
        let q = e.queue_proposal(&ins, 10, "tip").unwrap();
        assert_eq!(q.state, AutoState::Pending);
        assert!(e.pending.is_none(), "no new proposal while an earlier outcome is unknown");
        assert!(e.pending_action().is_none());
        assert_eq!(e.confirmed_count(), 0);

        // A pending Proposed proposal plus prior_intent_unknown -> Pending, still no second intent.
        let ok = base(atoms("110"));
        e.queue_proposal(&ok, 11, "tip").unwrap();
        assert_eq!(e.pending.as_ref().unwrap().id, 1);
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Pending);
        assert_eq!(ev.reason, "unknown_outcome");
        e.queue_proposal(&ins, 12, "tip").unwrap();
        assert_eq!(e.pending.as_ref().unwrap().id, 1);
        assert_eq!(e.next_id, 2);
    }

    #[test]
    fn test_unknown_intent_reconcile_and_foreign_tx_refused() {
        let mut e = enabled_engine();
        let ins = base(atoms("110"));
        e.queue_proposal(&ins, 10, "tip").unwrap();
        e.prepare_approval(&ins, true, 11).unwrap();
        let c = e.commit_approval(&ins, true, false, 12).unwrap();
        let pid = c.intent_id;
        // Response lost before the txid could be recorded.
        e.mark_unknown(pid, 13).unwrap();
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Unknown);
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Pending);
        assert_eq!(ev.reason, "unknown_outcome");
        assert!(e.pending_action().is_none(), "unknown outcome never allows a new signature");
        // Queueing during Unknown does nothing.
        e.queue_proposal(&ins, 14, "tip").unwrap();
        assert_eq!(e.pending.as_ref().unwrap().id, pid);
        assert_eq!(e.next_id, 2);
        assert_eq!(e.confirmed_count(), 0);

        // Not found yet -> stays pending, outcome Pending.
        assert_eq!(e.reconcile(pid, None, None, 15).unwrap(), ReconcileOutcome::Pending);
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Pending);
        assert!(e.pending_action().is_none());
        assert_eq!(e.reconcile(pid, None, None, 16).unwrap(), ReconcileOutcome::Pending);
        assert_eq!(e.confirmed_count(), 0);

        // Found in mempool (txid adopted, unconfirmed) -> Pending, broadcast_count 1.
        assert_eq!(e.reconcile(pid, Some("tx-lost-0001"), None, 17).unwrap(), ReconcileOutcome::Pending);
        assert_eq!(e.pending.as_ref().unwrap().broadcast_txid.as_deref(), Some("tx-lost-0001"));
        assert_eq!(e.pending.as_ref().unwrap().broadcast_count, 1);
        assert_eq!(e.evaluate(&ins).reason, "pending");

        // Confirmed with the same txid -> Confirmed exactly once.
        assert_eq!(e.reconcile(pid, Some("tx-lost-0001"), Some(88), 18).unwrap(), ReconcileOutcome::Confirmed);
        assert!(e.pending.is_none());
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.confirmed_bond_values(), vec![BOND_ATOMS]);
        assert_eq!(e.evaluate(&base(atoms("10"))).state, AutoState::Waiting);

        // A different txid is never adopted (not before, not after confirmation).
        assert!(e.reconcile(pid, Some("tx-foreign-9999"), Some(89), 19).is_err());
        assert!(e.reconcile(pid, Some("tx-foreign-9999"), None, 20).is_err());
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.history.len(), 1);
        assert_eq!(e.history[0].confirmed_height, Some(88));

        // Unknown id -> error.
        assert!(e.reconcile(4242, Some("tx-x"), Some(1), 21).is_err());
    }

    #[test]
    fn test_broadcast_reconcile_with_recorded_txid_and_foreign_refusal() {
        let mut e = enabled_engine();
        let ins = base(atoms("110"));
        e.queue_proposal(&ins, 10, "tip").unwrap();
        e.prepare_approval(&ins, true, 11).unwrap();
        let pid = e.commit_approval(&ins, true, false, 12).unwrap().intent_id;
        e.mark_broadcast(pid, "tx-recorded-0001", 13).unwrap();
        e.mark_unknown(pid, 14).unwrap();
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Unknown);
        assert_eq!(e.evaluate(&ins).reason, "unknown_outcome");
        // Foreign txid refused; the recorded txid is unchanged and nothing is counted.
        let err = e.reconcile(pid, Some("tx-other-0002"), Some(50), 15).unwrap_err();
        assert!(err.contains("foreign") || err.contains("does not match"), "got {}", err);
        assert_eq!(e.pending.as_ref().unwrap().broadcast_txid.as_deref(), Some("tx-recorded-0001"));
        assert_eq!(e.confirmed_count(), 0);
        // Same txid, unconfirmed -> Pending (not Unknown anymore), no new signature.
        assert_eq!(e.reconcile(pid, Some("tx-recorded-0001"), None, 16).unwrap(), ReconcileOutcome::Pending);
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Pending);
        assert!(e.pending_action().is_none());
        // Same txid confirmed -> Confirmed.
        assert_eq!(e.reconcile(pid, Some("tx-recorded-0001"), Some(51), 17).unwrap(), ReconcileOutcome::Confirmed);
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.confirmed_bond_values(), vec![BOND_ATOMS]);
        assert!(e.pending.is_none());
        assert_eq!(e.history[0].confirmed_height, Some(51));
    }

    #[test]
    fn test_reorg_same_tx_reconfirmed_at_new_height_counts_once() {
        let mut e = enabled_engine();
        let ins = base(atoms("110"));
        let pid = run_bond(&mut e, &ins, false, 100, "tx-reorg-0001", 200);
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.history.len(), 1);
        assert_eq!(e.history[0].confirmed_height, Some(200));

        // Reorg: the same tx is seen again in the mempool (not confirmed at this observation).
        assert_eq!(e.reconcile(pid, Some("tx-reorg-0001"), None, 110).unwrap(), ReconcileOutcome::Pending);
        assert_eq!(e.confirmed_count(), 1, "still exactly one bond");
        assert!(e.pending.is_none(), "no pending slot is reopened by a reorg");
        assert!(e.pending_action().is_none());

        // Reconfirmed at a different height: still ONE bond, height updated.
        assert_eq!(e.reconcile(pid, Some("tx-reorg-0001"), Some(201), 111).unwrap(), ReconcileOutcome::Confirmed);
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.history.len(), 1);
        assert_eq!(e.confirmed_bond_values(), vec![BOND_ATOMS]);
        assert_eq!(e.history[0].confirmed_height, Some(201));

        // Repeated reconfirmation at yet another height: still one.
        assert_eq!(e.reconcile(pid, Some("tx-reorg-0001"), Some(202), 112).unwrap(), ReconcileOutcome::Confirmed);
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.history.len(), 1);
        assert_eq!(e.history[0].confirmed_height, Some(202));

        // A foreign txid claiming the same intent is refused and changes nothing.
        assert!(e.reconcile(pid, Some("tx-foreign-0002"), Some(203), 113).is_err());
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.history[0].confirmed_height, Some(202));

        // mark_confirmed on the already confirmed id stays idempotent.
        e.mark_confirmed(pid, 204, 114).unwrap();
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.history.len(), 1);
    }

    #[test]
    fn test_stop_after_prep_confirmed_disables_auto() {
        let mut e = enabled_engine();
        let ins = prep_ins(atoms("130"), 0, 0, &[atoms("80"), atoms("50")]);
        e.queue_proposal(&ins, 10, "tip").unwrap();
        e.prepare_approval(&ins, true, 11).unwrap();
        let c = e.commit_approval(&ins, true, false, 12).unwrap();
        let pid = c.intent_id;
        assert!(c.plan.prep.is_some());

        // Owner approves only the preparation self-payment and stops there.
        let ev = e.handle_prep_confirmed(pid, &ins, false, 13).unwrap();
        assert_eq!(ev, EngineEvent::StopAfterPrep { auto_disabled: true });
        assert!(!e.settings.enabled);
        assert!(e.pending.is_none(), "no bond intent remains");
        assert!(e.pending_action().is_none());
        assert_eq!(e.confirmed_count(), 0);
        assert_eq!(e.confirmed_bond_values(), Vec::<u128>::new());
        assert_eq!(e.history.len(), 1);
        assert_eq!(e.history[0].state, "stopped");
        assert_eq!(e.history[0].amount_atoms, 0, "the self-payment is not a bond");
        assert_eq!(e.history[0].prep_atoms, atoms("100"));
        assert_eq!(e.history[0].confirmed_height, None);
        let after = e.evaluate(&ins);
        assert_eq!(after.state, AutoState::Off);
        assert!(!after.auto);
        assert_eq!(e.evaluate(&prep_ins(atoms("30"), 0, 0, &[atoms("30")])).state, AutoState::Off);
        // No bond can be proposed or submitted after the stop.
        assert!(e.queue_proposal(&ins, 14, "tip").unwrap().state == AutoState::Off);
        assert!(e.pending.is_none());
        assert!(e.commit_approval(&ins, true, true, 15).is_err());
        assert_eq!(e.confirmed_count(), 0);
        // History survives a round-trip.
        let loaded = Engine::load(&e.to_json()).unwrap();
        assert_eq!(loaded.confirmed_count(), 0);
        assert_eq!(loaded.history.len(), 1);
        assert_eq!(loaded.history[0].state, "stopped");
        assert!(!loaded.settings.enabled);

        // Stop is also safe when the caller reports the prep confirmation on a plan that had no
        // separate prep (the fixture seeds prepared_note=true): auto disables, no bond is created.
        let mut e2 = enabled_engine();
        let ins2 = base(atoms("110"));
        e2.queue_proposal(&ins2, 10, "tip").unwrap();
        e2.prepare_approval(&ins2, true, 11).unwrap();
        let pid2 = e2.commit_approval(&ins2, true, false, 12).unwrap().intent_id;
        let ev = e2.handle_prep_confirmed(pid2, &ins2, false, 13).unwrap();
        assert_eq!(ev, EngineEvent::StopAfterPrep { auto_disabled: true });
        assert!(!e2.settings.enabled);
        assert!(e2.pending.is_none());
        assert_eq!(e2.confirmed_count(), 0);
        assert_eq!(e2.history[0].state, "stopped");
    }

    #[test]
    fn test_prep_confirmed_with_reauthorisation_needs_fresh_approval() {
        let mut e = enabled_engine();
        let ins = prep_ins(atoms("130"), 0, 0, &[atoms("80"), atoms("50")]);
        e.queue_proposal(&ins, 10, "tip").unwrap();
        e.prepare_approval(&ins, true, 11).unwrap();
        let c = e.commit_approval(&ins, true, false, 12).unwrap();
        let pid = c.intent_id;
        let digest_before = e.pending.as_ref().unwrap().input_digest.clone();

        // Owner re-authenticates after the prep confirmed and wants to continue.
        let ev = e.handle_prep_confirmed(pid, &ins, true, 13).unwrap();
        assert_eq!(ev, EngineEvent::Nothing);
        {
            let p = e.pending.as_ref().unwrap();
            assert_eq!(p.state, IntentState::Proposed);
            assert_eq!(p.approved_at, None);
            assert!(!p.fresh_auth_at_approval);
            assert!(!p.preview_matches_original);
            assert_eq!(p.plan.prep, None, "the prepared note exists now; no second preparation");
            assert_eq!(p.plan.remaining_after_atoms, atoms("30"));
            assert_ne!(p.input_digest, digest_before);
        }
        assert!(e.pending_action().is_none());
        // Old inputs (before preparation) can no longer commit: inputs changed.
        assert!(e.commit_approval(&ins, true, false, 14).is_err());
        // Fresh authentication is required.
        let refreshed = BondInputs {
            auto: true,
            free_spendable_atoms: atoms("130"),
            prepared_note: true,
            notes_atoms: vec![atoms("30"), atoms("100")],
            ..BondInputs::default()
        };
        assert!(e.prepare_approval(&refreshed, false, 15).is_err());
        let pv = e.prepare_approval(&refreshed, true, 16).unwrap();
        assert!(!pv.preview_changed, "refreshed inputs match the post-preparation digest");
        assert!(pv.approval_required);
        assert_eq!(pv.plan.prep, None);
        assert_eq!(pv.plan.bond_atoms, BOND_ATOMS);
        assert_eq!(pv.plan.remaining_after_atoms, atoms("30"));
        let c2 = e.commit_approval(&refreshed, true, false, 17).unwrap();
        assert_eq!(c2.intent_id, pid);
        assert_eq!(c2.plan.prep, None);
        e.mark_broadcast(pid, "tx-after-prep", 18).unwrap();
        e.mark_confirmed(pid, 60, 19).unwrap();
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.history[0].prep_atoms, 0, "preparation happened in the earlier, unconfirmed intent");
        assert_eq!(e.history[0].amount_atoms, BOND_ATOMS);
        assert_eq!(e.evaluate(&prep_ins(atoms("30"), 0, 0, &[atoms("30")])).state, AutoState::Waiting);
    }

    #[test]
    fn test_handle_prep_confirmed_error_paths() {
        let mut e = enabled_engine();
        assert!(e.handle_prep_confirmed(1, &base(atoms("110")), false, 1).is_err());
        let ins = base(atoms("110"));
        e.queue_proposal(&ins, 1, "tip").unwrap();
        assert!(e.handle_prep_confirmed(99, &ins, false, 2).is_err());
        // Proposed (not approved) can be stopped, but cannot continue to a bond.
        assert!(e.handle_prep_confirmed(1, &ins, true, 3).is_err());
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Proposed);
        let pid = e.pending.as_ref().unwrap().id;
        e.prepare_approval(&ins, true, 4).unwrap();
        e.commit_approval(&ins, true, false, 5).unwrap();
        // No preparation was planned for this intent: "continue" is refused.
        assert!(e.handle_prep_confirmed(pid, &ins, true, 6).is_err());
        e.mark_broadcast(pid, "tx-noprep", 7).unwrap();
        // Already broadcast: handle_prep_confirmed refuses, never touches the in-flight bond.
        assert!(e.handle_prep_confirmed(pid, &ins, false, 8).is_err());
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Broadcast);
        assert!(e.settings.enabled);
    }

    #[test]
    fn test_manual_spend_race_commit_refused() {
        let mut e = enabled_engine();
        let ins = base(atoms("110"));
        e.queue_proposal(&ins, 10, "tip").unwrap();
        let pid = e.pending.as_ref().unwrap().id;
        e.prepare_approval(&ins, true, 11).unwrap();
        // A manual spend wins the race: refreshed confirmed spendable is 109 Z0.
        let raced = base(atoms("109"));
        let err = e.commit_approval(&raced, true, false, 12).unwrap_err();
        assert!(err.contains("below_threshold"), "got {}", err);
        assert!(e.seen_manual_conflict);
        assert!(e.pending.is_none(), "reservation dropped without consuming any input");
        assert!(e.pending_action().is_none());
        assert_eq!(e.confirmed_count(), 0);
        assert_eq!(e.confirmed_bond_values(), Vec::<u128>::new());
        assert!(e.history.is_empty(), "no bond or failure is recorded for an unreserved cancel");
        let _ = pid;
        // Status reflects Waiting after the conflict.
        let st = status(&e, &raced);
        assert_eq!(jget(&st, "auto_state"), &J::s("waiting"));
        assert_eq!(jget(&st, "confirmed_new_bonds"), &J::u64(0));
        assert_eq!(jget(&st, "pending"), &J::Null);
        assert_eq!(jget(&st, "seen_manual_conflict"), &J::Bool(true));

        // A later scan with enough funds can propose again (new id, single pending).
        let ins2 = base(atoms("110"));
        e.queue_proposal(&ins2, 20, "tip-2").unwrap();
        let id2 = e.pending.as_ref().unwrap().id;
        assert_eq!(id2, 2);
        e.prepare_approval(&ins2, true, 21).unwrap();
        let c = e.commit_approval(&ins2, true, false, 22).unwrap();
        e.mark_broadcast(c.intent_id, "tx-after-race", 23).unwrap();
        e.mark_confirmed(c.intent_id, 31, 24).unwrap();
        assert_eq!(e.confirmed_count(), 1);
    }

    #[test]
    fn test_prepare_cancels_preview_when_funds_drop() {
        let mut e = enabled_engine();
        let ins = base(atoms("110"));
        e.queue_proposal(&ins, 10, "tip").unwrap();
        let pv = e.prepare_approval(&base(atoms("109")), true, 11).unwrap();
        assert!(pv.preview_changed);
        assert!(!pv.approval_required, "no approval can be offered when the bond is no longer warranted");
        assert!(pv.fresh_auth_required);
        assert!(e.seen_manual_conflict);
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Proposed);
        assert!(e.commit_approval(&base(atoms("109")), true, false, 12).is_err());
        assert_eq!(e.confirmed_count(), 0);
        assert!(e.pending.is_none());
    }

    #[test]
    fn test_input_change_requires_new_fresh_approval() {
        let mut e = enabled_engine();
        let ins = base(atoms("110"));
        e.queue_proposal(&ins, 10, "tip-A").unwrap();
        let pid = e.pending.as_ref().unwrap().id;
        let d0 = e.pending.as_ref().unwrap().input_digest.clone();
        assert_eq!(d0.len(), 32);
        assert!(d0.bytes().all(|b| b.is_ascii_hexdigit()));

        // Balance grew before approval (110 -> 150): commit without a refreshed preview is refused.
        let refreshed = base(atoms("150"));
        let err = e.commit_approval(&refreshed, true, false, 11).unwrap_err();
        assert!(err.contains("inputs changed; fresh approval required"), "got {}", err);
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Proposed);
        assert!(e.pending_action().is_none());
        assert_eq!(e.confirmed_count(), 0);

        // Fresh preview shows the changed plan and flags that a NEW fresh approval is required.
        let pv = e.prepare_approval(&refreshed, true, 12).unwrap();
        assert!(pv.preview_changed);
        assert!(pv.approval_required);
        assert!(pv.fresh_auth_required);
        assert_eq!(pv.intent_id, pid);
        assert_eq!(pv.plan.remaining_after_atoms, atoms("50"));
        assert_eq!(pv.plan.notes_after, vec![atoms("50")]);
        {
            let p = e.pending.as_ref().unwrap();
            assert_eq!(p.approved_at, None);
            assert!(!p.preview_matches_original);
            assert_ne!(p.input_digest, d0);
            assert_eq!(p.state, IntentState::Proposed);
        }
        // Preparing again with the same refreshed inputs matches the new preview.
        let pv2 = e.prepare_approval(&refreshed, true, 13).unwrap();
        assert!(!pv2.preview_changed);
        assert!(pv2.approval_required);
        assert!(e.pending.as_ref().unwrap().preview_matches_original);
        // Commit the refreshed plan.
        let c = e.commit_approval(&refreshed, true, false, 14).unwrap();
        assert_eq!(c.intent_id, pid);
        assert_eq!(c.plan.remaining_after_atoms, atoms("50"));
        e.mark_broadcast(pid, "tx-150-refreshed", 15).unwrap();
        e.mark_confirmed(pid, 33, 16).unwrap();
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.confirmed_bond_values(), vec![BOND_ATOMS]);
    }

    #[test]
    fn test_fee_change_requires_new_approval_and_disclosure() {
        let mut e = enabled_engine();
        let ins = ins_fee(atoms("110"), 0, 0);
        e.queue_proposal(&ins, 10, "tip").unwrap();
        let pid = e.pending.as_ref().unwrap().id;
        e.prepare_approval(&ins, true, 11).unwrap();
        // Fee appears: 0.01 with approved limit 0.01 -> remainder 9.99 -> disclosure needed.
        let refreshed = ins_fee(atoms("110"), atoms("0.01"), atoms("0.01"));
        let err = e.commit_approval(&refreshed, true, true, 12).unwrap_err();
        assert!(err.contains("inputs changed"), "got {}", err);
        let pv = e.prepare_approval(&refreshed, true, 13).unwrap();
        assert!(pv.preview_changed);
        assert!(pv.approval_required);
        assert!(pv.fee_disclosure);
        assert!(pv.disclosure_text.contains("0.01"));
        // Owner confirmation flag still required after the refreshed disclosure.
        assert!(e.commit_approval(&refreshed, true, false, 14).is_err());
        let c = e.commit_approval(&refreshed, true, true, 15).unwrap();
        assert_eq!(c.intent_id, pid);
        assert_eq!(c.plan.fee_atoms, atoms("0.01"));
        assert_eq!(c.plan.remaining_after_atoms, atoms("9.99"));
        assert_eq!(c.plan.bond_atoms, BOND_ATOMS);
        e.mark_broadcast(pid, "tx-fee-refreshed", 16).unwrap();
        e.mark_confirmed(pid, 34, 17).unwrap();
        assert_eq!(e.confirmed_count(), 1);
    }

    #[test]
    fn test_digest_sensitivity_and_note_order() {
        let mut e = enabled_engine();
        let ins = prep_ins(atoms("130"), 0, 0, &[atoms("80"), atoms("50")]);
        e.queue_proposal(&ins, 10, "tip-1").unwrap();
        let d0 = e.pending.as_ref().unwrap().input_digest.clone();
        // Same inputs in another order -> identical digest and preview.
        let reordered = prep_ins(atoms("130"), 0, 0, &[atoms("50"), atoms("80")]);
        let pv = e.prepare_approval(&reordered, true, 11).unwrap();
        assert!(!pv.preview_changed);
        assert_eq!(e.pending.as_ref().unwrap().input_digest, d0);

        // Extra note -> digest changes.
        let more_notes = prep_ins(atoms("135"), 0, 0, &[atoms("80"), atoms("50"), atoms("5")]);
        let pv = e.prepare_approval(&more_notes, true, 12).unwrap();
        assert!(pv.preview_changed);
        let d1 = e.pending.as_ref().unwrap().input_digest.clone();
        assert_ne!(d1, d0);

        // Fee change -> digest changes.
        let fee_changed = prep_ins(atoms("135"), 1_000_000, 1_000_000, &[atoms("80"), atoms("50"), atoms("5")]);
        let pv = e.prepare_approval(&fee_changed, true, 13).unwrap();
        assert!(pv.preview_changed);
        let d2 = e.pending.as_ref().unwrap().input_digest.clone();
        assert_ne!(d2, d1);

        // Fee limit change (max_fee) -> digest changes.
        let max_changed = prep_ins(atoms("135"), 1_000_000, 2_000_000, &[atoms("80"), atoms("50"), atoms("5")]);
        let pv = e.prepare_approval(&max_changed, true, 14).unwrap();
        assert!(pv.preview_changed);
        let d3 = e.pending.as_ref().unwrap().input_digest.clone();
        assert_ne!(d3, d2);

        // Term change (settings) -> digest changes.
        e.settings.term = "90d".to_string();
        let pv = e.prepare_approval(&max_changed, true, 15).unwrap();
        assert!(pv.preview_changed);
        assert!(pv.approval_required);
        let d4 = e.pending.as_ref().unwrap().input_digest.clone();
        assert_ne!(d4, d3);

        // Identity change (settings) -> digest changes.
        e.settings.identity = "fp-synthetic-wallet-0002".to_string();
        let pv = e.prepare_approval(&max_changed, true, 16).unwrap();
        assert!(pv.preview_changed);
        assert!(pv.approval_required);
        let d5 = e.pending.as_ref().unwrap().input_digest.clone();
        assert_ne!(d5, d4);

        // Tip hash change -> the old preview no longer matches; commit is refused until the
        // preview is refreshed against the new tip, and the refreshed digest differs.
        assert!(e.refresh_tip_hash("tip-2"));
        assert!(!e.refresh_tip_hash("tip-2"));
        assert!(!e.pending.as_ref().unwrap().preview_matches_original);
        let err = e.commit_approval(&max_changed, true, true, 18).unwrap_err();
        assert!(err.contains("inputs changed"), "got {}", err);
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Proposed);
        assert!(e.pending_action().is_none());
        let pv = e.prepare_approval(&max_changed, true, 19).unwrap();
        assert!(pv.preview_changed);
        assert!(pv.approval_required);
        let d6 = e.pending.as_ref().unwrap().input_digest.clone();
        assert_ne!(d6, d5);
        let pv = e.prepare_approval(&max_changed, true, 20).unwrap();
        assert!(!pv.preview_changed);
        assert!(e.pending.as_ref().unwrap().preview_matches_original);
        // The refreshed plan commits under the new tip context.
        let c = e.commit_approval(&max_changed, true, true, 21).unwrap();
        assert_eq!(c.plan.bond_atoms, BOND_ATOMS);
        e.mark_broadcast(c.intent_id, "tx-tip-refreshed", 22).unwrap();
        e.mark_confirmed(c.intent_id, 15, 23).unwrap();
        assert_eq!(e.confirmed_count(), 1);

        // fnv1a128 sanity: deterministic, 32 hex chars, different inputs differ.
        assert_eq!(fnv1a128_hex(b"autobond"), fnv1a128_hex(b"autobond"));
        assert_ne!(fnv1a128_hex(b"autobond"), fnv1a128_hex(b"autobond2"));
        assert_eq!(fnv1a128_hex(b"autobond").len(), 32);
    }

    #[test]
    fn test_prepare_and_commit_error_paths() {
        let mut e = enabled_engine();
        let ins = base(atoms("110"));
        assert!(e.prepare_approval(&ins, true, 1).is_err());
        assert!(e.commit_approval(&ins, true, true, 1).is_err());
        e.queue_proposal(&ins, 1, "tip").unwrap();
        let pid = e.pending.as_ref().unwrap().id;
        // Fresh auth refused leaves the proposal untouched.
        assert!(e.prepare_approval(&ins, false, 2).is_err());
        assert!(e.commit_approval(&ins, false, false, 2).is_err());
        assert_eq!(e.pending.as_ref().unwrap().approved_at, None);
        // Wrong intent id for broadcast/confirm/fail is refused.
        assert!(e.mark_broadcast(pid + 1, "tx", 3).is_err());
        assert!(e.mark_confirmed(pid + 1, 1, 3).is_err());
        assert!(e.mark_failed(pid + 1, "x", 3).is_err());
        assert!(e.mark_unknown(pid + 1, 3).is_err());
        // Broadcast from Proposed is refused; unknown from Proposed is refused.
        assert!(e.mark_broadcast(pid, "tx", 3).is_err());
        assert!(e.mark_unknown(pid, 3).is_err());
        // Confirm from Proposed is refused (confirmation implies an approved, broadcast bond).
        assert!(e.mark_confirmed(pid, 1, 3).is_err());
        // Empty txid is refused once approved.
        e.prepare_approval(&ins, true, 4).unwrap();
        e.commit_approval(&ins, true, false, 5).unwrap();
        assert!(e.mark_broadcast(pid, "   ", 6).is_err());
        assert!(e.mark_broadcast(pid, "", 6).is_err());
        e.mark_broadcast(pid, "tx-ok", 7).unwrap();
        // Reconcile on a broadcast intent: not found -> Pending; then failed from Pending refused.
        assert_eq!(e.reconcile(pid, None, None, 8).unwrap(), ReconcileOutcome::Pending);
        assert!(e.mark_failed(pid, "late failure", 9).is_err());
        assert!(e.pending.is_some(), "pending kept for reconciliation");
        // Confirm without txid in reconcile still requires a found txid to confirm; after
        // mark_confirmed from Pending it is accepted (confirmation proves broadcast).
        e.mark_confirmed(pid, 5, 10).unwrap();
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.pending.as_ref().map(|p| p.id), None);
        let st = status(&e, &base(atoms("10")));
        let arr = jget(&st, "history").as_arr().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0].get("prep_atoms").unwrap(), &J::u(0));
    }

    #[test]
    fn test_mark_failed_rules() {
        let mut e = enabled_engine();
        let ins = base(atoms("110"));
        // Fail a Proposed proposal (never broadcast): allowed, Failed history, slot cleared.
        e.queue_proposal(&ins, 10, "tip").unwrap();
        let pid = e.pending.as_ref().unwrap().id;
        e.mark_failed(pid, "owner declined", 11).unwrap();
        assert!(e.pending.is_none());
        assert_eq!(e.history.len(), 1);
        assert_eq!(e.history[0].state, "failed");
        assert_eq!(e.history[0].amount_atoms, BOND_ATOMS);
        assert_eq!(e.history[0].confirmed_height, None);
        assert!(e.history[0].note.contains("owner declined"));
        assert_eq!(e.confirmed_count(), 0);
        assert_eq!(e.confirmed_bond_values(), Vec::<u128>::new());
        // Idempotent retry adds nothing.
        e.mark_failed(pid, "owner declined", 12).unwrap();
        assert_eq!(e.history.len(), 1);
        // Reconcile a failed intent without any found tx -> Failed.
        assert_eq!(e.reconcile(pid, None, None, 13).unwrap(), ReconcileOutcome::Failed);
        // A found tx for a failed intent requires manual review (never auto-adopted).
        assert!(e.reconcile(pid, Some("tx-surprise"), Some(3), 14).is_err());
        // Confirmed ids cannot later be failed.
        let ins2 = base(atoms("110"));
        let pid2 = run_bond(&mut e, &ins2, false, 20, "tx-fail-2", 21);
        assert_eq!(e.confirmed_count(), 1);
        assert!(e.mark_failed(pid2, "too late", 22).is_err());
        assert_eq!(e.confirmed_count(), 1);

        // Submitting (approved, provably not broadcast by caller): failure allowed.
        let mut e2 = enabled_engine();
        e2.queue_proposal(&ins, 10, "tip").unwrap();
        e2.prepare_approval(&ins, true, 11).unwrap();
        let c = e2.commit_approval(&ins, true, false, 12).unwrap();
        e2.mark_failed(c.intent_id, "signer unavailable", 13).unwrap();
        assert!(e2.pending.is_none());
        assert_eq!(e2.confirmed_count(), 0);
        assert_eq!(e2.history[0].state, "failed");
        assert!(e2.history[0].note.contains("signer unavailable"));

        // Broadcast / Pending / Unknown: failure is refused, intent kept.
        for step in 0..3 {
            let mut e3 = enabled_engine();
            e3.queue_proposal(&ins, 10, "tip").unwrap();
            e3.prepare_approval(&ins, true, 11).unwrap();
            let id = e3.commit_approval(&ins, true, false, 12).unwrap().intent_id;
            e3.mark_broadcast(id, "tx-live", 13).unwrap();
            if step >= 1 {
                e3.mark_unknown(id, 14).unwrap();
            }
            if step == 2 {
                e3.reconcile(id, Some("tx-live"), None, 15).unwrap();
            }
            let err = e3.mark_failed(id, "cannot", 16).unwrap_err();
            assert!(err.contains("reconcile"), "got {}", err);
            assert!(e3.pending.is_some(), "in-flight intent kept for reconciliation");
            assert_eq!(e3.confirmed_count(), 0);
            assert!(e3.history.is_empty());
        }
    }

    #[test]
    fn test_disable_cancels_proposed_and_keeps_broadcast() {
        let mut e = enabled_engine();
        let ins = base(atoms("110"));
        e.queue_proposal(&ins, 10, "tip").unwrap();
        assert!(e.pending.is_some());
        e.disable(11).unwrap();
        assert!(!e.settings.enabled);
        assert!(!e.settings.authorised);
        assert!(!e.settings.background_permission);
        assert!(e.pending.is_none(), "Proposed proposal cancelled without any signature");
        assert!(e.pending_action().is_none());
        assert!(e.history.is_empty());
        assert_eq!(e.confirmed_count(), 0);
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Off);
        assert!(!ev.auto);
        // Disabled: queueing does nothing.
        e.queue_proposal(&ins, 12, "tip").unwrap();
        assert!(e.pending.is_none());

        // Disable after commit (not yet broadcast): nothing executable, no signature.
        let mut e2 = enabled_engine();
        e2.queue_proposal(&ins, 10, "tip").unwrap();
        e2.prepare_approval(&ins, true, 11).unwrap();
        let c = e2.commit_approval(&ins, true, false, 12).unwrap();
        let pid = c.intent_id;
        e2.disable(13).unwrap();
        assert!(e2.pending_action().is_none(), "disabled engine must not execute the approved plan");
        assert!(e2.pending.is_some());
        assert_eq!(e2.pending.as_ref().unwrap().state, IntentState::Stopped);
        assert_eq!(e2.evaluate(&ins).state, AutoState::Off);
        // The stopped intent can be cleared as failed (provably not broadcast).
        assert!(e2.mark_broadcast(pid, "tx-after-disable", 14).is_err());
        e2.mark_failed(pid, "disabled before broadcast", 15).unwrap();
        assert!(e2.pending.is_none());
        assert_eq!(e2.history[0].state, "failed");
        assert_eq!(e2.confirmed_count(), 0);

        // Disable while Broadcast: intent NOT dropped, blocks new proposals, reconciles.
        let mut e3 = enabled_engine();
        e3.queue_proposal(&ins, 10, "tip").unwrap();
        e3.prepare_approval(&ins, true, 11).unwrap();
        let id = e3.commit_approval(&ins, true, false, 12).unwrap().intent_id;
        e3.mark_broadcast(id, "tx-in-flight", 13).unwrap();
        e3.disable(14).unwrap();
        assert!(!e3.settings.enabled);
        assert!(e3.pending.is_some());
        assert_eq!(e3.pending.as_ref().unwrap().state, IntentState::Broadcast);
        assert!(e3.pending_action().is_none());
        let ev = e3.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Pending);
        assert_eq!(ev.reason, "pending");
        // Re-enabling does not allow a second bond while the first is unresolved.
        e3.enable("fp-synthetic-wallet-0001", "open", 0, true, 15).unwrap();
        let q = e3.queue_proposal(&ins, 16, "tip").unwrap();
        assert_eq!(q.state, AutoState::Pending);
        assert_eq!(e3.pending.as_ref().unwrap().id, id);
        assert_eq!(e3.next_id, 2);
        // Confirmation arrives: exactly one bond, then auto resumes normally.
        e3.mark_confirmed(id, 44, 17).unwrap();
        assert_eq!(e3.confirmed_count(), 1);
        assert!(e3.pending.is_none());
        let ins2 = base(atoms("110"));
        assert_eq!(e3.evaluate(&ins2).state, AutoState::Approval);
        run_bond(&mut e3, &ins2, false, 18, "tx-second", 45);
        assert_eq!(e3.confirmed_count(), 2);
    }

    #[test]
    fn test_identity_binding_fail_closed() {
        // Fresh engine, unbound identity: bind persists while enabled.
        let mut e = Engine::new();
        assert!(!e.bind_identity("fp-synthetic-wallet-0001"), "disabled engine cannot bind");
        assert_eq!(e.settings.identity, "");
        e.enable("", "open", 0, true, 100).unwrap();
        assert!(e.settings.enabled);
        assert_eq!(e.settings.identity, "");
        assert!(!e.bind_identity("  "), "empty identity never binds");
        assert!(e.bind_identity("fp-synthetic-wallet-0001"));
        assert_eq!(e.settings.identity, "fp-synthetic-wallet-0001");
        assert!(e.bind_identity("fp-synthetic-wallet-0001"), "same identity is stable");
        assert!(e.settings.enabled);

        // Different wallet identity: fail closed.
        assert!(!e.bind_identity("fp-synthetic-wallet-9999"));
        assert!(!e.settings.enabled);
        assert!(!e.settings.authorised);
        assert!(!e.settings.background_permission);
        let ev = e.evaluate(&base(atoms("110")));
        assert_eq!(ev.state, AutoState::Off);
        assert!(!ev.auto);
        assert!(e.queue_proposal(&base(atoms("110")), 200, "tip").unwrap().state == AutoState::Off);
        assert!(e.pending.is_none());

        // Mismatch cancels a Proposed proposal (no signature) and keeps an in-flight intent.
        let mut e2 = enabled_engine();
        e2.enable("fp-synthetic-wallet-0001", "open", 0, true, 100).unwrap();
        e2.queue_proposal(&base(atoms("110")), 10, "tip").unwrap();
        assert!(e2.pending.is_some());
        assert!(!e2.bind_identity("fp-other"));
        assert!(e2.pending.is_none());
        assert_eq!(e2.confirmed_count(), 0);

        let mut e3 = enabled_engine();
        let ins = base(atoms("110"));
        e3.queue_proposal(&ins, 10, "tip").unwrap();
        e3.prepare_approval(&ins, true, 11).unwrap();
        let id = e3.commit_approval(&ins, true, false, 12).unwrap().intent_id;
        e3.mark_broadcast(id, "tx-id-test", 13).unwrap();
        assert!(!e3.bind_identity("fp-other"));
        assert!(e3.pending.is_some(), "in-flight intent kept for reconciliation");
        assert_eq!(e3.pending.as_ref().unwrap().state, IntentState::Broadcast);
        assert!(e3.pending_action().is_none());
        e3.mark_confirmed(id, 21, 14).unwrap();
        assert_eq!(e3.confirmed_count(), 1);

        // enable() with a different identity refuses while an intent is in flight.
        let mut e4 = enabled_engine();
        e4.queue_proposal(&ins, 10, "tip").unwrap();
        e4.prepare_approval(&ins, true, 11).unwrap();
        let id4 = e4.commit_approval(&ins, true, false, 12).unwrap().intent_id;
        e4.mark_broadcast(id4, "tx-id-test-2", 13).unwrap();
        assert!(e4.enable("fp-other-wallet", "open", 0, true, 14).is_err());
        assert_eq!(e4.settings.identity, "fp-synthetic-wallet-0001");
        // With only a Proposed proposal, enable() for another identity cancels it and re-binds.
        let mut e5 = enabled_engine();
        e5.queue_proposal(&ins, 10, "tip").unwrap();
        e5.enable("fp-other-wallet", "open", 0, true, 11).unwrap();
        assert!(e5.pending.is_none());
        assert_eq!(e5.settings.identity, "fp-other-wallet");
        assert_eq!(e5.settings.authorised_at, 11);
    }

    #[test]
    fn test_enable_validation_and_settings_reset() {
        let mut e = Engine::new();
        e.settings.background_permission = true; // tamper
        assert!(e.enable("fp-synthetic-0001", "bad term!", 0, true, 5).is_err());
        assert!(e.enable("fp-synthetic-0001", "term\nx", 0, true, 5).is_err());
        assert!(e.enable("fp-with\u{0007}bell", "open", 0, true, 5).is_err());
        assert!(!e.settings.enabled, "failed enable leaves settings untouched");
        e.enable("fp-synthetic-0001", "", atoms("0.01"), true, 55).unwrap();
        assert_eq!(e.settings.term, "open", "empty term defaults to open");
        assert!(e.settings.enabled);
        assert!(e.settings.authorised);
        assert!(e.settings.term_approved);
        assert_eq!(e.settings.max_fee_atoms, atoms("0.01"));
        assert_eq!(e.settings.identity, "fp-synthetic-0001");
        assert_eq!(e.settings.authorised_at, 55);
        assert!(!e.settings.background_permission, "background permission is always false");

        // Fee acknowledgement resets when the fee limit changes.
        e.settings.fee_ack_atoms = atoms("0.01");
        e.settings.fee_ack_remainder_atoms = Some(atoms("9.99"));
        e.enable("fp-synthetic-0001", "open", atoms("0.02"), true, 56).unwrap();
        assert_eq!(e.settings.fee_ack_atoms, 0);
        assert_eq!(e.settings.fee_ack_remainder_atoms, None);
        assert_eq!(e.settings.max_fee_atoms, atoms("0.02"));
        // Same fee limit + same identity keeps an existing acknowledgement.
        e.settings.fee_ack_atoms = atoms("0.02");
        e.enable("fp-synthetic-0001", "open", atoms("0.02"), true, 57).unwrap();
        assert_eq!(e.settings.fee_ack_atoms, atoms("0.02"));
        // Term approval is recorded even when false.
        e.enable("fp-synthetic-0001", "90d", 0, false, 58).unwrap();
        assert_eq!(e.settings.term, "90d");
        assert!(!e.settings.term_approved);
    }

    #[test]
    fn test_concurrent_queue_proposal_creates_single_intent() {
        let engine = Arc::new(Mutex::new(enabled_engine()));
        let ins = base(atoms("110"));
        let mut handles = Vec::new();
        for i in 0..8u64 {
            let eng = Arc::clone(&engine);
            let inp = ins.clone();
            handles.push(thread::spawn(move || {
                let mut g = eng.lock().unwrap();
                let ev = g.queue_proposal(&inp, 500 + i, "tip-concurrent").unwrap();
                (ev.state, g.pending.as_ref().map(|p| p.id), g.next_id)
            }));
        }
        let mut states = Vec::new();
        for h in handles {
            let (state, pid, next_id) = h.join().unwrap();
            assert_eq!(state, AutoState::Approval);
            assert_eq!(pid, Some(1), "every concurrent caller sees the same single proposal");
            assert_eq!(next_id, 2, "only one intent id was allocated");
            states.push(state);
        }
        assert_eq!(states.len(), 8);
        {
            let g = engine.lock().unwrap();
            assert_eq!(g.pending.as_ref().unwrap().id, 1);
            assert_eq!(g.pending.as_ref().unwrap().state, IntentState::Proposed);
            assert_eq!(g.confirmed_count(), 0);
            assert!(g.history.is_empty());
            assert_eq!(g.next_id, 2);
        }
        // Repeated sequential calls also never create a second proposal.
        {
            let mut g = engine.lock().unwrap();
            for i in 0..5u64 {
                let ev = g.queue_proposal(&ins, 600 + i, "tip-concurrent").unwrap();
                assert_eq!(ev.state, AutoState::Approval);
            }
            assert_eq!(g.next_id, 2);
            assert_eq!(g.pending.as_ref().unwrap().id, 1);
            // One approval flow -> exactly one confirmed bond.
            let pv = g.prepare_approval(&ins, true, 700).unwrap();
            assert!(!pv.preview_changed);
            let c = g.commit_approval(&ins, true, false, 701).unwrap();
            g.mark_broadcast(c.intent_id, "tx-concurrent", 702).unwrap();
            g.mark_confirmed(c.intent_id, 90, 703).unwrap();
            assert_eq!(g.confirmed_count(), 1);
            assert_eq!(g.confirmed_bond_values(), vec![BOND_ATOMS]);
            assert!(g.pending.is_none());
        }
    }

    #[test]
    fn test_crash_restart_recovery_paths() {
        // (a) Crash AFTER commit, BEFORE broadcast: reloaded state still offers the same action.
        let mut e = enabled_engine();
        let ins = base(atoms("110"));
        e.queue_proposal(&ins, 10, "tip-persist").unwrap();
        e.prepare_approval(&ins, true, 11).unwrap();
        let c = e.commit_approval(&ins, true, false, 12).unwrap();
        let json = e.to_json();
        let mut r = Engine::load(&json).unwrap();
        let act = r.pending_action().expect("persisted Submitting intent must be executable");
        assert_eq!(act.intent_id, c.intent_id);
        assert_eq!(act.plan, c.plan);
        assert_eq!(r.evaluate(&ins).state, AutoState::Pending);
        assert!(r.commit_approval(&ins, true, false, 13).is_err(), "approval is never counted twice after restart");
        r.mark_broadcast(act.intent_id, "tx-restart-1", 14).unwrap();
        // (b) Crash AFTER broadcast: reloaded state is Broadcast, no executable action, no
        // duplicate broadcast allowed; reconcile confirms exactly once.
        let json2 = r.to_json();
        let mut r2 = Engine::load(&json2).unwrap();
        assert!(r2.pending_action().is_none());
        assert_eq!(r2.pending.as_ref().unwrap().state, IntentState::Broadcast);
        assert_eq!(r2.pending.as_ref().unwrap().broadcast_count, 1);
        assert!(r2.mark_broadcast(act.intent_id, "tx-replacement", 15).is_err(), "no duplicate/replacement after restart");
        r2.mark_broadcast(act.intent_id, "tx-restart-1", 15).unwrap(); // idempotent same txid
        assert_eq!(r2.pending.as_ref().unwrap().broadcast_count, 1);
        assert_eq!(r2.evaluate(&ins).reason, "pending");
        assert!(r2.queue_proposal(&ins, 16, "tip-persist").unwrap().state == AutoState::Pending);
        assert_eq!(r2.pending.as_ref().unwrap().id, act.intent_id);
        assert_eq!(r2.next_id, 2);
        assert_eq!(r2.reconcile(act.intent_id, Some("tx-restart-1"), Some(300), 17).unwrap(), ReconcileOutcome::Confirmed);
        assert_eq!(r2.confirmed_count(), 1);
        assert_eq!(r2.confirmed_bond_values(), vec![BOND_ATOMS]);
        assert!(r2.pending.is_none());
        // (c) Persisted again and reloaded: the confirmed bond is remembered, not repeated.
        let json3 = r2.to_json();
        let r3 = Engine::load(&json3).unwrap();
        assert_eq!(r3.confirmed_count(), 1);
        assert_eq!(r3.confirmed_bond_values(), vec![BOND_ATOMS]);
        assert!(r3.pending.is_none());
        assert_eq!(r3.evaluate(&base(atoms("10"))).state, AutoState::Waiting);
        assert_eq!(r3.next_id, 2);
        // (d) Crash after approve+confirm recorded only via persistence of history.
        let mut e4 = enabled_engine();
        let ins4 = base(atoms("110"));
        e4.queue_proposal(&ins4, 10, "tip").unwrap();
        e4.prepare_approval(&ins4, true, 11).unwrap();
        let id4 = e4.commit_approval(&ins4, true, false, 12).unwrap().intent_id;
        e4.mark_broadcast(id4, "tx-persist-4", 13).unwrap();
        e4.mark_unknown(id4, 14).unwrap();
        let r4 = Engine::load(&e4.to_json()).unwrap();
        assert_eq!(r4.pending.as_ref().unwrap().state, IntentState::Unknown);
        assert!(r4.pending_action().is_none());
        assert_eq!(r4.evaluate(&ins4).reason, "unknown_outcome");
    }

    #[test]
    fn test_json_round_trip_and_status_keys() {
        let mut e = enabled_engine();
        e.enable("fp-synthetic-wallet-0001", "open", atoms("0.01"), true, 1_001).unwrap();
        let ins = ins_fee(atoms("110.01"), atoms("0.01"), atoms("0.01"));
        e.queue_proposal(&ins, 100, "tip-rt").unwrap();
        let j1 = e.to_json();
        let l1 = Engine::load(&j1).unwrap();
        assert_eq!(l1.to_json(), j1, "proposed state must round-trip byte-for-byte");
        assert_eq!(l1.status_json(&ins), e.status_json(&ins));
        assert_eq!(l1.settings.enabled, e.settings.enabled);
        assert_eq!(l1.settings.authorised, e.settings.authorised);
        assert_eq!(l1.settings.term, "open");
        assert!(l1.settings.term_approved);
        assert_eq!(l1.settings.max_fee_atoms, atoms("0.01"));
        assert_eq!(l1.settings.identity, "fp-synthetic-wallet-0001");
        assert_eq!(l1.settings.authorised_at, 1_001);
        assert!(!l1.settings.background_permission);
        assert_eq!(l1.pending.as_ref().unwrap().id, 1);
        assert_eq!(l1.pending.as_ref().unwrap().plan.fee_atoms, atoms("0.01"));
        assert_eq!(l1.pending.as_ref().unwrap().tip_hash, "tip-rt");

        // Round-trip mid-flight (Submitting) and with broadcast txid.
        let pv = e.prepare_approval(&ins, true, 101).unwrap();
        assert!(!pv.preview_changed);
        let c = e.commit_approval(&ins, true, false, 102).unwrap();
        let j2 = e.to_json();
        let mut l2 = Engine::load(&j2).unwrap();
        assert_eq!(l2.to_json(), j2);
        assert_eq!(l2.pending_action(), Some(Commit { intent_id: c.intent_id, plan: c.plan.clone() }));
        l2.mark_broadcast(c.intent_id, "tx-rt-0001", 103).unwrap();
        let j3 = l2.to_json();
        let l3 = Engine::load(&j3).unwrap();
        assert_eq!(l3.to_json(), j3);
        assert_eq!(l3.pending.as_ref().unwrap().broadcast_txid.as_deref(), Some("tx-rt-0001"));
        assert_eq!(l3.pending.as_ref().unwrap().broadcast_count, 1);
        l2.mark_confirmed(c.intent_id, 500, 104).unwrap();
        let j4 = l2.to_json();
        let l4 = Engine::load(&j4).unwrap();
        assert_eq!(l4.to_json(), j4, "confirmed state must round-trip (history + archive)");
        assert_eq!(l4.confirmed_count(), 1);
        assert_eq!(l4.confirmed_bond_values(), vec![BOND_ATOMS]);
        assert_eq!(l4.next_id, 2);
        assert_eq!(l4.history[0].confirmed_height, Some(500));
        assert_eq!(l4.confirmed_txs.len(), 1);
        assert_eq!(l4.confirmed_txs[0].txid.as_deref(), Some("tx-rt-0001"));
        assert_eq!(l4.status_json(&ins), l2.status_json(&ins));

        // Round-trip with a preparation plan pending.
        let mut ep = enabled_engine();
        let p_ins = prep_ins(atoms("130"), 0, 0, &[atoms("80"), atoms("50")]);
        ep.queue_proposal(&p_ins, 10, "tip-prep-rt").unwrap();
        let jp = ep.to_json();
        let lp = Engine::load(&jp).unwrap();
        assert_eq!(lp.to_json(), jp);
        let prep = lp.pending.as_ref().unwrap().plan.prep.as_ref().unwrap();
        assert_eq!(prep.input_atoms, vec![atoms("80"), atoms("50")]);
        assert_eq!(prep.to_self_atoms, atoms("100"));
        assert_eq!(prep.change_atoms, atoms("30"));
        assert_eq!(lp.pending.as_ref().unwrap().plan.notes_after, vec![atoms("30")]);

        // Round-trip with escaped strings in identity/term is handled by the parser.
        let mut eq = Engine::new();
        eq.enable("fp-\"quoted\"-\\slash", "open", 0, true, 9).unwrap();
        let jq = eq.to_json();
        let lq = Engine::load(&jq).unwrap();
        assert_eq!(lq.to_json(), jq);
        assert_eq!(lq.settings.identity, "fp-\"quoted\"-\\slash");

        // status_json required keys and values (waiting / approval / confirmed).
        let e5 = enabled_engine();
        let st = status(&e5, &base(atoms("99")));
        for key in [
            "auto", "auto_state", "state_label", "reason", "message", "next_action", "spending_locked",
            "threshold_atoms", "bond_atoms", "confirmed_new_bonds", "confirmed_bond_values_atoms",
            "history", "pending", "approval_required", "fee_atoms", "max_fee_atoms",
            "remaining_after_atoms", "prep_required", "authorised", "term_approved",
            "background_permission", "locked_capability",
        ] {
            assert!(st.get(key).is_some(), "status_json missing key {}", key);
        }
        assert_eq!(jget(&st, "auto"), &J::Bool(true));
        assert_eq!(jget(&st, "auto_state"), &J::s("waiting"));
        assert_eq!(jget(&st, "state_label"), &J::s("Waiting"));
        assert_eq!(jget(&st, "reason"), &J::s("below_threshold"));
        assert_eq!(jget(&st, "spending_locked"), &J::Bool(true));
        assert_eq!(jget(&st, "threshold_atoms"), &J::u(11_000_000_000));
        assert_eq!(jget(&st, "bond_atoms"), &J::u(10_000_000_000));
        assert_eq!(jget(&st, "confirmed_new_bonds"), &J::u64(0));
        assert_eq!(jget(&st, "confirmed_bond_values_atoms").as_arr().unwrap().len(), 0);
        assert_eq!(jget(&st, "history").as_arr().unwrap().len(), 0);
        assert_eq!(jget(&st, "pending"), &J::Null);
        assert_eq!(jget(&st, "approval_required"), &J::Bool(false));
        assert_eq!(jget(&st, "fee_atoms"), &J::u(0));
        assert_eq!(jget(&st, "max_fee_atoms"), &J::u(0));
        assert_eq!(jget(&st, "remaining_after_atoms"), &J::Null);
        assert_eq!(jget(&st, "prep_required"), &J::Bool(false));
        assert_eq!(jget(&st, "authorised"), &J::Bool(true));
        assert_eq!(jget(&st, "term_approved"), &J::Bool(true));
        assert_eq!(jget(&st, "background_permission"), &J::Bool(false));
        assert_eq!(jget(&st, "locked_capability"), &J::Bool(false));

        let mut e6 = enabled_engine();
        let ins6 = base(atoms("110"));
        e6.queue_proposal(&ins6, 10, "tip-status").unwrap();
        let st = status(&e6, &ins6);
        assert_eq!(jget(&st, "auto_state"), &J::s("approval"));
        assert_eq!(jget(&st, "state_label"), &J::s("Approval required"));
        assert_eq!(jget(&st, "reason"), &J::s("approval_required"));
        assert_eq!(jget(&st, "approval_required"), &J::Bool(true));
        assert_eq!(jget(&st, "remaining_after_atoms"), &J::u(1_000_000_000));
        let pend = jget(&st, "pending");
        assert_ne!(pend, &J::Null);
        assert_eq!(jget(pend, "id"), &J::u64(1));
        assert_eq!(jget(pend, "state"), &J::s("proposed"));
        assert_eq!(jget(pend, "approved_at"), &J::Null);
        assert_eq!(jget(pend, "broadcast_count"), &J::u64(0));
        let pplan = jget(pend, "plan");
        assert_eq!(jget(pplan, "bond_atoms"), &J::u(10_000_000_000));
        assert_eq!(jget(pplan, "fee_atoms"), &J::u(0));
        assert_eq!(jget(pplan, "remaining_after_atoms"), &J::u(1_000_000_000));
        assert_eq!(jget(pplan, "prep"), &J::Null);
        assert_eq!(jget(&st, "confirmed_new_bonds"), &J::u64(0));

        // Confirmed status.
        e6.prepare_approval(&ins6, true, 11).unwrap();
        let id6 = e6.commit_approval(&ins6, true, false, 12).unwrap().intent_id;
        e6.mark_broadcast(id6, "tx-status-1", 13).unwrap();
        let st_mid = status(&e6, &ins6);
        assert_eq!(jget(&st_mid, "auto_state"), &J::s("pending"));
        assert_eq!(jget(&st_mid, "pending").get("state").unwrap(), &J::s("broadcast"));
        assert_eq!(jget(&st_mid, "confirmed_new_bonds"), &J::u64(0), "broadcast is not yet a bond");
        e6.mark_confirmed(id6, 77, 14).unwrap();
        let st_done = status(&e6, &base(atoms("10")));
        assert_eq!(jget(&st_done, "auto_state"), &J::s("waiting"));
        assert_eq!(jget(&st_done, "confirmed_new_bonds"), &J::u64(1));
        let vals = jget(&st_done, "confirmed_bond_values_atoms").as_arr().unwrap();
        assert_eq!(vals, &vec![J::u(10_000_000_000)]);
        assert_eq!(jget(&st_done, "pending"), &J::Null);
        let hist = jget(&st_done, "history").as_arr().unwrap();
        assert_eq!(hist.len(), 1);
        assert_eq!(jget(&hist[0], "state"), &J::s("confirmed"));
        assert_eq!(jget(&hist[0], "confirmed_height"), &J::u64(77));
        assert_eq!(jget(&hist[0], "amount_atoms"), &J::u(10_000_000_000));
        assert_eq!(jget(&hist[0], "fee_atoms"), &J::u(0));
        assert_eq!(jget(&hist[0], "prep_atoms"), &J::u(0));
        // history_json mirrors the status history array.
        let hj = parse_json(&e6.history_json()).unwrap();
        assert_eq!(hj, J::Arr(hist.to_vec()));
    }

    #[test]
    fn test_load_fail_closed_tampering_and_tolerance() {
        // Empty object: everything optional -> fresh disabled engine.
        let e = Engine::load("{}").unwrap();
        assert!(!e.settings.enabled);
        assert!(!e.settings.authorised);
        assert_eq!(e.settings.term, "open");
        assert!(e.pending.is_none());
        assert_eq!(e.next_id, 1);
        assert_eq!(e.to_json(), Engine::new().to_json());

        // background_permission tampered to true: never restored, never written true.
        let tampered = r#"{"version":1,"settings":{"enabled":true,"authorised":true,"term":"open","term_approved":true,"max_fee_atoms":0,"background_permission":true,"identity":"fp-synthetic-wallet-0001","authorised_at":5,"fee_ack_atoms":0,"fee_ack_remainder_atoms":null,"extra_future_key":123},"unknown_top":[1,2,3]}"#;
        let e = Engine::load(tampered).unwrap();
        assert!(e.settings.enabled);
        assert!(e.settings.authorised);
        assert!(!e.settings.background_permission);
        assert!(!e.to_json().contains("\"background_permission\":true"));
        assert!(e.to_json().contains("\"background_permission\":false"));
        let st = status(&e, &base(atoms("110")));
        assert_eq!(jget(&st, "auto"), &J::Bool(true));
        assert_eq!(jget(&st, "background_permission"), &J::Bool(false));
        assert_eq!(jget(&st, "locked_capability"), &J::Bool(false));
        assert_eq!(jget(&st, "auto_state"), &J::s("approval"));

        // enabled=true but authorised=false -> treated as disabled.
        let e = Engine::load(r#"{"settings":{"enabled":true,"authorised":false,"identity":"fp-x","term_approved":true}}"#).unwrap();
        assert!(!e.settings.enabled);
        assert!(!e.settings.authorised);
        let ev = e.evaluate(&base(atoms("110")));
        assert_eq!(ev.state, AutoState::Off);
        assert_eq!(ev.reason, "disabled");
        assert!(!ev.auto);

        // enabled=true, authorised=true but missing/empty identity -> fail closed disabled.
        let e = Engine::load(r#"{"settings":{"enabled":true,"authorised":true,"term_approved":true,"identity":""}}"#).unwrap();
        assert!(!e.settings.enabled);
        assert!(!e.settings.authorised);
        let e = Engine::load(r#"{"settings":{"enabled":true,"authorised":true,"term_approved":true}}"#).unwrap();
        assert!(!e.settings.enabled);
        assert!(!e.settings.authorised);

        // enabled=true, authorised=true, identity present, missing term_approved -> Approval term_not_approved.
        let e = Engine::load(r#"{"settings":{"enabled":true,"authorised":true,"identity":"fp-x"}}"#).unwrap();
        assert!(e.settings.enabled);
        assert!(!e.settings.term_approved);
        let ev = e.evaluate(&base(atoms("110")));
        assert_eq!(ev.state, AutoState::Approval);
        assert_eq!(ev.reason, "term_not_approved");
        assert!(!ev.eligible);
        assert_eq!(e.settings.term, "open");
        assert_eq!(e.settings.max_fee_atoms, 0);

        // Corrupted JSON / wrong shapes are rejected.
        assert!(Engine::load("not json").is_err());
        assert!(Engine::load("[]").is_err());
        assert!(Engine::load("{\"settings\":").is_err());
        assert!(Engine::load("{} trailing").is_err());
        assert!(Engine::load(r#"{"pending":{"state":"bogus"}}"#).is_err());
        assert!(Engine::load(r#"{"pending":"oops"}"#).is_err());
        assert!(Engine::load(r#"{"pending":{"id":1,"state":"proposed","plan":{"bond_atoms":10000000000}}}"#).is_ok());

        // broadcast_count can never exceed 1 after load.
        let e = Engine::load(r#"{"settings":{"enabled":true,"authorised":true,"identity":"fp-x","term_approved":true},"pending":{"id":1,"state":"broadcast","broadcast_txid":"tx-1","broadcast_count":7,"plan":{"bond_atoms":10000000000,"fee_atoms":0,"prep":null,"remaining_after_atoms":1000000000,"notes_after":[]}},"next_id":1}"#).unwrap();
        assert_eq!(e.pending.as_ref().unwrap().broadcast_count, 1);
        assert_eq!(e.next_id, 2);
        assert!(e.pending_action().is_none());

        // A confirmed transaction archive entry without a history record is restored as Confirmed
        // (the same bond can never be repeated after a corrupted restore).
        let e = Engine::load(r#"{"settings":{"enabled":true,"authorised":true,"identity":"fp-x","term_approved":true},"history":[],"confirmed_txs":[{"intent_id":3,"txid":"tx-arch","height":12,"amount_atoms":10000000000}],"pending":{"id":4,"state":"proposed","input_digest":"x","plan":{"bond_atoms":10000000000}},"next_id":2}"#).unwrap();
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.confirmed_bond_values(), vec![BOND_ATOMS]);
        assert_eq!(e.history[0].confirmed_height, Some(12));
        assert_eq!(e.next_id, 5);

        // A pending record reusing an already-confirmed id is dropped (fail closed).
        let e = Engine::load(r#"{"settings":{"enabled":true,"authorised":true,"identity":"fp-x","term_approved":true},"history":[{"id":2,"at":1,"state":"confirmed","amount_atoms":10000000000,"confirmed_height":9}],"pending":{"id":2,"state":"proposed","plan":{"bond_atoms":10000000000}},"next_id":1}"#).unwrap();
        assert!(e.pending.is_none());
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.next_id, 3);
        assert_eq!(e.confirmed_txs.len(), 1);
        assert_eq!(e.evaluate(&base(atoms("10"))).state, AutoState::Waiting);
    }

    #[test]
    fn test_json_parser_edge_cases() {
        let v = parse_json(r#" { "a" : [ true , false , null , -1.5e+3 , "x\u00e9\ud83d\ude00\n" ] , "b" : {} } "#).unwrap();
        let a = jget(&v, "a").as_arr().unwrap();
        assert_eq!(a.len(), 5);
        assert_eq!(a[0], J::Bool(true));
        assert_eq!(a[1], J::Bool(false));
        assert_eq!(a[2], J::Null);
        assert_eq!(a[3], J::Num("-1.5e+3".to_string()));
        assert_eq!(a[3].as_u128(), None, "floats/negatives are never atoms");
        assert_eq!(a[4].as_str().unwrap(), "x\u{e9}\u{1f600}\n");
        assert_eq!(jget(&v, "b").as_arr(), None);
        assert_eq!(jget(&v, "b").get("missing"), None);
        assert!(parse_json("{\"a\":1,}").is_err());
        assert!(parse_json("[1,]").is_err());
        assert!(parse_json("\"unterminated").is_err());
        assert_eq!(parse_json("12345678901234567890").unwrap().as_u128(), Some(12345678901234567890u128));
        assert_eq!(parse_json("0").unwrap().as_u64(), Some(0));
        assert_eq!(parse_json("1.5").unwrap().as_u128(), None);
        assert_eq!(parse_json("-3").unwrap().as_u128(), None);
        assert_eq!(parse_json("\"42\"").unwrap().as_u128(), None);
        assert_eq!(parse_json("12345678901234567890").unwrap().as_u64(), Some(12345678901234567890u64));
        assert_eq!(parse_json("18446744073709551616").unwrap().as_u64(), None, "u64::MAX + 1 is not a u64");
        assert_eq!(parse_json("18446744073709551616").unwrap().as_u128(), Some(18446744073709551616u128));
        let s = J::s("line\n\"q\"\\ tab\t\u{0001}");
        let dumped = s.dump();
        assert_eq!(parse_json(&dumped).unwrap(), s);
    }

    #[test]
    fn test_cancel_proposal_and_pending_action_helpers() {
        let mut e = enabled_engine();
        assert!(!e.cancel_proposal("none", 1));
        let ins = base(atoms("110"));
        e.queue_proposal(&ins, 10, "tip").unwrap();
        let pid = e.pending.as_ref().unwrap().id;
        e.prepare_approval(&ins, true, 11).unwrap();
        e.commit_approval(&ins, true, false, 12).unwrap();
        // Approved/Submitting: cancel_proposal refuses (may already be handed to the signer);
        // the caller must use mark_broadcast or mark_failed.
        assert!(!e.cancel_proposal("too late", 13));
        assert!(e.pending_action().is_some());
        assert_eq!(e.pending.as_ref().unwrap().id, pid);
        e.mark_failed(pid, "caller guarantees not broadcast", 14).unwrap();

        let ins2 = base(atoms("110"));
        e.queue_proposal(&ins2, 20, "tip").unwrap();
        assert!(e.pending_action().is_none());
        assert!(e.cancel_proposal("owner dismissed", 21));
        assert!(e.pending.is_none());
        assert!(!e.cancel_proposal("owner dismissed", 22));
        assert_eq!(e.confirmed_count(), 0, "a cancelled proposal is never a bond");

        // Cancel with reason below_threshold marks the manual conflict.
        let mut e2 = enabled_engine();
        e2.queue_proposal(&ins, 10, "tip").unwrap();
        assert!(!e2.seen_manual_conflict);
        assert!(e2.cancel_proposal("below_threshold", 11));
        assert!(e2.seen_manual_conflict);

        // Cancel refuses an in-flight Broadcast intent.
        let mut e3 = enabled_engine();
        e3.queue_proposal(&ins, 10, "tip").unwrap();
        e3.prepare_approval(&ins, true, 11).unwrap();
        let id = e3.commit_approval(&ins, true, false, 12).unwrap().intent_id;
        e3.mark_broadcast(id, "tx-cancel-test", 13).unwrap();
        assert!(!e3.cancel_proposal("nope", 14));
        assert!(e3.pending.is_some());
        assert_eq!(e3.pending.as_ref().unwrap().state, IntentState::Broadcast);
    }

    #[test]
    fn test_status_never_allows_ordinary_send_or_attestation_break() {
        // The engine has no API to send to an external destination; the only payment it can plan
        // is a same-wallet self-payment whose destination is hard-coded in the plan JSON.
        let mut e = enabled_engine();
        let ins = prep_ins(atoms("130"), 0, 0, &[atoms("80"), atoms("50")]);
        e.queue_proposal(&ins, 10, "tip").unwrap();
        let st = status(&e, &ins);
        let pend = jget(&st, "pending");
        let prep = jget(jget(pend, "plan"), "prep");
        assert_eq!(jget(prep, "destination"), &J::s("same_wallet_only"));
        let inputs = jget(prep, "input_atoms").as_arr().unwrap();
        let sum: u128 = inputs.iter().map(|x| x.as_u128().unwrap()).sum();
        assert_eq!(sum, atoms("130"));
        assert_eq!(jget(prep, "to_self_atoms"), &J::u(10_000_000_000));
        assert_eq!(jget(prep, "change_atoms"), &J::u(3_000_000_000));
        // Attestation flag on inputs never enables unattended submission.
        let with_att = BondInputs { attestations: true, ..base(atoms("110")) };
        assert_eq!(e.evaluate(&with_att).state, AutoState::Approval);
        let without_att = BondInputs { attestations: false, ..base(atoms("110")) };
        assert_eq!(e.evaluate(&without_att).state, AutoState::Approval);
    }

    // ---------------------------------------------------------------------------------------
    // Phase 3: validated plan approval terms, full-plan digest/equality, PrepPaid/dismiss/late
    // ---------------------------------------------------------------------------------------

    const T_DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const T_DIGEST2: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    const T_HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    /// Validated plan terms with a same-wallet preparing payment: two inputs 80 + 50 Z0, floor
    /// 500 000 for 2 inputs, to-self 100 Z0, change 29.995 Z0, total fee 0.005 Z0, remaining
    /// 29.995 Z0.
    fn t_prep_terms() -> ApprovalTerms {
        ApprovalTerms {
            chain: "z0-main".to_string(),
            bond_fee_atoms: 0,
            send_fee_atoms: 0,
            prep_required: true,
            prep_input_count: 2,
            prep_input_atoms: vec![atoms("80"), atoms("50")],
            prep_inputs_hash: T_HASH.to_string(),
            prep_to_self_atoms: atoms("100"),
            prep_fee_floor_atoms: 500_000,
            prep_payment_fee_atoms: 500_000,
            prep_change_atoms: atoms("29.995"),
            merge_count: 0,
            merge_input_count: 0,
            merge_fee_atoms: 0,
            merge_fee_floor_atoms: 0,
            merge_input_total_atoms: 0,
            total_fee_atoms: 500_000,
            notes_after_atoms: vec![atoms("29.995")],
            remaining_after_atoms: atoms("29.995"),
            plan_digest: T_DIGEST.to_string(),
            fee_limit_atoms: atoms("0.01"),
            tip_height: 500,
            reference_height: Some(500),
        }
    }

    /// Validated exact-note plan terms (no preparing payment, zero fee).
    fn t_exact_terms() -> ApprovalTerms {
        ApprovalTerms {
            chain: "z0-main".to_string(),
            bond_fee_atoms: 0,
            send_fee_atoms: 0,
            prep_required: false,
            prep_input_count: 1,
            prep_input_atoms: vec![atoms("100")],
            prep_inputs_hash: T_HASH.to_string(),
            prep_to_self_atoms: atoms("100"),
            prep_fee_floor_atoms: 0,
            prep_payment_fee_atoms: 0,
            prep_change_atoms: 0,
            merge_count: 0,
            merge_input_count: 0,
            merge_fee_atoms: 0,
            merge_fee_floor_atoms: 0,
            merge_input_total_atoms: 0,
            total_fee_atoms: 0,
            notes_after_atoms: vec![atoms("10")],
            remaining_after_atoms: atoms("10"),
            plan_digest: T_DIGEST.to_string(),
            fee_limit_atoms: 0,
            tip_height: 500,
            reference_height: Some(500),
        }
    }

    fn t_ins(terms: &ApprovalTerms, free: u128, max_fee: u128) -> BondInputs {
        let mut ins = base(free);
        ins.max_fee_atoms = max_fee;
        ins.fee_atoms = terms.total_fee_atoms;
        ins.prepared_note = !terms.prep_required;
        ins.preparation_permitted = terms.prep_required;
        ins.approval = Some(terms.clone());
        ins
    }

    #[test]
    fn test_approval_terms_wellformed_plan_and_digest_cover_full_plan() {
        let e = enabled_engine();
        let t = t_prep_terms();
        let ins = t_ins(&t, atoms("130"), atoms("0.01"));
        assert!(t.wellformed(&ins));
        assert_eq!(e.evaluate(&ins).state, AutoState::Approval);
        let ev = e.evaluate(&ins);
        assert!(ev.eligible, "{ev:?}");
        assert!(ev.prep_required);
        assert_eq!(ev.total_fee_atoms, 500_000);
        assert_eq!(ev.prep_self_payment_atoms, atoms("100"));
        assert_eq!(ev.remaining_after_atoms, Some(atoms("29.995")));
        assert!(!ev.fee_exceeds_limit && !ev.remainder_below_ten && !ev.disclosure_required);
        let pl = plan_for(&ins).expect("approval plan");
        assert_eq!(pl.bond_atoms, BOND_ATOMS);
        assert_eq!(pl.fee_atoms, 0);
        assert_eq!(pl.total_fee_atoms, 500_000);
        assert!(pl.prep_required);
        assert_eq!(pl.plan_digest, T_DIGEST);
        assert_eq!(pl.chain, "z0-main");
        assert_eq!(pl.approval.as_ref(), Some(&t));
        let prep = pl.prep.as_ref().unwrap();
        assert_eq!(prep.input_atoms, vec![atoms("80"), atoms("50")]);
        assert_eq!(prep.to_self_atoms, atoms("100"));
        assert_eq!(prep.change_atoms, atoms("29.995"));
        assert_eq!(prep.fee_atoms, 500_000);
        assert_eq!(prep.fee_floor_atoms, 500_000);
        assert_eq!(prep.inputs_hash, T_HASH);
        assert_eq!(pl.notes_after, vec![atoms("29.995")]);

        // Exact-note approval terms: no preparation, zero fee, no disclosure.
        let te = t_exact_terms();
        let inse = t_ins(&te, atoms("110"), 0);
        assert!(te.wellformed(&inse));
        let eve = e.evaluate(&inse);
        assert!(eve.eligible && !eve.prep_required);
        assert_eq!(eve.total_fee_atoms, 0);
        let ple = plan_for(&inse).unwrap();
        assert!(ple.prep.is_none() && !ple.prep_required);
        assert_eq!(ple.total_fee_atoms, 0);
        assert_eq!(ple.notes_after, vec![atoms("10")]);

        // The digest covers the full approval-relevant plan: every single mutation changes it.
        let d0 = compute_input_digest(&ins, "tip-500", "open", "fp-1");
        let mut d_base = t.chain.clone();
        d_base.push_str(&compute_input_digest(&t_ins(&te, atoms("130"), atoms("0.01")), "tip-500", "open", "fp-1"));
        assert_ne!(d0, compute_input_digest(&ins, "tip-501", "open", "fp-1"), "tip hash");
        assert_ne!(d0, compute_input_digest(&ins, "tip-500", "30", "fp-1"), "term");
        assert_ne!(d0, compute_input_digest(&ins, "tip-500", "open", "fp-2"), "identity");
        let mut legacy = ins.clone();
        legacy.approval = None;
        assert_ne!(d0, compute_input_digest(&legacy, "tip-500", "open", "fp-1"), "legacy vs approval");
        let mut ins_fee = ins.clone();
        ins_fee.fee_atoms += 1;
        assert_ne!(d0, compute_input_digest(&ins_fee, "tip-500", "open", "fp-1"), "ins.fee_atoms");
        let mut ins_max = ins.clone();
        ins_max.max_fee_atoms += 1;
        assert_ne!(d0, compute_input_digest(&ins_max, "tip-500", "open", "fp-1"), "max fee");
        let mut ins_free = ins.clone();
        ins_free.free_spendable_atoms += 1;
        assert_ne!(d0, compute_input_digest(&ins_free, "tip-500", "open", "fp-1"), "free spendable");
        type Mut = (&'static str, fn(&mut ApprovalTerms));
        let muts: Vec<Mut> = vec![
            ("chain", |t| t.chain = "z0-test".into()),
            ("bond fee", |t| t.bond_fee_atoms = 1),
            ("send fee", |t| t.send_fee_atoms = 1),
            ("prep required", |t| t.prep_required = !t.prep_required),
            ("prep input count", |t| t.prep_input_count = 3),
            ("prep input atoms", |t| t.prep_input_atoms[0] += 1),
            ("prep inputs hash", |t| t.prep_inputs_hash = "b".repeat(32)),
            ("to self", |t| t.prep_to_self_atoms += 1),
            ("fee floor", |t| t.prep_fee_floor_atoms += 1),
            ("payment fee", |t| t.prep_payment_fee_atoms += 1),
            ("change", |t| t.prep_change_atoms += 1),
            ("merge count", |t| t.merge_count = 1),
            ("merge input count", |t| t.merge_input_count = 2),
            ("merge fee", |t| t.merge_fee_atoms += 1),
            ("merge floor", |t| t.merge_fee_floor_atoms += 1),
            ("merge input total", |t| t.merge_input_total_atoms += 1),
            ("total fee", |t| t.total_fee_atoms += 1),
            ("notes after", |t| t.notes_after_atoms = vec![atoms("29.994")]),
            ("remaining", |t| t.remaining_after_atoms += 1),
            ("plan digest", |t| t.plan_digest = T_DIGEST2.into()),
            ("fee limit", |t| t.fee_limit_atoms += 1),
            ("tip height", |t| t.tip_height += 1),
            ("reference height", |t| t.reference_height = Some(501)),
            ("reference none", |t| t.reference_height = None),
        ];
        for (name, f) in muts {
            let mut t2 = t.clone();
            f(&mut t2);
            let mut ins2 = ins.clone();
            ins2.approval = Some(t2.clone());
            let d2 = compute_input_digest(&ins2, "tip-500", "open", "fp-1");
            assert_ne!(d0, d2, "digest must change when {name} changes");
            let pl2 = plan_for(&ins2);
            assert!(pl2.map_or(true, |p| p != pl), "plan equality must change when {name} changes");
        }
        // Wellformedness refusals.
        let mut bad = t.clone();
        bad.prep_change_atoms += 1;
        assert!(!bad.wellformed(&ins));
        let mut bad = t.clone();
        bad.prep_fee_floor_atoms += 1;
        assert!(!bad.wellformed(&ins));
        let mut bad = t.clone();
        bad.merge_count = 1;
        bad.merge_fee_atoms = 1;
        assert!(!bad.wellformed(&ins));
        let mut bad = t.clone();
        bad.total_fee_atoms += 1;
        assert!(!bad.wellformed(&ins));
        let mut bad = t.clone();
        bad.notes_after_atoms = vec![atoms("10"), atoms("20")];
        assert!(!bad.wellformed(&ins));
        let mut bad = t.clone();
        bad.plan_digest = "xyz".into();
        assert!(!bad.wellformed(&ins));
        let mut bad = te.clone();
        bad.prep_change_atoms = 1;
        assert!(!bad.wellformed(&inse));
        let mut bad = te.clone();
        bad.prep_input_atoms = vec![atoms("99")];
        assert!(!bad.wellformed(&inse));
    }

    #[test]
    fn test_approval_prepare_commit_disclosure_cap_and_round_trip() {
        // Exact-note approval: zero fee, no owner fee confirmation needed.
        let te = t_exact_terms();
        let inse = t_ins(&te, atoms("110"), 0);
        let mut e = enabled_engine();
        e.queue_proposal(&inse, 10, "tip-500").unwrap();
        let pv = e.prepare_approval(&inse, true, 11).unwrap();
        assert!(pv.approval_required && !pv.preview_changed && !pv.fee_disclosure);
        assert_eq!(pv.plan.approval.as_ref(), Some(&te));
        let c = e.commit_approval(&inse, true, false, 12).unwrap();
        assert_eq!(c.intent_id, 1);
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Submitting);
        let json = e.to_json();
        let l = Engine::load(&json).unwrap();
        assert_eq!(l.to_json(), json, "approval plan must round-trip byte-for-byte");
        assert_eq!(l.pending.as_ref().unwrap().plan.approval.as_ref(), Some(&te));
        assert_eq!(l.pending_action().unwrap().plan, c.plan);
        l.status_json(&inse);

        // Preparing-payment approval: full plan stored, owner fee confirmation enforced.
        let t = t_prep_terms();
        let ins = t_ins(&t, atoms("130"), atoms("0.01"));
        let mut e = enabled_engine();
        e.queue_proposal(&ins, 10, "tip-500").unwrap();
        let pv = e.prepare_approval(&ins, true, 11).unwrap();
        assert!(pv.approval_required);
        assert!(!pv.preview_changed, "queued and prepared with the same validated plan terms");
        assert_eq!(pv.plan.prep.as_ref().unwrap().to_self_atoms, atoms("100"));
        assert_eq!(pv.plan.total_fee_atoms, 500_000);
        let c = e.commit_approval(&ins, true, false, 12).unwrap();
        assert_eq!(c.plan.total_fee_atoms, 500_000);
        assert_eq!(c.plan.fee_atoms, 0);
        assert_eq!(c.plan.approval.as_ref(), Some(&t));
        let json = e.to_json();
        let l = Engine::load(&json).unwrap();
        assert_eq!(l.to_json(), json);
        assert_eq!(l.pending.as_ref().unwrap().plan, c.plan);
        // Confirming the prep-paid approval records the full fee breakdown and prep ids later.
        let mut l2 = Engine::load(&json).unwrap();
        let rec = OutcomeRecord {
            ok: true,
            phase: "done".into(),
            submitted: true,
            complete: true,
            fees_paid_atoms: 500_000,
            bonds: vec![RecordedBond { index: Some(2), id: "b0nd".into(), commitment: "ab".repeat(32), reference_height: 510, amount_atoms: BOND_ATOMS, fee_atoms: 0, unconfirmed: false }],
            prep_payments: vec![RecordedPayment { id: "prep0001".into(), kind: "stake_preparation".into(), amount_atoms: atoms("100"), fee_atoms: 500_000, change_atoms: atoms("29.995"), reference_height: 500, valid_until_height: 741, unconfirmed: false }],
            plan_digest: Some(T_DIGEST.into()),
            ..Default::default()
        };
        l2.record_bond_submitted(1, rec, 13).unwrap();
        l2.mark_confirmed_bond(1, 900, Some(2), 14).unwrap();
        let h = &l2.history[l2.history.len() - 1];
        assert_eq!(h.state, "confirmed");
        assert_eq!(h.amount_atoms, BOND_ATOMS);
        assert_eq!(h.fee_atoms, 500_000);
        assert_eq!(h.total_fee_atoms, 500_000);
        assert_eq!(h.prep_fee_atoms, 500_000);
        assert_eq!(h.merge_fee_atoms, 0);
        assert_eq!(h.prep_atoms, atoms("100"));
        assert_eq!(h.bond_index, Some(2));
        assert_eq!(h.bond_id.as_deref(), Some("b0nd"));
        assert_eq!(h.bond_reference, Some(510));
        assert_eq!(h.plan_digest, T_DIGEST);
        assert_eq!(h.prep_payment_ids, vec!["prep0001".to_string()]);
        assert!(h.note.contains("total fee 0.005 Z0"), "{}", h.note);
        let hj = l2.to_json();
        assert_eq!(Engine::load(&hj).unwrap().to_json(), hj);

        // Remainder below 10 Z0 with a fee -> disclosure required; commit needs owner_confirmed_fee.
        let mut tr = t.clone();
        tr.remaining_after_atoms = atoms("9.996");
        tr.notes_after_atoms = vec![atoms("9.996")];
        let insr = t_ins(&tr, atoms("110.001"), atoms("0.01"));
        let mut e2 = enabled_engine();
        let ev = e2.evaluate(&insr);
        assert!(ev.disclosure_required && ev.remainder_below_ten && ev.eligible, "{ev:?}");
        e2.queue_proposal(&insr, 10, "tip-500").unwrap();
        let pv = e2.prepare_approval(&insr, true, 11).unwrap();
        assert!(pv.fee_disclosure && !pv.disclosure_text.is_empty());
        let err = e2.commit_approval(&insr, true, false, 12).unwrap_err();
        assert!(err.contains("fee disclosure not confirmed by owner"), "{err}");
        assert_eq!(e2.pending.as_ref().unwrap().state, IntentState::Proposed);
        assert!(e2.commit_approval(&insr, true, true, 13).is_ok());

        // A plan whose total fee exceeds the owner-approved limit is refused (hard cap; owner
        // confirmation never overrides it) and the proposal is NOT cancelled.
        let ins_cap = t_ins(&t, atoms("130"), 400_000);
        let mut e3 = enabled_engine();
        let ev = e3.evaluate(&ins_cap);
        assert!(ev.fee_exceeds_limit);
        e3.queue_proposal(&ins_cap, 10, "tip-500").unwrap();
        e3.prepare_approval(&ins_cap, true, 11).unwrap();
        let err = e3.commit_approval(&ins_cap, true, true, 12).unwrap_err();
        assert!(err.contains("fee cap exceeded") && err.contains("400000"), "{err}");
        assert_eq!(e3.pending.as_ref().unwrap().state, IntentState::Proposed);

        // Inconsistent approval terms are not committable.
        let mut badt = t.clone();
        badt.prep_change_atoms += 1;
        let ins_bad = t_ins(&badt, atoms("130"), atoms("0.01"));
        assert!(!badt.wellformed(&ins_bad));
        let ev = enabled_engine().evaluate(&ins_bad);
        assert_eq!(ev.state, AutoState::Approval);
        assert!(!ev.eligible);
        assert!(plan_for(&ins_bad).is_none());
    }

    fn t_commit_err(e: &mut Engine, ins: &BondInputs, now: u64) -> String {
        e.commit_approval(ins, true, false, now).unwrap_err()
    }

    #[test]
    fn test_approval_commit_refuses_any_full_plan_change() {
        let t = t_prep_terms();
        let ins = t_ins(&t, atoms("130"), atoms("0.01"));
        let setup = || {
            let mut e = enabled_engine();
            e.queue_proposal(&ins, 10, "tip-500").unwrap();
            e.prepare_approval(&ins, true, 11).unwrap();
            e
        };
        // Each well-formed mutation of the approval terms must refuse as "inputs changed".
        type InsMut = (&'static str, fn(&mut BondInputs));
        let muts: Vec<InsMut> = vec![
            ("notes after / remaining", |i| {
                let tt = i.approval.as_mut().unwrap();
                tt.notes_after_atoms = vec![atoms("20")];
                tt.remaining_after_atoms = atoms("20");
            }),
            ("chain", |i| i.approval.as_mut().unwrap().chain = "z0-test".into()),
            ("prep input order", |i| i.approval.as_mut().unwrap().prep_input_atoms = vec![atoms("50"), atoms("80")]),
            ("prep input atoms", |i| {
                let tt = i.approval.as_mut().unwrap();
                tt.prep_input_atoms = vec![atoms("79"), atoms("51")];
            }),
            ("send fee / payment fee / total / change", |i| {
                let tt = i.approval.as_mut().unwrap();
                tt.send_fee_atoms = 100_000;
                tt.prep_payment_fee_atoms = 600_000;
                tt.total_fee_atoms = 600_000;
                tt.prep_change_atoms = atoms("29.994");
                i.fee_atoms = 600_000;
            }),
            ("fee limit + max fee", |i| {
                let tt = i.approval.as_mut().unwrap();
                tt.fee_limit_atoms = atoms("0.02");
                i.max_fee_atoms = atoms("0.02");
            }),
            ("tip height", |i| {
                let tt = i.approval.as_mut().unwrap();
                tt.tip_height = 501;
                tt.reference_height = Some(501);
            }),
            ("plan digest", |i| i.approval.as_mut().unwrap().plan_digest = T_DIGEST2.into()),
            ("free spendable", |i| i.free_spendable_atoms += 1),
            ("max fee", |i| i.max_fee_atoms = atoms("0.02")),
            ("prep required false", |i| {
                let tt = i.approval.as_mut().unwrap();
                tt.prep_required = false;
                tt.prep_payment_fee_atoms = 0;
                tt.prep_fee_floor_atoms = 0;
                tt.prep_change_atoms = 0;
                tt.total_fee_atoms = 0;
                tt.prep_input_count = 1;
                tt.prep_input_atoms = vec![atoms("100")];
                i.fee_atoms = 0;
                i.prepared_note = true;
                i.preparation_permitted = false;
            }),
        ];
        for (name, f) in muts {
            let mut e = setup();
            let mut ins2 = ins.clone();
            f(&mut ins2);
            let err = t_commit_err(&mut e, &ins2, 12);
            assert!(err.contains("inputs changed"), "{name}: expected inputs changed, got: {err}");
        }
        // A moved chain tip hash after prepare refuses (engine.refresh_tip_hash simulates the
        // route updating the tip before commit_approval).
        let mut e = setup();
        assert!(e.refresh_tip_hash("tip-501"));
        let err = t_commit_err(&mut e, &ins, 12);
        assert!(err.contains("inputs changed"), "{err}");
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Proposed);
        // Identity or term change after prepare refuses.
        let mut e = setup();
        e.settings.identity = "fp-someone-else".into();
        assert!(t_commit_err(&mut e, &ins, 12).contains("inputs changed"));
        let mut e = setup();
        e.settings.term = "30".into();
        assert!(t_commit_err(&mut e, &ins, 12).contains("inputs changed"));
        // A legacy Proposed proposal (queued with note-based inputs, no approval terms) cannot
        // be committed with validated approval terms without a fresh prepare.
        let te = t_exact_terms();
        let inse = t_ins(&te, atoms("110"), 0);
        let mut e = enabled_engine();
        e.queue_proposal(&base(atoms("110")), 10, "tip-500").unwrap();
        let err = t_commit_err(&mut e, &inse, 12);
        assert!(err.contains("inputs changed"), "{err}");
        // And a legacy prepared digest never matches validated terms either.
        let mut e = enabled_engine();
        let leg = base(atoms("110"));
        e.queue_proposal(&leg, 10, "tip-500").unwrap();
        e.prepare_approval(&leg, true, 11).unwrap();
        assert!(t_commit_err(&mut e, &inse, 12).contains("inputs changed"));
        // The unchanged approval commits fine (control).
        let mut e = setup();
        assert!(e.commit_approval(&ins, true, false, 12).is_ok());
    }

    #[test]
    fn test_prep_paid_bond_submitted_and_unknown_outcome_transitions() {
        let t = t_prep_terms();
        let ins = t_ins(&t, atoms("130"), atoms("0.01"));
        let prep_record = |id: &str| RecordedPayment { id: id.into(), kind: "stake_preparation".into(), amount_atoms: atoms("100"), fee_atoms: 500_000, change_atoms: atoms("29.995"), reference_height: 500, valid_until_height: 741, unconfirmed: false };
        let sub = || {
            let mut e = enabled_engine();
            e.queue_proposal(&ins, 10, "tip-500").unwrap();
            e.prepare_approval(&ins, true, 11).unwrap();
            e.commit_approval(&ins, true, false, 12).unwrap();
            e
        };

        // ---- Bond submitted: Submitting -> Pending, no replacement, confirm once ----
        let mut e = sub();
        let rec = OutcomeRecord { ok: true, phase: "done".into(), submitted: true, complete: true, fees_paid_atoms: 500_000, bonds: vec![RecordedBond { index: Some(4), id: "b0nd4".into(), commitment: "cd".repeat(32), reference_height: 510, amount_atoms: BOND_ATOMS, fee_atoms: 0, unconfirmed: false }], prep_payments: vec![prep_record("prep1")], plan_digest: Some(T_DIGEST.into()), source: "watcher".into(), ..Default::default() };
        assert_eq!(e.record_bond_submitted(1, rec, 13).unwrap(), IntentState::Pending);
        {
            let p = e.pending.as_ref().unwrap();
            assert_eq!(p.broadcast_count, 1);
            assert_eq!(p.broadcast_txid.as_deref(), Some("b0nd4"));
            assert_eq!(p.outcome.as_ref().unwrap().bonds[0].index, Some(4));
        }
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Pending);
        assert_eq!(ev.reason, "pending");
        assert!(e.commit_approval(&ins, true, false, 14).is_err(), "approval is never counted twice");
        assert!(e.queue_proposal(&ins, 14, "tip-500").unwrap().state == AutoState::Pending);
        assert_eq!(e.pending.as_ref().unwrap().id, 1, "no second proposal");
        assert!(e.mark_broadcast(1, "b0nd-other", 14).is_err(), "no replacement");
        assert!(e.mark_failed(1, "x", 14).unwrap_err().contains("reconcile"));
        e.mark_confirmed_bond(1, 900, Some(4), 15).unwrap();
        assert!(e.pending.is_none());
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.history.len(), 1);
        let h = &e.history[0];
        assert_eq!(h.state, "confirmed");
        assert_eq!(h.fee_atoms, 500_000);
        assert_eq!(h.prep_fee_atoms, 500_000);
        assert_eq!(h.bond_index, Some(4));
        assert_eq!(h.bond_reference, Some(510));
        assert_eq!(h.prep_payment_ids, vec!["prep1".to_string()]);
        // Re-confirmation is idempotent and never counts twice.
        e.mark_confirmed_bond(1, 905, Some(4), 16).unwrap();
        assert_eq!(e.confirmed_count(), 1);
        assert_eq!(e.history.len(), 1);
        assert_eq!(e.history[0].confirmed_height, Some(900));

        // ---- Prep paid, bond missing: Submitting -> PrepPaid; blocks new proposals; confirm later ----
        let mut e = sub();
        let prep_only = OutcomeRecord { ok: false, phase: "partial".into(), submitted: false, complete: true, error: Some("node stalled".into()), fees_paid_atoms: 500_000, prep_payments: vec![prep_record("prep2")], plan_digest: Some(T_DIGEST.into()), source: "watcher".into(), ..Default::default() };
        assert_eq!(e.mark_prep_paid(1, prep_only.clone(), 13).unwrap(), IntentState::PrepPaid);
        let ev = e.evaluate(&ins);
        assert_eq!(ev.state, AutoState::Pending);
        assert_eq!(ev.reason, "prep_paid_bond_missing");
        assert!(!ev.eligible);
        assert!(e.queue_proposal(&ins, 14, "tip-500").unwrap().state == AutoState::Pending);
        assert_eq!(e.pending.as_ref().unwrap().id, 1);
        assert!(e.commit_approval(&ins, true, false, 14).is_err());
        assert!(e.mark_broadcast(1, "tx", 14).is_err(), "PrepPaid never signs a bond");
        assert!(e.mark_failed(1, "x", 14).unwrap_err().contains("prep_paid"));
        assert!(e.reconcile(1, None, None, 14).unwrap_err().contains("preparing payment"));
        assert!(e.record_bond_submitted(1, OutcomeRecord { bonds: vec![], ..Default::default() }, 14).is_err());
        // disable keeps PrepPaid for reconciliation and blocks new proposals.
        e.disable(15).unwrap();
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::PrepPaid);
        let mut e2 = sub();
        e2.mark_prep_paid(1, prep_only.clone(), 13).unwrap();
        // enable() refuses an identity change while a paid preparation is in flight.
        assert!(e2.enable("fp-other-identity", "open", 0, true, 14).unwrap_err().contains("in flight"));
        // A matching bond confirms PrepPaid (with the prep ids/fees recorded).
        e2.mark_confirmed_bond(1, 901, Some(5), 16).unwrap();
        assert!(e2.pending.is_none());
        assert_eq!(e2.confirmed_count(), 1);
        assert_eq!(e2.history[0].prep_payment_ids, vec!["prep2".to_string()]);
        assert_eq!(e2.history[0].fee_atoms, 500_000);
        // status_json surfaces PrepPaid and its additive fields.
        let mut e3 = sub();
        e3.mark_prep_paid(1, prep_only.clone(), 13).unwrap();
        let st = status(&e3, &ins);
        assert_eq!(jget(&st, "auto_state"), &J::s("pending"));
        assert_eq!(jget(&st, "reason"), &J::s("prep_paid_bond_missing"));
        assert_eq!(jget(&st, "prep_paid_bond_missing"), &J::Bool(true));
        assert_eq!(jget(&st, "dismissable"), &J::Bool(true));
        assert_eq!(jget(&st, "pending_state"), &J::s("prep_paid"));
        let pend = jget(&st, "pending");
        assert_eq!(jget(pend, "state"), &J::s("prep_paid"));
        assert!(jget(pend, "outcome").get("prep_payments").is_some());
        // Round trip of PrepPaid + outcome.
        let j = e3.to_json();
        let l = Engine::load(&j).unwrap();
        assert_eq!(l.to_json(), j);
        assert_eq!(l.pending.as_ref().unwrap().state, IntentState::PrepPaid);
        assert_eq!(l.pending.as_ref().unwrap().outcome.as_ref().unwrap().prep_payments[0].id, "prep2");

        // ---- Unknown with recorded outcome; transitions out of Unknown ----
        let mut e4 = sub();
        assert_eq!(e4.mark_unknown_with_outcome(1, prep_only.clone(), 13).unwrap(), IntentState::Unknown);
        assert_eq!(e4.evaluate(&ins).reason, "unknown_outcome");
        assert!(e4.pending.as_ref().unwrap().outcome.is_some());
        assert_eq!(e4.mark_prep_paid(1, prep_only.clone(), 14).unwrap(), IntentState::PrepPaid);
        let mut e5 = sub();
        e5.mark_unknown_with_outcome(1, prep_only, 13).unwrap();
        let rec_b = OutcomeRecord { ok: true, phase: "done".into(), submitted: true, complete: true, bonds: vec![RecordedBond { index: Some(4), id: "b0nd4".into(), commitment: "cd".repeat(32), reference_height: 510, amount_atoms: BOND_ATOMS, fee_atoms: 0, unconfirmed: false }], ..Default::default() };
        assert_eq!(e5.record_bond_submitted(1, rec_b, 14).unwrap(), IntentState::Pending);
        // mark_prep_paid is refused from Proposed.
        let mut e6 = enabled_engine();
        e6.queue_proposal(&ins, 10, "tip-500").unwrap();
        assert!(e6.mark_prep_paid(1, OutcomeRecord::default(), 11).is_err());
        // record_bond_submitted requires at least one bond.
        let mut e7 = sub();
        assert!(e7.record_bond_submitted(1, OutcomeRecord::default(), 13).is_err());
        // mark_unknown from PrepPaid is refused (PrepPaid is sticky until confirm/dismiss).
        let mut e8 = sub();
        e8.mark_prep_paid(1, OutcomeRecord::default(), 13).unwrap();
        assert!(e8.mark_unknown(1, 14).is_err());
        // note_conflict surfaces a manual conflict but never confirms.
        assert!(e8.note_conflict(1, "2 new bonds", 15));
        assert!(!e8.note_conflict(1, "2 new bonds", 16));
        assert_eq!(e8.pending.as_ref().unwrap().conflict.as_deref(), Some("2 new bonds"));
        assert!(e8.seen_manual_conflict);
        assert_eq!(e8.evaluate(&ins).state, AutoState::Pending);
    }

    fn t_dismiss_ev(state: &str, prep_ids: &[&str], prep_fee: u128, fees: u128, rec_idx: Option<u64>) -> DismissEvidence {
        DismissEvidence {
            state: state.into(),
            note: "test evidence".into(),
            prep_payment_ids: prep_ids.iter().map(|s| s.to_string()).collect(),
            merge_payment_ids: Vec::new(),
            prep_fee_atoms: prep_fee,
            merge_fee_atoms: 0,
            prep_to_self_atoms: if prep_ids.is_empty() { 0 } else { atoms("100") },
            fees_paid_atoms: fees,
            recorded_bond_index: rec_idx,
            recorded_bond_commitment: None,
            recorded_bond_id: None,
            baseline_known: true,
            baseline_idx: vec![],
            stop_after_prep: false,
        }
    }

    #[test]
    fn test_dismiss_rules_history_late_bonds_and_round_trip() {
        let t = t_prep_terms();
        let ins = t_ins(&t, atoms("130"), atoms("0.01"));
        let sub = || {
            let mut e = enabled_engine();
            e.queue_proposal(&ins, 10, "tip-500").unwrap();
            e.prepare_approval(&ins, true, 11).unwrap();
            e.commit_approval(&ins, true, false, 12).unwrap();
            e
        };
        // Dismiss is refused in every state except Unknown / PrepPaid.
        let mut e_prop = enabled_engine();
        e_prop.queue_proposal(&ins, 10, "tip-500").unwrap();
        assert!(e_prop.dismiss(1, t_dismiss_ev("dismissed", &["prep1"], 500_000, 500_000, None), 11).unwrap_err().contains("cannot dismiss"));
        let mut e_sub = sub();
        assert!(e_sub.dismiss(1, t_dismiss_ev("failed", &[], 0, 0, None), 13).unwrap_err().contains("cannot dismiss"));
        let mut e_pend = sub();
        e_pend.record_bond_submitted(1, OutcomeRecord { ok: true, submitted: true, complete: true, bonds: vec![RecordedBond { index: Some(1), id: "b".into(), commitment: "ab".repeat(32), reference_height: 505, amount_atoms: BOND_ATOMS, fee_atoms: 0, unconfirmed: false }], ..Default::default() }, 13).unwrap();
        assert!(e_pend.dismiss(1, t_dismiss_ev("dismissed", &[], 0, 0, Some(1)), 14).unwrap_err().contains("cannot dismiss"));
        let mut e_bc = sub();
        e_bc.mark_broadcast(1, "tx-1", 13).unwrap();
        assert!(e_bc.dismiss(1, t_dismiss_ev("dismissed", &[], 0, 0, None), 14).unwrap_err().contains("cannot dismiss"));
        // Evidence structural checks on an Unknown intent.
        let mut e = sub();
        e.mark_unknown_with_outcome(1, OutcomeRecord { ok: false, phase: "partial".into(), complete: true, fees_paid_atoms: 500_000, prep_payments: vec![RecordedPayment { id: "prep1".into(), kind: "stake_preparation".into(), amount_atoms: atoms("100"), fee_atoms: 500_000, change_atoms: atoms("29.995"), reference_height: 500, valid_until_height: 741, unconfirmed: false }], ..Default::default() }, 13).unwrap();
        assert!(e.dismiss(1, t_dismiss_ev("bogus", &["prep1"], 500_000, 500_000, None), 14).unwrap_err().contains("dismiss evidence state"));
        assert!(e.dismiss(1, t_dismiss_ev("failed", &["prep1"], 500_000, 500_000, None), 14).unwrap_err().contains("failing payments"));
        assert!(e.dismiss(1, t_dismiss_ev("dismissed", &["prep1"], 500_000, 0, None), 14).unwrap_err().contains("do not match"));
        let mut ev = t_dismiss_ev("dismissed", &["prep1"], 500_000, 500_000, None);
        ev.baseline_known = false;
        assert!(e.dismiss(1, ev, 14).unwrap_err().contains("baseline"));
        assert!(e.dismiss(2, t_dismiss_ev("dismissed", &["prep1"], 500_000, 500_000, None), 14).unwrap_err().contains("does not match"));
        // Valid dismissal: history discloses the prep ids/fees, pending cleared, auto unchanged.
        let mut ev = t_dismiss_ev("dismissed", &["prep1"], 500_000, 500_000, Some(9));
        ev.merge_payment_ids = vec!["merge1".into()];
        ev.merge_fee_atoms = 0;
        ev.recorded_bond_commitment = Some("ab".repeat(32));
        e.dismiss(1, ev.clone(), 15).unwrap();
        assert!(e.pending.is_none());
        assert!(e.settings.enabled && e.settings.authorised, "dismiss leaves auto settings unchanged");
        let h = e.history.last().unwrap();
        assert_eq!(h.state, "dismissed");
        assert_eq!(h.amount_atoms, 0, "a dismissed entry never claims a bond");
        assert_eq!(h.fee_atoms, 500_000);
        assert_eq!(h.total_fee_atoms, 500_000);
        assert_eq!(h.prep_fee_atoms, 500_000);
        assert_eq!(h.prep_payment_ids, vec!["prep1".to_string()]);
        assert_eq!(h.merge_payment_ids, vec!["merge1".to_string()]);
        assert_eq!(h.plan_digest, T_DIGEST);
        assert!(h.note.contains("fees paid 0.005 Z0"), "{}", h.note);
        assert_eq!(e.confirmed_count(), 0);
        assert_eq!(e.dismissed.len(), 1);
        assert_eq!(e.dismissed[0].recorded_bond_index, Some(9));
        assert_eq!(e.dismissed[0].baseline_idx, Vec::<u64>::new());
        // The engine now allows a new proposal (auto still enabled).
        assert_eq!(e.evaluate(&ins).state, AutoState::Approval);
        // Dismissing again (nothing pending) is refused.
        assert!(e.dismiss(1, ev.clone(), 16).unwrap_err().contains("no pending"));
        // Round trip with the dismissed archive.
        let j = e.to_json();
        let mut l = Engine::load(&j).unwrap();
        assert_eq!(l.to_json(), j);
        assert_eq!(l.dismissed.len(), 1);
        assert_eq!(l.dismissed[0].late_bond, None);
        // A late matching bond is archived once for the dismissed intent (never double counted).
        l.archive_late_bond(1, 9, Some(950), 20).unwrap();
        assert_eq!(l.confirmed_count(), 1);
        assert_eq!(l.history.last().unwrap().state, "confirmed");
        assert_eq!(l.history.last().unwrap().bond_index, Some(9));
        assert_eq!(l.history.last().unwrap().fee_atoms, 500_000);
        assert_eq!(l.dismissed[0].late_bond.as_ref().unwrap().index, 9);
        assert!(l.archive_late_bond(1, 9, Some(950), 21).is_err());
        assert_eq!(l.confirmed_count(), 1);
        let j2 = l.to_json();
        let l2 = Engine::load(&j2).unwrap();
        assert_eq!(l2.to_json(), j2);
        assert_eq!(l2.dismissed[0].late_bond.as_ref().unwrap().index, 9);
        assert_eq!(l2.confirmed_count(), 1);
        // Unattributed late bond: surfaced as "late_bond" but NOT counted as confirmed.
        let mut e2 = sub();
        e2.mark_unknown_with_outcome(1, OutcomeRecord { ok: false, phase: "partial".into(), complete: true, prep_payments: vec![RecordedPayment { id: "prep1".into(), kind: "stake_preparation".into(), amount_atoms: atoms("100"), fee_atoms: 500_000, change_atoms: 0, reference_height: 500, valid_until_height: 0, unconfirmed: false }], fees_paid_atoms: 500_000, ..Default::default() }, 13).unwrap();
        e2.dismiss(1, t_dismiss_ev("dismissed", &["prep1"], 500_000, 500_000, None), 14).unwrap();
        e2.archive_late_bond_unattributed(1, 8, Some(960), 20).unwrap();
        assert_eq!(e2.confirmed_count(), 0);
        assert_eq!(e2.history.last().unwrap().state, "late_bond");
        assert_eq!(e2.history.last().unwrap().amount_atoms, 0);
        assert!(e2.archive_late_bond_unattributed(1, 8, Some(960), 21).is_err());
        assert!(e2.archive_late_bond(1, 8, Some(960), 21).is_err());
        assert!(e2.archive_late_bond(99, 8, Some(960), 21).is_err());
        // "failed" dismissal: only allowed when no payment/fee/bond was recorded; stops auto when asked.
        let mut e3 = sub();
        e3.mark_unknown_with_outcome(1, OutcomeRecord { ok: false, phase: "error_before_submit".into(), complete: true, ..Default::default() }, 13).unwrap();
        let mut evf = t_dismiss_ev("failed", &[], 0, 0, None);
        evf.stop_after_prep = true;
        e3.dismiss(1, evf, 14).unwrap();
        assert!(!e3.settings.enabled && !e3.settings.authorised && !e3.settings.term_approved, "stop-after-prep disables auto");
        assert_eq!(e3.history.last().unwrap().state, "failed");
        assert_eq!(e3.history.last().unwrap().amount_atoms, 0);
        assert_eq!(e3.dismissed[0].state, "failed");
        let mut evp = t_dismiss_ev("dismissed", &["prep1"], 500_000, 500_000, None);
        evp.stop_after_prep = true;
        let mut e4 = sub();
        e4.mark_prep_paid(1, OutcomeRecord { ok: false, phase: "partial".into(), complete: true, fees_paid_atoms: 500_000, prep_payments: vec![RecordedPayment { id: "prep1".into(), kind: "stake_preparation".into(), amount_atoms: atoms("100"), fee_atoms: 500_000, change_atoms: 0, reference_height: 500, valid_until_height: 0, unconfirmed: false }], ..Default::default() }, 13).unwrap();
        e4.dismiss(1, evp, 14).unwrap();
        assert!(!e4.settings.enabled && !e4.settings.authorised);
        assert_eq!(e4.history.last().unwrap().state, "dismissed");
        // Prepaid finality marker persistence.
        let mut e5 = sub();
        e5.mark_prep_paid(1, OutcomeRecord { prep_payments: vec![RecordedPayment { id: "prep1".into(), kind: "stake_preparation".into(), amount_atoms: atoms("100"), fee_atoms: 500_000, change_atoms: 0, reference_height: 500, valid_until_height: 0, unconfirmed: false }], ..Default::default() }, 13).unwrap();
        assert!(e5.mark_prep_finality(1, true, Some(530), 20));
        assert!(!e5.mark_prep_finality(1, true, Some(530), 21), "a repeated finality check at a later time is not a state change");
        assert!(e5.pending.as_ref().unwrap().outcome.as_ref().unwrap().prep_final);
        assert_eq!(e5.pending.as_ref().unwrap().outcome.as_ref().unwrap().prep_final_height, Some(530));
        let j = e5.to_json();
        assert_eq!(Engine::load(&j).unwrap().to_json(), j);
    }

    #[test]
    fn test_legacy_state_load_and_outcome_records_persist() {
        // Legacy Submitting state (pre-remediation style, no approval terms / outcome) loads and still
        // fails closed: it cannot be approved again and can move to Unknown.
        let legacy_sub = r#"{"settings":{"enabled":true,"authorised":true,"identity":"fp-x","term_approved":true,"term":"open","max_fee_atoms":0},"pending":{"id":1,"state":"submitting","created_at":1,"approved_at":100,"input_digest":"abc","tip_hash":"height:5","plan":{"bond_atoms":10000000000,"fee_atoms":0,"prep":null,"remaining_after_atoms":1000000000,"notes_after":[]}},"next_id":2}"#;
        let mut e = Engine::load(legacy_sub).unwrap();
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Submitting);
        assert!(e.pending.as_ref().unwrap().plan.approval.is_none());
        assert!(e.pending.as_ref().unwrap().outcome.is_none());
        assert!(e.dismissed.is_empty());
        let te = t_exact_terms();
        let inse = t_ins(&te, atoms("110"), 0);
        assert!(e.commit_approval(&inse, true, false, 101).unwrap_err().contains("proposal already approved"));
        e.mark_unknown(1, 300).unwrap();
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Unknown);
        // Re-saving the legacy state is additive (new keys have safe defaults).
        let j = e.to_json();
        let l = Engine::load(&j).unwrap();
        assert_eq!(l.to_json(), j);

        // Legacy Proposed: cannot commit validated terms; a fresh legacy prepare keeps legacy
        // semantics (no approval terms in the stored plan).
        let legacy_prop = r#"{"settings":{"enabled":true,"authorised":true,"identity":"fp-x","term_approved":true,"term":"open","max_fee_atoms":0},"pending":{"id":1,"state":"proposed","created_at":1,"input_digest":"abc","tip_hash":"tip-1","plan":{"bond_atoms":10000000000,"fee_atoms":0,"prep":null,"remaining_after_atoms":1000000000,"notes_after":[]}},"next_id":2}"#;
        let mut e = Engine::load(legacy_prop).unwrap();
        assert!(e.commit_approval(&inse, true, false, 101).is_err());
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::Proposed);
        let leg = base(atoms("110"));
        let pv = e.prepare_approval(&leg, true, 102).unwrap();
        assert!(pv.plan.approval.is_none());
        assert!(e.commit_approval(&leg, true, false, 103).is_ok());
        let p = e.pending.as_ref().unwrap();
        assert!(p.plan.approval.is_none());
        assert_eq!(p.plan.total_fee_atoms, 0);

        // PrepPaid state string round trip ("prep_paid" and the alias "prep_paid_bond_missing").
        assert_eq!(IntentState::parse("prep_paid"), Some(IntentState::PrepPaid));
        assert_eq!(IntentState::parse("prep_paid_bond_missing"), Some(IntentState::PrepPaid));
        assert_eq!(IntentState::PrepPaid.as_str(), "prep_paid");
        let legacy_prep = r#"{"settings":{"enabled":true,"authorised":true,"identity":"fp-x","term_approved":true,"term":"open","max_fee_atoms":0},"pending":{"id":3,"state":"prep_paid","created_at":1,"approved_at":100,"plan":{"bond_atoms":10000000000,"fee_atoms":0,"prep":null,"remaining_after_atoms":0,"notes_after":[]}},"next_id":4}"#;
        let e = Engine::load(legacy_prep).unwrap();
        assert_eq!(e.pending.as_ref().unwrap().state, IntentState::PrepPaid);
        assert_eq!(e.evaluate(&base(atoms("110"))).reason, "prep_paid_bond_missing");
        let j = e.to_json();
        assert_eq!(Engine::load(&j).unwrap().to_json(), j);

        // Outcome record with conflict + unknown source round-trips exactly.
        let mut e = enabled_engine();
        let ins = base(atoms("110"));
        e.queue_proposal(&ins, 10, "tip").unwrap();
        e.prepare_approval(&ins, true, 11).unwrap();
        let id = e.commit_approval(&ins, true, false, 12).unwrap().intent_id;
        let rec = OutcomeRecord {
            ok: false,
            phase: "partial".into(),
            submitted: true,
            complete: true,
            error: Some("later error".into()),
            plan_digest: None,
            fees_paid_atoms: 0,
            bonds: vec![RecordedBond { index: Some(0), id: "b0".into(), commitment: "ab".repeat(32), reference_height: 20, amount_atoms: BOND_ATOMS, fee_atoms: 0, unconfirmed: true }],
            prep_payments: vec![],
            merges: vec![RecordedPayment { id: "m1".into(), kind: "consolidation".into(), amount_atoms: 1, fee_atoms: 0, change_atoms: 0, reference_height: 1, valid_until_height: 2, unconfirmed: false }],
            bond_deadline_height: Some(261),
            prep_final: false,
            prep_final_height: None,
            prep_checked_at: 0,
            recorded_at: 33,
            source: "watcher".into(),
            conflict: Some("conflict note".into()),
        };
        e.record_bond_submitted(id, rec, 33).unwrap();
        let j = e.to_json();
        let l = Engine::load(&j).unwrap();
        assert_eq!(l.to_json(), j);
        let o = l.pending.as_ref().unwrap().outcome.as_ref().unwrap();
        assert_eq!(o.bond_deadline_height, Some(261));
        assert_eq!(o.bonds[0].unconfirmed, true);
        assert_eq!(o.merges[0].id, "m1");
        assert_eq!(o.conflict.as_deref(), Some("conflict note"));
    }
}
