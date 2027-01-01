//! autostake_plan.rs - v3.2.0 Phase 3 pure parsing / validation / classification of the
//! machine-readable stake documents produced by native patch 11 (`patches/upstream-wallet-stake-json`):
//!
//!   * `z0-wallet stake --plan-json`  (schema `z0-wallet-stake-plan`, version 1)
//!   * `z0-wallet stake --result-json` (schema `z0-wallet-stake-result`, version 1)
//!   * the public node RPC `gettxstatus {id}` answer (preparing / merge payment finality)
//!
//! Every amount is an exact integer number of atoms parsed with the exact-integer JSON parser
//! of `autobond` (no f64 anywhere for money). Nothing in this module performs I/O, signs,
//! submits or talks to a node: the dashboard routes use it to turn the CLI's JSON into the
//! approval terms bound into the engine digest and into the outcome the watcher/reconcile
//! applies. Every rejection message is a fixed, non-secret reason.

use crate::autobond::{fnv1a128_hex, parse_json, ApprovalTerms, J, MAX_PREP_INPUTS};

/// Version of both stake JSON documents.
pub const STAKE_JSON_VERSION: u32 = 1;
/// `schema` of the plan document.
pub const PLAN_SCHEMA: &str = "z0-wallet-stake-plan";
/// `schema` of the result document.
pub const RESULT_SCHEMA: &str = "z0-wallet-stake-result";
/// `kind` of a preparing payment.
pub const PREP_KIND: &str = "stake_preparation";
/// `kind` of a consolidation merge.
pub const MERGE_KIND: &str = "consolidation";
/// 1 Z0 in atoms.
pub const ATOMS_PER_Z0: u64 = 100_000_000;
/// The bond denomination (100 Z0) in atoms.
pub const BOND_ATOMS_U64: u64 = 10_000_000_000;
/// Largest supported preparing-payment input count (patch 11 `BOND_NOTE_INPUTS`).
pub const MAX_PREP_INPUTS_U64: u64 = MAX_PREP_INPUTS as u64;

fn req_obj<'a>(j: &'a J, what: &str) -> Result<&'a J, String> {
    if matches!(j, J::Obj(_)) {
        Ok(j)
    } else {
        Err(format!("{what} must be a JSON object"))
    }
}

fn req_u64(j: &J, k: &str, what: &str) -> Result<u64, String> {
    j.get(k).and_then(J::as_u64).ok_or_else(|| format!("{what}: {k} is missing or not a non-negative integer"))
}

fn opt_u64(j: &J, k: &str, what: &str) -> Result<Option<u64>, String> {
    match j.get(k) {
        None | Some(J::Null) => Ok(None),
        Some(v) => v.as_u64().map(Some).ok_or_else(|| format!("{what}: {k} must be a non-negative integer or null")),
    }
}

fn req_bool(j: &J, k: &str, what: &str) -> Result<bool, String> {
    j.get(k).and_then(J::as_bool).ok_or_else(|| format!("{what}: {k} is missing or not a boolean"))
}

fn opt_str(j: &J, k: &str, what: &str) -> Result<Option<String>, String> {
    match j.get(k) {
        None | Some(J::Null) => Ok(None),
        Some(v) => v.as_str().map(|s| Some(s.to_string())).ok_or_else(|| format!("{what}: {k} must be a string or null")),
    }
}

fn req_str(j: &J, k: &str, what: &str) -> Result<String, String> {
    j.get(k).and_then(J::as_str).map(|s| s.to_string()).ok_or_else(|| format!("{what}: {k} is missing or not a string"))
}

fn u64_arr(j: &J, k: &str, what: &str) -> Result<Vec<u64>, String> {
    match j.get(k) {
        Some(J::Arr(a)) => a.iter().map(|v| v.as_u64().ok_or_else(|| format!("{what}: {k} must contain only non-negative integers"))).collect(),
        _ => Err(format!("{what}: {k} is missing or not an array")),
    }
}

fn hexish(s: &str, min_len: usize, max_len: usize) -> bool {
    s.len() >= min_len && s.len() <= max_len && s.bytes().all(|c| c.is_ascii_hexdigit())
}

fn safe_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 160 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.len() <= 20 && s.bytes().all(|c| c.is_ascii_digit())
}

// ---------------------------------------------------------------------------------------------
// Plan JSON (schema z0-wallet-stake-plan, version 1)
// ---------------------------------------------------------------------------------------------

/// One note in the plan (its public identity and amount only: never an opening or key).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanInput {
    pub commitment: Option<String>,
    pub amount_atoms: u64,
    pub height: u64,
}

/// A consolidation merge predicted before a bond's preparing payment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanMerge {
    pub inputs: Vec<PlanInput>,
    pub inputs_atoms: Vec<u64>,
    pub input_count: usize,
    pub input_total_atoms: u64,
    pub amount_atoms: u64,
    pub fee_atoms: u64,
    pub fee_floor_atoms: u64,
}

/// The preparing payment (self-payment) of a planned bond.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanPrep {
    pub required: bool,
    pub in_flight: bool,
    pub to_self_atoms: u64,
    pub send_fee_atoms: u64,
    pub fee_floor_atoms: u64,
    pub payment_fee_atoms: u64,
    pub in_flight_fee_atoms: u64,
    pub inputs: Vec<PlanInput>,
    pub inputs_atoms: Vec<u64>,
    pub input_count: usize,
    pub input_total_atoms: u64,
    pub change_atoms: u64,
}

/// One bond of the plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanBond {
    pub position: usize,
    pub denomination_atoms: u64,
    pub fee_atoms: u64,
    pub need_atoms: u64,
    pub prep: PlanPrep,
    pub merges: Vec<PlanMerge>,
    pub prep_fee_atoms: u64,
    pub merge_fee_atoms: u64,
    pub total_fee_atoms: u64,
    pub source: String,
    pub exact_note: Option<PlanInput>,
}

/// The parsed stake plan document (`--plan-json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StakePlan {
    pub version: u32,
    pub schema: String,
    pub mode: String,
    pub dry_run: bool,
    pub chain: String,
    pub wallet_network: String,
    pub open_bonds: bool,
    pub term_epochs: u64,
    pub max_bonds: usize,
    pub node_height: u64,
    pub tip_height: u64,
    pub reference_height: Option<u64>,
    pub fee_floor_base_atoms: u64,
    pub fee_floor_per_item_atoms: u64,
    pub fee_floor_reported: bool,
    pub bond_fee_atoms: u64,
    pub fee_per_bond_atoms: u64,
    pub send_fee_atoms: u64,
    pub max_fee_atoms: Option<u64>,
    pub fee_cap_ok: bool,
    pub queue_before: Vec<u64>,
    pub queue: Vec<u64>,
    pub bonds: Vec<PlanBond>,
    pub merges: Vec<PlanMerge>,
    pub denomination_atoms: Option<u64>,
    pub need_atoms: u64,
    pub prep: Option<PlanPrep>,
    pub prep_required: bool,
    pub exact_note_available: bool,
    pub prepared: bool,
    pub total_fee_atoms: u64,
    pub prep_fee_total_atoms: u64,
    pub merge_fee_total_atoms: u64,
    pub spendable_now_atoms: u64,
    pub remaining_after_atoms: Option<u64>,
    pub notes_after_atoms: Vec<u64>,
    pub executable: bool,
    pub error: Option<String>,
    pub plan_digest: String,
}

fn parse_input(j: &J, what: &str) -> Result<PlanInput, String> {
    req_obj(j, what)?;
    let commitment = match j.get("commitment") {
        None | Some(J::Null) => None,
        Some(J::Str(s)) => {
            if !hexish(s, 1, 128) {
                return Err(format!("{what}: commitment must be hex or null"));
            }
            Some(s.clone())
        }
        _ => return Err(format!("{what}: commitment must be hex or null")),
    };
    Ok(PlanInput { commitment, amount_atoms: req_u64(j, "amount_atoms", what)?, height: req_u64(j, "height", what)? })
}

fn parse_inputs(j: &J, k: &str, what: &str) -> Result<Vec<PlanInput>, String> {
    match j.get(k) {
        Some(J::Arr(a)) => a.iter().enumerate().map(|(i, x)| parse_input(x, &format!("{what}.{k}[{i}]"))).collect(),
        _ => Err(format!("{what}: {k} is missing or not an array")),
    }
}

fn parse_merge(j: &J, what: &str) -> Result<PlanMerge, String> {
    req_obj(j, what)?;
    Ok(PlanMerge {
        inputs: parse_inputs(j, "inputs", what)?,
        inputs_atoms: u64_arr(j, "inputs_atoms", what)?,
        input_count: req_u64(j, "input_count", what)? as usize,
        input_total_atoms: req_u64(j, "input_total_atoms", what)?,
        amount_atoms: req_u64(j, "amount_atoms", what)?,
        fee_atoms: req_u64(j, "fee_atoms", what)?,
        fee_floor_atoms: req_u64(j, "fee_floor_atoms", what)?,
    })
}

fn parse_prep(j: &J, what: &str) -> Result<PlanPrep, String> {
    req_obj(j, what)?;
    Ok(PlanPrep {
        required: req_bool(j, "required", what)?,
        in_flight: req_bool(j, "in_flight", what)?,
        to_self_atoms: req_u64(j, "to_self_atoms", what)?,
        send_fee_atoms: req_u64(j, "send_fee_atoms", what)?,
        fee_floor_atoms: req_u64(j, "fee_floor_atoms", what)?,
        payment_fee_atoms: req_u64(j, "payment_fee_atoms", what)?,
        in_flight_fee_atoms: req_u64(j, "in_flight_fee_atoms", what)?,
        inputs: parse_inputs(j, "inputs", what)?,
        inputs_atoms: u64_arr(j, "inputs_atoms", what)?,
        input_count: req_u64(j, "input_count", what)? as usize,
        input_total_atoms: req_u64(j, "input_total_atoms", what)?,
        change_atoms: req_u64(j, "change_atoms", what)?,
    })
}

fn parse_bond(j: &J, what: &str) -> Result<PlanBond, String> {
    req_obj(j, what)?;
    let merges = match j.get("merges") {
        Some(J::Arr(a)) => a.iter().enumerate().map(|(i, x)| parse_merge(x, &format!("{what}.merges[{i}]"))).collect::<Result<Vec<_>, _>>()?,
        _ => return Err(format!("{what}: merges is missing or not an array")),
    };
    Ok(PlanBond {
        position: req_u64(j, "position", what)? as usize,
        denomination_atoms: req_u64(j, "denomination_atoms", what)?,
        fee_atoms: req_u64(j, "fee_atoms", what)?,
        need_atoms: req_u64(j, "need_atoms", what)?,
        prep: parse_prep(j.get("prep").ok_or_else(|| format!("{what}: prep is missing"))?, &format!("{what}.prep"))?,
        merges,
        prep_fee_atoms: req_u64(j, "prep_fee_atoms", what)?,
        merge_fee_atoms: req_u64(j, "merge_fee_atoms", what)?,
        total_fee_atoms: req_u64(j, "total_fee_atoms", what)?,
        source: req_str(j, "source", what)?,
        exact_note: match j.get("exact_note") {
            None | Some(J::Null) => None,
            Some(v) => Some(parse_input(v, &format!("{what}.exact_note"))?),
        },
    })
}

fn parse_plan_v(j: &J) -> Result<StakePlan, String> {
    let what = "plan";
    req_obj(j, what)?;
    let version = req_u64(j, "version", what)?;
    if version != STAKE_JSON_VERSION as u64 {
        return Err(format!("plan: unsupported version {version} (expected {STAKE_JSON_VERSION})"));
    }
    let ff = j.get("fee_floor").ok_or_else(|| "plan: fee_floor is missing".to_string())?;
    req_obj(ff, "plan.fee_floor")?;
    let scope = "plan";
    Ok(StakePlan {
        version: version as u32,
        schema: req_str(j, "schema", scope)?,
        mode: req_str(j, "mode", scope)?,
        dry_run: req_bool(j, "dry_run", scope)?,
        chain: req_str(j, "chain", scope)?,
        wallet_network: req_str(j, "wallet_network", scope)?,
        open_bonds: req_bool(j, "open_bonds", scope)?,
        term_epochs: req_u64(j, "term_epochs", scope)?,
        max_bonds: req_u64(j, "max_bonds", scope)? as usize,
        node_height: req_u64(j, "node_height", scope)?,
        tip_height: req_u64(j, "tip_height", scope)?,
        reference_height: opt_u64(j, "reference_height", scope)?,
        fee_floor_base_atoms: req_u64(ff, "base_atoms", "plan.fee_floor")?,
        fee_floor_per_item_atoms: req_u64(ff, "per_item_atoms", "plan.fee_floor")?,
        fee_floor_reported: req_bool(ff, "reported", "plan.fee_floor")?,
        bond_fee_atoms: req_u64(j, "bond_fee_atoms", scope)?,
        fee_per_bond_atoms: req_u64(j, "fee_per_bond_atoms", scope)?,
        send_fee_atoms: req_u64(j, "send_fee_atoms", scope)?,
        max_fee_atoms: opt_u64(j, "max_fee_atoms", scope)?,
        fee_cap_ok: req_bool(j, "fee_cap_ok", scope)?,
        queue_before: u64_arr(j, "queue_before", scope)?,
        queue: u64_arr(j, "queue", scope)?,
        bonds: match j.get("bonds") {
            Some(J::Arr(a)) => a.iter().enumerate().map(|(i, x)| parse_bond(x, &format!("plan.bonds[{i}]"))).collect::<Result<Vec<_>, _>>()?,
            _ => return Err("plan: bonds is missing or not an array".to_string()),
        },
        merges: match j.get("merges") {
            Some(J::Arr(a)) => a.iter().enumerate().map(|(i, x)| parse_merge(x, &format!("plan.merges[{i}]"))).collect::<Result<Vec<_>, _>>()?,
            _ => return Err("plan: merges is missing or not an array".to_string()),
        },
        denomination_atoms: opt_u64(j, "denomination_atoms", scope)?,
        need_atoms: req_u64(j, "need_atoms", scope)?,
        prep: match j.get("prep") {
            None | Some(J::Null) => None,
            Some(v) => Some(parse_prep(v, "plan.prep")?),
        },
        prep_required: req_bool(j, "prep_required", scope)?,
        exact_note_available: req_bool(j, "exact_note_available", scope)?,
        prepared: req_bool(j, "prepared", scope)?,
        total_fee_atoms: req_u64(j, "total_fee_atoms", scope)?,
        prep_fee_total_atoms: req_u64(j, "prep_fee_total_atoms", scope)?,
        merge_fee_total_atoms: req_u64(j, "merge_fee_total_atoms", scope)?,
        spendable_now_atoms: req_u64(j, "spendable_now_atoms", scope)?,
        remaining_after_atoms: opt_u64(j, "remaining_after_atoms", scope)?,
        notes_after_atoms: u64_arr(j, "notes_after_atoms", scope)?,
        executable: req_bool(j, "executable", scope)?,
        error: opt_str(j, "error", scope)?,
        plan_digest: req_str(j, "plan_digest", scope)?,
    })
}

/// Parse a plan JSON document. Every field is required and strictly typed (exact integers only;
/// floats, negative numbers, strings where an integer is expected and unknown versions fail).
pub fn parse_plan(raw: &str) -> Result<StakePlan, String> {
    let j = parse_json(raw).map_err(|e| format!("plan json: {e}"))?;
    parse_plan_v(&j)
}

/// FNV-1a-128 hex over the preparing payment's input notes (commitment or "-", amount, height),
/// in plan order. Binds which notes the preparing payment spends into the engine digest.
pub fn prep_inputs_hash(inputs: &[PlanInput]) -> String {
    let mut s = String::from("autostake-prep-inputs-v1");
    for i in inputs {
        s.push(';');
        s.push_str(i.commitment.as_deref().unwrap_or("-"));
        s.push(':');
        s.push_str(&i.amount_atoms.to_string());
        s.push(':');
        s.push_str(&i.height.to_string());
    }
    fnv1a128_hex(s.as_bytes())
}

/// What the approval route expects the plan to be for this owner-approved policy.
#[derive(Clone, Debug)]
pub struct PlanExpectations<'a> {
    /// Chain name the plan must carry (`plan.chain == plan.wallet_network == chain`).
    pub chain: &'a str,
    /// Approved bond creation fee (`--fee`); 0 for the zero-fee policy.
    pub bond_fee_atoms: u64,
    /// Approved sender fee per preparing/merge payment (`--send-fee`); 0 by default.
    pub send_fee_atoms: u64,
    /// Owner-approved fee limit (`settings.max_fee_atoms`), also passed as `--max-fee-atoms`.
    pub max_fee_atoms: u64,
    /// Hard policy cap (`ACC_MAX_FEE_ATOMS`, 10 Z0).
    pub hard_cap_atoms: u64,
    /// Whether the plan must be a dry-run preview (`true` for prepare and commit re-plan).
    pub dry_run: bool,
    /// Must be 1 for the fixed approval flow.
    pub max_bonds: usize,
}

/// A validated plan: the parsed document plus the approval terms bound into the engine digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedPlan {
    pub plan: StakePlan,
    pub terms: ApprovalTerms,
}

fn check_floor(floor_base: u64, floor_per_item: u64, reported: bool, input_count: usize, label: &str, expected: u64) -> Result<(), String> {
    if !reported && (floor_base != 0 || floor_per_item != 0) {
        return Err(format!("{label}: fee floor numbers reported as not reported"));
    }
    let shape = (input_count as u64).checked_add(2).ok_or_else(|| format!("{label}: input count overflows"))?;
    let calc = floor_per_item.checked_mul(shape).and_then(|x| x.checked_add(floor_base)).ok_or_else(|| format!("{label}: fee floor overflows"))?;
    if calc != expected {
        return Err(format!("{label}: fee floor mismatch ({expected} atoms, expected {calc})"));
    }
    Ok(())
}

fn sum_u64(mut iter: impl Iterator<Item = u64>) -> Option<u64> {
    iter.try_fold(0u64, |s, x| s.checked_add(x))
}

/// Strictly validate a parsed plan for the automatic-staking approval policy and derive the
/// full approval terms (bond fee, preparing payment inputs/fee/floor/change, merges, total fee,
/// remaining notes, plan digest, chain). Refuses:
///   * wrong version/schema/mode/chain/bonds count/denomination/bond fee/send fee,
///   * a non-empty queue before the run, a plan that is not executable or carries an error,
///   * inconsistent preparing-payment / merge / change / total-fee / remaining arithmetic,
///   * an in-flight preparing payment (not a fresh plan this approval can execute),
///   * a total fee above the owner-approved limit or above the hard policy cap.
pub fn validate_plan(plan: &StakePlan, exp: &PlanExpectations<'_>) -> Result<ValidatedPlan, String> {
    if plan.version != STAKE_JSON_VERSION {
        return Err(format!("plan: unsupported version {} (expected {})", plan.version, STAKE_JSON_VERSION));
    }
    if plan.schema != PLAN_SCHEMA {
        return Err(format!("plan: unexpected schema {:?} (expected {PLAN_SCHEMA})", plan.schema));
    }
    if plan.mode != "amount" {
        return Err(format!("plan: mode {:?} is not accepted (expected \"amount\")", plan.mode));
    }
    if plan.dry_run != exp.dry_run {
        return Err(format!("plan: dry_run is {} but the approval flow requires {}", plan.dry_run, exp.dry_run));
    }
    if plan.chain.is_empty() || plan.chain != plan.wallet_network {
        return Err(format!("plan: chain {:?} does not match the wallet network {:?}", plan.chain, plan.wallet_network));
    }
    if plan.chain != exp.chain {
        return Err(format!("plan: chain {:?} does not match the expected chain {:?}", plan.chain, exp.chain));
    }
    if !plan.open_bonds || plan.term_epochs != 0 {
        return Err("plan: only the open-ended bond term is accepted for automatic staking".to_string());
    }
    if plan.max_bonds != 1 || plan.max_bonds != exp.max_bonds {
        return Err(format!("plan: max_bonds {} is not accepted (expected {})", plan.max_bonds, exp.max_bonds));
    }
    if !plan.queue_before.is_empty() {
        return Err(format!("plan: the stake queue is not empty before the run ({} queued bond(s)); resume or clear it before approving a new bond", plan.queue_before.len()));
    }
    if plan.bonds.len() != 1 {
        return Err(format!("plan: exactly one bond is required (got {})", plan.bonds.len()));
    }
    let b = &plan.bonds[0];
    if b.position != 0 {
        return Err(format!("plan: bonds[0].position is {} (expected 0)", b.position));
    }
    if plan.queue != vec![BOND_ATOMS_U64] || b.denomination_atoms != BOND_ATOMS_U64 || plan.denomination_atoms != Some(BOND_ATOMS_U64) || plan.need_atoms != BOND_ATOMS_U64 || b.need_atoms != BOND_ATOMS_U64 {
        return Err(format!("plan: the bond must be exactly one 100 Z0 bond (denomination {} / need {} atoms)", b.denomination_atoms, plan.need_atoms));
    }
    if exp.bond_fee_atoms != 0 || exp.send_fee_atoms != 0 {
        return Err("plan: only the zero-fee policy (bond fee 0, send fee 0) is accepted by this approval flow".to_string());
    }
    if plan.fee_per_bond_atoms != exp.bond_fee_atoms || b.fee_atoms != exp.bond_fee_atoms || plan.bond_fee_atoms != exp.bond_fee_atoms {
        return Err(format!("plan: bond fee ({} per bond, {} total, bonds[0] {}) is not the approved fee {}", plan.fee_per_bond_atoms, plan.bond_fee_atoms, b.fee_atoms, exp.bond_fee_atoms));
    }
    if plan.send_fee_atoms != exp.send_fee_atoms {
        return Err(format!("plan: send fee {} is not the approved send fee {}", plan.send_fee_atoms, exp.send_fee_atoms));
    }
    let need = BOND_ATOMS_U64.checked_add(exp.bond_fee_atoms).ok_or_else(|| "plan: bond need overflows".to_string())?;
    if b.need_atoms != need || plan.need_atoms != need {
        return Err(format!("plan: bond need atoms ({}) do not equal 100 Z0 + approved bond fee ({need})", b.need_atoms));
    }
    // ---- preparing payment ----
    let prep = plan.prep.as_ref().ok_or_else(|| "plan: prep is missing for a single-bond plan".to_string())?;
    if prep != &b.prep {
        return Err("plan: prep differs from bonds[0].prep".to_string());
    }
    if prep.in_flight {
        return Err("plan: a same-wallet preparation is already in flight; wait for it to confirm or expire before approving a new plan".to_string());
    }
    if prep.required != plan.prep_required {
        return Err("plan: prep.required disagrees with prep_required".to_string());
    }
    if prep.required != (b.source == "prepared") {
        return Err(format!("plan: bonds[0].source {:?} disagrees with prep.required {}", b.source, prep.required));
    }
    if prep.to_self_atoms != need {
        return Err(format!("plan: prep.to_self_atoms ({}) does not equal the bond need {}", prep.to_self_atoms, need));
    }
    if prep.send_fee_atoms != plan.send_fee_atoms {
        return Err(format!("plan: prep.send_fee_atoms ({}) does not equal the approved send fee {}", prep.send_fee_atoms, plan.send_fee_atoms));
    }
    if prep.in_flight_fee_atoms != 0 {
        return Err("plan: an in-flight preparing payment fee is not accepted in a fresh plan".to_string());
    }
    // ---- merges ----
    if plan.merges != b.merges {
        return Err("plan: merges differ from bonds[0].merges".to_string());
    }
    let mut merge_fee_sum: u64 = 0;
    let mut merge_floor_sum: u64 = 0;
    let mut merge_atoms: u64 = 0;
    let mut merge_inputs: u64 = 0;
    for (i, m) in b.merges.iter().enumerate() {
        let what = format!("plan.merges[{i}]");
        if m.input_count < 2 || m.input_count > 8 || m.inputs.len() != m.input_count || m.inputs_atoms.len() != m.input_count {
            return Err(format!("{what}: inconsistent merge input count {}", m.input_count));
        }
        if m.inputs.iter().map(|x| x.amount_atoms).collect::<Vec<_>>() != m.inputs_atoms {
            return Err(format!("{what}: inputs amounts disagree with inputs_atoms"));
        }
        let total = sum_u64(m.inputs_atoms.iter().copied()).ok_or_else(|| format!("{what}: input total overflows"))?;
        if total != m.input_total_atoms {
            return Err(format!("{what}: input_total_atoms mismatch ({}, sum {total})", m.input_total_atoms));
        }
        check_floor(plan.fee_floor_base_atoms, plan.fee_floor_per_item_atoms, plan.fee_floor_reported, m.input_count, &what, m.fee_floor_atoms)?;
        let fee = plan.send_fee_atoms.checked_add(m.fee_floor_atoms).ok_or_else(|| format!("{what}: fee overflows"))?;
        if m.fee_atoms != fee {
            return Err(format!("{what}: fee_atoms {} does not equal send fee + fee floor ({fee})", m.fee_atoms));
        }
        if total.checked_sub(m.fee_atoms) != Some(m.amount_atoms) || m.amount_atoms == 0 {
            return Err(format!("{what}: merge amount mismatch (inputs {total} - fee {} != {})", m.fee_atoms, m.amount_atoms));
        }
        merge_fee_sum = merge_fee_sum.checked_add(m.fee_atoms).ok_or_else(|| "plan: merge fees overflow".to_string())?;
        merge_floor_sum = merge_floor_sum.checked_add(m.fee_floor_atoms).ok_or_else(|| "plan: merge floors overflow".to_string())?;
        merge_atoms = merge_atoms.checked_add(total).ok_or_else(|| "plan: merge inputs overflow".to_string())?;
        merge_inputs = merge_inputs.checked_add(m.input_count as u64).ok_or_else(|| "plan: merge input count overflows".to_string())?;
    }
    // ---- preparing payment inputs and arithmetic ----
    if prep.input_count != prep.inputs.len() || prep.inputs_atoms.len() != prep.input_count || prep.inputs.iter().map(|x| x.amount_atoms).collect::<Vec<_>>() != prep.inputs_atoms {
        return Err("plan: prep input count/atoms are inconsistent".to_string());
    }
    let prep_total = sum_u64(prep.inputs_atoms.iter().copied()).ok_or_else(|| "plan: prep input total overflows".to_string())?;
    if prep_total != prep.input_total_atoms {
        return Err(format!("plan: prep.input_total_atoms ({}) does not equal the sum of its inputs ({prep_total})", prep.input_total_atoms));
    }
    if prep.required {
        if prep.input_count == 0 || prep.input_count as u64 > MAX_PREP_INPUTS_U64 {
            return Err(format!("plan: prep.input_count {} is outside 1..={MAX_PREP_INPUTS_U64}", prep.input_count));
        }
        if b.merges.is_empty() && prep.inputs.iter().any(|x| x.commitment.is_none()) {
            return Err("plan: a preparing payment without merges must spend identified notes (commitments present)".to_string());
        }
        if prep.payment_fee_atoms == 0 {
            return Err("plan: a preparing payment must carry a nonzero fee (send fee + chain fee floor)".to_string());
        }
        check_floor(plan.fee_floor_base_atoms, plan.fee_floor_per_item_atoms, plan.fee_floor_reported, prep.input_count, "plan.prep", prep.fee_floor_atoms)?;
        let fee = plan.send_fee_atoms.checked_add(prep.fee_floor_atoms).ok_or_else(|| "plan: prep fee overflows".to_string())?;
        if prep.payment_fee_atoms != fee {
            return Err(format!("plan: prep.payment_fee_atoms ({}) does not equal send fee + fee floor ({fee})", prep.payment_fee_atoms));
        }
        let parts = prep.to_self_atoms.checked_add(prep.payment_fee_atoms).and_then(|x| x.checked_add(prep.change_atoms)).ok_or_else(|| "plan: prep arithmetic overflows".to_string())?;
        if prep.input_total_atoms != parts {
            return Err(format!("plan: prep change arithmetic mismatch (inputs {} != to_self {} + fee {} + change {})", prep.input_total_atoms, prep.to_self_atoms, prep.payment_fee_atoms, prep.change_atoms));
        }
    } else {
        // Exact prepared note: no new payment, no change, no merges.
        if b.source != "exact_note" {
            return Err(format!("plan: bonds[0].source {:?} is not accepted for a plan without a preparing payment", b.source));
        }
        if prep.payment_fee_atoms != 0 || prep.fee_floor_atoms != 0 || prep.in_flight_fee_atoms != 0 || prep.change_atoms != 0 {
            return Err("plan: a plan without a preparing payment must carry zero prep fee/floor/change".to_string());
        }
        if !b.merges.is_empty() {
            return Err("plan: merges are not accepted without a preparing payment".to_string());
        }
        if prep.input_count != 1 || prep.inputs.len() != 1 || prep.inputs_atoms != vec![need] || prep.input_total_atoms != need {
            return Err("plan: the exact-note preparation must list the one exact note of 100 Z0 + fee".to_string());
        }
        if prep.inputs[0].commitment.is_none() {
            return Err("plan: the exact note must be an identified wallet note (commitment present)".to_string());
        }
        if !plan.exact_note_available {
            return Err("plan: exact_note_available is false for a plan without a preparing payment".to_string());
        }
    }
    // ---- fee totals ----
    let prep_part = if prep.required { prep.payment_fee_atoms } else { 0 };
    if b.prep_fee_atoms != prep_part || plan.prep_fee_total_atoms != prep_part {
        return Err(format!("plan: preparation fee total mismatch ({}, expected {prep_part})", plan.prep_fee_total_atoms));
    }
    if b.merge_fee_atoms != merge_fee_sum || plan.merge_fee_total_atoms != merge_fee_sum {
        return Err(format!("plan: merge fee total mismatch ({}, expected {merge_fee_sum})", plan.merge_fee_total_atoms));
    }
    let bond_total = exp.bond_fee_atoms.checked_add(prep_part).and_then(|x| x.checked_add(merge_fee_sum)).ok_or_else(|| "plan: total fee overflows".to_string())?;
    if b.total_fee_atoms != bond_total || plan.total_fee_atoms != bond_total {
        return Err(format!("plan: total fee mismatch (plan {}, sum of bond + preparation + merge fees {bond_total})", plan.total_fee_atoms));
    }
    // ---- remaining notes ----
    let mut prev = 0u64;
    for (i, &n) in plan.notes_after_atoms.iter().enumerate() {
        if n == 0 || (i > 0 && n < prev) {
            return Err("plan: notes_after_atoms must be positive ascending amounts".to_string());
        }
        prev = n;
    }
    let notes_sum = sum_u64(plan.notes_after_atoms.iter().copied()).ok_or_else(|| "plan: notes_after_atoms sum overflows".to_string())?;
    match plan.remaining_after_atoms {
        Some(r) if r == notes_sum => {}
        Some(r) => return Err(format!("plan: remaining_after_atoms ({r}) does not equal the sum of notes_after_atoms ({notes_sum})")),
        None => return Err("plan: remaining_after_atoms is missing".to_string()),
    }
    if plan.notes_after_atoms.len() > 4096 {
        return Err("plan: too many notes_after_atoms".to_string());
    }
    // ---- fee caps (owner-approved limit + hard policy cap) ----
    if exp.max_fee_atoms > exp.hard_cap_atoms {
        return Err(format!("fee limit {} atoms exceeds the hard {} Z0 policy cap ({} atoms)", exp.max_fee_atoms, exp.hard_cap_atoms / ATOMS_PER_Z0, exp.hard_cap_atoms));
    }
    if plan.total_fee_atoms > exp.max_fee_atoms {
        return Err(format!(
            "the plan's total fee is {} atoms ({} Z0), above the approved fee limit of {} atoms ({} Z0); raise the fee limit with fresh authentication (/api/autostake/fee) and prepare again",
            plan.total_fee_atoms,
            crate::autobond::fmt_z0_atoms(plan.total_fee_atoms as u128),
            exp.max_fee_atoms,
            crate::autobond::fmt_z0_atoms(exp.max_fee_atoms as u128)
        ));
    }
    if plan.total_fee_atoms > exp.hard_cap_atoms {
        return Err(format!("the plan's total fee {} atoms exceeds the hard {} Z0 policy cap", plan.total_fee_atoms, exp.hard_cap_atoms / ATOMS_PER_Z0));
    }
    if plan.max_fee_atoms != Some(exp.max_fee_atoms) {
        return Err(format!("plan: max_fee_atoms {:?} does not equal the approved fee limit {}", plan.max_fee_atoms, exp.max_fee_atoms));
    }
    if !plan.fee_cap_ok {
        return Err("plan: fee_cap_ok is false".to_string());
    }
    if !plan.executable {
        let why = plan.error.clone().unwrap_or_else(|| "the stake plan is not executable".to_string());
        return Err(format!("the stake plan is not executable: {why}"));
    }
    if let Some(e) = &plan.error {
        if !e.is_empty() {
            return Err(format!("plan: executable plan carries an error: {e}"));
        }
    }
    if !hexish(&plan.plan_digest, 64, 64) {
        return Err("plan: plan_digest must be 64 hex characters".to_string());
    }
    if !plan.prepared && !prep.required && b.source != "exact_note" {
        return Err("plan: prepared flag inconsistent with prep.required/source".to_string());
    }
    let inputs_hash = prep_inputs_hash(&prep.inputs);
    let terms = ApprovalTerms {
        chain: plan.chain.clone(),
        bond_fee_atoms: exp.bond_fee_atoms as u128,
        send_fee_atoms: exp.send_fee_atoms as u128,
        prep_required: prep.required,
        prep_input_count: prep.input_count,
        prep_input_atoms: prep.inputs_atoms.iter().map(|&x| x as u128).collect(),
        prep_inputs_hash: inputs_hash,
        prep_to_self_atoms: prep.to_self_atoms as u128,
        prep_fee_floor_atoms: prep.fee_floor_atoms as u128,
        prep_payment_fee_atoms: prep.payment_fee_atoms as u128,
        prep_change_atoms: prep.change_atoms as u128,
        merge_count: b.merges.len(),
        merge_input_count: merge_inputs as usize,
        merge_fee_atoms: merge_fee_sum as u128,
        merge_fee_floor_atoms: merge_floor_sum as u128,
        merge_input_total_atoms: merge_atoms as u128,
        total_fee_atoms: plan.total_fee_atoms as u128,
        notes_after_atoms: plan.notes_after_atoms.iter().map(|&x| x as u128).collect(),
        remaining_after_atoms: notes_sum as u128,
        plan_digest: plan.plan_digest.clone(),
        fee_limit_atoms: exp.max_fee_atoms as u128,
        tip_height: plan.tip_height,
        reference_height: plan.reference_height,
    };
    // Self-check: the terms must satisfy the engine's own arithmetic invariants.
    let mut probe = crate::autobond::BondInputs::default();
    probe.fee_atoms = terms.total_fee_atoms;
    probe.max_fee_atoms = exp.max_fee_atoms as u128;
    probe.prepared_note = !terms.prep_required;
    probe.preparation_permitted = terms.prep_required;
    probe.approval = Some(terms.clone());
    if !terms.wellformed(&probe) {
        return Err("plan: approval terms are inconsistent".to_string());
    }
    let _ = &plan.error;
    Ok(ValidatedPlan { plan: plan.clone(), terms })
}

/// Human-readable fee disclosure for an approval preview. Always mentions the total fee and the
/// owner-approved fee limit; when a preparing payment is involved it lists the preparing
/// payment inputs, the to-self amount, the payment fee (send fee + chain floor), change, merge
/// fees and the total. Empty string only for a zero-fee exact-note plan whose remainder stays
/// above 10 Z0 (no disclosure required).
pub fn approval_disclosure(plan: &StakePlan, fee_limit_atoms: u64) -> String {
    let z = |a: u64| crate::autobond::fmt_z0_atoms(a as u128);
    let b = &plan.bonds[0];
    let prep = &b.prep;
    let total = plan.total_fee_atoms;
    let rem = plan.remaining_after_atoms.unwrap_or(0);
    let rem_low = total > 0 && rem < (10 * ATOMS_PER_Z0);
    if total == 0 && !prep.required && !rem_low {
        return String::new();
    }
    let mut s = String::new();
    if prep.required {
        s.push_str(&format!(
            "This approval includes a same-wallet preparing payment: {} input note(s) totalling {} Z0 are spent to send {} Z0 to this same wallet, paying a preparation fee of {} Z0 (send fee {} + chain fee floor {}) with {} Z0 change. ",
            prep.input_count,
            z(prep.input_total_atoms),
            z(prep.to_self_atoms),
            z(prep.payment_fee_atoms),
            z(prep.send_fee_atoms),
            z(prep.fee_floor_atoms),
            z(prep.change_atoms)
        ));
        if !b.merges.is_empty() {
            s.push_str(&format!(
                "{} consolidation merge payment(s) first ({} input note(s), merge fees {} Z0). ",
                b.merges.len(),
                prep_inputs_count(&b.merges),
                z(b.merge_fee_atoms)
            ));
        }
    }
    s.push_str(&format!(
        "The total fee of this 100 Z0 bond is {} Z0 (bond fee {} Z0 + preparation fee {} Z0 + merge fees {} Z0), within the approved fee limit of {} Z0; about {} Z0 remains after the bond.",
        z(total),
        z(b.fee_atoms),
        z(if prep.required { prep.payment_fee_atoms } else { 0 }),
        z(b.merge_fee_atoms),
        z(fee_limit_atoms),
        z(rem)
    ));
    if rem_low {
        s.push_str(" The remainder after the fee is below the 10 Z0 minimum; confirm the fee and the reduced remainder to approve this bond.");
    }
    s
}

fn prep_inputs_count(merges: &[PlanMerge]) -> usize {
    merges.iter().map(|m| m.input_count).sum()
}

// ---------------------------------------------------------------------------------------------
// Result JSON (schema z0-wallet-stake-result, version 1)
// ---------------------------------------------------------------------------------------------

/// One preparing or merge payment record of the result JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultPayment {
    pub id: String,
    pub kind: String,
    pub amount_atoms: u64,
    pub fee_atoms: u64,
    pub change_atoms: u64,
    pub reference_height: u64,
    pub valid_until_height: u64,
    pub unconfirmed: bool,
    pub status: String,
}

/// One created bond record of the result JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultBond {
    pub index: u32,
    pub id: String,
    pub commitment: String,
    pub reference_height: u64,
    pub amount_atoms: u64,
    pub fee_atoms: u64,
    pub creation_epoch: u64,
    pub activation_epoch: u64,
    pub unlock_epoch: u64,
    pub unconfirmed: bool,
    pub status: String,
}

/// The parsed stake result document (`--result-json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StakeResult {
    pub version: u32,
    pub schema: String,
    pub ok: bool,
    pub error: Option<String>,
    pub phase: String,
    pub complete: bool,
    pub dry_run: bool,
    pub mode: String,
    pub submitted: bool,
    pub any_submitted: bool,
    pub plan_digest: Option<String>,
    pub prep_payments: Vec<ResultPayment>,
    pub merges: Vec<ResultPayment>,
    pub bonds: Vec<ResultBond>,
    pub total_fee_atoms: u64,
    pub fees_paid_atoms: u64,
    pub planned_total_fee_atoms: Option<u64>,
    pub remaining_after_atoms: Option<u64>,
    pub queue_left: Vec<u64>,
}

fn parse_payment(j: &J, what: &str) -> Result<ResultPayment, String> {
    req_obj(j, what)?;
    Ok(ResultPayment {
        id: req_str(j, "id", what)?,
        kind: req_str(j, "kind", what)?,
        amount_atoms: req_u64(j, "amount_atoms", what)?,
        fee_atoms: req_u64(j, "fee_atoms", what)?,
        change_atoms: req_u64(j, "change_atoms", what)?,
        reference_height: req_u64(j, "reference_height", what)?,
        valid_until_height: req_u64(j, "valid_until_height", what)?,
        unconfirmed: req_bool(j, "unconfirmed", what)?,
        status: req_str(j, "status", what)?,
    })
}

fn parse_bond_result(j: &J, what: &str) -> Result<ResultBond, String> {
    req_obj(j, what)?;
    let index = req_u64(j, "index", what)?;
    if index > u32::MAX as u64 {
        return Err(format!("{what}: index is out of range"));
    }
    Ok(ResultBond {
        index: index as u32,
        id: req_str(j, "id", what)?,
        commitment: req_str(j, "commitment", what)?,
        reference_height: req_u64(j, "reference_height", what)?,
        amount_atoms: req_u64(j, "amount_atoms", what)?,
        fee_atoms: req_u64(j, "fee_atoms", what)?,
        creation_epoch: req_u64(j, "creation_epoch", what)?,
        activation_epoch: req_u64(j, "activation_epoch", what)?,
        unlock_epoch: req_u64(j, "unlock_epoch", what)?,
        unconfirmed: req_bool(j, "unconfirmed", what)?,
        status: req_str(j, "status", what)?,
    })
}

fn parse_result_v(j: &J) -> Result<StakeResult, String> {
    let what = "result";
    req_obj(j, what)?;
    let version = req_u64(j, "version", what)?;
    if version != STAKE_JSON_VERSION as u64 {
        return Err(format!("result: unsupported version {version} (expected {STAKE_JSON_VERSION})"));
    }
    let schema = req_str(j, "schema", what)?;
    if schema != RESULT_SCHEMA {
        return Err(format!("result: unexpected schema {schema:?} (expected {RESULT_SCHEMA})"));
    }
    let payments = |k: &str| -> Result<Vec<ResultPayment>, String> {
        match j.get(k) {
            Some(J::Arr(a)) => a.iter().enumerate().map(|(i, x)| parse_payment(x, &format!("result.{k}[{i}]"))).collect(),
            _ => Err(format!("result: {k} is missing or not an array")),
        }
    };
    Ok(StakeResult {
        version: version as u32,
        schema,
        ok: req_bool(j, "ok", what)?,
        error: opt_str(j, "error", what)?,
        phase: req_str(j, "phase", what)?,
        complete: req_bool(j, "complete", what)?,
        dry_run: req_bool(j, "dry_run", what)?,
        mode: req_str(j, "mode", what)?,
        submitted: req_bool(j, "submitted", what)?,
        any_submitted: req_bool(j, "any_submitted", what)?,
        plan_digest: opt_str(j, "plan_digest", what)?,
        prep_payments: payments("prep_payments")?,
        merges: payments("merges")?,
        bonds: match j.get("bonds") {
            Some(J::Arr(a)) => a.iter().enumerate().map(|(i, x)| parse_bond_result(x, &format!("result.bonds[{i}]"))).collect::<Result<Vec<_>, _>>()?,
            _ => return Err("result: bonds is missing or not an array".to_string()),
        },
        total_fee_atoms: req_u64(j, "total_fee_atoms", what)?,
        fees_paid_atoms: req_u64(j, "fees_paid_atoms", what)?,
        planned_total_fee_atoms: opt_u64(j, "planned_total_fee_atoms", what)?,
        remaining_after_atoms: opt_u64(j, "remaining_after_atoms", what)?,
        queue_left: u64_arr(j, "queue_left", what)?,
    })
}

/// Parse a result JSON document strictly (version, schema, exact integers).
pub fn parse_result(raw: &str) -> Result<StakeResult, String> {
    let j = parse_json(raw).map_err(|e| format!("result json: {e}"))?;
    parse_result_v(&j)
}

/// The approved plan expectations a result must match.
#[derive(Clone, Debug)]
pub struct ResultExpectations<'a> {
    /// The approved CLI plan digest (`plan_digest` bound at prepare).
    pub plan_digest: &'a str,
    /// The approved total fee (also passed as `--max-fee-atoms` on the real run).
    pub approved_total_fee_atoms: u64,
    /// The owner-approved fee limit at commit time.
    pub fee_limit_atoms: u64,
}

/// Conservative classification of a stake result (stake.md section 3.2 Stage 4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutcomeClass {
    /// At least one bond creation was recorded (`bonds[]` non-empty): Pending (reconcile confirms).
    BondSubmitted { partial: bool },
    /// Preparing/merge payments were recorded but no bond: PrepPaid ("prep_paid_bond_missing").
    PrepPaid { partial: bool },
    /// Nothing was submitted and the CLI provably did nothing: Failed (no money moved).
    FailedNoMoney,
    /// Missing/unreadable/mismatched/ambiguous outcome: Unknown (never Failed).
    Unknown { reason: String },
}

/// Classify a parsed result against the approved plan. Rules:
///   * the result schema/version must be valid, the phase known, and `plan_digest` must be
///     present and equal the approved digest (otherwise Unknown, never Failed);
///   * `submitted` / `any_submitted` must be consistent with the recorded records, and every
///     bond must be a 100 Z0 bond with a nonzero fee within the approved cap;
///   * `complete:false` (write-through after a submission): bond -> BondSubmitted(partial),
///     payments only -> PrepPaid(partial), nothing -> Unknown;
///   * `ok && submitted && bonds>=1` -> BondSubmitted; `ok && !submitted`: payments -> PrepPaid,
///     none -> FailedNoMoney;
///   * `!ok`: bonds -> BondSubmitted(partial); payments -> PrepPaid(partial); both empty and
///     phase `error_before_submit` -> FailedNoMoney; anything else -> Unknown.
pub fn classify_result(res: &StakeResult, exp: &ResultExpectations<'_>) -> OutcomeClass {
    let unknown = |r: &str| OutcomeClass::Unknown { reason: r.to_string() };
    if res.version != STAKE_JSON_VERSION || res.schema != RESULT_SCHEMA {
        return unknown("result schema/version mismatch");
    }
    if res.dry_run || res.phase == "dry_run" {
        return unknown("a dry-run result cannot prove a real stake run");
    }
    match res.phase.as_str() {
        "in_progress" | "done" | "error_before_submit" | "partial" => {}
        _ => return unknown("result phase is not recognised"),
    }
    match res.plan_digest.as_deref() {
        Some(d) if d == exp.plan_digest => {}
        Some(_) => return unknown("result plan_digest does not match the approved plan (inputs or chain state changed)"),
        None => return unknown("result has no plan_digest"),
    }
    if res.phase == "in_progress" && res.complete {
        return unknown("result is marked in_progress but complete");
    }
    if res.phase == "done" && !res.complete {
        return unknown("result is marked done but not complete");
    }
    let any_records = !res.bonds.is_empty() || !res.prep_payments.is_empty() || !res.merges.is_empty();
    if res.submitted != !res.bonds.is_empty() {
        return unknown("result submitted flag is inconsistent with its bonds");
    }
    if res.any_submitted != any_records {
        return unknown("result any_submitted flag is inconsistent with its records");
    }
    for p in res.prep_payments.iter().chain(res.merges.iter()) {
        if !safe_id(&p.id) || p.fee_atoms == 0 || p.amount_atoms == 0 {
            return unknown("result carries a malformed payment record");
        }
        if p.unconfirmed != (p.status == "unconfirmed") || (p.status != "unconfirmed" && p.status != "accepted") {
            return unknown("result payment status is inconsistent");
        }
    }
    for p in &res.prep_payments {
        if p.kind != PREP_KIND {
            return unknown("result preparing payment has an unexpected kind");
        }
    }
    for m in &res.merges {
        if m.kind != MERGE_KIND {
            return unknown("result merge payment has an unexpected kind");
        }
    }
    for b in &res.bonds {
        if b.amount_atoms != BOND_ATOMS_U64 || !safe_id(&b.id) || !hexish(&b.commitment, 32, 128) {
            return unknown("result carries a malformed bond record (not a 100 Z0 bond)");
        }
        if b.unconfirmed != (b.status == "unconfirmed") || (b.status != "unconfirmed" && b.status != "accepted") {
            return unknown("result bond status is inconsistent");
        }
    }
    let fees_sum = res
        .bonds
        .iter()
        .map(|b| b.fee_atoms)
        .chain(res.prep_payments.iter().map(|p| p.fee_atoms))
        .chain(res.merges.iter().map(|m| m.fee_atoms))
        .try_fold(0u64, |s, x| s.checked_add(x));
    match fees_sum {
        Some(f) if f == res.fees_paid_atoms => {}
        _ => return unknown("result fees_paid_atoms is inconsistent with its records"),
    }
    if res.fees_paid_atoms > exp.approved_total_fee_atoms {
        return unknown("result reports fees above the approved fee cap");
    }
    if res.fees_paid_atoms > exp.fee_limit_atoms || res.total_fee_atoms > exp.fee_limit_atoms {
        return unknown("result reports a total fee above the approved fee limit");
    }
    if res.complete && res.ok && !res.submitted && res.phase != "done" {
        return unknown("result ok without a submission has an unexpected phase");
    }
    if !res.complete {
        // Write-through after a submission while the run continues (or a crash mid-run).
        if !res.bonds.is_empty() {
            return OutcomeClass::BondSubmitted { partial: true };
        }
        if !any_records {
            return unknown("incomplete result without any recorded submission");
        }
        return OutcomeClass::PrepPaid { partial: true };
    }
    if res.ok {
        if res.submitted && !res.bonds.is_empty() {
            OutcomeClass::BondSubmitted { partial: res.phase != "done" }
        } else if !any_records {
            OutcomeClass::FailedNoMoney
        } else {
            OutcomeClass::PrepPaid { partial: res.phase != "done" }
        }
    } else if !res.bonds.is_empty() {
        OutcomeClass::BondSubmitted { partial: true }
    } else if any_records {
        OutcomeClass::PrepPaid { partial: true }
    } else if res.phase == "error_before_submit" {
        OutcomeClass::FailedNoMoney
    } else {
        unknown("stake command failed with no recorded submission and an ambiguous phase")
    }
}

/// Creation deadline of a bond creation anchored at `reference_height`:
/// `reference_height + payment_window + 1` (the same bound the wallet uses for
/// `PendingSpend.valid_until_height`). `None` when the node reported no payment window.
pub fn creation_deadline(reference_height: u64, payment_window: u64) -> Option<u64> {
    if payment_window == 0 {
        return None;
    }
    reference_height.checked_add(payment_window).and_then(|x| x.checked_add(1))
}

/// Whether a creation deadline is strictly past the node tip height (the creation can no
/// longer be included in a block).
pub fn deadline_passed(deadline: u64, tip_height: Option<u64>) -> bool {
    matches!(tip_height, Some(t) if t > deadline)
}

/// Build the durable outcome record from a parsed result. `payment_window` is the node's
/// reported payment window (0 when unknown: no creation deadline is recorded then).
pub fn outcome_record(res: &StakeResult, payment_window: u64, now: u64, source: &str) -> crate::autobond::OutcomeRecord {
    use crate::autobond::{OutcomeRecord, RecordedBond, RecordedPayment};
    let prep_payments: Vec<RecordedPayment> = res
        .prep_payments
        .iter()
        .map(|p| RecordedPayment { id: p.id.clone(), kind: p.kind.clone(), amount_atoms: p.amount_atoms as u128, fee_atoms: p.fee_atoms as u128, change_atoms: p.change_atoms as u128, reference_height: p.reference_height, valid_until_height: p.valid_until_height, unconfirmed: p.unconfirmed })
        .collect();
    let merges: Vec<RecordedPayment> = res
        .merges
        .iter()
        .map(|p| RecordedPayment { id: p.id.clone(), kind: p.kind.clone(), amount_atoms: p.amount_atoms as u128, fee_atoms: p.fee_atoms as u128, change_atoms: p.change_atoms as u128, reference_height: p.reference_height, valid_until_height: p.valid_until_height, unconfirmed: p.unconfirmed })
        .collect();
    let bonds: Vec<RecordedBond> = res
        .bonds
        .iter()
        .map(|b| RecordedBond { index: Some(b.index as u64), id: b.id.clone(), commitment: b.commitment.clone(), reference_height: b.reference_height, amount_atoms: b.amount_atoms as u128, fee_atoms: b.fee_atoms as u128, unconfirmed: b.unconfirmed })
        .collect();
    let bond_deadline_height = res.bonds.iter().find(|b| b.unconfirmed).and_then(|b| creation_deadline(b.reference_height, payment_window));
    OutcomeRecord {
        ok: res.ok,
        phase: res.phase.clone(),
        submitted: res.submitted,
        complete: res.complete,
        error: res.error.clone().map(|e| e.chars().take(240).collect()),
        plan_digest: res.plan_digest.clone(),
        fees_paid_atoms: res.fees_paid_atoms as u128,
        bonds,
        prep_payments,
        merges,
        bond_deadline_height,
        prep_final: false,
        prep_final_height: None,
        prep_checked_at: 0,
        recorded_at: now,
        source: source.to_string(),
        conflict: None,
    }
}

// ---------------------------------------------------------------------------------------------
// Public node RPC `gettxstatus {id}` (preparing/merge payment finality)
// ---------------------------------------------------------------------------------------------

/// Parsed `gettxstatus` answer for a payment id.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TxStatus {
    pub found: bool,
    pub in_mempool: bool,
    pub height: Option<u64>,
    pub final_: bool,
    pub kind: String,
}

/// Parse the `result` object of `gettxstatus {id}` (unknown layout -> None, fail closed).
pub fn parse_tx_status(j: &J) -> Option<TxStatus> {
    if !matches!(j, J::Obj(_)) {
        return None;
    }
    let found = j.get("found").and_then(J::as_bool)?;
    let kind = j.get("kind").and_then(J::as_str).unwrap_or("").to_string();
    let height = j.get("height").and_then(J::as_u64);
    let in_mempool = j.get("in_mempool").and_then(J::as_bool).unwrap_or(false);
    let final_ = j.get("final").and_then(J::as_bool).unwrap_or(false);
    Some(TxStatus { found, in_mempool, height, final_, kind })
}

/// Finality of the recorded preparing/merge payments: `(all_final, height)`. A payment is final
/// only when the node says `found && final` (a mempool-only or unfound id is not final). The
/// height is the highest mined height among them. `statuses` empty -> (false, None).
pub fn prep_finality(statuses: &[TxStatus]) -> (bool, Option<u64>) {
    if statuses.is_empty() {
        return (false, None);
    }
    let all_final = statuses.iter().all(|s| s.found && s.final_);
    let height = statuses.iter().filter_map(|s| s.height).max();
    (all_final, height)
}

/// A payment id acceptable for `gettxstatus`: bounded hex/alphanumeric token (no JSON/URL
/// injection into the node RPC body).
pub fn valid_payment_id(id: &str) -> bool {
    safe_id(id) && id.len() >= 8 && id.len() <= 128
}

/// Validated lookups for a result/digest token: 64 hex characters.
pub fn valid_plan_digest(d: &str) -> bool {
    hexish(d, 64, 64)
}

/// The plan digest recorded in a result file, if the file parses to a result carrying one.
pub fn result_plan_digest(raw: &str) -> Option<String> {
    parse_result(raw).ok().and_then(|r| r.plan_digest)
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    /// A valid exact-note dry-run plan (no preparing payment, zero fees).
    pub(crate) fn exact_plan_json() -> String {
        r#"{
          "version":1,"schema":"z0-wallet-stake-plan","mode":"amount","dry_run":true,
          "chain":"z0-main","wallet_network":"z0-main","open_bonds":true,"term_epochs":0,"max_bonds":1,
          "node_height":12345,"tip_height":12345,"reference_height":12345,
          "fee_floor":{"base_atoms":100000,"per_item_atoms":100000,"reported":true},
          "bond_fee_atoms":0,"fee_per_bond_atoms":0,"send_fee_atoms":0,
          "max_fee_atoms":0,"fee_cap_ok":true,"queue_before":[],"queue":[10000000000],
          "bonds":[{"position":0,"denomination_atoms":10000000000,"fee_atoms":0,"need_atoms":10000000000,
            "prep":{"required":false,"in_flight":false,"to_self_atoms":10000000000,"send_fee_atoms":0,"fee_floor_atoms":0,"payment_fee_atoms":0,"in_flight_fee_atoms":0,
              "inputs":[{"commitment":"aa11","amount_atoms":10000000000,"height":100}],"inputs_atoms":[10000000000],"input_count":1,"input_total_atoms":10000000000,"change_atoms":0},
            "merges":[],"prep_fee_atoms":0,"merge_fee_atoms":0,"total_fee_atoms":0,"source":"exact_note",
            "exact_note":{"commitment":"aa11","amount_atoms":10000000000,"height":100}}],
          "merges":[],"denomination_atoms":10000000000,"need_atoms":10000000000,
          "prep":{"required":false,"in_flight":false,"to_self_atoms":10000000000,"send_fee_atoms":0,"fee_floor_atoms":0,"payment_fee_atoms":0,"in_flight_fee_atoms":0,
            "inputs":[{"commitment":"aa11","amount_atoms":10000000000,"height":100}],"inputs_atoms":[10000000000],"input_count":1,"input_total_atoms":10000000000,"change_atoms":0},
          "prep_required":false,"exact_note_available":true,"prepared":true,
          "total_fee_atoms":0,"prep_fee_total_atoms":0,"merge_fee_total_atoms":0,"spendable_now_atoms":15000000000,
          "remaining_after_atoms":5000000000,"notes_after_atoms":[5000000000],
          "executable":true,"error":null,"plan_digest":"DIGEST"
        }"#
            .replace("DIGEST", DIGEST)
    }

    pub(crate) fn prep_plan_json() -> String {
        // 150 Z0 single note -> preparing payment 1 input, floor 400000, to_self 100 Z0, change
        // 49.996 Z0, total fee 400000 atoms, remaining 49.996 Z0.
        r#"{
          "version":1,"schema":"z0-wallet-stake-plan","mode":"amount","dry_run":true,
          "chain":"z0-main","wallet_network":"z0-main","open_bonds":true,"term_epochs":0,"max_bonds":1,
          "node_height":12345,"tip_height":12345,"reference_height":12345,
          "fee_floor":{"base_atoms":100000,"per_item_atoms":100000,"reported":true},
          "bond_fee_atoms":0,"fee_per_bond_atoms":0,"send_fee_atoms":0,
          "max_fee_atoms":1000000,"fee_cap_ok":true,"queue_before":[],"queue":[10000000000],
          "bonds":[{"position":0,"denomination_atoms":10000000000,"fee_atoms":0,"need_atoms":10000000000,
            "prep":{"required":true,"in_flight":false,"to_self_atoms":10000000000,"send_fee_atoms":0,"fee_floor_atoms":400000,"payment_fee_atoms":400000,"in_flight_fee_atoms":0,
              "inputs":[{"commitment":"bb22","amount_atoms":15000000000,"height":90}],"inputs_atoms":[15000000000],"input_count":1,"input_total_atoms":15000000000,"change_atoms":4999600000},
            "merges":[],"prep_fee_atoms":400000,"merge_fee_atoms":0,"total_fee_atoms":400000,"source":"prepared",
            "exact_note":null}],
          "merges":[],"denomination_atoms":10000000000,"need_atoms":10000000000,
          "prep":{"required":true,"in_flight":false,"to_self_atoms":10000000000,"send_fee_atoms":0,"fee_floor_atoms":400000,"payment_fee_atoms":400000,"in_flight_fee_atoms":0,
            "inputs":[{"commitment":"bb22","amount_atoms":15000000000,"height":90}],"inputs_atoms":[15000000000],"input_count":1,"input_total_atoms":15000000000,"change_atoms":4999600000},
          "prep_required":true,"exact_note_available":false,"prepared":false,
          "total_fee_atoms":400000,"prep_fee_total_atoms":400000,"merge_fee_total_atoms":0,"spendable_now_atoms":15000000000,
          "remaining_after_atoms":4999600000,"notes_after_atoms":[4999600000],
          "executable":true,"error":null,"plan_digest":"DIGEST"
        }"#
            .replace("DIGEST", DIGEST)
    }

    pub(crate) fn merge_plan_json() -> String {
        // 6 x 25 Z0 -> 1 merge (4 inputs, floor 100000 + 100000*(4+2) = 700000, amount
        // 99.993 Z0) then a prep with 3 inputs (merge output 99.993 Z0 + 25 + 25 = 149.993 Z0,
        // floor 100000 + 100000*(3+2) = 600000) to_self 100 Z0, change 49.987 Z0.
        // Total fee = 600000 + 700000 = 1.3 Z0.
        r#"{
          "version":1,"schema":"z0-wallet-stake-plan","mode":"amount","dry_run":true,
          "chain":"z0-main","wallet_network":"z0-main","open_bonds":true,"term_epochs":0,"max_bonds":1,
          "node_height":100,"tip_height":100,"reference_height":100,
          "fee_floor":{"base_atoms":100000,"per_item_atoms":100000,"reported":true},
          "bond_fee_atoms":0,"fee_per_bond_atoms":0,"send_fee_atoms":0,
          "max_fee_atoms":2000000,"fee_cap_ok":true,"queue_before":[],"queue":[10000000000],
          "bonds":[{"position":0,"denomination_atoms":10000000000,"fee_atoms":0,"need_atoms":10000000000,
            "prep":{"required":true,"in_flight":false,"to_self_atoms":10000000000,"send_fee_atoms":0,"fee_floor_atoms":600000,"payment_fee_atoms":600000,"in_flight_fee_atoms":0,
              "inputs":[{"commitment":null,"amount_atoms":9999300000,"height":101},{"commitment":"c3","amount_atoms":2500000000,"height":50},{"commitment":"c4","amount_atoms":2500000000,"height":50}],
              "inputs_atoms":[9999300000,2500000000,2500000000],"input_count":3,"input_total_atoms":14999300000,"change_atoms":4998700000},
            "merges":[{"inputs":[{"commitment":"c1","amount_atoms":2500000000,"height":50},{"commitment":"c2","amount_atoms":2500000000,"height":50},{"commitment":"c5","amount_atoms":2500000000,"height":50},{"commitment":"c6","amount_atoms":2500000000,"height":50}],
              "inputs_atoms":[2500000000,2500000000,2500000000,2500000000],"input_count":4,"input_total_atoms":10000000000,"amount_atoms":9999300000,"fee_atoms":700000,"fee_floor_atoms":700000}],
            "prep_fee_atoms":600000,"merge_fee_atoms":700000,"total_fee_atoms":1300000,"source":"prepared","exact_note":null}],
          "merges":[{"inputs":[{"commitment":"c1","amount_atoms":2500000000,"height":50},{"commitment":"c2","amount_atoms":2500000000,"height":50},{"commitment":"c5","amount_atoms":2500000000,"height":50},{"commitment":"c6","amount_atoms":2500000000,"height":50}],
            "inputs_atoms":[2500000000,2500000000,2500000000,2500000000],"input_count":4,"input_total_atoms":10000000000,"amount_atoms":9999300000,"fee_atoms":700000,"fee_floor_atoms":700000}],
          "denomination_atoms":10000000000,"need_atoms":10000000000,
          "prep":{"required":true,"in_flight":false,"to_self_atoms":10000000000,"send_fee_atoms":0,"fee_floor_atoms":600000,"payment_fee_atoms":600000,"in_flight_fee_atoms":0,
            "inputs":[{"commitment":null,"amount_atoms":9999300000,"height":101},{"commitment":"c3","amount_atoms":2500000000,"height":50},{"commitment":"c4","amount_atoms":2500000000,"height":50}],
            "inputs_atoms":[9999300000,2500000000,2500000000],"input_count":3,"input_total_atoms":14999300000,"change_atoms":4998700000},
          "prep_required":true,"exact_note_available":false,"prepared":false,
          "total_fee_atoms":1300000,"prep_fee_total_atoms":600000,"merge_fee_total_atoms":700000,"spendable_now_atoms":15000000000,
          "remaining_after_atoms":4998700000,"notes_after_atoms":[4998700000],
          "executable":true,"error":null,"plan_digest":"DIGEST"
        }"#
            .replace("DIGEST", DIGEST)
    }

    fn exp<'a>(max_fee: u64) -> PlanExpectations<'a> {
        PlanExpectations { chain: "z0-main", bond_fee_atoms: 0, send_fee_atoms: 0, max_fee_atoms: max_fee, hard_cap_atoms: 1_000_000_000, dry_run: true, max_bonds: 1 }
    }

    #[test]
    fn plan_parser_accepts_exact_note_prep_and_merge_plans() {
        let p = parse_plan(&exact_plan_json()).unwrap();
        assert_eq!(p.bonds.len(), 1);
        assert!(!p.prep_required);
        let v = validate_plan(&p, &exp(0)).unwrap();
        assert!(!v.terms.prep_required);
        assert_eq!(v.terms.total_fee_atoms, 0);
        assert_eq!(v.terms.prep_input_atoms, vec![10_000_000_000u128]);
        assert_eq!(v.terms.remaining_after_atoms, 5_000_000_000);
        assert_eq!(approval_disclosure(&v.plan, 0), "", "zero-fee exact note needs no disclosure");

        let p = parse_plan(&prep_plan_json()).unwrap();
        let v = validate_plan(&p, &exp(1_000_000)).unwrap();
        assert!(v.terms.prep_required);
        assert_eq!(v.terms.prep_payment_fee_atoms, 400_000);
        assert_eq!(v.terms.prep_fee_floor_atoms, 400_000);
        assert_eq!(v.terms.prep_change_atoms, 4_999_600_000);
        assert_eq!(v.terms.total_fee_atoms, 400_000);
        assert_eq!(v.terms.prep_input_count, 1);
        assert!(v.terms.wellformed(&{
            let mut i = crate::autobond::BondInputs::default();
            i.fee_atoms = 400_000;
            i.prepared_note = false;
            i.preparation_permitted = true;
            i.approval = Some(v.terms.clone());
            i
        }));
        let d = approval_disclosure(&v.plan, 1_000_000);
        assert!(d.contains("same-wallet preparing payment") && d.contains("total fee") && d.contains("preparation fee"), "{d}");

        let p = parse_plan(&merge_plan_json()).unwrap();
        let v = validate_plan(&p, &exp(2_000_000)).unwrap();
        assert_eq!(v.terms.merge_count, 1);
        assert_eq!(v.terms.merge_input_count, 4);
        assert_eq!(v.terms.merge_fee_atoms, 700_000);
        assert_eq!(v.terms.merge_fee_floor_atoms, 700_000);
        assert_eq!(v.terms.merge_input_total_atoms, 10_000_000_000);
        assert_eq!(v.terms.total_fee_atoms, 1_300_000);
        assert_eq!(v.terms.prep_input_count, 3);
        assert_eq!(v.terms.prep_change_atoms, 4_998_700_000);
        let d = approval_disclosure(&v.plan, 2_000_000);
        assert!(d.contains("consolidation merge"), "{d}");
    }

    #[test]
    fn plan_parser_rejects_malformed_documents() {
        assert!(parse_plan("not json").unwrap_err().contains("plan json"));
        assert!(parse_plan("[]").unwrap_err().contains("object"));
        let base = prep_plan_json();
        let mut bad = base.replace("\"version\":1", "\"version\":2");
        assert!(parse_plan(&bad).unwrap_err().contains("version"));
        bad = base.replace("\"amount_atoms\":15000000000", "\"amount_atoms\":15000000000.5");
        assert!(parse_plan(&bad).unwrap_err().contains("amount_atoms"));
        bad = base.replace("\"input_count\":1,\"input_total_atoms\":15000000000", "\"input_count\":1,\"input_total_atoms\":\"15000000000\"");
        assert!(parse_plan(&bad).unwrap_err().contains("input_total_atoms"));
        bad = base.replace("\"plan_digest\":\"", "\"plan_digest\":");
        assert!(parse_plan(&bad).is_err());
    }

    fn validate_err(plan_json: &str, max_fee: u64) -> String {
        let p = parse_plan(plan_json).unwrap();
        validate_plan(&p, &exp(max_fee)).unwrap_err()
    }

    #[test]
    fn plan_validation_rejects_every_policy_violation() {
        let base = prep_plan_json();
        // schema
        assert!(validate_err(&base.replace("z0-wallet-stake-plan", "z0-other-plan"), 1_000_000).contains("schema"));
        // chain mismatch (plan chain vs wallet network, and vs expected chain)
        assert!(validate_err(&base.replace("\"chain\":\"z0-main\"", "\"chain\":\"z0-test\""), 1_000_000).contains("chain"));
        {
            let p = parse_plan(&base).unwrap();
            let e = PlanExpectations { chain: "z0-test", ..exp(1_000_000) };
            assert!(validate_plan(&p, &e).unwrap_err().contains("expected chain"));
        }
        // mode / dry_run
        assert!(validate_err(&base.replace("\"mode\":\"amount\"", "\"mode\":\"resume\""), 1_000_000).contains("mode"));
        assert!(validate_err(&base.replace("\"dry_run\":true", "\"dry_run\":false"), 1_000_000).contains("dry_run"));
        // bonds count != 1
        {
            let mut p = parse_plan(&base).unwrap();
            p.bonds.clear();
            assert!(validate_plan(&p, &exp(1_000_000)).unwrap_err().contains("exactly one bond"));
        }
        // denomination / need
        assert!(validate_err(&base.replace("\"denomination_atoms\":10000000000", "\"denomination_atoms\":5000000000"), 1_000_000).contains("100 Z0"));
        assert!(validate_err(&base.replace("\"need_atoms\":10000000000", "\"need_atoms\":9999999999"), 1_000_000).contains("100 Z0"));
        // bond fee / send fee
        assert!(validate_err(&base.replace("\"fee_per_bond_atoms\":0", "\"fee_per_bond_atoms\":1000"), 1_000_000).contains("bond fee"));
        assert!(validate_err(&base.replace("\"bond_fee_atoms\":0,\"fee_per_bond_atoms\":0,\"send_fee_atoms\":0,", "\"bond_fee_atoms\":0,\"fee_per_bond_atoms\":0,\"send_fee_atoms\":1000,"), 1_000_000).contains("send fee"));
        // prep.to_self != need
        assert!(validate_err(&base.replace("\"to_self_atoms\":10000000000", "\"to_self_atoms\":9999999999"), 1_000_000).contains("to_self_atoms"));
        // input arithmetic: input_total sum mismatch, change mismatch, floor mismatch, payment fee mismatch
        assert!(validate_err(&base.replace("\"input_total_atoms\":15000000000,\"change_atoms\":4999600000", "\"input_total_atoms\":14999999999,\"change_atoms\":4999600000"), 1_000_000).contains("input_total"));
        assert!(validate_err(&base.replace("\"change_atoms\":4999600000", "\"change_atoms\":4995000000"), 1_000_000).contains("change arithmetic"));
        assert!(validate_err(&base.replace("\"fee_floor_atoms\":400000", "\"fee_floor_atoms\":500000"), 1_000_000).contains("fee floor"));
        assert!(validate_err(&base.replace("\"payment_fee_atoms\":400000", "\"payment_fee_atoms\":300000"), 1_000_000).contains("payment_fee_atoms"));
        // empty prep inputs
        assert!(validate_err(&base.replace("\"inputs\":[{\"commitment\":\"bb22\",\"amount_atoms\":15000000000,\"height\":90}],\"inputs_atoms\":[15000000000],\"input_count\":1,\"input_total_atoms\":15000000000,\"change_atoms\":4999600000", "\"inputs\":[],\"inputs_atoms\":[],\"input_count\":0,\"input_total_atoms\":0,\"change_atoms\":0"), 1_000_000).contains("input_count"));
        // total fee mismatch
        assert!(validate_err(&base.replace("\"total_fee_atoms\":400000,\"prep_fee_total_atoms\"", "\"total_fee_atoms\":400001,\"prep_fee_total_atoms\""), 1_000_000).contains("total fee"));
        assert!(validate_err(&base.replace("\"prep_fee_total_atoms\":400000", "\"prep_fee_total_atoms\":0"), 1_000_000).contains("preparation fee total"));
        // notes / remaining mismatch
        assert!(validate_err(&base.replace("\"remaining_after_atoms\":4999600000", "\"remaining_after_atoms\":4995000000"), 1_000_000).contains("remaining_after_atoms"));
        assert!(validate_err(&base.replace("\"notes_after_atoms\":[4999600000]", "\"notes_after_atoms\":[4999600000,100]"), 1_000_000).contains("notes_after_atoms"));
        // queue rules: mode amount with a non-empty queue before the run
        assert!(validate_err(&base.replace("\"queue_before\":[]", "\"queue_before\":[10000000000]"), 1_000_000).contains("queue"));
        // not executable / error present
        assert!(validate_err(&base.replace("\"executable\":true,\"error\":null", "\"executable\":false,\"error\":\"insufficient funds\""), 1_000_000).contains("not executable"));
        assert!(validate_err(&base.replace("\"executable\":true,\"error\":null", "\"executable\":true,\"error\":\"something\""), 1_000_000).contains("error"));
        // fee cap: over the owner-approved limit, and over the hard cap
        let e = validate_err(&base, 399_999);
        assert!(e.contains("above the approved fee limit") && e.contains("400000"), "{e}");
        let hard = PlanExpectations { hard_cap_atoms: 100_000, ..exp(1_000_000) };
        let p = parse_plan(&base).unwrap();
        assert!(validate_plan(&p, &hard).unwrap_err().contains("exceeds the hard"));
        // in-flight preparation is not a fresh plan
        assert!(validate_err(&base.replace("\"required\":true,\"in_flight\":false", "\"required\":true,\"in_flight\":true"), 1_000_000).contains("in flight"));
        // exact-note plan over a nonzero fee cap: max_fee_atoms must equal the approved cap
        {
            let p = parse_plan(&exact_plan_json()).unwrap();
            assert!(validate_plan(&p, &exp(1000)).unwrap_err().contains("max_fee_atoms"));
        }
        // exact-note plan with a merge is refused
        let mut p = parse_plan(&exact_plan_json()).unwrap();
        let m = parse_plan(&merge_plan_json()).unwrap();
        let merge = m.merges[0].clone();
        p.bonds[0].merges = vec![merge.clone()];
        p.merges = vec![merge];
        assert!(validate_plan(&p, &exp(0)).unwrap_err().contains("merges"));
        // exact-note plan whose exact note has no commitment
        let mut p = parse_plan(&exact_plan_json()).unwrap();
        p.bonds[0].prep.inputs[0].commitment = None;
        p.prep.as_mut().unwrap().inputs[0].commitment = None;
        assert!(validate_plan(&p, &exp(0)).unwrap_err().contains("identified"));
        // prepared exact-note plan without the exact note available
        let mut p = parse_plan(&exact_plan_json()).unwrap();
        p.exact_note_available = false;
        assert!(validate_plan(&p, &exp(0)).unwrap_err().contains("exact_note_available"));
    }

    #[test]
    fn prep_plan_with_bad_merges_or_pledges_is_refused() {
        // merge count/atoms mismatch
        let base = merge_plan_json();
        let bad = base.replace("\"input_total_atoms\":10000000000,\"amount_atoms\":9999300000", "\"input_total_atoms\":10000000000,\"amount_atoms\":9999300001");
        assert!(validate_err(&bad, 2_000_000).contains("merge amount"));
        // merge fee mismatch against send fee + floor
        let bad = base.replace("\"fee_atoms\":700000,\"fee_floor_atoms\":700000", "\"fee_atoms\":700001,\"fee_floor_atoms\":700000");
        assert!(validate_err(&bad, 2_000_000).contains("fee_atoms"));
        // total fee above the cap
        assert!(validate_err(&base, 1_299_999).contains("above the approved fee limit"));
        // prep spending an unidentified note without merges
        let bad = prep_plan_json().replace("\"commitment\":\"bb22\"", "\"commitment\":null");
        assert!(validate_err(&bad, 1_000_000).contains("identified notes"));
    }

    // ---- result JSON fixtures / classification ----

    pub(crate) fn result_json(extra: &str) -> String {
        format!(
            r#"{{"version":1,"schema":"z0-wallet-stake-result","ok":true,"error":null,"phase":"done","complete":true,"dry_run":false,"mode":"amount","submitted":false,"any_submitted":false,"plan_digest":"{DIGEST}","prep":{{"payment_id":null,"txid":null,"payment_ids":[],"amount_atoms":0,"fee_atoms":0,"change_atoms":0,"reference_height":null,"valid_until_height":null,"confirmed_height":null,"status":"not_required","required":false,"planned_fee_atoms":0,"planned_change_atoms":0,"payments":[]}},"prep_payments":[],"merges":[],"bonds":[],"total_fee_atoms":0,"fees_paid_atoms":0,"planned_total_fee_atoms":0,"remaining_after_atoms":5000000000,"notes_after_atoms":[],"queue_left":[]{extra}}}"#
        )
    }

    fn rexp<'a>() -> ResultExpectations<'a> {
        ResultExpectations { plan_digest: DIGEST, approved_total_fee_atoms: 400_000, fee_limit_atoms: 1_000_000 }
    }

    pub(crate) fn bond_rec() -> &'static str {
        r#""bonds":[{"index":3,"id":"b0nd1d","creation_id":"b0nd1d","commitment":"abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789","reference_height":120,"amount_atoms":10000000000,"fee_atoms":0,"epoch":4,"creation_epoch":4,"activation_epoch":6,"unlock_epoch":10,"claim_amount_atoms":0,"node_fee_atoms":0,"unconfirmed":false,"status":"accepted"}]"#
    }

    pub(crate) fn prep_rec() -> &'static str {
        r#""prep_payments":[{"id":"prep0001aaaa","kind":"stake_preparation","amount_atoms":10000000000,"fee_atoms":400000,"change_atoms":4999600000,"reference_height":115,"valid_until_height":356,"unconfirmed":false,"status":"accepted"}]"#
    }

    pub(crate) fn done_bond_json() -> String {
        format!(
            r#"{{"version":1,"schema":"z0-wallet-stake-result","ok":true,"error":null,"phase":"done","complete":true,"dry_run":false,"mode":"amount","submitted":true,"any_submitted":true,"plan_digest":"{DIGEST}","prep":{{}},"prep_payments":[],"merges":[],"bonds":[{{"index":3,"id":"b0nd1d","creation_id":"b0nd1d","commitment":"abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789","reference_height":120,"amount_atoms":10000000000,"fee_atoms":0,"epoch":4,"creation_epoch":4,"activation_epoch":6,"unlock_epoch":10,"claim_amount_atoms":0,"node_fee_atoms":0,"unconfirmed":false,"status":"accepted"}}],"total_fee_atoms":0,"fees_paid_atoms":0,"planned_total_fee_atoms":0,"remaining_after_atoms":5000000000,"notes_after_atoms":[],"queue_left":[]}}"#
        )
    }

    #[test]
    fn result_classification_maps_every_outcome() {
        // ok && submitted && bonds >= 1 -> BondSubmitted (done)
        let done_bond = done_bond_json();
        let r = parse_result(&done_bond).unwrap();
        assert_eq!(classify_result(&r, &rexp()), OutcomeClass::BondSubmitted { partial: false });

        // ok && submitted with prep + bond (fees 400000)
        let with_prep = done_bond
            .replace(r#""prep_payments":[]"#, prep_rec())
            .replace(r#""fees_paid_atoms":0"#, r#""fees_paid_atoms":400000"#)
            .replace(r#""total_fee_atoms":0"#, r#""total_fee_atoms":400000"#);
        let r = parse_result(&with_prep).unwrap();
        assert_eq!(classify_result(&r, &rexp()), OutcomeClass::BondSubmitted { partial: false });
        let rec = outcome_record(&r, 240, 1000, "watcher");
        assert_eq!(rec.bonds.len(), 1);
        assert_eq!(rec.bonds[0].index, Some(3));
        assert_eq!(rec.prep_payments.len(), 1);
        assert_eq!(rec.prep_payments[0].id, "prep0001aaaa");
        assert_eq!(rec.fees_paid_atoms, 400_000);

        // ok && !submitted && no payments -> FailedNoMoney (queue reconciled away)
        let r = parse_result(&result_json("")).unwrap();
        assert_eq!(classify_result(&r, &rexp()), OutcomeClass::FailedNoMoney);

        // ok && !submitted && prep payments -> PrepPaid
        let prep_only = result_json(&format!(r#","any_submitted":true,"total_fee_atoms":400000,"fees_paid_atoms":400000,{}"#, prep_rec()));
        let r = parse_result(&prep_only).unwrap();
        assert_eq!(classify_result(&r, &rexp()), OutcomeClass::PrepPaid { partial: false });

        // !ok with prep payments (phase partial) -> PrepPaid (never Failed)
        let partial_prep = prep_only.replace(r#""ok":true"#, r#""ok":false"#).replace(r#""error":null"#, r#""error":"node stalled""#).replace(r#""phase":"done""#, r#""phase":"partial""#);
        let r = parse_result(&partial_prep).unwrap();
        assert_eq!(classify_result(&r, &rexp()), OutcomeClass::PrepPaid { partial: true });

        // !ok with a bond (partial / write-through) -> BondSubmitted (Pending), never Failed
        let partial_bond = done_bond.replace(r#""ok":true"#, r#""ok":false"#).replace(r#""phase":"done""#, r#""phase":"partial""#).replace(r#""error":null"#, r#""error":"later error""#);
        let r = parse_result(&partial_bond).unwrap();
        assert_eq!(classify_result(&r, &rexp()), OutcomeClass::BondSubmitted { partial: true });

        // complete:false write-through after the prep payment -> PrepPaid(partial)
        let wt_prep = prep_only.replace(r#""phase":"done","complete":true"#, r#""phase":"in_progress","complete":false"#).replace(r#""ok":true"#, r#""ok":false"#);
        let r = parse_result(&wt_prep).unwrap();
        assert_eq!(classify_result(&r, &rexp()), OutcomeClass::PrepPaid { partial: true });

        // !ok, both empty, phase error_before_submit -> FailedNoMoney
        let refused = result_json("").replace(r#""ok":true"#, r#""ok":false"#).replace(r#""error":null"#, r#""error":"fee cap exceeded""#).replace(r#""phase":"done""#, r#""phase":"error_before_submit""#);
        let r = parse_result(&refused).unwrap();
        assert_eq!(classify_result(&r, &rexp()), OutcomeClass::FailedNoMoney);

        // !ok, both empty, phase partial -> Unknown
        let ambiguous = refused.replace(r#""phase":"error_before_submit""#, r#""phase":"partial""#);
        let r = parse_result(&ambiguous).unwrap();
        assert!(matches!(classify_result(&r, &rexp()), OutcomeClass::Unknown { .. }));

        // dry-run result is never a real outcome
        let dry = result_json("").replace(r#""dry_run":false"#, r#""dry_run":true"#).replace(r#""phase":"done""#, r#""phase":"dry_run""#);
        let r = parse_result(&dry).unwrap();
        assert!(matches!(classify_result(&r, &rexp()), OutcomeClass::Unknown { .. }));
    }

    #[test]
    fn result_classification_refuses_mismatch_malformed_and_over_cap() {
        let done_bond = done_bond_json();
        // plan_digest mismatch -> Unknown (never Failed), even for an error_before_submit result
        let refused = result_json("").replace(r#""ok":true"#, r#""ok":false"#).replace(r#""error":null"#, r#""error":"refused""#).replace(r#""phase":"done""#, r#""phase":"error_before_submit""#);
        let mismatch = refused.replace(DIGEST, &"f".repeat(64));
        let r = parse_result(&mismatch).unwrap();
        assert!(matches!(classify_result(&r, &rexp()), OutcomeClass::Unknown { reason } if reason.contains("plan_digest")));
        let missing = refused.replace(&format!(r#""plan_digest":"{DIGEST}""#), r#""plan_digest":null"#);
        let r = parse_result(&missing).unwrap();
        assert!(matches!(classify_result(&r, &rexp()), OutcomeClass::Unknown { reason } if reason.contains("plan_digest")));
        // malformed: bond not 100 Z0
        let bad_bond = refused.clone().replace(r#""bonds":[]"#, r#""bonds":[{"index":0,"id":"b0nd1d","commitment":"abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789","reference_height":1,"amount_atoms":5000000000,"fee_atoms":0,"creation_epoch":1,"activation_epoch":1,"unlock_epoch":1,"unconfirmed":false,"status":"accepted"}]"#).replace(r#""submitted":false"#, r#""submitted":true"#).replace(r#""any_submitted":false"#, r#""any_submitted":true"#);
        let r = parse_result(&bad_bond).unwrap();
        assert!(matches!(classify_result(&r, &rexp()), OutcomeClass::Unknown { reason } if reason.contains("malformed bond")));
        // submitted flag inconsistent
        let incons = refused.clone().replace(r#""submitted":false"#, r#""submitted":true"#);
        let r = parse_result(&incons).unwrap();
        assert!(matches!(classify_result(&r, &rexp()), OutcomeClass::Unknown { .. }));
        // fees above the approved cap
        let over = refused.clone().replace(r#""fees_paid_atoms":0"#, r#""fees_paid_atoms":400001"#);
        let r = parse_result(&over).unwrap();
        assert!(matches!(classify_result(&r, &rexp()), OutcomeClass::Unknown { reason } if reason.contains("fee")));
        // fees_paid inconsistent with records
        let incons_fee = result_json(&format!(r#","any_submitted":true,"fees_paid_atoms":0,{}"#, prep_rec()));
        let r = parse_result(&incons_fee).unwrap();
        assert!(matches!(classify_result(&r, &rexp()), OutcomeClass::Unknown { reason } if reason.contains("fees_paid_atoms")));
        // parse errors on wrong version/schema/types
        assert!(parse_result(&result_json("").replace(r#""version":1"#, r#""version":2"#)).unwrap_err().contains("version"));
        assert!(parse_result(&result_json("").replace("z0-wallet-stake-result", "x")).unwrap_err().contains("schema"));
        assert!(parse_result(&result_json("").replace(r#""complete":true"#, r#""complete":"yes""#)).is_err());
        // the outcome record carries the creation deadline only for an unconfirmed bond
        let unconf = done_bond.replace(r#""unconfirmed":false"#, r#""unconfirmed":true"#).replace(r#""status":"accepted""#, r#""status":"unconfirmed""#);
        let r = parse_result(&unconf).unwrap();
        let rec = outcome_record(&r, 240, 5, "watcher");
        assert_eq!(rec.bond_deadline_height, Some(120 + 240 + 1));
        assert_eq!(outcome_record(&r, 0, 5, "watcher").bond_deadline_height, None);
        assert_eq!(outcome_record(&parse_result(&done_bond).unwrap(), 240, 5, "watcher").bond_deadline_height, None);
    }

    #[test]
    fn creation_deadline_and_prep_finality_helpers() {
        assert_eq!(creation_deadline(120, 240), Some(361));
        assert_eq!(creation_deadline(120, 0), None);
        assert!(!deadline_passed(361, Some(361)));
        assert!(deadline_passed(361, Some(362)));
        assert!(!deadline_passed(361, None));
        let st = |found, final_, h: Option<u64>| TxStatus { found, in_mempool: false, height: h, final_, kind: "payment".into() };
        assert_eq!(prep_finality(&[]), (false, None));
        assert_eq!(prep_finality(&[st(true, false, None)]), (false, None));
        assert_eq!(prep_finality(&[st(true, true, Some(50))]), (true, Some(50)));
        assert_eq!(prep_finality(&[st(true, true, Some(50)), st(true, true, Some(52))]), (true, Some(52)));
        assert_eq!(prep_finality(&[st(true, true, Some(50)), st(false, false, None)]), (false, Some(50)));
        // gettxstatus parse (fail closed on unknown shapes)
        let j = crate::autobond::parse_json(r#"{"found":true,"kind":"payment","height":50,"in_mempool":false,"final":true}"#).unwrap();
        let ts = parse_tx_status(&j).unwrap();
        assert!(ts.found && ts.final_ && ts.height == Some(50) && ts.kind == "payment");
        assert!(parse_tx_status(&crate::autobond::parse_json(r#"{"kind":"payment"}"#).unwrap()).is_none());
        assert!(parse_tx_status(&crate::autobond::parse_json("null").unwrap()).is_none());
        assert!(valid_payment_id("prep0001aaaa"));
        assert!(!valid_payment_id("short") && !valid_payment_id("{\"x\":1}") && !valid_payment_id("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
        assert!(valid_plan_digest(DIGEST) && !valid_plan_digest("abc"));
    }
}
