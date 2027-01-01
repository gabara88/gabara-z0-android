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
        }
    }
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
}

#[derive(Clone, Debug, PartialEq)]
pub struct BondPlan {
    pub bond_atoms: u128,
    pub fee_atoms: u128,
    pub prep: Option<SelfPayment>,
    pub remaining_after_atoms: u128,
    pub notes_after: Vec<u128>,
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
}

#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub id: u64,
    pub at: u64,
    /// "confirmed" | "failed" | "stopped".
    pub state: String,
    pub amount_atoms: u128,
    pub fee_atoms: u128,
    pub prep_atoms: u128,
    pub confirmed_height: Option<u64>,
    pub next_action: String,
    pub note: String,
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
enum J {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    fn u(v: u128) -> J {
        J::Num(v.to_string())
    }
    fn ou(v: Option<u128>) -> J {
        v.map(J::u).unwrap_or(J::Null)
    }
    fn u64(v: u64) -> J {
        J::Num(v.to_string())
    }
    fn ou64(v: Option<u64>) -> J {
        v.map(J::u64).unwrap_or(J::Null)
    }
    fn s(v: &str) -> J {
        J::Str(v.to_string())
    }
    fn os(v: &Option<String>) -> J {
        v.as_deref().map(J::s).unwrap_or(J::Null)
    }
    fn get(&self, key: &str) -> Option<&J> {
        if let J::Obj(v) = self {
            v.iter().rev().find(|(k, _)| k == key).map(|(_, x)| x)
        } else {
            None
        }
    }
    fn as_bool(&self) -> Option<bool> {
        if let J::Bool(b) = self {
            Some(*b)
        } else {
            None
        }
    }
    fn as_u128(&self) -> Option<u128> {
        if let J::Num(raw) = self {
            if !raw.is_empty() && raw.bytes().all(|c| c.is_ascii_digit()) {
                return raw.parse::<u128>().ok();
            }
        }
        None
    }
    fn as_u64(&self) -> Option<u64> {
        self.as_u128().and_then(|v| u64::try_from(v).ok())
    }
    fn as_str(&self) -> Option<&str> {
        if let J::Str(s) = self {
            Some(s.as_str())
        } else {
            None
        }
    }
    fn as_arr(&self) -> Option<&[J]> {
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
    fn dump(&self) -> String {
        let mut o = String::new();
        self.write(&mut o);
        o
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

fn parse_json(s: &str) -> Result<J, String> {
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

fn fnv1a128_hex(bytes: &[u8]) -> String {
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
    Some(SelfPayment { input_atoms, to_self_atoms: need, change_atoms: sum.checked_sub(need)? })
}

/// Committable plan for the given inputs (prep=None when no preparation is needed,
/// Some(..) when a same-wallet preparation payment is planned). Returns None when the inputs
/// cannot support a plan.
fn plan_for(ins: &BondInputs) -> Option<BondPlan> {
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
        })
    }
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
        let rem = need.and_then(|n| free.checked_sub(n));
        let fee_exceeds_limit = fee > max_fee;
        let remainder_below_ten =
            fee > 0 && rem.map_or(true, |r| r < MIN_REMAINDER_AFTER_NONZERO_FEE_ATOMS);
        e.fee_exceeds_limit = fee_exceeds_limit;
        e.remainder_below_ten = remainder_below_ten;
        e.disclosure_required = fee_exceeds_limit || remainder_below_ten;

        // Note / preparation analysis. The bond is ALWAYS exactly 100 Z0; a fee is never absorbed
        // by changing the denomination.
        e.prep_required = !ins.prepared_note;
        e.prep_self_payment_atoms = if e.prep_required { BOND_ATOMS.saturating_add(fee) } else { 0 };
        let prep_possible = if ins.prepared_note {
            true
        } else if ins.preparation_permitted {
            need.and_then(|n| prep_payment(&ins.notes_atoms, n)).is_some()
        } else {
            false
        };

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
                    | IntentState::Unknown => {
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
        let need = BOND_ATOMS.checked_add(plan.fee_atoms).ok_or_else(|| "fee overflow".to_string())?;
        let rem = refreshed
            .free_spendable_atoms
            .checked_sub(need)
            .ok_or_else(|| "insufficient funds for bond plus fee".to_string())?;
        if rem != plan.remaining_after_atoms {
            return Err("plan remainder mismatch".to_string());
        }
        if plan.remaining_after_atoms < MIN_REMAINDER_AFTER_NONZERO_FEE_ATOMS && plan.fee_atoms > 0 && !owner_confirmed_fee {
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
            let entry = HistoryEntry {
                id: intent_id,
                at: now,
                state: "stopped".to_string(),
                amount_atoms: 0,
                fee_atoms: fee,
                prep_atoms: if had_prep { to_self } else { 0 },
                confirmed_height: None,
                next_action: "None".to_string(),
                note: "Automatic staking stopped after the same-wallet preparation payment was confirmed; no bond was created.".to_string(),
            };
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

    /// Record on-chain confirmation. Only once per intent; idempotent afterwards. Clears the
    /// pending slot and appends exactly one Confirmed history entry (the only way a bond counts).
    pub fn mark_confirmed(&mut self, intent_id: u64, height: u64, now: u64) -> Result<(), String> {
        if let Some(h) = self.history.iter().find(|h| h.id == intent_id && is_confirmed_state(&h.state)) {
            // Already recorded once: a repeated confirmation is the same single bond.
            let _ = h;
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
                | IntentState::Unknown => {}
                other => {
                    return Err(format!("cannot confirm a bond from state {}", other.as_str()));
                }
            }
        }
        self.finalize_confirmed(intent_id, height, now);
        Ok(())
    }

    fn finalize_confirmed(&mut self, intent_id: u64, height: u64, now: u64) -> bool {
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
        let fee = p.plan.fee_atoms;
        let txid = p.broadcast_txid.clone();
        let note = format!(
            "Bond of {} Z0 confirmed at height {}{}.",
            fmt_z0_atoms(amount),
            height,
            if prep_atoms > 0 {
                format!(" (same-wallet preparation of {} Z0, fee {} Z0)", fmt_z0_atoms(prep_atoms), fmt_z0_atoms(fee))
            } else if fee > 0 {
                format!(" (fee {} Z0)", fmt_z0_atoms(fee))
            } else {
                String::new()
            }
        );
        let entry = HistoryEntry {
            id: intent_id,
            at: now,
            state: "confirmed".to_string(),
            amount_atoms: amount,
            fee_atoms: fee,
            prep_atoms,
            confirmed_height: Some(height),
            next_action: "Rescan and re-evaluate automatic staking".to_string(),
            note,
        };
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
    /// was never broadcast; from Broadcast / Pending / Unknown it refuses and keeps the intent.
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
        let fee = p.plan.fee_atoms;
        let prep_atoms = p.plan.prep.as_ref().map(|x| x.to_self_atoms).unwrap_or(0);
        let entry = HistoryEntry {
            id: intent_id,
            at: now,
            state: "failed".to_string(),
            amount_atoms: amount,
            fee_atoms: fee,
            prep_atoms,
            confirmed_height: None,
            next_action: "Review the failure and re-authenticate to propose a new bond".to_string(),
            note: format!("Bond not created: {}", reason_txt),
        };
        self.push_history(entry);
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
                            self.finalize_confirmed(intent_id, h, now);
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
        if let Some(p) = extra_confirmed {
            let amount = if p.plan.bond_atoms == 0 { BOND_ATOMS } else { p.plan.bond_atoms };
            if !history.iter().any(|h| h.id == p.id && is_confirmed_state(&h.state)) {
                history.push(HistoryEntry {
                    id: p.id,
                    at: p.confirmed_at.unwrap_or(0),
                    state: "confirmed".to_string(),
                    amount_atoms: amount,
                    fee_atoms: p.plan.fee_atoms,
                    prep_atoms: p.plan.prep.as_ref().map(|x| x.to_self_atoms).unwrap_or(0),
                    confirmed_height: p.confirmed_height,
                    next_action: "Rescan and re-evaluate automatic staking".to_string(),
                    note: "Restored confirmed bond from the pending record.".to_string(),
                });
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
                history.push(HistoryEntry {
                    id: r.intent_id,
                    at: 0,
                    state: "confirmed".to_string(),
                    amount_atoms: if r.amount_atoms == 0 { BOND_ATOMS } else { r.amount_atoms },
                    fee_atoms: 0,
                    prep_atoms: 0,
                    confirmed_height: r.height,
                    next_action: "Rescan and re-evaluate automatic staking".to_string(),
                    note: "Restored confirmed bond from the transaction archive.".to_string(),
                });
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
                ]),
                None => J::Null,
            },
        ),
        ("remaining_after_atoms".to_string(), J::u(pl.remaining_after_atoms)),
        (
            "notes_after".to_string(),
            J::Arr(pl.notes_after.iter().map(|&x| J::u(x)).collect()),
        ),
    ])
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
    BondPlan { bond_atoms, fee_atoms, prep, remaining_after_atoms, notes_after }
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
    })
}

fn parse_history_entry(j: &J) -> HistoryEntry {
    HistoryEntry {
        id: j.get("id").and_then(J::as_u64).unwrap_or(0),
        at: j.get("at").and_then(J::as_u64).unwrap_or(0),
        state: j.get("state").and_then(J::as_str).unwrap_or("").to_string(),
        amount_atoms: j.get("amount_atoms").and_then(J::as_u128).unwrap_or(0),
        fee_atoms: j.get("fee_atoms").and_then(J::as_u128).unwrap_or(0),
        prep_atoms: j.get("prep_atoms").and_then(J::as_u128).unwrap_or(0),
        confirmed_height: j.get("confirmed_height").and_then(J::as_u64),
        next_action: j.get("next_action").and_then(J::as_str).unwrap_or("").to_string(),
        note: j.get("note").and_then(J::as_str).unwrap_or("").to_string(),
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
}
