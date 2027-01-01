//! v3.2.0 wallet alert policy (pure std, no I/O, no external crates, no crate-internal imports).
//!
//! Private-by-default alert policy and pure detection/outbox state machine for the full owner
//! notification list (10 kinds / 10 category toggles, v3.2.0 "Complete Android notifications"):
//! incoming payments (deposits), mining rewards received, staking rewards received, matured
//! mining/staking rewards, automatic staking proposals, successful bond creation, failed staking
//! attempts, monitoring interruptions and monitoring recovery.
//!
//! * Screen-locked (public) notification text is generic: it NEVER contains amounts, addresses,
//!   txids, heights or any other identifier.
//! * Every system notification is posted redacted (`lockscreen_visible = false`, i.e. Android
//!   `VISIBILITY_SECRET`), even when composed while the screen is unlocked; detailed text is
//!   only composed for the unlocked/in-app view. Android attaches a generic public version
//!   (title + body from [`AlertKind::public_title`]/[`AlertKind::public_body`]) to every posted
//!   notification.
//! * Events are deduplicated by event id: a replayed event is reported as `duplicate = true`
//!   and never delivered or recorded again. Ledger-derived ids are opaque (`<kind>:<height>:<fnv1a64>`)
//!   so cumulative atom amounts never appear in ids returned by `/api/alerts/status`.
//! * When POST_NOTIFICATIONS permission is denied no system alert is delivered or counted
//!   (`system_alerts` unchanged) but the in-app history is still recorded.
//! * Lifecycle markers (`restart`, `replay_same_events`) create no alert and are never counted
//!   as alert events.
//!
//! This module is pure policy only: the persisted `run/alerts.json` schema (version 2), the
//! ledger-delta / autostake / monitor detectors, category toggles, the bounded outbox with
//! monotonic sequence ids, ack accounting and the tolerant JSON codecs live here so the file I/O
//! glue in `main.rs` stays thin (`alerts.md` sections 2, 4.1-4.4 and 5.2). Existing `AlertLog`,
//! `AlertContent`, `dispatch` and `event_from_str` remain unchanged and backwards compatible.

/// Notification channel used for every wallet system alert.
pub const CHANNEL_ID: &str = "z0-wallet-alerts";
pub const CHANNEL_NAME: &str = "Wallet alerts";

/// Atoms per Z0 (1 Z0 = 100,000,000 atoms, same unit as `autobond`/`viewwatch`).
pub const UNIT_ATOMS: u128 = 100_000_000;
/// `run/alerts.json` schema version written by [`OutboxState::to_json`].
pub const OUTBOX_VERSION: u64 = 2;
/// Bounded outbox retention (newest events kept, ascending `seq`).
pub const OUTBOX_MAX: usize = 256;
/// Bounded in-app history retention (newest events kept).
pub const HISTORY_MAX: usize = 200;
/// Bounded dedupe set retention (newest ids kept).
pub const SEEN_MAX: usize = 512;
/// An outage is notified for Yellow (non-red) monitor states only after this many seconds of
/// continuous non-Live samples. Red states notify immediately.
pub const MONITOR_GRACE_SECS: u64 = 600;
/// Default and maximum `limit` for `GET /api/alerts/outbox` (clamped by the route).
pub const OUTBOX_DEFAULT_LIMIT: usize = 16;
pub const OUTBOX_MAX_LIMIT: usize = 64;
/// `POST /api/alerts/ack` validation bounds.
pub const ACK_MAX_DELIVERED: usize = 128;
pub const ACK_MAX_SEQ: u64 = 1_000_000_000;
pub const ACK_MAX_DUPLICATES: u64 = 1000;
/// Fixed reason codes used in the monitor dedupe id (`monitor_failed:<episode>:<code>`).
pub const MONITOR_REASON_CODES: [&str; 12] = [
    "no_snapshot",
    "unreadable",
    "incoming_only",
    "full_view_required",
    "disconnected",
    "fork",
    "expired",
    "behind_node",
    "ahead_of_node",
    "tip_mismatch",
    "below_last_good",
    "disabled",
];
/// Owner-facing category groups (each group maps to one or more individual kind toggles).
pub const ALERT_CATEGORY_GROUPS: [&str; 8] = [
    "deposits",
    "mining_rewards",
    "staking_rewards",
    "matured_rewards",
    "auto_staking",
    "bonds",
    "failures",
    "monitoring",
];

/// The 10 owner alert kinds. The first 6 legacy variants keep their order, canonical strings,
/// public texts and Android notification-id indices (0..5) unchanged; the 4 new kinds are
/// appended (indices 6..9 → notification ids 23006..23009).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlertKind {
    /// 0 — Incoming payment / deposit.
    Deposit,
    /// 1 — Matured mining reward (legacy name `mining_mature`).
    MiningRewardMatured,
    /// 2 — Matured staking reward (legacy name `staking_mature`).
    StakingRewardMatured,
    /// 3 — Successful bond creation (automatic staking confirmed).
    BondConfirmed,
    /// 4 — Failed staking attempt.
    BondFailed,
    /// 5 — Monitoring interrupted (once per failure episode).
    MonitorFailed,
    /// 6 — Mining reward received (new, immature).
    MiningReward,
    /// 7 — Staking reward received.
    StakingReward,
    /// 8 — Automatic staking proposal queued / approval required.
    AutostakeProposal,
    /// 9 — Monitoring recovered (after a notified interruption).
    MonitorRecovered,
}

/// All 10 alert kinds in canonical (notification-id) order.
pub const ALL_KINDS: [AlertKind; 10] = [
    AlertKind::Deposit,
    AlertKind::MiningRewardMatured,
    AlertKind::StakingRewardMatured,
    AlertKind::BondConfirmed,
    AlertKind::BondFailed,
    AlertKind::MonitorFailed,
    AlertKind::MiningReward,
    AlertKind::StakingReward,
    AlertKind::AutostakeProposal,
    AlertKind::MonitorRecovered,
];

/// The 6 legacy kinds in their original order (kept for backwards-compatibility tests).
pub const LEGACY_KINDS: [AlertKind; 6] = [
    AlertKind::Deposit,
    AlertKind::MiningRewardMatured,
    AlertKind::StakingRewardMatured,
    AlertKind::BondConfirmed,
    AlertKind::BondFailed,
    AlertKind::MonitorFailed,
];

impl AlertKind {
    /// Canonical kind string (`as_str`) — also the per-category toggle key in `run/alerts.json`,
    /// the `categories` object of `/api/alerts/settings|status|outbox` and the outbox `kind`.
    pub fn as_str(&self) -> &'static str {
        match self {
            AlertKind::Deposit => "deposit",
            AlertKind::MiningRewardMatured => "mining_mature",
            AlertKind::StakingRewardMatured => "staking_mature",
            AlertKind::BondConfirmed => "bond_confirmed",
            AlertKind::BondFailed => "bond_failed",
            AlertKind::MonitorFailed => "monitor_failed",
            AlertKind::MiningReward => "mining_reward",
            AlertKind::StakingReward => "staking_reward",
            AlertKind::AutostakeProposal => "autostake_proposal",
            AlertKind::MonitorRecovered => "monitor_recovered",
        }
    }

    /// The 10 individual category toggle keys in canonical order (`ALL_KINDS[i].as_str()`).
    pub fn category_list() -> [&'static str; 10] {
        [
            "deposit",
            "mining_mature",
            "staking_mature",
            "bond_confirmed",
            "bond_failed",
            "monitor_failed",
            "mining_reward",
            "staking_reward",
            "autostake_proposal",
            "monitor_recovered",
        ]
    }

    /// Notification-id index (0..10) in `ALL_KINDS` order. Android uses
    /// `NOTIF_ID_BASE + index`; the legacy indices 0..5 never move.
    pub fn index(&self) -> usize {
        match self {
            AlertKind::Deposit => 0,
            AlertKind::MiningRewardMatured => 1,
            AlertKind::StakingRewardMatured => 2,
            AlertKind::BondConfirmed => 3,
            AlertKind::BondFailed => 4,
            AlertKind::MonitorFailed => 5,
            AlertKind::MiningReward => 6,
            AlertKind::StakingReward => 7,
            AlertKind::AutostakeProposal => 8,
            AlertKind::MonitorRecovered => 9,
        }
    }

    /// Inverse of [`AlertKind::index`].
    pub fn from_index(index: usize) -> Option<AlertKind> {
        ALL_KINDS.get(index).copied()
    }

    /// Parse an alert kind (tolerant: aliases accepted, case-insensitive, trimmed).
    ///
    /// Canonical names: `deposit`, `mining_mature`, `staking_mature`, `bond_confirmed`,
    /// `bond_failed`, `monitor_failed`, `mining_reward`, `staking_reward`,
    /// `autostake_proposal`, `monitor_recovered`.
    ///
    /// v3.2.0 alias move (documented in `alerts.md` §2): the bare names `mining_reward` and
    /// `staking_reward` now name the NEW "reward received" kinds; the matured kinds keep
    /// `mining_mature`/`mining_reward_matured`/`mining_rewards_matured` and
    /// `staking_mature`/`staking_reward_matured`/`staking_rewards_matured`. All other legacy
    /// aliases are unchanged.
    pub fn from_str(s: &str) -> Option<AlertKind> {
        match s.trim().to_ascii_lowercase().as_str() {
            "deposit" | "deposits" => Some(AlertKind::Deposit),
            "mining_mature" | "mining_reward_matured" | "mining_rewards_matured" => {
                Some(AlertKind::MiningRewardMatured)
            }
            "staking_mature" | "staking_reward_matured" | "staking_rewards_matured" => {
                Some(AlertKind::StakingRewardMatured)
            }
            "bond_confirmed" | "bond_created" | "confirm_bond" => Some(AlertKind::BondConfirmed),
            "bond_failed" | "auto_bond_failed" | "automatic_bond_failed" => {
                Some(AlertKind::BondFailed)
            }
            "monitor_failed" | "monitoring_failed" | "monitor_interrupted"
            | "monitoring_interrupted" => Some(AlertKind::MonitorFailed),
            "mining_reward" | "mining_rewards" | "mining_reward_received" => {
                Some(AlertKind::MiningReward)
            }
            "staking_reward" | "staking_rewards" | "staking_reward_received" => {
                Some(AlertKind::StakingReward)
            }
            "autostake_proposal" | "automatic_staking_proposal" | "bond_proposal" => {
                Some(AlertKind::AutostakeProposal)
            }
            "monitor_recovered" | "monitoring_recovered" | "monitor_restored" => {
                Some(AlertKind::MonitorRecovered)
            }
            _ => None,
        }
    }

    /// Strict parser for the canonical kind strings only (exactly what [`AlertKind::as_str`]
    /// emits). Used to validate `POST /api/alerts/settings` `categories` keys: aliases are
    /// rejected there, only the 10 canonical toggle keys are accepted.
    pub fn from_canonical_str(s: &str) -> Option<AlertKind> {
        match s.trim() {
            "deposit" => Some(AlertKind::Deposit),
            "mining_mature" => Some(AlertKind::MiningRewardMatured),
            "staking_mature" => Some(AlertKind::StakingRewardMatured),
            "bond_confirmed" => Some(AlertKind::BondConfirmed),
            "bond_failed" => Some(AlertKind::BondFailed),
            "monitor_failed" => Some(AlertKind::MonitorFailed),
            "mining_reward" => Some(AlertKind::MiningReward),
            "staking_reward" => Some(AlertKind::StakingReward),
            "autostake_proposal" => Some(AlertKind::AutostakeProposal),
            "monitor_recovered" => Some(AlertKind::MonitorRecovered),
            _ => None,
        }
    }

    /// Owner-facing category group of this kind (one of [`ALERT_CATEGORY_GROUPS`]):
    /// `deposits` (deposit), `mining_rewards` (mining_reward), `staking_rewards`
    /// (staking_reward), `matured_rewards` (mining_mature, staking_mature), `auto_staking`
    /// (autostake_proposal), `bonds` (bond_confirmed), `failures` (bond_failed), `monitoring`
    /// (monitor_failed, monitor_recovered).
    pub fn category(&self) -> &'static str {
        match self {
            AlertKind::Deposit => "deposits",
            AlertKind::MiningReward => "mining_rewards",
            AlertKind::StakingReward => "staking_rewards",
            AlertKind::MiningRewardMatured | AlertKind::StakingRewardMatured => "matured_rewards",
            AlertKind::AutostakeProposal => "auto_staking",
            AlertKind::BondConfirmed => "bonds",
            AlertKind::BondFailed => "failures",
            AlertKind::MonitorFailed | AlertKind::MonitorRecovered => "monitoring",
        }
    }

    /// All kinds that belong to an owner-facing category group (empty for an unknown group).
    pub fn category_kinds(category: &str) -> Vec<AlertKind> {
        let group = category.trim().to_ascii_lowercase();
        ALL_KINDS.iter().copied().filter(|k| k.category() == group).collect()
    }

    /// Generic public title: safe on a locked screen and in any public surface (also the first
    /// line of Android's generic `setPublicVersion` notification).
    pub fn public_title(&self) -> &'static str {
        match self {
            AlertKind::Deposit => "New deposit",
            AlertKind::MiningRewardMatured => "Mining reward matured",
            AlertKind::StakingRewardMatured => "Staking reward matured",
            AlertKind::BondConfirmed => "Bond created",
            AlertKind::BondFailed => "Automatic bond failed",
            AlertKind::MonitorFailed => "Balance monitoring interrupted",
            AlertKind::MiningReward => "Mining reward received",
            AlertKind::StakingReward => "Staking reward received",
            AlertKind::AutostakeProposal => "Automatic staking proposal ready",
            AlertKind::MonitorRecovered => "Balance monitoring restored",
        }
    }

    /// Generic public body: safe on a locked screen and in any public surface. Never contains
    /// amounts, addresses, txids, heights or identifiers.
    pub fn public_body(&self) -> &'static str {
        match self {
            AlertKind::Deposit
            | AlertKind::MiningRewardMatured
            | AlertKind::StakingRewardMatured
            | AlertKind::MiningReward
            | AlertKind::StakingReward => "Open the app to view your updated balance.",
            AlertKind::BondConfirmed => "Open the app to view bond details.",
            AlertKind::BondFailed => "Open the app to review what happened.",
            AlertKind::MonitorFailed | AlertKind::MonitorRecovered => {
                "Open the app to check wallet monitoring."
            }
            AlertKind::AutostakeProposal => "Open the app to review the proposal.",
        }
    }

    /// Detailed (unlocked / in-app only) text: the public title plus the amount in Z0 and the
    /// optional extra detail. NEVER use this for screen-locked or public notification content —
    /// it may contain sensitive values.
    pub fn detail(&self, amount: Option<&str>, extra: Option<&str>) -> String {
        let mut s = String::from(self.public_title());
        if let Some(a) = amount {
            let a = a.trim();
            if !a.is_empty() {
                s.push_str(": ");
                s.push_str(a);
                if !a.to_ascii_lowercase().ends_with("z0") {
                    s.push_str(" Z0");
                }
            }
        }
        if let Some(e) = extra {
            let e = e.trim();
            if !e.is_empty() {
                s.push_str(" — ");
                s.push_str(e);
            }
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlertEvent {
    pub id: String,
    pub kind: AlertKind,
    pub at: u64,
    pub amount_z0: Option<String>,
    pub address: Option<String>,
    pub txid: Option<String>,
    pub detail_extra: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AlertContent {
    pub event_id: String,
    pub channel_id: String,
    pub title: String,
    pub body: String,
    /// `false` = `VISIBILITY_SECRET` / redacted on the lock screen. Always false: wallet
    /// notifications are private by default regardless of when they were composed.
    pub lockscreen_visible: bool,
    /// True only when unlocked/in-app detail (amount, address, txid, extra) was composed into
    /// `body`. Must be false for every locked or public content.
    pub sensitive_detail_included: bool,
    pub delivered_system: bool,
    pub in_app_recorded: bool,
    pub duplicate: bool,
}

#[derive(Clone, Debug, Default)]
pub struct AlertLog {
    /// Event ids already processed (dedupe set).
    pub seen: Vec<String>,
    /// Unique recorded alert events (in-app history, kept even without notification permission).
    pub history: Vec<AlertEvent>,
    /// Every content produced by `dispatch`, including duplicate attempts (with `duplicate=true`).
    pub contents: Vec<AlertContent>,
    /// Count of system notifications actually delivered.
    pub system_alerts: u32,
}

fn trimmed_non_empty(s: Option<&str>) -> Option<&str> {
    s.map(str::trim).filter(|x| !x.is_empty())
}

fn has_sensitive_fields(ev: &AlertEvent) -> bool {
    trimmed_non_empty(ev.amount_z0.as_deref()).is_some()
        || trimmed_non_empty(ev.address.as_deref()).is_some()
        || trimmed_non_empty(ev.txid.as_deref()).is_some()
        || trimmed_non_empty(ev.detail_extra.as_deref()).is_some()
}

/// Extra detail for the unlocked/in-app body: free-form detail, txid and address (only placed
/// in unlocked content; never in public or screen-locked content).
fn unlocked_extra(ev: &AlertEvent) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(e) = trimmed_non_empty(ev.detail_extra.as_deref()) {
        parts.push(e.to_string());
    }
    if let Some(t) = trimmed_non_empty(ev.txid.as_deref()) {
        parts.push(format!("txid {}", t));
    }
    if let Some(a) = trimmed_non_empty(ev.address.as_deref()) {
        parts.push(format!("address {}", a));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("; "))
    }
}

impl AlertLog {
    /// Dispatch one alert event.
    ///
    /// * Duplicate event id → `duplicate = true`; nothing is delivered or recorded in `history`,
    ///   `system_alerts` is unchanged, and the returned content is generic public text. The
    ///   duplicate attempt is appended to `contents` (with `duplicate = true`) so
    ///   [`AlertLog::duplicate_count`] can report it.
    /// * `screen_locked` → public generic title/body only, `sensitive_detail_included = false`.
    /// * `!permission_granted` → `delivered_system = false`, `system_alerts` unchanged, but the
    ///   event is recorded in the in-app history (`in_app_recorded = true`).
    /// * Otherwise → `delivered_system = true`, `system_alerts += 1`, `in_app_recorded = true`.
    ///
    /// `lockscreen_visible` is always false (VISIBILITY_SECRET / redacted).
    pub fn dispatch(
        &mut self,
        ev: &AlertEvent,
        screen_locked: bool,
        permission_granted: bool,
        _now: u64,
    ) -> AlertContent {
        if self.seen.iter().any(|id| id == &ev.id) {
            // Duplicate: generic public text only (even when unlocked), never delivered.
            let mut content = public_version(ev);
            content.duplicate = true;
            self.contents.push(content.clone());
            return content;
        }
        self.seen.push(ev.id.clone());

        // Locked / no-sensitive-field events get the generic public text; unlocked events with
        // sensitive fields get the detailed body (still VISIBILITY_SECRET / redacted).
        let content = notification_content(ev, screen_locked, permission_granted);
        if content.delivered_system {
            self.system_alerts = self.system_alerts.saturating_add(1);
        }
        self.history.push(ev.clone());
        self.contents.push(content.clone());
        content
    }

    /// Record a lifecycle marker. `restart` is a lifecycle marker: it creates NO alert, is not
    /// added to the history or dedupe set and is not counted among unique alert events; the
    /// return value is `true` for restart markers. `replay_same_events` (and any other marker)
    /// returns `false`. Neither creates an alert.
    pub fn record_lifecycle(&mut self, ev: &str) -> bool {
        match ev.trim().to_ascii_lowercase().as_str() {
            "restart" | "restarted" | "app_restart" | "service_restart" => true,
            "replay_same_events" | "replay" => false,
            _ => false,
        }
    }

    /// Number of distinct alert events recorded in the in-app history, deduplicated by
    /// `(kind, id)`. Lifecycle markers are never counted.
    pub fn unique_event_count(&self) -> u32 {
        let mut seen_pairs: Vec<(AlertKind, &str)> = Vec::new();
        for ev in &self.history {
            let key = (ev.kind, ev.id.as_str());
            if !seen_pairs.iter().any(|(k, id)| *k == key.0 && *id == key.1) {
                seen_pairs.push(key);
            }
        }
        seen_pairs.len() as u32
    }

    /// Number of duplicate dispatch attempts (an event id that had already been processed).
    pub fn duplicate_count(&self) -> u32 {
        self.contents.iter().filter(|c| c.duplicate).count() as u32
    }
}

/// Build an [`AlertEvent`] from plain parts. Accepts kinds `deposit`, `mining_mature`,
/// `staking_mature`, `bond_confirmed`, `bond_failed`, `monitor_failed`; the id must be
/// non-empty; `amount_z0` is trimmed (empty becomes `None`).
pub fn event_from_str(
    kind: &str,
    id: &str,
    at: u64,
    amount_z0: Option<&str>,
) -> Result<AlertEvent, String> {
    let k = AlertKind::from_str(kind).ok_or_else(|| format!("unknown alert kind '{}'", kind.trim()))?;
    let id_t = id.trim();
    if id_t.is_empty() {
        return Err("alert event id is required".to_string());
    }
    let amount = trimmed_non_empty(amount_z0).map(|a| a.to_string());
    Ok(AlertEvent {
        id: id_t.to_string(),
        kind: k,
        at,
        amount_z0: amount,
        address: None,
        txid: None,
        detail_extra: None,
    })
}

/// Canonical decimal form of a numeric amount string (for substring checks): `"25.0000"` →
/// `"25"`, `"0.50"` → `"0.5"`, `"025"` → `"25"`. Returns `None` for non-numeric strings.
fn canonical_amount(s: &str) -> Option<String> {
    let t = s.trim();
    let t = t
        .strip_suffix(" Z0")
        .or_else(|| t.strip_suffix(" z0"))
        .unwrap_or(t)
        .trim();
    if t.is_empty() {
        return None;
    }
    let (int, frac) = match t.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (t, None),
    };
    if int.is_empty() && frac.is_none() {
        return None;
    }
    if !int.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if let Some(f) = frac {
        if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    let int_trim = int.trim_start_matches('0');
    let int_norm = if int_trim.is_empty() { "0" } else { int_trim };
    let frac_norm = frac.map(|f| f.trim_end_matches('0')).unwrap_or("");
    if frac_norm.is_empty() {
        Some(int_norm.to_string())
    } else {
        Some(format!("{}.{}", int_norm, frac_norm))
    }
}

/// Whether `text` contains any sensitive value of `ev` (case-insensitive substring check):
/// the event id, the amount (raw and in canonical numeric form), the address, the txid or the
/// free-form detail. Used by tests (and callers) to prove that public/locked content leaks
/// nothing.
pub fn contains_sensitive(text: &str, ev: &AlertEvent) -> bool {
    let hay = text.to_lowercase();
    let mut needles: Vec<String> = Vec::new();
    {
        let mut push = |s: &str| {
            let t = s.trim().to_lowercase();
            if !t.is_empty() && !needles.iter().any(|n| *n == t) {
                needles.push(t);
            }
        };
        push(&ev.id);
        if let Some(a) = &ev.amount_z0 {
            push(a);
            if let Some(c) = canonical_amount(a) {
                push(&c);
            }
        }
        if let Some(a) = &ev.address {
            push(a);
        }
        if let Some(t) = &ev.txid {
            push(t);
        }
        if let Some(e) = &ev.detail_extra {
            push(e);
        }
    }
    needles.iter().any(|n| hay.contains(n.as_str()))
}

// ---------------------------------------------------------------------------------------------
// Tiny self-contained JSON reader/writer (pure std; same approach as autobond/viewwatch)
// ---------------------------------------------------------------------------------------------

/// Minimal JSON value used by the tolerant codecs below. Numbers are kept as raw text so exact
/// integers (atoms, seqs, timestamps) never pass through a float.
#[derive(Clone, Debug, PartialEq)]
enum JsonVal {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    fn get(&self, key: &str) -> Option<&JsonVal> {
        match self {
            JsonVal::Obj(items) => items.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            JsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn as_u64(&self) -> Option<u64> {
        match self {
            JsonVal::Num(n) => n.parse::<u64>().ok(),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Arr(v) => Some(v.as_slice()),
            _ => None,
        }
    }
    fn as_obj(&self) -> Option<&[(String, JsonVal)]> {
        match self {
            JsonVal::Obj(v) => Some(v.as_slice()),
            _ => None,
        }
    }
}

const JSON_MAX_DEPTH: usize = 64;
const JSON_MAX_BYTES: usize = 4 * 1024 * 1024;

struct JsonParser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn err(&self, msg: &str) -> String {
        format!("invalid json: {} at byte {}", msg, self.i)
    }

    fn literal(&mut self, word: &str) -> Result<(), String> {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(())
        } else {
            Err(self.err("unexpected literal"))
        }
    }

    fn value(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > JSON_MAX_DEPTH {
            return Err(self.err("nesting too deep"));
        }
        self.skip_ws();
        let Some(&c) = self.b.get(self.i) else {
            return Err(self.err("unexpected end of input"));
        };
        match c {
            b'n' => {
                self.literal("null")?;
                Ok(JsonVal::Null)
            }
            b't' => {
                self.literal("true")?;
                Ok(JsonVal::Bool(true))
            }
            b'f' => {
                self.literal("false")?;
                Ok(JsonVal::Bool(false))
            }
            b'"' => Ok(JsonVal::Str(self.string()?)),
            b'[' => self.array(depth),
            b'{' => self.object(depth),
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err(self.err("unexpected character")),
        }
    }

    fn number(&mut self) -> Result<JsonVal, String> {
        let start = self.i;
        if self.b.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        match self.b.get(self.i) {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => {
                while matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                    self.i += 1;
                }
            }
            _ => return Err(self.err("invalid number")),
        }
        if self.b.get(self.i) == Some(&b'.') {
            self.i += 1;
            if !matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                return Err(self.err("invalid number fraction"));
            }
            while matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        if matches!(self.b.get(self.i), Some(b'e') | Some(b'E')) {
            self.i += 1;
            if matches!(self.b.get(self.i), Some(b'+') | Some(b'-')) {
                self.i += 1;
            }
            if !matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                return Err(self.err("invalid number exponent"));
            }
            while matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        let raw = std::str::from_utf8(&self.b[start..self.i]).map_err(|_| self.err("bad number"))?;
        Ok(JsonVal::Num(raw.to_string()))
    }

    fn hex4(&mut self) -> Result<u16, String> {
        let mut v: u16 = 0;
        for _ in 0..4 {
            let Some(&c) = self.b.get(self.i) else {
                return Err(self.err("truncated unicode escape"));
            };
            let d = match c {
                b'0'..=b'9' => (c - b'0') as u16,
                b'a'..=b'f' => (c - b'a' + 10) as u16,
                b'A'..=b'F' => (c - b'A' + 10) as u16,
                _ => return Err(self.err("invalid unicode escape")),
            };
            v = (v << 4) | d;
            self.i += 1;
        }
        Ok(v)
    }

    fn string(&mut self) -> Result<String, String> {
        self.i += 1; // opening quote
        let mut out: Vec<u8> = Vec::new();
        loop {
            let Some(&c) = self.b.get(self.i) else {
                return Err(self.err("unterminated string"));
            };
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let Some(&e) = self.b.get(self.i) else {
                        return Err(self.err("unterminated escape"));
                    };
                    self.i += 1;
                    match e {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'/' => out.push(b'/'),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0c),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            let cp: u32 = if (0xd800..=0xdbff).contains(&hi) {
                                if self.b.get(self.i) != Some(&b'\\')
                                    || self.b.get(self.i + 1) != Some(&b'u')
                                {
                                    return Err(self.err("unpaired surrogate"));
                                }
                                self.i += 2;
                                let lo = self.hex4()?;
                                if !(0xdc00..=0xdfff).contains(&lo) {
                                    return Err(self.err("invalid low surrogate"));
                                }
                                0x10000 + (((hi as u32) - 0xd800) << 10) + ((lo as u32) - 0xdc00)
                            } else if (0xdc00..=0xdfff).contains(&hi) {
                                return Err(self.err("unexpected low surrogate"));
                            } else {
                                hi as u32
                            };
                            let ch = char::from_u32(cp).ok_or_else(|| self.err("bad code point"))?;
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => return Err(self.err("invalid escape")),
                    }
                }
                c if c < 0x20 => return Err(self.err("control character in string")),
                c => out.push(c),
            }
        }
        String::from_utf8(out).map_err(|_| self.err("invalid utf-8 in string"))
    }

    fn array(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.i += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.b.get(self.i) == Some(&b']') {
            self.i += 1;
            return Ok(JsonVal::Arr(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            self.skip_ws();
            match self.b.get(self.i) {
                Some(&b',') => {
                    self.i += 1;
                }
                Some(&b']') => {
                    self.i += 1;
                    return Ok(JsonVal::Arr(items));
                }
                _ => return Err(self.err("expected ',' or ']'")),
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.i += 1; // '{'
        let mut items: Vec<(String, JsonVal)> = Vec::new();
        self.skip_ws();
        if self.b.get(self.i) == Some(&b'}') {
            self.i += 1;
            return Ok(JsonVal::Obj(items));
        }
        loop {
            self.skip_ws();
            if self.b.get(self.i) != Some(&b'"') {
                return Err(self.err("expected object key"));
            }
            let key = self.string()?;
            self.skip_ws();
            if self.b.get(self.i) != Some(&b':') {
                return Err(self.err("expected ':'"));
            }
            self.i += 1;
            let val = self.value(depth + 1)?;
            items.push((key, val));
            self.skip_ws();
            match self.b.get(self.i) {
                Some(&b',') => {
                    self.i += 1;
                }
                Some(&b'}') => {
                    self.i += 1;
                    return Ok(JsonVal::Obj(items));
                }
                _ => return Err(self.err("expected ',' or '}'")),
            }
        }
    }
}

fn parse_json_value(s: &str) -> Result<JsonVal, String> {
    if s.len() > JSON_MAX_BYTES {
        return Err("invalid json: document too large".to_string());
    }
    let mut p = JsonParser { b: s.as_bytes(), i: 0 };
    p.skip_ws();
    let v = p.value(0)?;
    p.skip_ws();
    if p.i != p.b.len() {
        return Err(format!("invalid json: trailing data at byte {}", p.i));
    }
    Ok(v)
}

/// JSON string literal (quotes + escaping of `"`, `\` and control characters).
fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_opt_str(s: Option<&str>) -> String {
    match s {
        Some(v) => json_str(v),
        None => "null".to_string(),
    }
}

// ---------------------------------------------------------------------------------------------
// Amounts, hashing and stable dedupe ids
// ---------------------------------------------------------------------------------------------

/// Exact decimal Z0 string for an atom amount (1 Z0 = 1e8 atoms), trimming trailing fractional
/// zeros: `2_500_000_000` → `"25"`, `50_000_000` → `"0.5"`, `0` → `"0"`, `1` → `"0.00000001"`.
/// This is the `amount_z0` display string stored in the outbox/history and shown only in the
/// unlocked/in-app detail.
pub fn fmt_atoms(atoms: u128) -> String {
    let whole = atoms / UNIT_ATOMS;
    let frac = atoms % UNIT_ATOMS;
    if frac == 0 {
        return whole.to_string();
    }
    let mut f = format!("{:08}", frac);
    while f.ends_with('0') {
        f.pop();
    }
    format!("{}.{}", whole, f)
}

/// Alias of [`fmt_atoms`] using the name from `alerts.md` §3 (`fmt_z0_atoms(delta)`).
pub fn fmt_z0_atoms(atoms: u128) -> String {
    fmt_atoms(atoms)
}

/// Parse a non-negative decimal atom amount (ASCII digits only, trimmed). Used for the
/// `observed` JSON fields (atoms stored as decimal strings). `None` on anything else.
pub fn parse_atoms(s: &str) -> Option<u128> {
    let t = s.trim();
    if t.is_empty() || t.len() > 40 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse::<u128>().ok()
}

const FNV1A64_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A64_PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a 64-bit over the parts joined by a single `\x1f` separator (no trailing separator).
/// Offset basis `0xcbf29ce484222325`, prime `0x100000001b3`.
pub fn fnv1a64(parts: &[&str]) -> u64 {
    let mut h = FNV1A64_OFFSET;
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            h ^= 0x1f;
            h = h.wrapping_mul(FNV1A64_PRIME);
        }
        for b in p.as_bytes() {
            h ^= *b as u64;
            h = h.wrapping_mul(FNV1A64_PRIME);
        }
    }
    h
}

/// Stable, opaque ledger dedupe id: `<kind>:<height>:<16 hex of fnv1a64(kind, height, before,
/// after)>`. Opaque because the cumulative atom counters are hashed, never rendered — so ids in
/// `/api/alerts/status.history[].id` never reveal cumulative amounts. The same
/// `(kind, height, before, after)` always yields the same id across restarts, so a re-reported
/// or replayed snapshot can never produce a second alert.
pub fn ledger_event_id(kind: &str, height: u64, before: u128, after: u128) -> String {
    ledger_event_id_tagged(kind, kind, height, before, after)
}

/// Same `<kind>:<height>:<16 hex>` shape as [`ledger_event_id`] but with a distinct hash domain
/// `tag` (used when the same visible event kind is derived from a different counter: the
/// immature fallbacks `mining_reward_imm`, `staking_reward_imm` and the v1 total-immature
/// fallbacks `mining_mature_total`, `staking_mature_total`).
pub fn ledger_event_id_tagged(kind: &str, tag: &str, height: u64, before: u128, after: u128) -> String {
    let h = height.to_string();
    let b = before.to_string();
    let a = after.to_string();
    format!("{}:{}:{:016x}", kind, height, fnv1a64(&[tag, &h, &b, &a]))
}

// ---------------------------------------------------------------------------------------------
// Observed ledger snapshot (last Live watch-snapshot counters)
// ---------------------------------------------------------------------------------------------

/// Last Live watch-snapshot ledger counters (`run/alerts.json` `observed`). Atoms are `u128` in
/// memory and decimal strings in JSON (`atoms` never pass through floats).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ObservedLedger {
    pub scan_height: u64,
    pub snapshot_at: u64,
    pub deposits_atoms: u128,
    pub mining_rewards_atoms: u128,
    pub staking_rewards_atoms: u128,
    pub mining_rewards_immature_atoms: u128,
    pub staking_rewards_immature_atoms: u128,
    pub immature_atoms: u128,
    pub spendable_atoms: u128,
    pub bonded_atoms: u128,
    pub bond_count: u32,
}

fn parse_atom_field(v: Option<&JsonVal>) -> Result<u128, String> {
    match v {
        None => Ok(0),
        Some(JsonVal::Str(s)) => parse_atoms(s).ok_or_else(|| "invalid atom amount".to_string()),
        Some(JsonVal::Num(n)) => {
            if n.starts_with('-') {
                return Err("negative atom amount".to_string());
            }
            n.parse::<u128>().map_err(|_| "invalid atom amount".to_string())
        }
        Some(_) => Err("invalid atom amount".to_string()),
    }
}

fn parse_u64_field(v: Option<&JsonVal>) -> Result<u64, String> {
    match v {
        None => Ok(0),
        Some(JsonVal::Num(n)) => n.parse::<u64>().map_err(|_| "invalid integer".to_string()),
        Some(_) => Err("invalid integer".to_string()),
    }
}

/// Every field of the persisted `observed` object. A persisted object missing any of them is
/// treated as absent so the next Live snapshot re-baselines silently instead of fabricating a
/// delta from zeros (a partial/corrupt snapshot can never cause a burst of alerts).
const OBSERVED_LEDGER_KEYS: [&str; 11] = [
    "scan_height",
    "snapshot_at",
    "deposits_atoms",
    "mining_rewards_atoms",
    "staking_rewards_atoms",
    "mining_rewards_immature_atoms",
    "staking_rewards_immature_atoms",
    "immature_atoms",
    "spendable_atoms",
    "bonded_atoms",
    "bond_count",
];

impl ObservedLedger {
    /// Deterministic JSON object (schema key order; atoms as decimal strings).
    pub fn to_json(&self) -> String {
        let mut s = String::from("{");
        s.push_str(&format!("\"scan_height\":{}", self.scan_height));
        s.push_str(&format!(",\"snapshot_at\":{}", self.snapshot_at));
        s.push_str(&format!(",\"deposits_atoms\":\"{}\"", self.deposits_atoms));
        s.push_str(&format!(",\"mining_rewards_atoms\":\"{}\"", self.mining_rewards_atoms));
        s.push_str(&format!(",\"staking_rewards_atoms\":\"{}\"", self.staking_rewards_atoms));
        s.push_str(&format!(
            ",\"mining_rewards_immature_atoms\":\"{}\"",
            self.mining_rewards_immature_atoms
        ));
        s.push_str(&format!(
            ",\"staking_rewards_immature_atoms\":\"{}\"",
            self.staking_rewards_immature_atoms
        ));
        s.push_str(&format!(",\"immature_atoms\":\"{}\"", self.immature_atoms));
        s.push_str(&format!(",\"spendable_atoms\":\"{}\"", self.spendable_atoms));
        s.push_str(&format!(",\"bonded_atoms\":\"{}\"", self.bonded_atoms));
        s.push_str(&format!(",\"bond_count\":{}", self.bond_count));
        s.push('}');
        s
    }

    /// Parse a JSON object into an [`ObservedLedger`]. Missing numeric fields default to 0;
    /// a wrong-typed field is an error (callers treat an unreadable `observed` as absent so the
    /// next Live snapshot silently re-baselines instead of fabricating a delta from zeros).
    pub fn from_json(s: &str) -> Result<ObservedLedger, String> {
        let v = parse_json_value(s)?;
        ObservedLedger::from_val(&v)
    }

    /// Strict loader for persisted state: every [`OBSERVED_LEDGER_KEYS`] field must be present
    /// (see [`OutboxState::from_json`], which turns a partial `observed` into `None`).
    fn from_state_val(v: &JsonVal) -> Result<ObservedLedger, String> {
        let Some(items) = v.as_obj() else {
            return Err("observed ledger must be a JSON object".to_string());
        };
        for key in OBSERVED_LEDGER_KEYS {
            if !items.iter().any(|(k, _)| k == key) {
                return Err(format!("observed ledger is missing '{}'", key));
            }
        }
        ObservedLedger::from_val(v)
    }

    fn from_val(v: &JsonVal) -> Result<ObservedLedger, String> {
        if !matches!(v, JsonVal::Obj(_)) {
            return Err("observed ledger must be a JSON object".to_string());
        }
        let bond_count = parse_u64_field(v.get("bond_count"))?
            .min(u32::MAX as u64) as u32;
        Ok(ObservedLedger {
            scan_height: parse_u64_field(v.get("scan_height"))?,
            snapshot_at: parse_u64_field(v.get("snapshot_at"))?,
            deposits_atoms: parse_atom_field(v.get("deposits_atoms"))?,
            mining_rewards_atoms: parse_atom_field(v.get("mining_rewards_atoms"))?,
            staking_rewards_atoms: parse_atom_field(v.get("staking_rewards_atoms"))?,
            mining_rewards_immature_atoms: parse_atom_field(v.get("mining_rewards_immature_atoms"))?,
            staking_rewards_immature_atoms: parse_atom_field(v.get("staking_rewards_immature_atoms"))?,
            immature_atoms: parse_atom_field(v.get("immature_atoms"))?,
            spendable_atoms: parse_atom_field(v.get("spendable_atoms"))?,
            bonded_atoms: parse_atom_field(v.get("bonded_atoms"))?,
            bond_count,
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Candidate event + ledger-delta detection (alerts.md §4.2)
// ---------------------------------------------------------------------------------------------

/// A not-yet-persisted alert candidate produced by a detector (or directly by a caller).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: String,
    pub kind: AlertKind,
    pub at: u64,
    pub amount_z0: Option<String>,
}

impl Candidate {
    pub fn new(id: impl Into<String>, kind: AlertKind, at: u64, amount_z0: Option<String>) -> Candidate {
        Candidate { id: id.into(), kind, at, amount_z0 }
    }
}

/// Detect ledger-derived alert candidates between two consecutive **Live** watch-snapshot
/// observations (`prev` = last stored `observed`, `cur` = the current Live snapshot).
///
/// Policy:
/// * A reorg/rollback — lower `scan_height`, or a decrease in any monotonic counter
///   (`deposits_atoms`, `mining_rewards_atoms`, `staking_rewards_atoms`, `spendable_atoms`,
///   `bonded_atoms`, `bond_count`) — returns **no events**; the caller silently replaces
///   `observed` with `cur` (re-baseline, never a negative delta, never a duplicate).
/// * The reward-immature counters are deliberately NOT in the rollback guard: a decrease in
///   `mining_rewards_immature_atoms` / `staking_rewards_immature_atoms` (and the matching drain
///   of `immature_atoms`) is the maturity signal itself (step 3). A canonical Live snapshot is
///   already required by the caller, and a reorg is caught by the height guard and the monotonic
///   counters.
/// * Positive deltas produce candidates with `at = cur.snapshot_at` and `id` from
///   [`ledger_event_id`] (opaque hash of kind, height, before, after):
///   - `deposits_atoms` ↑ → `deposit` (`deposit:<h>:<fnv>`);
///   - `mining_rewards_atoms` ↑ → `mining_reward`; else if `mining_rewards_immature_atoms` ↑
///     (scanner that does not maintain the cumulative counter) → `mining_reward` hashed with
///     tag `mining_reward_imm`; never both;
///   - `staking_rewards_atoms` ↑ / `staking_rewards_immature_atoms` ↑ → `staking_reward`
///     (tag `staking_reward_imm`), symmetric, never both;
///   - `mining_rewards_immature_atoms` ↓ → `mining_mature`; `staking_rewards_immature_atoms` ↓
///     → `staking_mature`;
///   - v1 fallback: when both reward-immature sub-buckets are 0 on `prev` AND `cur` and
///     `immature_atoms` ↓, attribute the drop only when unambiguous: `staking_rewards_atoms == 0`
///     on both (and mining non-zero on at least one side) → `mining_mature` (tag
///     `mining_mature_total`); `mining_rewards_atoms == 0` on both (and staking non-zero) →
///     `staking_mature` (tag `staking_mature_total`); both non-zero, or both zero → no event
///     (never guess a mislabel; the scanner must populate the sub-buckets).
/// * Output is sorted by `(at, id)` ascending for deterministic sequence assignment.
pub fn detect_ledger_events(prev: &ObservedLedger, cur: &ObservedLedger) -> Vec<Candidate> {
    // 1. Reorg / rollback guard (height + monotonic counters).
    if cur.scan_height < prev.scan_height {
        return Vec::new();
    }
    // spendable_atoms is NOT a rollback indicator: a normal send/stake lowers it legitimately
    // and must not drop a deposit/reward observed in the same scan (review fix).
    let monotonic_decreased = cur.deposits_atoms < prev.deposits_atoms
        || cur.mining_rewards_atoms < prev.mining_rewards_atoms
        || cur.staking_rewards_atoms < prev.staking_rewards_atoms
        || cur.bonded_atoms < prev.bonded_atoms
        || cur.bond_count < prev.bond_count;
    if monotonic_decreased {
        return Vec::new();
    }

    let h = cur.scan_height;
    let at = cur.snapshot_at;
    let mut out: Vec<Candidate> = Vec::new();

    // Incoming payment.
    if cur.deposits_atoms > prev.deposits_atoms {
        let delta = cur.deposits_atoms - prev.deposits_atoms;
        out.push(Candidate::new(
            ledger_event_id("deposit", h, prev.deposits_atoms, cur.deposits_atoms),
            AlertKind::Deposit,
            at,
            Some(fmt_atoms(delta)),
        ));
    }

    // Mining reward received: cumulative counter first, immature sub-bucket only as fallback.
    if cur.mining_rewards_atoms > prev.mining_rewards_atoms {
        let delta = cur.mining_rewards_atoms - prev.mining_rewards_atoms;
        out.push(Candidate::new(
            ledger_event_id("mining_reward", h, prev.mining_rewards_atoms, cur.mining_rewards_atoms),
            AlertKind::MiningReward,
            at,
            Some(fmt_atoms(delta)),
        ));
    } else if cur.mining_rewards_immature_atoms > prev.mining_rewards_immature_atoms {
        let delta = cur.mining_rewards_immature_atoms - prev.mining_rewards_immature_atoms;
        out.push(Candidate::new(
            ledger_event_id_tagged(
                "mining_reward",
                "mining_reward_imm",
                h,
                prev.mining_rewards_immature_atoms,
                cur.mining_rewards_immature_atoms,
            ),
            AlertKind::MiningReward,
            at,
            Some(fmt_atoms(delta)),
        ));
    }

    // Staking reward received.
    if cur.staking_rewards_atoms > prev.staking_rewards_atoms {
        let delta = cur.staking_rewards_atoms - prev.staking_rewards_atoms;
        out.push(Candidate::new(
            ledger_event_id("staking_reward", h, prev.staking_rewards_atoms, cur.staking_rewards_atoms),
            AlertKind::StakingReward,
            at,
            Some(fmt_atoms(delta)),
        ));
    } else if cur.staking_rewards_immature_atoms > prev.staking_rewards_immature_atoms {
        let delta = cur.staking_rewards_immature_atoms - prev.staking_rewards_immature_atoms;
        out.push(Candidate::new(
            ledger_event_id_tagged(
                "staking_reward",
                "staking_reward_imm",
                h,
                prev.staking_rewards_immature_atoms,
                cur.staking_rewards_immature_atoms,
            ),
            AlertKind::StakingReward,
            at,
            Some(fmt_atoms(delta)),
        ));
    }

    // Matured mining / staking rewards (immature sub-bucket drops).
    if cur.mining_rewards_immature_atoms < prev.mining_rewards_immature_atoms {
        let delta = prev.mining_rewards_immature_atoms - cur.mining_rewards_immature_atoms;
        out.push(Candidate::new(
            ledger_event_id(
                "mining_mature",
                h,
                prev.mining_rewards_immature_atoms,
                cur.mining_rewards_immature_atoms,
            ),
            AlertKind::MiningRewardMatured,
            at,
            Some(fmt_atoms(delta)),
        ));
    }
    if cur.staking_rewards_immature_atoms < prev.staking_rewards_immature_atoms {
        let delta = prev.staking_rewards_immature_atoms - cur.staking_rewards_immature_atoms;
        out.push(Candidate::new(
            ledger_event_id(
                "staking_mature",
                h,
                prev.staking_rewards_immature_atoms,
                cur.staking_rewards_immature_atoms,
            ),
            AlertKind::StakingRewardMatured,
            at,
            Some(fmt_atoms(delta)),
        ));
    }

    out.sort_by(|a, b| (a.at, a.id.as_str()).cmp(&(b.at, b.id.as_str())));
    out
}

// ---------------------------------------------------------------------------------------------
// Automatic-staking transition detection (alerts.md §4.3)
// ---------------------------------------------------------------------------------------------

/// The engine's current pending intent, mapped from `autobond::Engine::pending` by `main.rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutostakePending {
    pub intent_id: u64,
    /// `autobond::IntentState::as_str()`: `proposed|approved|submitting|broadcast|pending|
    /// confirmed|failed|unknown|cancelled|stopped` (matched case-insensitively).
    pub state: String,
    /// `created_at` (or `approved_at` when set).
    pub at: u64,
    pub bond_atoms: u128,
}

/// One durable `run/autostake.json` history entry mapped by `main.rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutostakeEntry {
    pub id: u64,
    /// `"confirmed" | "failed" | "stopped"` (matched case-insensitively).
    pub state: String,
    pub at: u64,
    pub amount_atoms: u128,
}

/// Typed view of the durable autostake engine state needed for alert detection.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AutostakeView {
    pub pending: Option<AutostakePending>,
    pub history: Vec<AutostakeEntry>,
}

/// Durable restart-safe watermarks (`run/alerts.json` `autostake`): highest intent id whose
/// proposal was processed and highest history entry id whose result was processed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct AutostakeHw {
    pub proposal_hw: u64,
    pub result_hw: u64,
}

/// Watermarks that would silence every event currently present in `view` (used by the silent
/// baseline). `proposal_hw = max(pending id)`, `result_hw = max(history ids)`.
pub fn autostake_baseline_hw(view: &AutostakeView) -> AutostakeHw {
    AutostakeHw {
        proposal_hw: view.pending.as_ref().map(|p| p.intent_id).unwrap_or(0),
        result_hw: view.history.iter().map(|e| e.id).max().unwrap_or(0),
    }
}

/// Detect autostake candidates from the durable engine view and advance `hw` in place.
///
/// * Pending intent: only `state == "proposed"` and `intent_id > hw.proposal_hw` emits
///   `autostake_proposal:intent:<id>` (at = pending `at`, amount = `fmt_atoms(bond_atoms)` when
///   > 0). ANY pending state (`approved`, `submitting`, `broadcast`, `pending`, `unknown`, ...)
///   advances `proposal_hw` to `max(hw.proposal_hw, intent_id)` so an already-approved intent
///   can never emit a stale proposal event later.
/// * History: every entry with `id > hw.result_hw` (watermark at entry) is examined in stored
///   order: `"confirmed"` → `bond_confirmed:intent:<id>`, `"failed"` → `bond_failed:intent:<id>`
///   (at = entry `at`, amount = `fmt_atoms(amount_atoms)` when > 0 else `None`); any other
///   state (`"stopped"`, `"cancelled"`, ...) emits nothing. `hw.result_hw` advances to the
///   maximum id seen over ALL entries (including `stopped`). A re-confirmation after a reorg
///   updates the existing entry in place (no append) and `result_hw >= id` blocks any repeat.
/// * Only `Proposed` (proposal ready), `confirmed` (bond created) and `failed` (attempt failed)
///   produce alerts; ambiguous outcomes stay silent until reconciled.
/// * Watermarks are the bounded, restart-safe dedupe: autostake history is never trimmed by the
///   engine, so relying on the bounded `seen` list alone would re-alert old entries after 512
///   events.
///
/// Output is sorted by `(at, id)` ascending.
pub fn detect_autostake_events(view: &AutostakeView, hw: &mut AutostakeHw) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();

    if let Some(p) = &view.pending {
        if p.intent_id > 0 {
            let state = p.state.trim().to_ascii_lowercase();
            if state == "proposed" && p.intent_id > hw.proposal_hw {
                out.push(Candidate::new(
                    format!("autostake_proposal:intent:{}", p.intent_id),
                    AlertKind::AutostakeProposal,
                    p.at,
                    (p.bond_atoms > 0).then(|| fmt_atoms(p.bond_atoms)),
                ));
            }
            if p.intent_id > hw.proposal_hw {
                hw.proposal_hw = p.intent_id;
            }
        }
    }

    let start = hw.result_hw;
    let mut max_id = hw.result_hw;
    for e in &view.history {
        if e.id == 0 {
            continue;
        }
        // A dismissed intent keeps its id available: a late matching bond appends a later
        // 'confirmed' entry with the SAME id, which must still raise bond_confirmed (review
        // fix). Dismissed itself emits nothing, so it never advances the result watermark.
        if e.state.trim().eq_ignore_ascii_case("dismissed") {
            continue;
        }
        if e.id > max_id {
            max_id = e.id;
        }
        // Compare with the watermark at entry so out-of-order stored entries are still handled;
        // for the engine's increasing-id invariant this is identical to advancing in the loop.
        if e.id <= start {
            continue;
        }
        match e.state.trim().to_ascii_lowercase().as_str() {
            "confirmed" => out.push(Candidate::new(
                format!("bond_confirmed:intent:{}", e.id),
                AlertKind::BondConfirmed,
                e.at,
                (e.amount_atoms > 0).then(|| fmt_atoms(e.amount_atoms)),
            )),
            "failed" => out.push(Candidate::new(
                format!("bond_failed:intent:{}", e.id),
                AlertKind::BondFailed,
                e.at,
                (e.amount_atoms > 0).then(|| fmt_atoms(e.amount_atoms)),
            )),
            _ => {}
        }
    }
    hw.result_hw = max_id;

    out.sort_by(|a, b| (a.at, a.id.as_str()).cmp(&(b.at, b.id.as_str())));
    out
}

// ---------------------------------------------------------------------------------------------
// Monitor interruption / recovery detection (alerts.md §4.4)
// ---------------------------------------------------------------------------------------------

/// One monitor sample built by `main.rs` from the evaluated watch view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorSample {
    /// The read-only live-balance monitor is enabled (`run/watch.json` bound to this identity).
    pub watch_enabled: bool,
    /// `balance_state == Live` (fresh, canonical, full view, connected, caught up).
    pub live: bool,
    /// `indicator == Red` (Unavailable: no snapshot / scanner not running / unreadable /
    /// incoming-only / full-view required; or Stale/Red disconnected).
    pub red: bool,
    /// One of [`MONITOR_REASON_CODES`] (see [`monitor_reason_code`]). Goes into the dedupe id
    /// only — never into notification text or status text.
    pub reason_code: &'static str,
    pub now: u64,
}

/// Persisted monitor state (`run/alerts.json` `monitor`). `phase` is `"off" | "live" | "down"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorState {
    pub phase: String,
    pub failing: bool,
    pub down_since: u64,
    pub episode: u32,
    pub reason: String,
}

impl Default for MonitorState {
    fn default() -> Self {
        MonitorState {
            phase: "off".to_string(),
            failing: false,
            down_since: 0,
            episode: 0,
            reason: String::new(),
        }
    }
}

impl MonitorState {
    /// Take the silent baseline from a sample: `phase` = off/live/down as sampled, `failing`
    /// cleared, `down_since = now` when down else 0, `reason` cleared, `episode` unchanged. An
    /// ongoing red outage at enable time therefore fires on the FOLLOWING tick, not on the
    /// baseline tick.
    pub fn apply_baseline(&mut self, s: &MonitorSample) {
        self.failing = false;
        self.reason.clear();
        if !s.watch_enabled {
            self.phase = "off".to_string();
            self.down_since = 0;
        } else if s.live {
            self.phase = "live".to_string();
            self.down_since = 0;
        } else {
            self.phase = "down".to_string();
            self.down_since = s.now;
        }
    }

    /// `true` when the monitor is in a notified failure episode.
    pub fn is_failing(&self) -> bool {
        self.failing
    }
}

/// Map the viewwatch `stale_reason` text + the scanner-missing flag to a fixed code in
/// [`MONITOR_REASON_CODES`]. Unknown/empty reasons map to `unreadable` (fail-safe red).
pub fn monitor_reason_code(watch_enabled: bool, scanner_missing: bool, stale_reason: &str) -> &'static str {
    if !watch_enabled {
        return "disabled";
    }
    if scanner_missing {
        return "no_snapshot";
    }
    match stale_reason.trim().to_ascii_lowercase().as_str() {
        "monitoring disabled" => "disabled",
        "incoming-only view" => "incoming_only",
        "view data unreadable" => "unreadable",
        "full view key required" => "full_view_required",
        "disconnected" => "disconnected",
        "fork/orphaned scan" => "fork",
        "snapshot expired" => "expired",
        "scan behind node" => "behind_node",
        "scan ahead of node" => "ahead_of_node",
        "scan tip hash mismatch" => "tip_mismatch",
        "scan below last good height" => "below_last_good",
        _ => "unreadable",
    }
}

/// Advance the monitor state machine by one sample and return the candidate to emit, if any.
///
/// * `watch_enabled == false` → `phase = off`, `failing = false`, `down_since = 0`, `reason`
///   cleared; no event (a pending failure episode ends silently; `episode` is kept so dedupe
///   ids never repeat).
/// * `watch_enabled && live` → if `failing` was true: emit `monitor_recovered:<episode>` at
///   `now`, clear `failing`, `down_since = 0`, `phase = live`, `reason` cleared; otherwise just
///   `phase = live`, `down_since = 0`. Recovery is emitted once per notified episode.
/// * `watch_enabled && !live` → `phase = down`; latch `down_since = now` when unset. If not yet
///   `failing` and (`red` OR `now - down_since >= MONITOR_GRACE_SECS`): increment `episode`,
///   set `failing = true`, `reason = reason_code`, emit
///   `monitor_failed:<episode>:<reason_code>` at `now`. Red states fire immediately; Yellow
///   states are tolerated for up to 600 s of continuous non-Live samples. Once failing, no
///   further failure events until a Live sample clears the episode.
/// * Monitor candidates carry no amount.
pub fn detect_monitor_event(st: &mut MonitorState, s: &MonitorSample) -> Option<Candidate> {
    if !s.watch_enabled {
        st.phase = "off".to_string();
        st.failing = false;
        st.down_since = 0;
        st.reason.clear();
        return None;
    }
    if s.live {
        let was_failing = st.failing;
        let episode = st.episode;
        st.phase = "live".to_string();
        st.failing = false;
        st.down_since = 0;
        st.reason.clear();
        if was_failing {
            return Some(Candidate::new(
                format!("monitor_recovered:{}", episode),
                AlertKind::MonitorRecovered,
                s.now,
                None,
            ));
        }
        return None;
    }
    // watch enabled, not live → down.
    st.phase = "down".to_string();
    if st.down_since == 0 {
        st.down_since = s.now;
    }
    if !st.failing && (s.red || s.now.saturating_sub(st.down_since) >= MONITOR_GRACE_SECS) {
        st.episode = st.episode.saturating_add(1);
        st.failing = true;
        st.reason = s.reason_code.to_string();
        return Some(Candidate::new(
            format!("monitor_failed:{}:{}", st.episode, s.reason_code),
            AlertKind::MonitorFailed,
            s.now,
            None,
        ));
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Per-category toggles (alerts.md §4.1)
// ---------------------------------------------------------------------------------------------

/// The 10 individual category toggles (`run/alerts.json` `categories`), indexed by
/// [`AlertKind::index`] / [`AlertKind::category_list`]. Defaults to all-on: the per-category
/// switches are only effective while the master `notifications` opt-in is on, and the master
/// itself defaults to off (so nothing is ever delivered until the owner enables it). Missing
/// keys on load default to `true`; unknown keys are ignored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlertToggles {
    pub enabled: [bool; 10],
}

impl Default for AlertToggles {
    fn default() -> Self {
        AlertToggles::all_on()
    }
}

impl AlertToggles {
    pub const fn all_on() -> AlertToggles {
        AlertToggles { enabled: [true; 10] }
    }

    pub const fn all_off() -> AlertToggles {
        AlertToggles { enabled: [false; 10] }
    }

    /// Whether the individual toggle for `kind` is on.
    pub fn is_on(&self, kind: AlertKind) -> bool {
        self.enabled[kind.index()]
    }

    /// Set the individual toggle for `kind`.
    pub fn set(&mut self, kind: AlertKind, on: bool) {
        self.enabled[kind.index()] = on;
    }

    /// Whether any kind in an owner-facing category group (see [`AlertKind::category`],
    /// [`ALERT_CATEGORY_GROUPS`]) is enabled. Unknown groups are `false`.
    pub fn is_category_on(&self, category: &str) -> bool {
        AlertKind::category_kinds(category).iter().any(|k| self.is_on(*k))
    }

    /// Enable/disable every kind in an owner-facing category group. Returns `false` (and
    /// changes nothing) for an unknown group.
    pub fn set_category(&mut self, category: &str, on: bool) -> bool {
        let kinds = AlertKind::category_kinds(category);
        if kinds.is_empty() {
            return false;
        }
        for k in kinds {
            self.set(k, on);
        }
        true
    }

    /// Number of individual toggles that are on (0..=10).
    pub fn enabled_count(&self) -> usize {
        self.enabled.iter().filter(|b| **b).count()
    }

    /// Tolerant parse: a missing key, an unknown key or a non-boolean value leaves that toggle
    /// at its default `true`. Invalid JSON or a non-object yields all-on (missing keys default
    /// true).
    pub fn from_json(s: &str) -> AlertToggles {
        match parse_json_value(s) {
            Ok(v) => AlertToggles::from_val(&v),
            Err(_) => AlertToggles::all_on(),
        }
    }

    fn from_val(v: &JsonVal) -> AlertToggles {
        let mut t = AlertToggles::all_on();
        if v.as_obj().is_none() {
            return t;
        }
        for k in ALL_KINDS {
            if let Some(b) = v.get(k.as_str()).and_then(|x| x.as_bool()) {
                t.set(k, b);
            }
        }
        t
    }

    /// Deterministic JSON object with the 10 canonical keys in [`ALL_KINDS`] order.
    pub fn to_json(&self) -> String {
        let mut s = String::from("{");
        for (i, k) in ALL_KINDS.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&json_str(k.as_str()));
            s.push(':');
            s.push_str(if self.is_on(*k) { "true" } else { "false" });
        }
        s.push('}');
        s
    }
}

/// Strictly parse a `categories` JSON object from `POST /api/alerts/settings` into
/// `(kind, value)` updates. Keys must be canonical kind strings ([`AlertKind::as_str`]; aliases
/// are rejected), values must be booleans:
/// * unknown key → `Err("unknown alert category '<k>'")`
/// * non-boolean value → `Err("alert category '<k>' must be true or false")`
/// * non-object / invalid JSON → `Err(...)`
pub fn parse_category_updates(s: &str) -> Result<Vec<(AlertKind, bool)>, String> {
    let v = parse_json_value(s).map_err(|_| "categories must be a JSON object".to_string())?;
    let Some(items) = v.as_obj() else {
        return Err("categories must be a JSON object".to_string());
    };
    let mut out: Vec<(AlertKind, bool)> = Vec::new();
    for (key, val) in items {
        let Some(kind) = AlertKind::from_canonical_str(key) else {
            return Err(format!("unknown alert category '{}'", key.trim()));
        };
        let Some(on) = val.as_bool() else {
            return Err(format!("alert category '{}' must be true or false", kind.as_str()));
        };
        // Last duplicate key wins, matching the JSON object lookup used everywhere else.
        if let Some(slot) = out.iter_mut().find(|(k, _)| *k == kind) {
            slot.1 = on;
        } else {
            out.push((kind, on));
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Stateless content builders (private / unlocked / generic public version / permission denied)
// ---------------------------------------------------------------------------------------------

/// Generic public version of an event's notification content: the text Android attaches as
/// `setPublicVersion` (and shows on a locked screen). Title = [`AlertKind::public_title`],
/// body = [`AlertKind::public_body`]; never carries amounts, addresses, txids, heights or
/// extra detail; `lockscreen_visible = false`, `sensitive_detail_included = false`,
/// `delivered_system = false`, `in_app_recorded = false`, `duplicate = false`.
pub fn public_version(ev: &AlertEvent) -> AlertContent {
    AlertContent {
        event_id: ev.id.clone(),
        channel_id: CHANNEL_ID.to_string(),
        title: ev.kind.public_title().to_string(),
        body: ev.kind.public_body().to_string(),
        lockscreen_visible: false,
        sensitive_detail_included: false,
        delivered_system: false,
        in_app_recorded: false,
        duplicate: false,
    }
}

/// Stateless notification content for a first-time event (the same text
/// [`AlertLog::dispatch`] composes and Android's `WalletAlertsPolicy.build` mirrors):
/// * `screen_locked == true` or no sensitive field → generic public title/body,
///   `sensitive_detail_included = false`;
/// * unlocked with sensitive fields → title = public title, body = [`AlertKind::detail`] with
///   the amount and the txid/address/extra, `sensitive_detail_included = true`.
///
/// `lockscreen_visible` is ALWAYS `false` (`VISIBILITY_SECRET`): even unlocked detail is hidden
/// on the lock screen and the generic [`public_version`] is what any public surface shows.
/// `permission_granted == false` yields `delivered_system = false` with `in_app_recorded =
/// true`: the event stays in the in-app history only, is never posted or counted as a system
/// alert, and a later permission grant never retro-delivers it.
pub fn notification_content(ev: &AlertEvent, screen_locked: bool, permission_granted: bool) -> AlertContent {
    let (title, body, sensitive) = if screen_locked || !has_sensitive_fields(ev) {
        (
            ev.kind.public_title().to_string(),
            ev.kind.public_body().to_string(),
            false,
        )
    } else {
        let extra = unlocked_extra(ev);
        (
            ev.kind.public_title().to_string(),
            ev.kind.detail(ev.amount_z0.as_deref(), extra.as_deref()),
            true,
        )
    };
    AlertContent {
        event_id: ev.id.clone(),
        channel_id: CHANNEL_ID.to_string(),
        title,
        body,
        lockscreen_visible: false,
        sensitive_detail_included: sensitive,
        delivered_system: permission_granted,
        in_app_recorded: true,
        duplicate: false,
    }
}

// ---------------------------------------------------------------------------------------------
// Outbox events, ack requests/outcomes (alerts.md §5.2)
// ---------------------------------------------------------------------------------------------

/// One canonical outbox delivery record (`run/alerts.json` `outbox[]`; also the
/// `events[]` item of `GET /api/alerts/outbox`). Carries only `seq, id, kind, at, amount_z0`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutboxEvent {
    pub seq: u64,
    pub id: String,
    pub kind: AlertKind,
    pub at: u64,
    /// Display amount (`fmt_atoms`, e.g. `"25"`, `"0.5"`); `None` for amount-less kinds
    /// (monitoring). Only ever shown in unlocked detail; the only potentially sensitive value
    /// returned by the token-authenticated loopback outbox route.
    pub amount_z0: Option<String>,
}

/// Validated `POST /api/alerts/ack` body (`AckRequest::default()` is an empty ack).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AckRequest {
    pub acked_seq: Option<u64>,
    pub delivered: Vec<u64>,
    pub permission: Option<String>,
    pub system_blocked: Option<bool>,
    pub duplicates: Option<u64>,
}

/// Result of [`OutboxState::apply_ack`] (the route response is built from these fields).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AckOutcome {
    pub acked_seq: u64,
    pub seq: u64,
    pub system_alerts: u64,
    pub duplicates: u64,
    /// Delivered seqs newly counted as system alerts by this ack.
    pub newly_delivered: u32,
    /// Delivered seqs that were at or below the previous cursor (replayed ack).
    pub replayed: u32,
}

fn normalize_permission(p: &str) -> String {
    match p.trim().to_ascii_lowercase().as_str() {
        "granted" => "granted".to_string(),
        "denied" => "denied".to_string(),
        _ => "unknown".to_string(),
    }
}

/// Strictly parse and validate a `POST /api/alerts/ack` JSON body:
/// * `acked_seq`: optional integer `0..=ACK_MAX_SEQ` (absent/null → `None`; `apply_ack` then
///   uses `max(delivered)` or 0);
/// * `delivered`: optional array of integers, at most [`ACK_MAX_DELIVERED`] entries (seqs
///   outside `1..=state.seq` are ignored later by `apply_ack`, never an error);
/// * `permission`: optional `granted|denied|unknown` (case-insensitive);
/// * `system_blocked`: optional boolean;
/// * `duplicates`: optional integer `0..=ACK_MAX_DUPLICATES`.
///
/// Unknown keys are ignored. Anything else is an error string suitable for `jreply`.
pub fn parse_ack_request(body: &str) -> Result<AckRequest, String> {
    let v = parse_json_value(body).map_err(|_| "ack body must be a JSON object".to_string())?;
    if v.as_obj().is_none() {
        return Err("ack body must be a JSON object".to_string());
    }
    let acked_seq = match v.get("acked_seq") {
        None | Some(JsonVal::Null) => None,
        Some(x) => {
            let n = x
                .as_u64()
                .ok_or_else(|| "acked_seq must be a non-negative integer".to_string())?;
            if n > ACK_MAX_SEQ {
                return Err(format!("acked_seq must be between 0 and {}", ACK_MAX_SEQ));
            }
            Some(n)
        }
    };
    let mut delivered: Vec<u64> = Vec::new();
    match v.get("delivered") {
        None | Some(JsonVal::Null) => {}
        Some(x) => {
            let arr = x
                .as_arr()
                .ok_or_else(|| "delivered must be an array of integers".to_string())?;
            if arr.len() > ACK_MAX_DELIVERED {
                return Err(format!("delivered must have at most {} entries", ACK_MAX_DELIVERED));
            }
            for it in arr {
                let n = it
                    .as_u64()
                    .ok_or_else(|| "delivered must be an array of integers".to_string())?;
                delivered.push(n);
            }
        }
    }
    let permission = match v.get("permission") {
        None | Some(JsonVal::Null) => None,
        Some(x) => {
            let s = x
                .as_str()
                .ok_or_else(|| "permission must be granted, denied or unknown".to_string())?;
            match s.trim().to_ascii_lowercase().as_str() {
                "granted" => Some("granted".to_string()),
                "denied" => Some("denied".to_string()),
                "unknown" => Some("unknown".to_string()),
                _ => return Err("permission must be granted, denied or unknown".to_string()),
            }
        }
    };
    let system_blocked = match v.get("system_blocked") {
        None | Some(JsonVal::Null) => None,
        Some(x) => Some(
            x.as_bool()
                .ok_or_else(|| "system_blocked must be true or false".to_string())?,
        ),
    };
    let duplicates = match v.get("duplicates") {
        None | Some(JsonVal::Null) => None,
        Some(x) => {
            let n = x
                .as_u64()
                .ok_or_else(|| format!("duplicates must be an integer between 0 and {}", ACK_MAX_DUPLICATES))?;
            if n > ACK_MAX_DUPLICATES {
                return Err(format!("duplicates must be an integer between 0 and {}", ACK_MAX_DUPLICATES));
            }
            Some(n)
        }
    };
    Ok(AckRequest { acked_seq, delivered, permission, system_blocked, duplicates })
}

// ---------------------------------------------------------------------------------------------
// OutboxState — the version 2 `run/alerts.json` document (alerts.md §3, §4.1)
// ---------------------------------------------------------------------------------------------

fn sanitize_event_id(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || t.len() > 160 {
        return None;
    }
    if t.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    Some(t.to_string())
}

/// Sanitize an `amount_z0` display string: trimmed plain decimal (`digits[.digits]`, at most 40
/// chars). Empty or malformed values become `None` (the event is still recorded, just without
/// an amount to show in the unlocked detail).
fn sanitize_amount_z0(raw: Option<&str>) -> Option<String> {
    let t = raw?.trim();
    if t.is_empty() || t.len() > 40 {
        return None;
    }
    let mut dots = 0usize;
    let mut digits = 0usize;
    for c in t.chars() {
        match c {
            '0'..='9' => digits += 1,
            '.' => dots += 1,
            _ => return None,
        }
    }
    if digits == 0 || dots > 1 || t.starts_with('.') || t.ends_with('.') {
        return None;
    }
    Some(t.to_string())
}

fn opt_u64(v: Option<&JsonVal>) -> u64 {
    v.and_then(|x| x.as_u64()).unwrap_or(0)
}

/// Persisted wallet-alert state: `run/alerts.json` version 2 (outbox with monotonic sequence
/// ids, bounded history and dedupe set, per-category toggles, ack cursors/counters, last
/// observed Live ledger, monitor state machine, autostake watermarks, baseline marker).
///
/// Pure data + policy: no I/O. `main.rs` owns reading/writing the file atomically under
/// `ACC_LOCK` and renames an unparseable doc to `run/alerts.json.corrupt` before starting from
/// [`OutboxState::default`] (`baseline_at = 0` → the next tick takes a silent baseline, so a
/// corrupt file can never cause a burst of replayed notifications).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutboxState {
    pub version: u64,
    pub notifications: bool,
    pub toggles: AlertToggles,
    pub permission: String,
    pub system_blocked: bool,
    pub permission_at: u64,
    pub system_alerts: u64,
    pub duplicates: u64,
    /// Last outbox sequence id issued (first event = 1).
    pub seq: u64,
    /// Highest cursor acked by Android.
    pub acked_seq: u64,
    pub outbox: Vec<OutboxEvent>,
    pub history: Vec<AlertEvent>,
    pub seen: Vec<String>,
    /// 0 = a silent baseline is owed on the next tick.
    pub baseline_at: u64,
    /// Last Live snapshot counters (`None` after a gap / disable / unreadable doc → the next
    /// Live snapshot re-baselines silently).
    pub observed: Option<ObservedLedger>,
    pub monitor: MonitorState,
    pub autostake: AutostakeHw,
    pub updated_at: u64,
}

impl Default for OutboxState {
    fn default() -> Self {
        OutboxState {
            version: OUTBOX_VERSION,
            notifications: false,
            toggles: AlertToggles::all_on(),
            permission: "unknown".to_string(),
            system_blocked: false,
            permission_at: 0,
            system_alerts: 0,
            duplicates: 0,
            seq: 0,
            acked_seq: 0,
            outbox: Vec::new(),
            history: Vec::new(),
            seen: Vec::new(),
            baseline_at: 0,
            observed: None,
            monitor: MonitorState::default(),
            autostake: AutostakeHw::default(),
            updated_at: 0,
        }
    }
}

impl OutboxState {
    /// Tolerant v1/v2 parser. Errors only for unparseable JSON, a non-object root, an
    /// unsupported `version`, or (via nested helpers) nothing else: malformed individual
    /// `outbox`/`history`/`seen` entries are skipped, an unreadable `observed` becomes `None`
    /// (silent re-baseline), missing v1 fields take their documented defaults (`categories`
    /// all true, `outbox` empty, `baseline_at = 0`, ...). v1 docs keep their `history` (ids,
    /// kinds, `at`, `amount_z0`) and `seen`.
    pub fn from_json(s: &str) -> Result<OutboxState, String> {
        let v = parse_json_value(s)?;
        OutboxState::from_val(&v)
    }

    fn from_val(v: &JsonVal) -> Result<OutboxState, String> {
        if v.as_obj().is_none() {
            return Err("alerts state must be a JSON object".to_string());
        }
        if let Some(ver) = v.get("version") {
            match ver {
                JsonVal::Null => {}
                JsonVal::Num(n) => {
                    let n = n.parse::<u64>().map_err(|_| "invalid alerts version".to_string())?;
                    if n != 1 && n != OUTBOX_VERSION {
                        return Err(format!("unsupported alerts version {}", n));
                    }
                }
                _ => return Err("invalid alerts version".to_string()),
            }
        }

        let mut st = OutboxState::default();
        if let Some(b) = v.get("notifications").and_then(|x| x.as_bool()) {
            st.notifications = b;
        }
        if let Some(c) = v.get("categories") {
            st.toggles = AlertToggles::from_val(c);
        }
        if let Some(p) = v.get("permission").and_then(|x| x.as_str()) {
            st.permission = normalize_permission(p);
        }
        if let Some(b) = v.get("system_blocked").and_then(|x| x.as_bool()) {
            st.system_blocked = b;
        }
        st.permission_at = opt_u64(v.get("permission_at"));
        st.system_alerts = opt_u64(v.get("system_alerts"));
        st.duplicates = opt_u64(v.get("duplicates"));
        st.seq = opt_u64(v.get("seq"));
        st.acked_seq = opt_u64(v.get("acked_seq")).min(st.seq);

        // outbox[] — ascending seq; malformed entries dropped, duplicate seq kept once.
        let mut outbox: Vec<OutboxEvent> = Vec::new();
        if let Some(arr) = v.get("outbox").and_then(|x| x.as_arr()) {
            for it in arr {
                let Some(seq) = it.get("seq").and_then(|x| x.as_u64()) else { continue };
                if seq == 0 || outbox.iter().any(|e| e.seq == seq) {
                    continue;
                }
                let Some(id) = it.get("id").and_then(|x| x.as_str()).and_then(sanitize_event_id) else {
                    continue;
                };
                let Some(kind) = it.get("kind").and_then(|x| x.as_str()).and_then(AlertKind::from_str) else {
                    continue;
                };
                let at = it.get("at").and_then(|x| x.as_u64()).unwrap_or(0);
                let amount_z0 = sanitize_amount_z0(it.get("amount_z0").and_then(|x| x.as_str()));
                outbox.push(OutboxEvent { seq, id, kind, at, amount_z0 });
            }
        }
        outbox.sort_by_key(|e| e.seq);
        if outbox.len() > OUTBOX_MAX {
            let drop_n = outbox.len() - OUTBOX_MAX;
            outbox.drain(0..drop_n);
        }
        // The issued sequence never moves backwards even if the stored value was lost.
        if let Some(last) = outbox.last() {
            if last.seq > st.seq {
                st.seq = last.seq;
            }
        }
        st.outbox = outbox;

        // history[] — in-app history entries (id, kind, at, amount_z0 only).
        let mut history: Vec<AlertEvent> = Vec::new();
        if let Some(arr) = v.get("history").and_then(|x| x.as_arr()) {
            for it in arr {
                let Some(id) = it.get("id").and_then(|x| x.as_str()).and_then(sanitize_event_id) else {
                    continue;
                };
                let Some(kind) = it.get("kind").and_then(|x| x.as_str()).and_then(AlertKind::from_str) else {
                    continue;
                };
                let at = it.get("at").and_then(|x| x.as_u64()).unwrap_or(0);
                let amount_z0 = sanitize_amount_z0(it.get("amount_z0").and_then(|x| x.as_str()));
                history.push(AlertEvent { id, kind, at, amount_z0, address: None, txid: None, detail_extra: None });
            }
        }
        if history.len() > HISTORY_MAX {
            let drop_n = history.len() - HISTORY_MAX;
            history.drain(0..drop_n);
        }
        st.history = history;

        // seen[] — bounded dedupe ids (newest kept).
        let mut seen: Vec<String> = Vec::new();
        if let Some(arr) = v.get("seen").and_then(|x| x.as_arr()) {
            for it in arr {
                if let Some(id) = it.as_str().and_then(sanitize_event_id) {
                    if !seen.contains(&id) {
                        seen.push(id);
                    }
                }
            }
        }
        if seen.len() > SEEN_MAX {
            let drop_n = seen.len() - SEEN_MAX;
            seen.drain(0..drop_n);
        }
        st.seen = seen;

        st.baseline_at = opt_u64(v.get("baseline_at"));
        // A missing, null, malformed or partial `observed` object becomes None: the next Live
        // snapshot then silently re-baselines (never a delta fabricated from zeros).
        st.observed = match v.get("observed") {
            None | Some(JsonVal::Null) => None,
            Some(o) => ObservedLedger::from_state_val(o).ok(),
        };

        if let Some(m) = v.get("monitor") {
            if m.as_obj().is_some() {
                let phase = match m
                    .get("phase")
                    .and_then(|x| x.as_str())
                    .map(|s| s.trim().to_ascii_lowercase())
                    .as_deref()
                {
                    Some("live") => "live",
                    Some("down") => "down",
                    _ => "off",
                };
                let reason: String = m
                    .get("reason")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(64)
                    .collect();
                st.monitor = MonitorState {
                    phase: phase.to_string(),
                    failing: phase != "off" && m.get("failing").and_then(|x| x.as_bool()).unwrap_or(false),
                    down_since: if phase == "down" { opt_u64(m.get("down_since")) } else { 0 },
                    episode: opt_u64(m.get("episode")).min(u32::MAX as u64) as u32,
                    reason,
                };
            }
        }
        if let Some(a) = v.get("autostake") {
            if a.as_obj().is_some() {
                st.autostake = AutostakeHw {
                    proposal_hw: opt_u64(a.get("proposal_hw")),
                    result_hw: opt_u64(a.get("result_hw")),
                };
            }
        }
        st.updated_at = opt_u64(v.get("updated_at"));
        st.version = OUTBOX_VERSION;
        Ok(st)
    }

    /// Deterministic JSON (fixed key order, no whitespace; every integer exact; atoms as
    /// decimal strings). Never contains addresses, txids, raw logs, error text, keys or paths:
    /// outbox entries are `seq,id,kind,at,amount_z0`, history entries are `id,kind,at,amount_z0`.
    pub fn to_json(&self) -> String {
        let mut s = String::with_capacity(1024);
        s.push('{');
        s.push_str(&format!("\"version\":{}", OUTBOX_VERSION));
        s.push_str(&format!(",\"notifications\":{}", self.notifications));
        s.push_str(",\"categories\":");
        s.push_str(&self.toggles.to_json());
        s.push_str(",\"permission\":");
        s.push_str(&json_str(&normalize_permission(&self.permission)));
        s.push_str(&format!(",\"system_blocked\":{}", self.system_blocked));
        s.push_str(&format!(",\"permission_at\":{}", self.permission_at));
        s.push_str(&format!(",\"system_alerts\":{}", self.system_alerts));
        s.push_str(&format!(",\"duplicates\":{}", self.duplicates));
        s.push_str(&format!(",\"seq\":{}", self.seq));
        s.push_str(&format!(",\"acked_seq\":{}", self.acked_seq));
        s.push_str(",\"outbox\":[");
        for (i, e) in self.outbox.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"seq\":{},\"id\":{},\"kind\":{},\"at\":{},\"amount_z0\":{}}}",
                e.seq,
                json_str(&e.id),
                json_str(e.kind.as_str()),
                e.at,
                json_opt_str(e.amount_z0.as_deref())
            ));
        }
        s.push(']');
        s.push_str(",\"history\":[");
        for (i, e) in self.history.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"id\":{},\"kind\":{},\"at\":{},\"amount_z0\":{}}}",
                json_str(&e.id),
                json_str(e.kind.as_str()),
                e.at,
                json_opt_str(e.amount_z0.as_deref())
            ));
        }
        s.push(']');
        s.push_str(",\"seen\":[");
        for (i, id) in self.seen.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&json_str(id));
        }
        s.push(']');
        s.push_str(&format!(",\"baseline_at\":{}", self.baseline_at));
        s.push_str(",\"observed\":");
        match &self.observed {
            Some(o) => s.push_str(&o.to_json()),
            None => s.push_str("null"),
        }
        s.push_str(&format!(
            ",\"monitor\":{{\"phase\":{},\"failing\":{},\"down_since\":{},\"episode\":{},\"reason\":{}}}",
            json_str(&self.monitor.phase),
            self.monitor.failing,
            self.monitor.down_since,
            self.monitor.episode,
            json_str(&self.monitor.reason)
        ));
        s.push_str(&format!(
            ",\"autostake\":{{\"proposal_hw\":{},\"result_hw\":{}}}",
            self.autostake.proposal_hw, self.autostake.result_hw
        ));
        s.push_str(&format!(",\"updated_at\":{}", self.updated_at));
        s.push('}');
        s
    }

    /// Append candidates to the outbox and in-app history.
    ///
    /// * Candidates are processed in `(at, id)` ascending order (deterministic sequence
    ///   assignment); a candidate with `at == 0` gets `now`.
    /// * Ids are trimmed and sanitized (non-empty, ≤ 160 chars, no whitespace/control chars);
    ///   ids already in `seen` (including duplicates within this batch) and ids that fail
    ///   sanitization are skipped. A malformed/empty `amount_z0` is dropped to `None` (the
    ///   event itself is still recorded).
    /// * Each accepted candidate gets `seq = seq + 1`, an [`OutboxEvent`] in `outbox`, an
    ///   [`AlertEvent`] (id/kind/at/amount only — never address/txid/detail) in `history`, and
    ///   its id in `seen`. The in-app history is recorded regardless of Android notification
    ///   permission (the engine records history; delivery filtering happens at the outbox
    ///   route / Android).
    /// * Bounded: `outbox` keeps the newest [`OUTBOX_MAX`] (256), `history` the newest
    ///   [`HISTORY_MAX`] (200), `seen` the newest [`SEEN_MAX`] (512).
    /// * Sets `updated_at = now` when at least one event was appended; returns the number
    ///   appended.
    pub fn ingest(&mut self, mut cands: Vec<Candidate>, now: u64) -> u32 {
        cands.sort_by(|a, b| (a.at, a.id.as_str()).cmp(&(b.at, b.id.as_str())));
        let mut added: u32 = 0;
        for c in cands {
            let Some(id) = sanitize_event_id(&c.id) else { continue };
            if self.seen.iter().any(|s| s == &id) {
                continue;
            }
            let at = if c.at > 0 { c.at } else { now };
            let amount = sanitize_amount_z0(c.amount_z0.as_deref());
            self.seq = self.seq.saturating_add(1);
            let seq = self.seq;
            self.outbox.push(OutboxEvent {
                seq,
                id: id.clone(),
                kind: c.kind,
                at,
                amount_z0: amount.clone(),
            });
            self.history.push(AlertEvent {
                id: id.clone(),
                kind: c.kind,
                at,
                amount_z0: amount,
                address: None,
                txid: None,
                detail_extra: None,
            });
            self.seen.push(id);
            added = added.saturating_add(1);
        }
        if self.outbox.len() > OUTBOX_MAX {
            let drop_n = self.outbox.len() - OUTBOX_MAX;
            self.outbox.drain(0..drop_n);
        }
        if self.history.len() > HISTORY_MAX {
            let drop_n = self.history.len() - HISTORY_MAX;
            self.history.drain(0..drop_n);
        }
        if self.seen.len() > SEEN_MAX {
            let drop_n = self.seen.len() - SEEN_MAX;
            self.seen.drain(0..drop_n);
        }
        if added > 0 {
            self.updated_at = now;
        }
        added
    }

    /// Take the silent baseline: advance the autostake watermarks to cover everything currently
    /// in `auto` (never moving backwards), store `observed`, set `baseline_at = now`, and
    /// baseline the monitor state (`phase` off/live/down, `failing` cleared, `down_since = now`
    /// when down, `episode` kept). Emits nothing; the next tick detects only events after it.
    pub fn baseline(
        &mut self,
        observed: Option<&ObservedLedger>,
        auto: &AutostakeView,
        mon: &MonitorSample,
        now: u64,
    ) {
        let hw = autostake_baseline_hw(auto);
        if hw.proposal_hw > self.autostake.proposal_hw {
            self.autostake.proposal_hw = hw.proposal_hw;
        }
        if hw.result_hw > self.autostake.result_hw {
            self.autostake.result_hw = hw.result_hw;
        }
        self.baseline_at = now;
        self.observed = observed.cloned();
        self.monitor.apply_baseline(mon);
        self.updated_at = now;
    }

    /// Oldest retained outbox seq, or `seq + 1` when the outbox is empty. A caller whose
    /// `after` cursor is below `trimmed_below - 1` missed trimmed events (bounded retention).
    pub fn trimmed_below(&self) -> u64 {
        self.outbox
            .iter()
            .map(|e| e.seq)
            .min()
            .unwrap_or_else(|| self.seq.saturating_add(1))
    }

    /// Deliverable outbox entries after cursor `after`: ascending by `seq`, `seq > after`,
    /// category enabled in `toggles`, capped at `limit`. Returns `(events, more, trimmed_below)`
    /// where `more` is true when at least one further deliverable entry exists beyond the cap
    /// (`limit == 0` returns no events and `more = true` if any deliverable entry exists).
    /// Master-off handling is the caller's (see [`OutboxState::deliverable_after`]).
    pub fn events_after(
        &self,
        after: u64,
        limit: usize,
        toggles: &AlertToggles,
    ) -> (Vec<&OutboxEvent>, bool, u64) {
        let mut all: Vec<&OutboxEvent> = self
            .outbox
            .iter()
            .filter(|e| e.seq > after && toggles.is_on(e.kind))
            .collect();
        all.sort_by_key(|e| e.seq);
        let more = all.len() > limit;
        all.truncate(limit);
        (all, more, self.trimmed_below())
    }

    /// Master-aware variant of [`OutboxState::events_after`]: when `notifications` (the master
    /// opt-in) is off returns no events and `more = false` (the cursor and `trimmed_below` are
    /// unchanged), otherwise filters by the state's own [`AlertToggles`].
    pub fn deliverable_after(&self, after: u64, limit: usize) -> (Vec<&OutboxEvent>, bool, u64) {
        if !self.notifications {
            return (Vec::new(), false, self.trimmed_below());
        }
        self.events_after(after, limit, &self.toggles)
    }

    /// Deliverable events not yet acked: outbox entries with `seq > acked_seq` whose category
    /// is enabled in `toggles` (the `pending` status field; callers apply the master switch).
    pub fn pending_count(&self, toggles: &AlertToggles) -> u32 {
        let n = self
            .outbox
            .iter()
            .filter(|e| e.seq > self.acked_seq && toggles.is_on(e.kind))
            .count();
        u32::try_from(n).unwrap_or(u32::MAX)
    }

    /// Latest event timestamp across the outbox and history (`last_event_at` status field;
    /// `None` when no event was ever recorded).
    pub fn last_event_at(&self) -> Option<u64> {
        self.outbox
            .iter()
            .map(|e| e.at)
            .chain(self.history.iter().map(|e| e.at))
            .max()
    }

    /// Apply a validated ack request (idempotent cursor + delivered-seq accounting).
    ///
    /// * `old = acked_seq`; `requested = acked_seq.unwrap_or(max(delivered) or 0)`;
    ///   `new = max(old, min(requested, seq))`.
    /// * Unique delivered seqs `d` in `1..=seq` with `old < d <= new` → `system_alerts += n`.
    /// * Unique delivered seqs `d` with `1 <= d <= old` → `duplicates += n` (a retried ack
    ///   after a lost response is idempotent for `system_alerts` and counted as a duplicate);
    ///   seqs `> new` or `> seq` or `0` are ignored.
    /// * `duplicates += req.duplicates` (Android-reported duplicate suppressions, saturating).
    /// * `acked_seq = new`; a present `permission` (normalized) sets `permission` and
    ///   `permission_at = now`; a present `system_blocked` sets `system_blocked`. Both are
    ///   recorded even while the master switch is off so `/api/alerts/status` shows the real
    ///   Android state.
    /// * `updated_at = now`.
    pub fn apply_ack(&mut self, req: &AckRequest, now: u64) -> AckOutcome {
        let old = self.acked_seq;
        let requested = req
            .acked_seq
            .unwrap_or_else(|| req.delivered.iter().copied().max().unwrap_or(0));
        let new_acked = old.max(requested.min(self.seq));

        let mut uniq: Vec<u64> = Vec::new();
        for &d in &req.delivered {
            if d >= 1 && d <= self.seq && !uniq.contains(&d) {
                uniq.push(d);
            }
        }
        let newly = uniq.iter().filter(|d| **d > old && **d <= new_acked).count() as u64;
        let replayed = uniq.iter().filter(|d| **d <= old).count() as u64;

        self.system_alerts = self.system_alerts.saturating_add(newly);
        self.duplicates = self
            .duplicates
            .saturating_add(replayed)
            .saturating_add(req.duplicates.unwrap_or(0));
        self.acked_seq = new_acked;
        if let Some(p) = &req.permission {
            self.permission = normalize_permission(p);
            self.permission_at = now;
        }
        if let Some(b) = req.system_blocked {
            self.system_blocked = b;
        }
        self.updated_at = now;

        AckOutcome {
            acked_seq: self.acked_seq,
            seq: self.seq,
            system_alerts: self.system_alerts,
            duplicates: self.duplicates,
            newly_delivered: newly.min(u32::MAX as u64) as u32,
            replayed: replayed.min(u32::MAX as u64) as u32,
        }
    }

    /// Reset for the master switch being turned off (or re-enabled from off): `baseline_at = 0`
    /// (a silent baseline is owed on the next tick), `observed = None`, `monitor = off` with
    /// `failing = false`, `down_since = 0`, `reason` cleared. `episode` is kept so the next
    /// failure gets a fresh dedupe id; history, outbox, seen, seq, acked_seq, counters,
    /// permission and autostake watermarks are preserved.
    pub fn reset_for_disable(&mut self) {
        self.baseline_at = 0;
        self.observed = None;
        let episode = self.monitor.episode;
        self.monitor = MonitorState {
            phase: "off".to_string(),
            failing: false,
            down_since: 0,
            episode,
            reason: String::new(),
        };
    }
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // `ALL_KINDS` (10 kinds, module level) and `LEGACY_KINDS` (the original 6, module level) are
    // in scope via `use super::*`.

    fn full_event(kind: AlertKind, id: &str) -> AlertEvent {
        AlertEvent {
            id: id.to_string(),
            kind,
            at: 1_800_000_000,
            amount_z0: Some("123.45678901".to_string()),
            address: Some("z0synthaddress0000000000000000000000000001".to_string()),
            txid: Some("synthtxid000000000000000000000000000000000000000000000000000001".to_string()),
            detail_extra: Some("height 58301 confirmations 6".to_string()),
        }
    }

    fn basic_event(kind: AlertKind, id: &str, amount: Option<&str>) -> AlertEvent {
        AlertEvent {
            id: id.to_string(),
            kind,
            at: 1_800_000_000,
            amount_z0: amount.map(|s| s.to_string()),
            address: None,
            txid: None,
            detail_extra: None,
        }
    }

    #[test]
    fn channel_constants() {
        assert_eq!(CHANNEL_ID, "z0-wallet-alerts");
        assert_eq!(CHANNEL_NAME, "Wallet alerts");
    }

    #[test]
    fn kind_strings_round_trip_and_aliases() {
        assert_eq!(AlertKind::Deposit.as_str(), "deposit");
        assert_eq!(AlertKind::MiningRewardMatured.as_str(), "mining_mature");
        assert_eq!(AlertKind::StakingRewardMatured.as_str(), "staking_mature");
        assert_eq!(AlertKind::BondConfirmed.as_str(), "bond_confirmed");
        assert_eq!(AlertKind::BondFailed.as_str(), "bond_failed");
        assert_eq!(AlertKind::MonitorFailed.as_str(), "monitor_failed");
        for k in ALL_KINDS {
            assert_eq!(AlertKind::from_str(k.as_str()), Some(k), "round trip {k:?}");
            assert_eq!(AlertKind::from_str(&format!("  {}  ", k.as_str().to_uppercase())), Some(k));
        }
        assert_eq!(AlertKind::from_str("mining_reward_matured"), Some(AlertKind::MiningRewardMatured));
        assert_eq!(AlertKind::from_str("staking_reward_matured"), Some(AlertKind::StakingRewardMatured));
        assert_eq!(AlertKind::from_str("automatic_bond_failed"), Some(AlertKind::BondFailed));
        assert_eq!(AlertKind::from_str("monitoring_interrupted"), Some(AlertKind::MonitorFailed));
        assert_eq!(AlertKind::from_str("restart"), None);
        assert_eq!(AlertKind::from_str("replay_same_events"), None);
        assert_eq!(AlertKind::from_str(""), None);
        assert_eq!(AlertKind::from_str("unknown"), None);

        // v3.2.0: the 4 new canonical names and their aliases.
        assert_eq!(AlertKind::MiningReward.as_str(), "mining_reward");
        assert_eq!(AlertKind::StakingReward.as_str(), "staking_reward");
        assert_eq!(AlertKind::AutostakeProposal.as_str(), "autostake_proposal");
        assert_eq!(AlertKind::MonitorRecovered.as_str(), "monitor_recovered");
        // Bare `mining_reward`/`staking_reward` moved from the matured kinds to the new
        // "reward received" kinds (alerts.md section 2); the matured kinds keep `*_mature`
        // and the `*_matured` aliases, so the 62 acceptance cases (`*_mature`) are unchanged.
        assert_eq!(AlertKind::from_str("mining_reward"), Some(AlertKind::MiningReward));
        assert_eq!(AlertKind::from_str("mining_rewards"), Some(AlertKind::MiningReward));
        assert_eq!(AlertKind::from_str("mining_reward_received"), Some(AlertKind::MiningReward));
        assert_eq!(AlertKind::from_str("MINING_REWARD_RECEIVED"), Some(AlertKind::MiningReward));
        assert_eq!(AlertKind::from_str("staking_reward"), Some(AlertKind::StakingReward));
        assert_eq!(AlertKind::from_str("staking_rewards"), Some(AlertKind::StakingReward));
        assert_eq!(AlertKind::from_str("staking_reward_received"), Some(AlertKind::StakingReward));
        assert_eq!(AlertKind::from_str("automatic_staking_proposal"), Some(AlertKind::AutostakeProposal));
        assert_eq!(AlertKind::from_str("bond_proposal"), Some(AlertKind::AutostakeProposal));
        assert_eq!(AlertKind::from_str("monitoring_recovered"), Some(AlertKind::MonitorRecovered));
        assert_eq!(AlertKind::from_str("monitor_restored"), Some(AlertKind::MonitorRecovered));
        // Legacy aliases still parse.
        assert_eq!(AlertKind::from_str("deposits"), Some(AlertKind::Deposit));
        assert_eq!(AlertKind::from_str("mining_rewards_matured"), Some(AlertKind::MiningRewardMatured));
        assert_eq!(AlertKind::from_str("staking_rewards_matured"), Some(AlertKind::StakingRewardMatured));
        assert_eq!(AlertKind::from_str("bond_created"), Some(AlertKind::BondConfirmed));
        assert_eq!(AlertKind::from_str("confirm_bond"), Some(AlertKind::BondConfirmed));
        assert_eq!(AlertKind::from_str("auto_bond_failed"), Some(AlertKind::BondFailed));
        assert_eq!(AlertKind::from_str("monitoring_failed"), Some(AlertKind::MonitorFailed));
        assert_eq!(AlertKind::from_str("monitor_interrupted"), Some(AlertKind::MonitorFailed));

        // Strict canonical parser accepts exactly the 10 as_str() values and rejects aliases.
        assert_eq!(ALL_KINDS.len(), 10);
        assert_eq!(LEGACY_KINDS.len(), 6);
        for (i, k) in ALL_KINDS.iter().enumerate() {
            assert_eq!(k.index(), i);
            assert_eq!(AlertKind::from_index(i), Some(*k));
            assert_eq!(AlertKind::from_canonical_str(k.as_str()), Some(*k));
            assert_eq!(AlertKind::category_list()[i], k.as_str());
        }
        assert_eq!(AlertKind::from_index(10), None);
        assert_eq!(AlertKind::from_canonical_str("bond_created"), None);
        assert_eq!(AlertKind::from_canonical_str("mining_rewards"), None);
        assert_eq!(AlertKind::from_canonical_str(""), None);
        // The 6 legacy kinds keep their original indices, strings and order.
        for (i, k) in LEGACY_KINDS.iter().enumerate() {
            assert_eq!(ALL_KINDS[i], *k);
            assert_eq!(k.index(), i);
        }
    }

    #[test]
    fn public_text_is_generic_and_sensitive_free() {
        assert_eq!(AlertKind::Deposit.public_title(), "New deposit");
        assert_eq!(AlertKind::Deposit.public_body(), "Open the app to view your updated balance.");
        assert_eq!(AlertKind::BondConfirmed.public_title(), "Bond created");
        assert_eq!(AlertKind::BondConfirmed.public_body(), "Open the app to view bond details.");
        assert_eq!(AlertKind::BondFailed.public_title(), "Automatic bond failed");
        assert_eq!(AlertKind::BondFailed.public_body(), "Open the app to review what happened.");
        assert_eq!(AlertKind::MonitorFailed.public_title(), "Balance monitoring interrupted");
        assert_eq!(AlertKind::MonitorFailed.public_body(), "Open the app to check wallet monitoring.");
        assert_eq!(AlertKind::MiningRewardMatured.public_title(), "Mining reward matured");
        assert_eq!(AlertKind::StakingRewardMatured.public_title(), "Staking reward matured");
        // v3.2.0 new kinds: exact public title/body (digit-free generic text).
        assert_eq!(AlertKind::MiningReward.public_title(), "Mining reward received");
        assert_eq!(AlertKind::StakingReward.public_title(), "Staking reward received");
        assert_eq!(AlertKind::AutostakeProposal.public_title(), "Automatic staking proposal ready");
        assert_eq!(AlertKind::MonitorRecovered.public_title(), "Balance monitoring restored");
        assert_eq!(AlertKind::MiningReward.public_body(), "Open the app to view your updated balance.");
        assert_eq!(AlertKind::StakingReward.public_body(), "Open the app to view your updated balance.");
        assert_eq!(AlertKind::AutostakeProposal.public_body(), "Open the app to review the proposal.");
        assert_eq!(AlertKind::MonitorRecovered.public_body(), "Open the app to check wallet monitoring.");
        assert_eq!(AlertKind::MonitorFailed.public_body(), "Open the app to check wallet monitoring.");
        for k in ALL_KINDS {
            let ev = full_event(k, "evt-pub-1");
            let title = k.public_title();
            let body = k.public_body();
            assert!(!contains_sensitive(title, &ev), "title leak for {k:?}");
            assert!(!contains_sensitive(body, &ev), "body leak for {k:?}");
            assert!(!title.chars().any(|c| c.is_ascii_digit()), "no digits in title {k:?}");
            assert!(!body.chars().any(|c| c.is_ascii_digit()), "no digits in body {k:?}");
            assert!(!title.contains("z0synth") && !body.contains("z0synth"));
            assert!(!title.contains("txid") && !body.contains("txid"));
            assert!(!title.contains("58301") && !body.contains("58301"));
            assert!(!title.is_empty() && !body.is_empty());
        }
    }

    #[test]
    fn detail_includes_amount_and_extra() {
        assert_eq!(AlertKind::Deposit.detail(Some("25"), None), "New deposit: 25 Z0");
        assert_eq!(
            AlertKind::Deposit.detail(Some("25"), Some("block confirmed")),
            "New deposit: 25 Z0 — block confirmed"
        );
        assert_eq!(AlertKind::Deposit.detail(None, None), "New deposit");
        assert_eq!(AlertKind::Deposit.detail(Some("  "), Some("  ")), "New deposit");
        assert_eq!(AlertKind::Deposit.detail(Some("25 Z0"), None), "New deposit: 25 Z0");
        assert_eq!(AlertKind::BondFailed.detail(Some("100"), Some("fee too high")), "Automatic bond failed: 100 Z0 — fee too high");
        assert_eq!(AlertKind::MonitorFailed.detail(None, Some("node offline")), "Balance monitoring interrupted — node offline");
        assert_eq!(AlertKind::MiningRewardMatured.detail(Some("3"), None), "Mining reward matured: 3 Z0");
        assert_eq!(AlertKind::StakingRewardMatured.detail(Some("1.5"), None), "Staking reward matured: 1.5 Z0");
        assert_eq!(AlertKind::BondConfirmed.detail(Some("100"), None), "Bond created: 100 Z0");
        // v3.2.0 new kinds.
        assert_eq!(AlertKind::MiningReward.detail(Some("25"), None), "Mining reward received: 25 Z0");
        assert_eq!(AlertKind::StakingReward.detail(Some("0.5"), None), "Staking reward received: 0.5 Z0");
        assert_eq!(AlertKind::AutostakeProposal.detail(Some("100"), None), "Automatic staking proposal ready: 100 Z0");
        assert_eq!(AlertKind::AutostakeProposal.detail(None, Some("review")), "Automatic staking proposal ready — review");
        assert_eq!(AlertKind::MonitorRecovered.detail(None, None), "Balance monitoring restored");
        assert_eq!(AlertKind::MonitorFailed.detail(None, None), "Balance monitoring interrupted");
    }

    #[test]
    fn event_from_str_validation() {
        let mut exp = basic_event(AlertKind::Deposit, "evt-1", Some("25"));
        exp.at = 42;
        assert_eq!(event_from_str("deposit", "evt-1", 42, Some("25")).unwrap(), exp);
        assert_eq!(event_from_str("mining_mature", "evt-2", 42, Some("3")).unwrap().kind, AlertKind::MiningRewardMatured);
        assert_eq!(event_from_str("staking_mature", "evt-3", 42, None).unwrap().kind, AlertKind::StakingRewardMatured);
        assert_eq!(event_from_str("bond_confirmed", "evt-4", 42, Some("100")).unwrap().kind, AlertKind::BondConfirmed);
        assert_eq!(event_from_str("bond_failed", "evt-5", 42, None).unwrap().kind, AlertKind::BondFailed);
        assert_eq!(event_from_str("monitor_failed", "evt-6", 42, None).unwrap().kind, AlertKind::MonitorFailed);
        // v3.2.0 new canonical kinds (and the moved bare reward aliases).
        assert_eq!(event_from_str("mining_reward", "evt-7a", 42, Some("25")).unwrap().kind, AlertKind::MiningReward);
        assert_eq!(event_from_str("staking_reward", "evt-7b", 42, Some("0.5")).unwrap().kind, AlertKind::StakingReward);
        assert_eq!(event_from_str("autostake_proposal", "evt-7c", 42, Some("100")).unwrap().kind, AlertKind::AutostakeProposal);
        assert_eq!(event_from_str("monitor_recovered", "evt-7d", 42, None).unwrap().kind, AlertKind::MonitorRecovered);
        assert_eq!(event_from_str("mining_mature", "evt-7e", 42, Some("3")).unwrap().kind, AlertKind::MiningRewardMatured);

        let e = event_from_str(" deposit ", "  evt-7  ", 7, Some("  25.5  ")).unwrap();
        assert_eq!(e.id, "evt-7");
        assert_eq!(e.kind, AlertKind::Deposit);
        assert_eq!(e.at, 7);
        assert_eq!(e.amount_z0.as_deref(), Some("25.5"));
        assert_eq!(e.address, None);
        assert_eq!(e.txid, None);
        assert_eq!(e.detail_extra, None);
        assert_eq!(event_from_str("deposit", "evt-8", 1, Some("   ")).unwrap().amount_z0, None);
        assert_eq!(event_from_str("deposit", "evt-9", 1, None).unwrap().amount_z0, None);

        assert!(event_from_str("restart", "evt-x", 1, None).is_err());
        assert!(event_from_str("bogus", "evt-x", 1, None).is_err());
        assert!(event_from_str("", "evt-x", 1, None).is_err());
        assert!(event_from_str("deposit", "", 1, None).is_err());
        assert!(event_from_str("deposit", "   ", 1, None).is_err());
    }

    #[test]
    fn contains_sensitive_detects_each_field() {
        let ev = full_event(AlertKind::Deposit, "evt-sens-1");
        assert!(contains_sensitive("amount 123.45678901 Z0", &ev));
        assert!(contains_sensitive("addr z0synthaddress0000000000000000000000000001", &ev));
        assert!(contains_sensitive("Z0SYNTHADDRESS0000000000000000000000000001", &ev), "case-insensitive");
        assert!(contains_sensitive("tx synthtxid000000000000000000000000000000000000000000000000000001", &ev));
        assert!(contains_sensitive("height 58301 confirmations 6", &ev));
        assert!(contains_sensitive("event evt-sens-1", &ev));
        assert!(!contains_sensitive("New deposit", &ev));
        assert!(!contains_sensitive("Open the app to view your updated balance.", &ev));
        assert!(!contains_sensitive("", &ev));

        // canonical numeric form is also detected
        let e2 = basic_event(AlertKind::Deposit, "evt-sens-2", Some("25.0000"));
        assert!(contains_sensitive("you received 25 Z0", &e2));
        assert!(!contains_sensitive("no numbers here", &e2));
        // non-numeric amount is only checked verbatim
        let e3 = basic_event(AlertKind::Deposit, "evt-sens-3", Some("many coins"));
        assert!(contains_sensitive("received MANY COINS", &e3));
        // event without sensitive fields never flags generic text
        let e4 = basic_event(AlertKind::MonitorFailed, "evt-sens-4", None);
        assert!(!contains_sensitive("Balance monitoring interrupted", &e4));
        assert!(!contains_sensitive("Open the app to check wallet monitoring.", &e4));
        assert!(contains_sensitive("id evt-sens-4", &e4));
    }

    #[test]
    fn default_log_is_empty() {
        let log = AlertLog::default();
        assert!(log.seen.is_empty());
        assert!(log.history.is_empty());
        assert!(log.contents.is_empty());
        assert_eq!(log.system_alerts, 0);
        assert_eq!(log.unique_event_count(), 0);
        assert_eq!(log.duplicate_count(), 0);
    }

    #[test]
    fn private_six_events_restart_and_replay_dedupe() {
        let mut log = AlertLog::default();
        let ids = ["evt-1", "evt-2", "evt-3", "evt-4", "evt-5", "evt-6"];
        // The original 6 legacy kinds: the 62-case acceptance expects 6 unique events here.
        let events: Vec<AlertEvent> = LEGACY_KINDS
            .iter()
            .zip(ids.iter())
            .map(|(k, id)| full_event(*k, id))
            .collect();

        // 1. first delivery of the 6 unique events while screen locked and permission granted
        for ev in &events {
            let c = log.dispatch(ev, true, true, 1_800_000_001);
            assert!(!c.duplicate);
            assert!(c.delivered_system);
            assert!(c.in_app_recorded);
            assert!(!c.lockscreen_visible, "always VISIBILITY_SECRET / redacted");
            assert!(!c.sensitive_detail_included);
            assert_eq!(c.event_id, ev.id);
            assert_eq!(c.channel_id, CHANNEL_ID);
            assert_eq!(c.title, ev.kind.public_title());
            assert_eq!(c.body, ev.kind.public_body());
            assert!(!contains_sensitive(&c.title, ev));
            assert!(!contains_sensitive(&c.body, ev));
            assert!(!c.title.contains("123.45678901") && !c.body.contains("123.45678901"));
            assert!(!c.body.contains("z0synthaddress"));
            assert!(!c.body.contains("synthtxid"));
            assert!(!c.body.contains("58301"));
        }
        assert_eq!(log.unique_event_count(), 6);
        assert_eq!(log.duplicate_count(), 0);
        assert_eq!(log.system_alerts, 6);
        assert_eq!(log.history.len(), 6);
        assert_eq!(log.contents.len(), 6);
        assert_eq!(log.seen.len(), 6);

        // 2. restart marker: lifecycle marker, no alert, no count change
        let before_counts = (log.unique_event_count(), log.duplicate_count(), log.system_alerts, log.history.len(), log.contents.len(), log.seen.len());
        assert!(log.record_lifecycle("restart"));
        assert!(log.record_lifecycle("  RESTART "));
        assert_eq!(log.unique_event_count(), 6);
        assert_eq!(log.duplicate_count(), 0);
        assert_eq!(log.system_alerts, 6);
        assert_eq!(log.history.len(), 6);
        assert_eq!(log.contents.len(), 6);
        assert_eq!(log.seen.len(), 6);
        assert_eq!(
            (log.unique_event_count(), log.duplicate_count(), log.system_alerts, log.history.len(), log.contents.len(), log.seen.len()),
            before_counts
        );
        assert!(!log.seen.iter().any(|id| id == "restart"), "restart is not an alert event id");

        // 3. replay marker: not a restart lifecycle marker, no alert, no count change
        assert!(!log.record_lifecycle("replay_same_events"));
        assert_eq!(log.unique_event_count(), 6);
        assert_eq!(log.contents.len(), 6);

        // 4. replay of the same 6 events: all duplicates, no delivery, no history growth
        for ev in &events {
            let c = log.dispatch(ev, true, true, 1_800_000_100);
            assert!(c.duplicate);
            assert!(!c.delivered_system);
            assert!(!c.in_app_recorded);
            assert!(!c.lockscreen_visible);
            assert!(!c.sensitive_detail_included);
            assert_eq!(c.title, ev.kind.public_title());
            assert_eq!(c.body, ev.kind.public_body());
            assert!(!contains_sensitive(&c.title, ev));
            assert!(!contains_sensitive(&c.body, ev));
        }
        assert_eq!(log.unique_event_count(), 6);
        assert_eq!(log.duplicate_count(), 6);
        assert_eq!(log.system_alerts, 6);
        assert_eq!(log.history.len(), 6);
        assert_eq!(log.contents.len(), 12);
        assert_eq!(log.seen.len(), 6);

        // 5. duplicates dispatched while the screen is UNLOCKED still never carry detail
        let c = log.dispatch(&events[0], false, true, 1_800_000_200);
        assert!(c.duplicate);
        assert!(!c.sensitive_detail_included);
        assert_eq!(c.body, events[0].kind.public_body());
        assert!(!contains_sensitive(&c.body, &events[0]));
        assert_eq!(log.duplicate_count(), 7);
        assert_eq!(log.system_alerts, 6);

        // 6. every locked/public content in the log leaks nothing
        for c in &log.contents {
            if !c.sensitive_detail_included {
                assert!(!c.title.contains("123.45678901"));
                assert!(!c.body.contains("123.45678901"));
                assert!(!c.title.contains("z0synthaddress"));
                assert!(!c.body.contains("z0synthaddress"));
                assert!(!c.title.contains("synthtxid"));
                assert!(!c.body.contains("synthtxid"));
                assert!(!c.body.contains("58301"));
            }
        }
    }

    #[test]
    fn denied_permission_yields_zero_system_alerts_but_keeps_history() {
        let mut log = AlertLog::default();
        let ev1 = full_event(AlertKind::Deposit, "evt-den-1");
        let c1 = log.dispatch(&ev1, true, false, 100);
        assert!(!c1.delivered_system);
        assert!(c1.in_app_recorded);
        assert!(!c1.duplicate);
        assert!(!c1.lockscreen_visible);
        assert!(!c1.sensitive_detail_included);
        assert_eq!(log.system_alerts, 0);
        assert_eq!(log.history.len(), 1);
        assert_eq!(log.history[0], ev1, "full event kept in in-app history");
        assert_eq!(log.history[0].amount_z0.as_deref(), Some("123.45678901"));
        assert_eq!(log.unique_event_count(), 1);
        assert!(!contains_sensitive(&c1.title, &ev1));
        assert!(!contains_sensitive(&c1.body, &ev1));

        // second denied event: still zero system alerts, history preserved and growing
        let ev2 = event_from_str("mining_mature", "evt-den-2", 101, Some("3")).unwrap();
        let c2 = log.dispatch(&ev2, true, false, 101);
        assert!(!c2.delivered_system);
        assert!(c2.in_app_recorded);
        assert_eq!(log.system_alerts, 0);
        assert_eq!(log.history.len(), 2);
        assert_eq!(log.unique_event_count(), 2);
        assert_eq!(log.history[0], ev1);
        assert_eq!(log.history[1], ev2);

        // a duplicate of an event recorded while denied stays a duplicate
        let dup = log.dispatch(&ev1, true, false, 102);
        assert!(dup.duplicate);
        assert!(!dup.in_app_recorded);
        assert_eq!(log.history.len(), 2);
        assert_eq!(log.system_alerts, 0);
        assert_eq!(log.duplicate_count(), 1);

        // permission granted later: only new events reach the system tray
        let ev3 = event_from_str("bond_confirmed", "evt-den-3", 103, Some("100")).unwrap();
        let c3 = log.dispatch(&ev3, true, true, 103);
        assert!(c3.delivered_system);
        assert!(c3.in_app_recorded);
        assert_eq!(log.system_alerts, 1);
        assert_eq!(log.history.len(), 3);
        assert_eq!(log.unique_event_count(), 3);
        // the earlier denied events are still only in-app (no retroactive system alert)
        let dup3 = log.dispatch(&ev2, true, true, 104);
        assert!(dup3.duplicate);
        assert!(!dup3.delivered_system);
        assert_eq!(log.system_alerts, 1);
        assert_eq!(log.duplicate_count(), 2);
        assert_eq!(log.history.len(), 3);
        // history is intact
        assert_eq!(log.history, vec![ev1, ev2, ev3]);
    }

    #[test]
    fn unlocked_dispatch_includes_detail_in_app_and_still_redacts_lockscreen() {
        let mut log = AlertLog::default();
        let ev = full_event(AlertKind::Deposit, "evt-unl-1");
        let c = log.dispatch(&ev, false, true, 500);
        assert!(c.delivered_system);
        assert!(c.in_app_recorded);
        assert!(!c.duplicate);
        assert!(!c.lockscreen_visible, "VISIBILITY_SECRET even for unlocked content");
        assert!(c.sensitive_detail_included);
        assert_eq!(c.title, "New deposit");
        assert!(c.body.contains("123.45678901"));
        assert!(c.body.contains("Z0"));
        assert!(c.body.contains("z0synthaddress0000000000000000000000000001"));
        assert!(c.body.contains("synthtxid000000000000000000000000000000000000000000000000000001"));
        assert!(c.body.contains("height 58301 confirmations 6"));
        assert!(contains_sensitive(&c.body, &ev));
        assert_eq!(log.system_alerts, 1);
        assert_eq!(log.history, vec![ev]);
        assert_eq!(log.unique_event_count(), 1);

        // unlocked content without any sensitive field is plain
        let plain = basic_event(AlertKind::MonitorFailed, "evt-unl-2", None);
        let cp = log.dispatch(&plain, false, true, 501);
        assert!(!cp.sensitive_detail_included);
        assert_eq!(cp.body, plain.kind.public_body());
        assert!(!contains_sensitive(&cp.body, &plain));
        assert_eq!(log.system_alerts, 2);

        // unlocked but permission denied: in-app detail recorded, nothing delivered system-wide
        let ev3 = full_event(AlertKind::BondFailed, "evt-unl-3");
        let c3 = log.dispatch(&ev3, false, false, 502);
        assert!(!c3.delivered_system);
        assert!(c3.in_app_recorded);
        assert!(c3.sensitive_detail_included);
        assert!(c3.body.contains("123.45678901"));
        assert!(!c3.lockscreen_visible);
        assert_eq!(log.system_alerts, 2);
        assert_eq!(log.history.len(), 3);
        assert_eq!(log.unique_event_count(), 3);

        // the very same event delivered while locked afterwards is a duplicate with generic text
        let dup = log.dispatch(&ev3, true, true, 503);
        assert!(dup.duplicate);
        assert!(!dup.sensitive_detail_included);
        assert_eq!(dup.body, ev3.kind.public_body());
        assert!(!contains_sensitive(&dup.body, &ev3));
        assert_eq!(log.system_alerts, 2);
        assert_eq!(log.duplicate_count(), 1);
    }

    #[test]
    fn dedupe_is_by_event_id_across_kinds() {
        let mut log = AlertLog::default();
        let a = basic_event(AlertKind::Deposit, "evt-same", Some("10"));
        let b = basic_event(AlertKind::BondFailed, "evt-same", None);
        let c1 = log.dispatch(&a, true, true, 1);
        assert!(!c1.duplicate);
        let c2 = log.dispatch(&b, true, true, 2);
        assert!(c2.duplicate, "same id is a duplicate even with a different kind");
        assert!(!c2.delivered_system);
        assert_eq!(log.system_alerts, 1);
        assert_eq!(log.history.len(), 1);
        assert_eq!(log.unique_event_count(), 1);
        assert_eq!(log.duplicate_count(), 1);

        // distinct ids of the same kind are distinct events
        let d = basic_event(AlertKind::Deposit, "evt-other", Some("10"));
        let c3 = log.dispatch(&d, true, true, 3);
        assert!(!c3.duplicate);
        assert_eq!(log.system_alerts, 2);
        assert_eq!(log.history.len(), 2);
        assert_eq!(log.unique_event_count(), 2);
        assert_eq!(log.duplicate_count(), 1);
        assert_eq!(log.seen, vec!["evt-same".to_string(), "evt-other".to_string()]);
    }

    #[test]
    fn lifecycle_markers_create_no_alerts() {
        let mut log = AlertLog::default();
        assert!(log.record_lifecycle("restart"));
        assert!(!log.record_lifecycle("replay_same_events"));
        assert!(!log.record_lifecycle(""));
        assert!(!log.record_lifecycle("something_else"));
        assert!(log.history.is_empty());
        assert!(log.contents.is_empty());
        assert!(log.seen.is_empty());
        assert_eq!(log.system_alerts, 0);
        assert_eq!(log.unique_event_count(), 0);
        assert_eq!(log.duplicate_count(), 0);

        // an alert dispatched after a restart is counted normally and restart is not added
        let ev = event_from_str("deposit", "evt-a", 10, Some("1")).unwrap();
        let c = log.dispatch(&ev, true, true, 10);
        assert!(!c.duplicate);
        assert!(c.delivered_system);
        assert_eq!(log.unique_event_count(), 1);
        assert_eq!(log.system_alerts, 1);
        assert_eq!(log.history.len(), 1);
        assert_eq!(log.seen, vec!["evt-a".to_string()]);
    }

    #[test]
    fn canonical_amount_helper() {
        assert_eq!(canonical_amount("25").as_deref(), Some("25"));
        assert_eq!(canonical_amount("25.0000").as_deref(), Some("25"));
        assert_eq!(canonical_amount("0.50").as_deref(), Some("0.5"));
        assert_eq!(canonical_amount("025").as_deref(), Some("25"));
        assert_eq!(canonical_amount("0").as_deref(), Some("0"));
        assert_eq!(canonical_amount("25 Z0").as_deref(), Some("25"));
        assert_eq!(canonical_amount("0.00000001").as_deref(), Some("0.00000001"));
        assert_eq!(canonical_amount("abc"), None);
        assert_eq!(canonical_amount(""), None);
        assert_eq!(canonical_amount("1.2.3"), None);
        assert_eq!(canonical_amount("1."), None);
    }

    // -----------------------------------------------------------------------------------------
    // v3.2.0 additions: 10 kinds, category mapping, toggles, formatting/hashing, detection
    // -----------------------------------------------------------------------------------------

    const Z0: u128 = UNIT_ATOMS;

    fn ledger(height: u64, at: u64) -> ObservedLedger {
        ObservedLedger { scan_height: height, snapshot_at: at, ..ObservedLedger::default() }
    }

    fn pending(id: u64, state: &str, at: u64, bond_atoms: u128) -> AutostakePending {
        AutostakePending { intent_id: id, state: state.to_string(), at, bond_atoms }
    }

    fn hist(id: u64, state: &str, at: u64, amount_atoms: u128) -> AutostakeEntry {
        AutostakeEntry { id, state: state.to_string(), at, amount_atoms }
    }

    fn sample(watch_enabled: bool, live: bool, red: bool, reason_code: &'static str, now: u64) -> MonitorSample {
        MonitorSample { watch_enabled, live, red, reason_code, now }
    }

    #[test]
    fn all_ten_kinds_category_groups_and_indices() {
        assert_eq!(ALL_KINDS.len(), 10);
        assert_eq!(AlertKind::category_list().len(), 10);
        assert_eq!(AlertKind::Deposit.category(), "deposits");
        assert_eq!(AlertKind::MiningReward.category(), "mining_rewards");
        assert_eq!(AlertKind::StakingReward.category(), "staking_rewards");
        assert_eq!(AlertKind::MiningRewardMatured.category(), "matured_rewards");
        assert_eq!(AlertKind::StakingRewardMatured.category(), "matured_rewards");
        assert_eq!(AlertKind::AutostakeProposal.category(), "auto_staking");
        assert_eq!(AlertKind::BondConfirmed.category(), "bonds");
        assert_eq!(AlertKind::BondFailed.category(), "failures");
        assert_eq!(AlertKind::MonitorFailed.category(), "monitoring");
        assert_eq!(AlertKind::MonitorRecovered.category(), "monitoring");
        let mut total = 0;
        for g in ALERT_CATEGORY_GROUPS {
            let kinds = AlertKind::category_kinds(g);
            assert!(!kinds.is_empty(), "group {g} has kinds");
            total += kinds.len();
        }
        assert_eq!(total, 10, "every kind belongs to exactly one listed group");
        assert!(AlertKind::category_kinds("bogus").is_empty());
        assert_eq!(AlertKind::category_kinds("monitoring"), vec![AlertKind::MonitorFailed, AlertKind::MonitorRecovered]);
        assert_eq!(
            AlertKind::category_kinds("MATURED_REWARDS"),
            vec![AlertKind::MiningRewardMatured, AlertKind::StakingRewardMatured]
        );
        let mut names: Vec<&str> = ALL_KINDS.iter().map(|k| k.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 10, "kind strings are unique");
        for (i, k) in ALL_KINDS.iter().enumerate() {
            assert_eq!(k.index(), i);
            assert_eq!(AlertKind::from_index(i), Some(*k));
        }
        assert!(ALL_KINDS.contains(&AlertKind::MiningReward));
        assert!(ALL_KINDS.contains(&AlertKind::StakingReward));
        assert!(ALL_KINDS.contains(&AlertKind::AutostakeProposal));
        assert!(ALL_KINDS.contains(&AlertKind::MonitorRecovered));
    }

    #[test]
    fn toggles_default_all_on_and_round_trip() {
        let t = AlertToggles::default();
        assert_eq!(t, AlertToggles::all_on());
        for k in ALL_KINDS {
            assert!(t.is_on(k), "default on for {k:?}");
        }
        assert_eq!(t.enabled_count(), 10);
        assert_eq!(AlertToggles::all_off().enabled_count(), 0);
        // to_json: deterministic canonical key order.
        let keys = AlertKind::category_list();
        let expected = format!(
            "{{{}}}",
            keys.iter().map(|k| format!("\"{}\":true", k)).collect::<Vec<_>>().join(",")
        );
        assert_eq!(t.to_json(), expected);
        // Round trip with some toggles off.
        let mut t2 = AlertToggles::all_on();
        t2.set(AlertKind::Deposit, false);
        t2.set(AlertKind::AutostakeProposal, false);
        t2.set(AlertKind::MonitorRecovered, false);
        let back = AlertToggles::from_json(&t2.to_json());
        assert_eq!(back, t2);
        assert!(!back.is_on(AlertKind::Deposit));
        assert!(!back.is_on(AlertKind::AutostakeProposal));
        assert!(!back.is_on(AlertKind::MonitorRecovered));
        assert!(back.is_on(AlertKind::MiningReward));
        assert_eq!(back.enabled_count(), 7);
        // Partial object: missing keys default true, unknown keys ignored.
        let partial = AlertToggles::from_json(r#"{"deposit":false,"bogus":false,"mining_mature":false}"#);
        assert!(!partial.is_on(AlertKind::Deposit));
        assert!(!partial.is_on(AlertKind::MiningRewardMatured));
        for k in [AlertKind::StakingRewardMatured, AlertKind::MiningReward, AlertKind::MonitorRecovered] {
            assert!(partial.is_on(k));
        }
        assert_eq!(partial.enabled_count(), 8);
        // Non-boolean value keeps the default true; invalid JSON / non-object → all on.
        let weird = AlertToggles::from_json(r#"{"deposit":"no","mining_reward":0,"staking_reward":null}"#);
        assert_eq!(weird, AlertToggles::all_on());
        assert_eq!(AlertToggles::from_json("not json"), AlertToggles::all_on());
        assert_eq!(AlertToggles::from_json("[]"), AlertToggles::all_on());
        assert_eq!(AlertToggles::from_json("{}"), AlertToggles::all_on());
        // Owner-facing category groups.
        let mut g = AlertToggles::all_on();
        assert!(g.is_category_on("monitoring"));
        assert!(g.set_category("monitoring", false));
        assert!(!g.is_category_on("monitoring"));
        assert!(!g.is_on(AlertKind::MonitorFailed) && !g.is_on(AlertKind::MonitorRecovered));
        assert!(g.is_on(AlertKind::Deposit));
        assert!(!g.set_category("nope", false));
        assert!(g.set_category("bonds", false));
        assert!(!g.is_on(AlertKind::BondConfirmed));
        assert_eq!(g.enabled_count(), 7);
        assert!(g.is_category_on("matured_rewards"));
        assert!(g.set_category("matured_rewards", false));
        assert!(!g.is_on(AlertKind::MiningRewardMatured) && !g.is_on(AlertKind::StakingRewardMatured));
        // Strict settings parser (canonical keys only, boolean values, exact error text).
        let ups = parse_category_updates(r#"{"deposit":false,"monitor_recovered":true,"mining_reward":false}"#).unwrap();
        assert_eq!(
            ups,
            vec![(AlertKind::Deposit, false), (AlertKind::MonitorRecovered, true), (AlertKind::MiningReward, false)]
        );
        assert_eq!(parse_category_updates("{}").unwrap(), Vec::<(AlertKind, bool)>::new());
        let e = parse_category_updates(r#"{"bogus":true}"#).unwrap_err();
        assert!(e.contains("unknown alert category 'bogus'"), "{e}");
        let e = parse_category_updates(r#"{"bond_created":true}"#).unwrap_err();
        assert!(e.contains("unknown alert category 'bond_created'"), "aliases are not canonical: {e}");
        let e = parse_category_updates(r#"{"deposit":"yes"}"#).unwrap_err();
        assert!(e.contains("deposit") && e.contains("true or false"), "{e}");
        assert!(parse_category_updates("[]").is_err());
        assert!(parse_category_updates("not json").is_err());
    }

    #[test]
    fn fmt_atoms_and_parse_atoms() {
        assert_eq!(UNIT_ATOMS, 100_000_000);
        assert_eq!(fmt_atoms(25 * Z0), "25");
        assert_eq!(fmt_atoms(50_000_000), "0.5");
        assert_eq!(fmt_atoms(100 * Z0), "100");
        assert_eq!(fmt_atoms(0), "0");
        assert_eq!(fmt_atoms(1), "0.00000001");
        assert_eq!(fmt_atoms(12 * Z0 + 75_000_000), "12.75");
        assert_eq!(fmt_atoms(3 * Z0 + 25_000_000), "3.25");
        assert_eq!(fmt_atoms(u128::MAX), format!("{}.{:08}", u128::MAX / Z0, u128::MAX % Z0));
        assert_eq!(fmt_z0_atoms(25 * Z0), fmt_atoms(25 * Z0));
        assert_eq!(parse_atoms("2500000000"), Some(2_500_000_000));
        assert_eq!(parse_atoms(" 0 "), Some(0));
        assert_eq!(parse_atoms(""), None);
        assert_eq!(parse_atoms("-1"), None);
        assert_eq!(parse_atoms("1.5"), None);
        assert_eq!(parse_atoms("abc"), None);
        assert_eq!(parse_atoms(&"9".repeat(41)), None);
        assert_eq!(parse_atoms("340282366920938463463374607431768211455"), Some(u128::MAX));
    }

    #[test]
    fn fnv1a64_vectors_and_ledger_ids_stable_opaque() {
        // Standard FNV-1a 64-bit test vectors.
        assert_eq!(fnv1a64(&[""]), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(&["a"]), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64(&["foobar"]), 0x8594_4171_f739_67e8);
        // \x1f separator: parts are not simply concatenated.
        assert_ne!(fnv1a64(&["a", "b"]), fnv1a64(&["ab"]));
        assert_eq!(fnv1a64(&["a", "b"]), fnv1a64(&["a", "b"]));
        // Ledger id shape: <kind>:<height>:<16 hex>; opaque (only the height + hash are visible).
        let h = 58_301u64;
        let id = ledger_event_id("deposit", h, 2_500_000_000, 5_000_000_000);
        assert!(id.starts_with("deposit:58301:"), "{id}");
        let hex = id.rsplit(':').next().unwrap();
        assert_eq!(hex.len(), 16);
        assert!(hex.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(id, ledger_event_id("deposit", h, 2_500_000_000, 5_000_000_000), "stable");
        let expected_hex = format!("{:016x}", fnv1a64(&["deposit", "58301", "2500000000", "5000000000"]));
        assert_eq!(id, format!("deposit:58301:{}", expected_hex));
        // Cumulative atom digits never appear in the id.
        assert!(!id.contains("2500000000") && !id.contains("5000000000"));
        // Counter or height change → new id.
        assert_ne!(id, ledger_event_id("deposit", h, 2_500_000_000, 6_000_000_000));
        assert_ne!(id, ledger_event_id("deposit", h + 1, 2_500_000_000, 5_000_000_000));
        assert_ne!(id, ledger_event_id("mining_reward", h, 2_500_000_000, 5_000_000_000));
        // Tagged variants share the visible kind prefix but a distinct hash domain.
        let imm = ledger_event_id_tagged("mining_reward", "mining_reward_imm", h, 0, 50_000_000);
        assert!(imm.starts_with("mining_reward:58301:"));
        assert_ne!(imm, ledger_event_id("mining_reward", h, 0, 50_000_000));
        assert_eq!(imm, ledger_event_id_tagged("mining_reward", "mining_reward_imm", h, 0, 50_000_000));
    }

    #[test]
    fn ledger_detects_deposit_rewards_and_maturity() {
        // --- deposit Δ 25 Z0 ---
        let mut prev = ledger(58_300, 1_700_000_000);
        prev.deposits_atoms = 100 * Z0;
        prev.spendable_atoms = 100 * Z0;
        let mut cur = prev.clone();
        cur.scan_height = 58_301;
        cur.snapshot_at = 1_700_000_100;
        cur.deposits_atoms = 125 * Z0;
        cur.spendable_atoms = 125 * Z0;
        let evs = detect_ledger_events(&prev, &cur);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, AlertKind::Deposit);
        assert_eq!(evs[0].amount_z0.as_deref(), Some("25"));
        assert_eq!(evs[0].at, 1_700_000_100);
        assert_eq!(evs[0].id, ledger_event_id("deposit", 58_301, 100 * Z0, 125 * Z0));
        // Unchanged counters / same snapshot → no events (no duplicate on unchanged counters).
        assert!(detect_ledger_events(&cur, &cur).is_empty());
        assert!(detect_ledger_events(&prev, &prev).is_empty());

        // --- mining reward received: cumulative counter Δ 25 Z0 (never both counters) ---
        let mut prev = ledger(58_300, 1_700_000_000);
        prev.spendable_atoms = 50 * Z0;
        let mut cur = prev.clone();
        cur.scan_height = 58_301;
        cur.snapshot_at = 1_700_000_060;
        cur.mining_rewards_atoms = 25 * Z0;
        cur.mining_rewards_immature_atoms = 25 * Z0;
        cur.immature_atoms = 25 * Z0;
        let evs = detect_ledger_events(&prev, &cur);
        assert_eq!(evs.len(), 1, "cumulative + immature increase yields one event");
        assert_eq!(evs[0].kind, AlertKind::MiningReward);
        assert_eq!(evs[0].amount_z0.as_deref(), Some("25"));
        assert_eq!(evs[0].id, ledger_event_id("mining_reward", 58_301, 0, 25 * Z0));

        // --- staking reward received: cumulative counter Δ 0.5 Z0 ---
        let prev = ledger(58_300, 1_700_000_000);
        let mut cur = prev.clone();
        cur.scan_height = 58_301;
        cur.snapshot_at = 1_700_000_090;
        cur.staking_rewards_atoms = 50_000_000;
        cur.staking_rewards_immature_atoms = 50_000_000;
        cur.immature_atoms = 50_000_000;
        let evs = detect_ledger_events(&prev, &cur);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, AlertKind::StakingReward);
        assert_eq!(evs[0].amount_z0.as_deref(), Some("0.5"));
        assert_eq!(evs[0].id, ledger_event_id("staking_reward", 58_301, 0, 50_000_000));

        // --- mining immature increase fallback when the cumulative counter stays flat ---
        let mut prev_fb = ledger(100, 1_000);
        prev_fb.mining_rewards_atoms = 10 * Z0;
        let prev = prev_fb;
        let mut cur = prev.clone();
        cur.scan_height = 101;
        cur.snapshot_at = 1_010;
        cur.mining_rewards_immature_atoms = 3 * Z0;
        cur.immature_atoms = 3 * Z0;
        let evs = detect_ledger_events(&prev, &cur);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, AlertKind::MiningReward);
        assert_eq!(evs[0].amount_z0.as_deref(), Some("3"));
        assert_eq!(evs[0].id, ledger_event_id_tagged("mining_reward", "mining_reward_imm", 101, 0, 3 * Z0));
        // Staking immature fallback, symmetric.
        let evs = detect_ledger_events(&prev, &{
            let mut c = prev.clone();
            c.scan_height = 101;
            c.snapshot_at = 1_010;
            c.staking_rewards_immature_atoms = Z0;
            c.immature_atoms = Z0;
            c
        });
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, AlertKind::StakingReward);
        assert_eq!(evs[0].amount_z0.as_deref(), Some("1"));
        assert_eq!(evs[0].id, ledger_event_id_tagged("staking_reward", "staking_reward_imm", 101, 0, Z0));

        // --- matured mining reward: sub-bucket drops 12.75 Z0 → 0 ---
        let mut prev = ledger(200, 2_000);
        prev.mining_rewards_immature_atoms = 12 * Z0 + 75_000_000;
        prev.immature_atoms = 12 * Z0 + 75_000_000;
        prev.spendable_atoms = 10 * Z0;
        let mut cur = prev.clone();
        cur.scan_height = 201;
        cur.snapshot_at = 2_100;
        cur.mining_rewards_immature_atoms = 0;
        cur.immature_atoms = 0;
        cur.spendable_atoms = 10 * Z0 + 12 * Z0 + 75_000_000;
        let evs = detect_ledger_events(&prev, &cur);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, AlertKind::MiningRewardMatured);
        assert_eq!(evs[0].amount_z0.as_deref(), Some("12.75"));
        assert_eq!(evs[0].id, ledger_event_id("mining_mature", 201, 12 * Z0 + 75_000_000, 0));

        // --- matured staking reward: sub-bucket drops 3.25 Z0 → 1 Z0 ---
        let mut prev = ledger(210, 2_200);
        prev.staking_rewards_immature_atoms = 3 * Z0 + 25_000_000;
        prev.immature_atoms = 3 * Z0 + 25_000_000;
        let mut cur = prev.clone();
        cur.scan_height = 211;
        cur.snapshot_at = 2_210;
        cur.staking_rewards_immature_atoms = Z0;
        cur.immature_atoms = Z0;
        cur.spendable_atoms = 2 * Z0 + 25_000_000;
        let evs = detect_ledger_events(&prev, &cur);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, AlertKind::StakingRewardMatured);
        assert_eq!(evs[0].amount_z0.as_deref(), Some("2.25"));
        assert_eq!(evs[0].id, ledger_event_id("staking_mature", 211, 3 * Z0 + 25_000_000, Z0));

        // --- both mature in one scan → two events sorted by (at, id) ---
        let mut prev = ledger(220, 2_300);
        prev.mining_rewards_immature_atoms = 2 * Z0;
        prev.staking_rewards_immature_atoms = Z0;
        prev.immature_atoms = 3 * Z0;
        let mut cur = prev.clone();
        cur.scan_height = 221;
        cur.snapshot_at = 2_310;
        cur.mining_rewards_immature_atoms = 0;
        cur.staking_rewards_immature_atoms = 0;
        cur.immature_atoms = 0;
        cur.spendable_atoms = 3 * Z0;
        let evs = detect_ledger_events(&prev, &cur);
        let kinds: Vec<AlertKind> = evs.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, vec![AlertKind::MiningRewardMatured, AlertKind::StakingRewardMatured]);
        assert_eq!(evs[0].id, ledger_event_id("mining_mature", 221, 2 * Z0, 0));
        assert_eq!(evs[1].id, ledger_event_id("staking_mature", 221, Z0, 0));

        // --- new reward received AND an older reward matured in the same scan: two events ---
        let mut prev = ledger(230, 2_400);
        prev.mining_rewards_atoms = 10 * Z0;
        prev.mining_rewards_immature_atoms = 5 * Z0;
        prev.immature_atoms = 5 * Z0;
        let mut cur = prev.clone();
        cur.scan_height = 231;
        cur.snapshot_at = 2_410;
        cur.mining_rewards_atoms = 15 * Z0; // +5 Z0 received (cumulative counter)
        cur.mining_rewards_immature_atoms = 2 * Z0; // sub-bucket dropped 5 Z0 -> 2 Z0
        cur.immature_atoms = 2 * Z0;
        cur.spendable_atoms = 3 * Z0;
        let evs = detect_ledger_events(&prev, &cur);
        assert_eq!(evs.len(), 2);
        let reward = evs.iter().find(|c| c.kind == AlertKind::MiningReward).expect("reward event");
        let mature = evs.iter().find(|c| c.kind == AlertKind::MiningRewardMatured).expect("maturity event");
        assert_eq!(reward.amount_z0.as_deref(), Some("5"));
        assert_eq!(mature.amount_z0.as_deref(), Some("3"));
    }

    #[test]
    fn ledger_no_events_on_decrease_rollback_or_reorg() {
        // Base pair: every positive delta present, so only the decreased counter suppresses.
        let mut prev = ledger(500, 5_000);
        prev.deposits_atoms = 10 * Z0;
        prev.mining_rewards_atoms = 10 * Z0;
        prev.staking_rewards_atoms = 5 * Z0;
        prev.mining_rewards_immature_atoms = 4 * Z0;
        prev.staking_rewards_immature_atoms = 2 * Z0;
        prev.immature_atoms = 6 * Z0;
        prev.spendable_atoms = 20 * Z0;
        prev.bonded_atoms = 100 * Z0;
        prev.bond_count = 1;
        let mut cur = prev.clone();
        cur.scan_height = 501;
        cur.snapshot_at = 5_100;
        cur.deposits_atoms = 15 * Z0;
        cur.mining_rewards_atoms = 12 * Z0;
        cur.staking_rewards_atoms = 6 * Z0;
        cur.mining_rewards_immature_atoms = Z0;
        cur.staking_rewards_immature_atoms = 0;
        cur.immature_atoms = Z0;
        cur.spendable_atoms = 31 * Z0;
        cur.bonded_atoms = 200 * Z0;
        cur.bond_count = 2;
        let ok = detect_ledger_events(&prev, &cur);
        assert_eq!(ok.len(), 5, "deposit + mining_reward + staking_reward + mining_mature + staking_mature");
        assert!(ok.iter().all(|c| c.amount_z0.as_deref().map(|a| !a.starts_with('-')).unwrap_or(true)));

        // Lower scan height → reorg rollback → no events at all.
        let mut m = cur.clone();
        m.scan_height = 499;
        assert!(detect_ledger_events(&prev, &m).is_empty(), "height rollback");
        let mut m = cur.clone();
        m.scan_height = 500; // same height is fine (same-block re-report)
        assert_eq!(detect_ledger_events(&prev, &m).len(), 5);

        // Each monotonic counter decrease → no events.
        let mut m = cur.clone();
        m.deposits_atoms = 9 * Z0;
        assert!(detect_ledger_events(&prev, &m).is_empty(), "deposits decreased");
        let mut m = cur.clone();
        m.mining_rewards_atoms = 9 * Z0;
        assert!(detect_ledger_events(&prev, &m).is_empty(), "mining_rewards decreased");
        let mut m = cur.clone();
        m.staking_rewards_atoms = 4 * Z0;
        assert!(detect_ledger_events(&prev, &m).is_empty(), "staking_rewards decreased");
        // A spendable decrease is legitimate (a send or bond lowers it) and is NOT a rollback
        // signal: simultaneous incoming events must still be reported.
        let mut m = cur.clone();
        m.spendable_atoms = 19 * Z0;
        assert_eq!(detect_ledger_events(&prev, &m).len(), 5, "spendable decrease is not a rollback");
        let mut m = cur.clone();
        m.bonded_atoms = 99 * Z0;
        assert!(detect_ledger_events(&prev, &m).is_empty(), "bonded decreased");
        let mut m = cur.clone();
        m.bond_count = 0;
        assert!(detect_ledger_events(&prev, &m).is_empty(), "bond_count decreased");

        // The reward-immature counters are the maturity signal, not a rollback: their decline
        // (with the matching drain of immature_atoms and a spendable increase) still emits.
        let mut p2 = ledger(600, 6_000);
        p2.mining_rewards_immature_atoms = 3 * Z0;
        p2.immature_atoms = 3 * Z0;
        p2.spendable_atoms = 5 * Z0;
        let mut c2 = p2.clone();
        c2.scan_height = 601;
        c2.snapshot_at = 6_100;
        c2.mining_rewards_immature_atoms = 0;
        c2.immature_atoms = 0;
        c2.spendable_atoms = 8 * Z0;
        let evs = detect_ledger_events(&p2, &c2);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, AlertKind::MiningRewardMatured);
    }

    #[test]
    fn ledger_same_block_aggregates_and_rescan_corrects() {
        // Deltas between two Live observations aggregate: one event per kind, aggregate amount.
        let mut base = ledger(700, 7_000);
        base.deposits_atoms = 10 * Z0;
        base.spendable_atoms = 10 * Z0;
        let mut cur = base.clone();
        cur.scan_height = 702; // two blocks later
        cur.snapshot_at = 7_120;
        cur.deposits_atoms = 35 * Z0; // +25 Z0 aggregate
        cur.spendable_atoms = 35 * Z0;
        let evs = detect_ledger_events(&base, &cur);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, AlertKind::Deposit);
        assert_eq!(evs[0].amount_z0.as_deref(), Some("25"));
        assert_eq!(evs[0].id, ledger_event_id("deposit", 702, 10 * Z0, 35 * Z0));

        // The scanner re-reports the SAME block with a higher counter: counter_after differs →
        // new id → corrective event for the increment only (never a repeat of the old amount).
        let mut fixed = cur.clone();
        fixed.deposits_atoms = 40 * Z0; // +5 Z0 correction
        fixed.spendable_atoms = 40 * Z0;
        fixed.snapshot_at = 7_130;
        let evs2 = detect_ledger_events(&cur, &fixed);
        assert_eq!(evs2.len(), 1);
        assert_eq!(evs2[0].kind, AlertKind::Deposit);
        assert_eq!(evs2[0].amount_z0.as_deref(), Some("5"), "only the increment");
        assert_eq!(evs2[0].id, ledger_event_id("deposit", 702, 35 * Z0, 40 * Z0));
        assert_ne!(evs2[0].id, evs[0].id, "same height, different counter_after → new id");
        assert_eq!(evs[0].id, ledger_event_id("deposit", 702, 10 * Z0, 35 * Z0), "old id unchanged");
        // Re-observing the identical snapshot produces nothing (no duplicate).
        assert!(detect_ledger_events(&fixed, &fixed).is_empty());

        // Deterministic order for a multi-kind observation: sorted by (at, id).
        let mut multi = base.clone();
        multi.scan_height = 703;
        multi.snapshot_at = 7_200;
        multi.deposits_atoms = 20 * Z0;
        multi.mining_rewards_atoms = 4 * Z0;
        multi.mining_rewards_immature_atoms = 4 * Z0;
        multi.staking_rewards_atoms = Z0;
        multi.staking_rewards_immature_atoms = Z0;
        multi.immature_atoms = 5 * Z0;
        multi.spendable_atoms = 30 * Z0;
        let evs3 = detect_ledger_events(&base, &multi);
        assert_eq!(evs3.len(), 3);
        let ids: Vec<&str> = evs3.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                ledger_event_id("deposit", 703, 10 * Z0, 20 * Z0),
                ledger_event_id("mining_reward", 703, 0, 4 * Z0),
                ledger_event_id("staking_reward", 703, 0, Z0),
            ]
        );
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(ids, sorted, "sorted by (at, id)");
        assert_eq!(detect_ledger_events(&base, &multi), evs3, "same input → same output and order");
    }

    #[test]
    fn ledger_total_immature_drop_without_split_is_never_guessed() {
        // A v1 snapshot without the per-kind split: total immature drops on a confirming
        // deposit or a reward maturity indistinguishably. Never guess a kind (review fix).
        let mut prev = ledger(300, 3_000);
        prev.mining_rewards_atoms = 10 * Z0;
        prev.immature_atoms = 6 * Z0;
        prev.spendable_atoms = 5 * Z0;
        let mut cur = prev.clone();
        cur.scan_height = 301;
        cur.snapshot_at = 3_100;
        cur.immature_atoms = 2 * Z0;
        cur.spendable_atoms = 9 * Z0;
        assert!(detect_ledger_events(&prev, &cur).is_empty(), "ambiguous total drop: mining-only must not guess");

        let mut prev_s = ledger(300, 3_000);
        prev_s.staking_rewards_atoms = 3 * Z0;
        prev_s.immature_atoms = 3 * Z0 + 25_000_000;
        let mut cur_s = prev_s.clone();
        cur_s.scan_height = 301;
        cur_s.snapshot_at = 3_100;
        cur_s.immature_atoms = 0;
        cur_s.spendable_atoms = 3 * Z0 + 25_000_000;
        assert!(detect_ledger_events(&prev_s, &cur_s).is_empty(), "ambiguous total drop: staking-only must not guess");

        let mut prev_b = prev.clone();
        prev_b.staking_rewards_atoms = 3 * Z0;
        let mut cur_b = cur.clone();
        cur_b.staking_rewards_atoms = 3 * Z0;
        assert!(detect_ledger_events(&prev_b, &cur_b).is_empty(), "ambiguous: both non-zero");
        let mut prev_z = ledger(300, 3_000);
        prev_z.immature_atoms = 5 * Z0;
        let mut cur_z = prev_z.clone();
        cur_z.scan_height = 301;
        cur_z.snapshot_at = 3_100;
        cur_z.immature_atoms = Z0;
        cur_z.spendable_atoms = 4 * Z0;
        assert!(detect_ledger_events(&prev_z, &cur_z).is_empty(), "ambiguous: both zero");

        // With the per-kind split populated (the shipped scanner's single-reward-kind case) a
        // sub-bucket drop is a real maturity.
        let mut prev_n = ledger(300, 3_000);
        prev_n.mining_rewards_atoms = 10 * Z0;
        prev_n.mining_rewards_immature_atoms = 3 * Z0;
        prev_n.immature_atoms = 3 * Z0;
        let mut cur_n = prev_n.clone();
        cur_n.scan_height = 301;
        cur_n.snapshot_at = 3_100;
        cur_n.mining_rewards_immature_atoms = 0;
        cur_n.immature_atoms = 0;
        cur_n.spendable_atoms = 3 * Z0;
        let evs_n = detect_ledger_events(&prev_n, &cur_n);
        assert_eq!(evs_n.len(), 1);
        assert_eq!(evs_n[0].kind, AlertKind::MiningRewardMatured);
        assert_eq!(evs_n[0].amount_z0.as_deref(), Some("3"));
        assert_eq!(evs_n[0].id, ledger_event_id("mining_mature", 301, 3 * Z0, 0));
    }

    #[test]
    fn autostake_proposal_confirmed_failed_dedupe() {
        let bond = 100 * Z0;
        let mut hw = AutostakeHw::default();
        // Proposal queued: intent id 7, Proposed → one autostake_proposal:intent:7.
        let mut view = AutostakeView { pending: Some(pending(7, "proposed", 1_000, bond)), history: vec![] };
        let evs = detect_autostake_events(&view, &mut hw);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, AlertKind::AutostakeProposal);
        assert_eq!(evs[0].id, "autostake_proposal:intent:7");
        assert_eq!(evs[0].at, 1_000);
        assert_eq!(evs[0].amount_z0.as_deref(), Some("100"));
        assert_eq!(hw, AutostakeHw { proposal_hw: 7, result_hw: 0 });
        // Second tick with the same view: nothing new.
        assert!(detect_autostake_events(&view, &mut hw).is_empty());
        assert_eq!(hw, AutostakeHw { proposal_hw: 7, result_hw: 0 });

        // Confirmed: pending gone, confirmed history entry for id 7 → bond_confirmed:intent:7.
        view.pending = None;
        view.history.push(hist(7, "confirmed", 1_200, bond));
        let evs = detect_autostake_events(&view, &mut hw);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, AlertKind::BondConfirmed);
        assert_eq!(evs[0].id, "bond_confirmed:intent:7");
        assert_eq!(evs[0].at, 1_200);
        assert_eq!(evs[0].amount_z0.as_deref(), Some("100"));
        assert_eq!(hw, AutostakeHw { proposal_hw: 7, result_hw: 7 });
        // Re-confirm at a new height (same history entry updated in place): nothing.
        assert!(detect_autostake_events(&view, &mut hw).is_empty());
        // Even a (never-appended) duplicate confirmed entry for the same id is blocked.
        view.history.push(hist(7, "confirmed", 1_500, bond));
        assert!(detect_autostake_events(&view, &mut hw).is_empty());
        assert_eq!(hw.result_hw, 7);
        view.history.pop();

        // Failed attempt id 8 → bond_failed:intent:8.
        view.history.push(hist(8, "failed", 1_600, 50 * Z0));
        let evs = detect_autostake_events(&view, &mut hw);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, AlertKind::BondFailed);
        assert_eq!(evs[0].id, "bond_failed:intent:8");
        assert_eq!(evs[0].at, 1_600);
        assert_eq!(evs[0].amount_z0.as_deref(), Some("50"));
        assert_eq!(hw, AutostakeHw { proposal_hw: 7, result_hw: 8 });

        // Stopped intent id 9 advances result_hw with no event.
        view.history.push(hist(9, "stopped", 1_700, bond));
        assert!(detect_autostake_events(&view, &mut hw).is_empty());
        assert_eq!(hw, AutostakeHw { proposal_hw: 7, result_hw: 9 });
        // A later lower-id result below the watermark is never emitted (high-water mark).
        view.history.push(hist(5, "failed", 1_750, bond));
        assert!(detect_autostake_events(&view, &mut hw).is_empty(), "id below the watermark is suppressed");
        assert_eq!(hw, AutostakeHw { proposal_hw: 7, result_hw: 9 });
        view.history.pop();

        // Failed id 10 with zero amount → no amount string.
        view.history.push(hist(10, "failed", 1_800, 0));
        let evs = detect_autostake_events(&view, &mut hw);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].id, "bond_failed:intent:10");
        assert_eq!(evs[0].amount_z0, None);
        assert_eq!(hw, AutostakeHw { proposal_hw: 7, result_hw: 10 });
        // Second tick with the same view → zero new.
        assert!(detect_autostake_events(&view, &mut hw).is_empty());

        // Watermark persists across a JSON restart: ingest, persist, reload → no events.
        let mut st = OutboxState::default();
        st.autostake = hw;
        assert_eq!(st.ingest(evs, 1_900), 1);
        let st2 = OutboxState::from_json(&st.to_json()).unwrap();
        let mut hw2 = st2.autostake;
        assert!(detect_autostake_events(&view, &mut hw2).is_empty(), "watermark survives to_json/from_json");
        assert_eq!(hw2, hw);
    }

    #[test]
    fn autostake_approved_pending_advances_proposal_watermark() {
        // An approved (not yet Proposed-notified) pending intent emits nothing but advances the
        // proposal watermark, so it can never emit a stale proposal event later.
        let mut hw = AutostakeHw::default();
        let view = AutostakeView { pending: Some(pending(12, "approved", 2_000, 100 * Z0)), history: vec![] };
        assert!(detect_autostake_events(&view, &mut hw).is_empty());
        assert_eq!(hw, AutostakeHw { proposal_hw: 12, result_hw: 0 });
        let stale = AutostakeView { pending: Some(pending(12, "proposed", 2_000, 100 * Z0)), history: vec![] };
        assert!(detect_autostake_events(&stale, &mut hw).is_empty(), "no stale proposal after approval");

        // Only "proposed" emits; every other pending state (incl. ambiguous ones) is silent and
        // advances the proposal watermark.
        for st in ["approved", "submitting", "broadcast", "pending", "unknown", "cancelled", "stopped", "confirmed", "failed"] {
            let mut h = AutostakeHw::default();
            let v = AutostakeView { pending: Some(pending(3, st, 10, 100 * Z0)), history: vec![] };
            let evs = detect_autostake_events(&v, &mut h);
            assert!(evs.is_empty(), "state {st} emits nothing");
            assert_eq!(h.proposal_hw, 3, "any pending state advances the proposal watermark ({st})");
        }
        // Case-insensitive state match.
        let mut h = AutostakeHw::default();
        let v = AutostakeView { pending: Some(pending(4, "PROPOSED", 10, 100 * Z0)), history: vec![] };
        assert_eq!(detect_autostake_events(&v, &mut h).len(), 1);
        // Pending intent without a valid id (0) is ignored.
        let mut h0 = AutostakeHw::default();
        let v0 = AutostakeView { pending: Some(pending(0, "proposed", 10, 100 * Z0)), history: vec![] };
        assert!(detect_autostake_events(&v0, &mut h0).is_empty());
        assert_eq!(h0, AutostakeHw::default());

        // Non-result history states emit nothing but advance the result watermark.
        let mut hw2 = AutostakeHw::default();
        let v = AutostakeView {
            pending: None,
            history: vec![hist(4, "cancelled", 50, 100 * Z0), hist(5, "unknown", 60, 0), hist(6, "CONFIRMED", 70, 100 * Z0)],
        };
        let evs = detect_autostake_events(&v, &mut hw2);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].id, "bond_confirmed:intent:6");
        assert_eq!(hw2, AutostakeHw { proposal_hw: 0, result_hw: 6 });

        // Multiple new results in one tick are ordered by (at, id).
        let mut hw3 = AutostakeHw::default();
        let v = AutostakeView {
            pending: None,
            history: vec![hist(8, "confirmed", 30, 100 * Z0), hist(7, "failed", 20, 100 * Z0)],
        };
        let evs = detect_autostake_events(&v, &mut hw3);
        let ids: Vec<&str> = evs.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["bond_failed:intent:7", "bond_confirmed:intent:8"]);
        assert_eq!(hw3, AutostakeHw { proposal_hw: 0, result_hw: 8 });
    }

    #[test]
    fn autostake_watermark_baseline_skips_history() {
        let view = AutostakeView {
            pending: Some(pending(3, "proposed", 100, 100 * Z0)),
            history: vec![hist(1, "confirmed", 10, 100 * Z0), hist(2, "failed", 20, 100 * Z0), hist(2, "stopped", 21, 0)],
        };
        assert_eq!(autostake_baseline_hw(&view), AutostakeHw { proposal_hw: 3, result_hw: 2 });
        let mut st = OutboxState::default();
        let mon = sample(true, true, false, "unreachable", 50);
        st.baseline(None, &view, &mon, 50);
        assert_eq!(st.autostake, AutostakeHw { proposal_hw: 3, result_hw: 2 });
        assert_eq!(st.baseline_at, 50);
        assert_eq!(st.seq, 0);
        assert!(st.outbox.is_empty() && st.history.is_empty());
        // Detection right after the baseline: zero events.
        let mut hw = st.autostake;
        assert!(detect_autostake_events(&view, &mut hw).is_empty());
        // Later history entries id 4 and 5 → events only for the new ids.
        let later = AutostakeView {
            pending: None,
            history: vec![
                hist(1, "confirmed", 10, 100 * Z0),
                hist(2, "failed", 20, 100 * Z0),
                hist(4, "confirmed", 300, 100 * Z0),
                hist(5, "confirmed", 400, 100 * Z0),
            ],
        };
        let mut hw2 = st.autostake;
        let evs = detect_autostake_events(&later, &mut hw2);
        let ids: Vec<&str> = evs.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["bond_confirmed:intent:4", "bond_confirmed:intent:5"]);
        assert_eq!(hw2, AutostakeHw { proposal_hw: 3, result_hw: 5 });
    }

    #[test]
    fn monitor_red_fires_once_grace_for_yellow_recovery_once() {
        // Baseline while down/red: no event; failing cleared; down_since latched; episode 0.
        let mut st = MonitorState::default();
        let red0 = sample(true, false, true, "disconnected", 1_000);
        st.apply_baseline(&red0);
        assert_eq!(st.phase, "down");
        assert!(!st.failing);
        assert!(!st.is_failing());
        assert_eq!(st.down_since, 1_000);
        assert_eq!(st.episode, 0);
        assert_eq!(st.reason, "");
        // Next red tick: one monitor_failed:<episode>:disconnected → episode 1.
        let c = detect_monitor_event(&mut st, &sample(true, false, true, "disconnected", 1_010)).unwrap();
        assert_eq!(c.kind, AlertKind::MonitorFailed);
        assert_eq!(c.id, "monitor_failed:1:disconnected");
        assert_eq!(c.at, 1_010);
        assert_eq!(c.amount_z0, None);
        assert!(st.failing && st.is_failing());
        assert_eq!(st.episode, 1);
        assert_eq!(st.reason, "disconnected");
        // Repeated down samples (red or yellow): no further failure events.
        assert!(detect_monitor_event(&mut st, &sample(true, false, true, "disconnected", 1_020)).is_none());
        assert!(detect_monitor_event(&mut st, &sample(true, false, false, "fork", 2_000)).is_none());
        assert!(detect_monitor_event(&mut st, &sample(true, false, true, "no_snapshot", 5_000)).is_none());
        assert_eq!(st.episode, 1);
        assert_eq!(st.reason, "disconnected", "reason stays the notified reason while failing");
        // Live clears the episode: one monitor_recovered:<episode>.
        let r = detect_monitor_event(&mut st, &sample(true, true, false, "unreachable", 6_000)).unwrap();
        assert_eq!(r.kind, AlertKind::MonitorRecovered);
        assert_eq!(r.id, "monitor_recovered:1");
        assert_eq!(r.at, 6_000);
        assert_eq!(r.amount_z0, None);
        assert!(!st.failing);
        assert_eq!(st.phase, "live");
        assert_eq!(st.down_since, 0);
        assert_eq!(st.reason, "");
        // Live again → nothing.
        assert!(detect_monitor_event(&mut st, &sample(true, true, false, "unreachable", 6_010)).is_none());

        // Yellow (non-red) state: tolerated for 599 s, fires at 600 s of continuous non-Live.
        let mut y = MonitorState::default();
        y.apply_baseline(&sample(true, true, false, "unreachable", 10_000)); // live baseline
        assert_eq!(y.phase, "live");
        assert!(detect_monitor_event(&mut y, &sample(true, false, false, "behind_node", 10_100)).is_none());
        assert_eq!(y.phase, "down");
        assert_eq!(y.down_since, 10_100);
        assert!(detect_monitor_event(&mut y, &sample(true, false, false, "behind_node", 10_100 + 599)).is_none());
        assert!(!y.failing);
        assert_eq!(y.episode, 0);
        let f = detect_monitor_event(&mut y, &sample(true, false, false, "behind_node", 10_100 + 600)).unwrap();
        assert_eq!(f.kind, AlertKind::MonitorFailed);
        assert_eq!(f.id, "monitor_failed:1:behind_node");
        assert_eq!(f.at, 10_700, "fires exactly at down_since + 600 s");
        assert!(y.failing);
        assert_eq!(y.episode, 1);
        // Other yellow reasons do not reset the continuous-down clock while failing.
        assert!(detect_monitor_event(&mut y, &sample(true, false, false, "expired", 11_400)).is_none());
        // Live → recovered.
        let rec = detect_monitor_event(&mut y, &sample(true, true, false, "unreachable", 11_500)).unwrap();
        assert_eq!(rec.id, "monitor_recovered:1");
        assert_eq!(rec.at, 11_500);

        // Yellow bouncing back to Live resets down_since: a later yellow spell needs its own 600 s.
        let mut b = MonitorState::default();
        b.apply_baseline(&sample(true, false, false, "fork", 20_000)); // baseline down/yellow
        assert_eq!(b.phase, "down");
        assert_eq!(b.down_since, 20_000);
        assert!(detect_monitor_event(&mut b, &sample(true, false, false, "fork", 20_500)).is_none());
        assert!(
            detect_monitor_event(&mut b, &sample(true, true, false, "unreachable", 20_700)).is_none(),
            "no failure was notified → no recovery event"
        );
        assert_eq!(b.phase, "live");
        assert_eq!(b.down_since, 0);
        assert!(!b.failing);
        assert_eq!(b.episode, 0);
        assert!(detect_monitor_event(&mut b, &sample(true, false, false, "fork", 30_000)).is_none());
        assert_eq!(b.down_since, 30_000, "new down clock starts at 30_000");
        assert!(detect_monitor_event(&mut b, &sample(true, false, false, "fork", 30_599)).is_none());
        let f2 = detect_monitor_event(&mut b, &sample(true, false, false, "fork", 30_600)).unwrap();
        assert_eq!(f2.id, "monitor_failed:1:fork");
        // Red after a notified yellow episode (while still failing) → still none.
        assert!(detect_monitor_event(&mut b, &sample(true, false, true, "disconnected", 30_700)).is_none());
        assert_eq!(b.episode, 1);

        // Watch off → phase off, failing cleared, no events (episode kept for unique ids).
        assert!(detect_monitor_event(&mut b, &sample(false, false, false, "disabled", 31_000)).is_none());
        assert_eq!(b.phase, "off");
        assert!(!b.failing);
        assert_eq!(b.down_since, 0);
        assert_eq!(b.episode, 1);
        assert!(detect_monitor_event(&mut b, &sample(false, false, true, "disabled", 31_100)).is_none());
        assert_eq!(b.phase, "off");

        // Red episode after recovery gets episode + 1 (fresh dedupe id per episode).
        let mut e = MonitorState::default();
        e.apply_baseline(&sample(true, true, false, "unreachable", 40_000));
        assert!(detect_monitor_event(&mut e, &sample(true, true, false, "unreachable", 40_100)).is_none());
        let f1 = detect_monitor_event(&mut e, &sample(true, false, true, "unreadable", 40_200)).unwrap();
        assert_eq!(f1.id, "monitor_failed:1:unreadable");
        let r1 = detect_monitor_event(&mut e, &sample(true, true, false, "unreachable", 40_300)).unwrap();
        assert_eq!(r1.id, "monitor_recovered:1");
        let f2 = detect_monitor_event(&mut e, &sample(true, false, true, "disconnected", 40_400)).unwrap();
        assert_eq!(f2.id, "monitor_failed:2:disconnected", "episode increments per notified failure");
        let r2 = detect_monitor_event(&mut e, &sample(true, true, false, "unreachable", 40_500)).unwrap();
        assert_eq!(r2.id, "monitor_recovered:2");
        assert_eq!(e.episode, 2);

        // Baseline of a live sample: phase live, down_since 0, failing cleared, episode kept.
        let mut lb = MonitorState { phase: "down".to_string(), failing: true, down_since: 5, episode: 4, reason: "fork".to_string() };
        lb.apply_baseline(&sample(true, true, false, "unreachable", 50_000));
        assert_eq!(lb.phase, "live");
        assert!(!lb.failing);
        assert_eq!(lb.down_since, 0);
        assert_eq!(lb.episode, 4);
        assert_eq!(lb.reason, "");
        // Baseline of a watch-off sample: phase off, down_since 0, episode kept.
        lb.apply_baseline(&sample(false, false, true, "disabled", 50_100));
        assert_eq!(lb.phase, "off");
        assert!(!lb.failing);
        assert_eq!(lb.down_since, 0);
        assert_eq!(lb.episode, 4);
    }

    #[test]
    fn monitor_reason_code_mapping() {
        assert_eq!(monitor_reason_code(false, false, "monitoring disabled"), "disabled");
        assert_eq!(monitor_reason_code(false, true, "disconnected"), "disabled");
        assert_eq!(monitor_reason_code(true, true, ""), "no_snapshot");
        assert_eq!(monitor_reason_code(true, false, "incoming-only view"), "incoming_only");
        assert_eq!(monitor_reason_code(true, false, "view data unreadable"), "unreadable");
        assert_eq!(monitor_reason_code(true, false, "full view key required"), "full_view_required");
        assert_eq!(monitor_reason_code(true, false, "disconnected"), "disconnected");
        assert_eq!(monitor_reason_code(true, false, "fork/orphaned scan"), "fork");
        assert_eq!(monitor_reason_code(true, false, "snapshot expired"), "expired");
        assert_eq!(monitor_reason_code(true, false, "scan behind node"), "behind_node");
        assert_eq!(monitor_reason_code(true, false, "scan ahead of node"), "ahead_of_node");
        assert_eq!(monitor_reason_code(true, false, "scan tip hash mismatch"), "tip_mismatch");
        assert_eq!(monitor_reason_code(true, false, "scan below last good height"), "below_last_good");
        // Case-insensitive on the known strings; unknown/empty → fail-safe red "unreadable".
        assert_eq!(monitor_reason_code(true, false, " Disconnected "), "disconnected");
        assert_eq!(monitor_reason_code(true, false, "something new"), "unreadable");
        assert_eq!(monitor_reason_code(true, false, ""), "unreadable");
        assert_eq!(MONITOR_REASON_CODES.len(), 12);
        for code in MONITOR_REASON_CODES {
            assert!(MONITOR_REASON_CODES.contains(&code));
        }
        for code in ["no_snapshot", "unreadable", "incoming_only", "full_view_required", "disconnected", "fork", "expired", "behind_node", "ahead_of_node", "tip_mismatch", "below_last_good", "disabled"] {
            assert!(MONITOR_REASON_CODES.contains(&code), "{code}");
        }
        // Dedupe id uses only the episode digits + the fixed code (never status text/heights).
        let mut st = MonitorState::default();
        let c = detect_monitor_event(&mut st, &sample(true, false, true, "behind_node", 7)).unwrap();
        assert_eq!(c.id, "monitor_failed:1:behind_node");
        assert!(!c.id.contains(' '));
        assert!(!c.id.contains("scan") && !c.id.contains("node "));
    }

    #[test]
    fn baseline_tick_emits_nothing_and_sets_observed() {
        let mut st = OutboxState::default();
        st.notifications = true;
        assert_eq!(st.baseline_at, 0, "a silent baseline is owed");
        let obs = ObservedLedger {
            scan_height: 58_301,
            snapshot_at: 1_700_000_000,
            deposits_atoms: 250 * Z0,
            spendable_atoms: 250 * Z0,
            mining_rewards_atoms: 10 * Z0,
            ..ObservedLedger::default()
        };
        let auto = AutostakeView {
            pending: Some(pending(2, "proposed", 900, 100 * Z0)),
            history: vec![hist(1, "confirmed", 800, 100 * Z0)],
        };
        let red = sample(true, false, true, "disconnected", 1_700_000_000);
        // Baseline tick: zero events, everything stored.
        st.baseline(Some(&obs), &auto, &red, 1_700_000_000);
        assert_eq!(st.seq, 0);
        assert!(st.outbox.is_empty() && st.history.is_empty() && st.seen.is_empty());
        assert_eq!(st.baseline_at, 1_700_000_000);
        assert_eq!(st.observed, Some(obs.clone()));
        assert_eq!(st.autostake, AutostakeHw { proposal_hw: 2, result_hw: 1 });
        assert_eq!(st.monitor.phase, "down");
        assert!(!st.monitor.failing);
        assert_eq!(st.monitor.down_since, 1_700_000_000);
        assert_eq!(st.monitor.episode, 0);
        assert_eq!(st.updated_at, 1_700_000_000);
        // The baseline call itself emitted nothing; autostake detection right after it is empty.
        let mut hw = st.autostake;
        assert!(detect_autostake_events(&auto, &mut hw).is_empty());
        // Next tick: still red → failure episode 1 (red fires on the tick AFTER the baseline);
        // the outbox holds one monitor_failed.
        let red2 = sample(true, false, true, "disconnected", 1_700_000_010);
        let mut cands2 = Vec::new();
        if let Some(c) = detect_monitor_event(&mut st.monitor, &red2) {
            cands2.push(c);
        }
        assert_eq!(st.ingest(cands2, 1_700_000_010), 1);
        assert_eq!(st.outbox[0].id, "monitor_failed:1:disconnected");
        assert_eq!(st.outbox[0].seq, 1);
        assert_eq!(st.outbox[0].kind, AlertKind::MonitorFailed);
        assert_eq!(st.outbox[0].amount_z0, None);
        assert_eq!(st.history.len(), 1);
        // Live tick → monitor_recovered:1 in the outbox as seq 2.
        let live = sample(true, true, false, "unreachable", 1_700_000_020);
        let rec = detect_monitor_event(&mut st.monitor, &live).unwrap();
        assert_eq!(rec.id, "monitor_recovered:1");
        assert_eq!(st.ingest(vec![rec], 1_700_000_020), 1);
        assert_eq!(st.outbox.len(), 2);
        assert_eq!(st.outbox[1].seq, 2);
        assert_eq!(st.outbox[1].kind, AlertKind::MonitorRecovered);
        // Replaying the live sample emits nothing; unchanged observed emits no ledger events.
        assert!(detect_monitor_event(&mut st.monitor, &live).is_none());
        assert!(detect_ledger_events(st.observed.as_ref().unwrap(), &obs).is_empty());
    }

    #[test]
    fn reset_for_disable_and_reenable() {
        let mut st = OutboxState::default();
        st.notifications = true;
        st.toggles.set(AlertKind::Deposit, false);
        st.ingest(
            vec![
                Candidate::new("deposit:1:aa", AlertKind::Deposit, 100, Some("5".to_string())),
                Candidate::new("monitor_failed:1:disconnected", AlertKind::MonitorFailed, 101, None),
            ],
            500,
        );
        st.acked_seq = 1;
        st.system_alerts = 1;
        st.permission = "granted".to_string();
        st.autostake = AutostakeHw { proposal_hw: 7, result_hw: 6 };
        st.observed = Some(ObservedLedger { scan_height: 10, snapshot_at: 500, ..ObservedLedger::default() });
        st.baseline_at = 500;
        st.monitor = MonitorState { phase: "down".to_string(), failing: true, down_since: 400, episode: 1, reason: "disconnected".to_string() };
        let json_before = st.to_json();
        st.reset_for_disable();
        assert_eq!(st.baseline_at, 0);
        assert!(st.observed.is_none());
        assert_eq!(st.monitor.phase, "off");
        assert!(!st.monitor.failing);
        assert_eq!(st.monitor.down_since, 0);
        assert_eq!(st.monitor.reason, "");
        assert_eq!(st.monitor.episode, 1, "episode kept so dedupe ids stay unique");
        // Everything else preserved.
        assert_eq!(st.history.len(), 2);
        assert_eq!(st.outbox.len(), 2);
        assert_eq!(st.seq, 2);
        assert_eq!(st.acked_seq, 1);
        assert_eq!(st.system_alerts, 1);
        assert_eq!(st.permission, "granted");
        assert_eq!(st.seen.len(), 2);
        assert_eq!(st.autostake, AutostakeHw { proposal_hw: 7, result_hw: 6 });
        assert!(!st.toggles.is_on(AlertKind::Deposit));
        assert_eq!(st.notifications, true);
        assert_ne!(st.to_json(), json_before);
        // Re-enable: silent baseline over the current red sample; the next tick fires episode 2.
        let red = sample(true, false, true, "disconnected", 600);
        let auto = AutostakeView::default();
        st.baseline(None, &auto, &red, 600);
        assert_eq!(st.baseline_at, 600);
        assert_eq!(st.monitor.phase, "down");
        assert!(!st.monitor.failing);
        assert_eq!(st.monitor.down_since, 600);
        assert_eq!(st.monitor.episode, 1);
        // Watermarks only move forward: a view with lower ids does not rewind them.
        let older = AutostakeView {
            pending: Some(pending(3, "proposed", 1, 100 * Z0)),
            history: vec![hist(2, "confirmed", 1, 100 * Z0)],
        };
        st.baseline(None, &older, &sample(false, false, false, "disabled", 610), 610);
        assert_eq!(st.autostake, AutostakeHw { proposal_hw: 7, result_hw: 6 }, "watermarks never move backwards");
        assert_eq!(st.monitor.phase, "off");
        assert_eq!(st.baseline_at, 610);
        let f = detect_monitor_event(&mut st.monitor, &sample(true, false, true, "disconnected", 620)).unwrap();
        assert_eq!(f.id, "monitor_failed:2:disconnected", "fresh episode id after re-enable");
    }

    #[test]
    fn ingest_assigns_monotonic_seq_and_dedupes() {
        let mut st = OutboxState::default();
        let c1 = Candidate::new("deposit:1:aa", AlertKind::Deposit, 100, Some("25".to_string()));
        let c2 = Candidate::new("mining_reward:1:bb", AlertKind::MiningReward, 101, Some("0.5".to_string()));
        let c3 = Candidate::new("monitor_failed:1:disconnected", AlertKind::MonitorFailed, 102, None);
        // Out-of-order input is sorted by (at, id) before seq assignment.
        assert_eq!(st.ingest(vec![c3.clone(), c1.clone(), c2.clone()], 500), 3);
        assert_eq!(st.seq, 3);
        let seqs: Vec<u64> = st.outbox.iter().map(|e| e.seq).collect();
        assert_eq!(seqs, vec![1, 2, 3]);
        let ids: Vec<&str> = st.outbox.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["deposit:1:aa", "mining_reward:1:bb", "monitor_failed:1:disconnected"]);
        assert_eq!(st.outbox[0].amount_z0.as_deref(), Some("25"));
        assert_eq!(st.outbox[2].amount_z0, None);
        assert_eq!(st.history.len(), 3);
        assert_eq!(st.history[0].kind, AlertKind::Deposit);
        assert_eq!(st.history[0].amount_z0.as_deref(), Some("25"));
        assert_eq!(st.history[0].address, None);
        assert_eq!(st.history[0].txid, None);
        assert_eq!(st.history[0].detail_extra, None);
        assert_eq!(
            st.seen,
            vec!["deposit:1:aa".to_string(), "mining_reward:1:bb".to_string(), "monitor_failed:1:disconnected".to_string()]
        );
        assert_eq!(st.updated_at, 500);
        // Replay of the same candidates → 0 added, seq unchanged (dedupe by id).
        assert_eq!(st.ingest(vec![c1.clone(), c2.clone(), c3.clone()], 600), 0);
        assert_eq!(st.seq, 3);
        assert_eq!(st.outbox.len(), 3);
        assert_eq!(st.updated_at, 500, "no change → updated_at untouched");
        // Duplicates inside one batch are accepted once.
        let c4 = Candidate::new("staking_reward:2:cc", AlertKind::StakingReward, 103, Some("1".to_string()));
        assert_eq!(st.ingest(vec![c4.clone(), c4.clone()], 700), 1);
        assert_eq!(st.seq, 4);
        // Empty / whitespace / control-char / over-long ids are skipped.
        let long_id = "x".repeat(161);
        let bad = vec![
            Candidate::new("", AlertKind::Deposit, 1, None),
            Candidate::new("   ", AlertKind::Deposit, 1, None),
            Candidate::new("bad id", AlertKind::Deposit, 1, None),
            Candidate::new("bad\nid", AlertKind::Deposit, 1, None),
            Candidate::new(long_id, AlertKind::Deposit, 1, None),
        ];
        assert_eq!(st.ingest(bad, 800), 0);
        assert_eq!(st.seq, 4);
        // Malformed amount → None (event still recorded); at == 0 falls back to now.
        let weird = Candidate::new("deposit:9:dd", AlertKind::Deposit, 0, Some("not-a-number".to_string()));
        assert_eq!(st.ingest(vec![weird], 900), 1);
        let last = st.outbox.last().unwrap();
        assert_eq!(last.amount_z0, None, "malformed amount sanitized to None");
        assert_eq!(last.at, 900, "at == 0 falls back to now");
        assert_eq!(st.seq, 5);
        assert_eq!(st.history.last().unwrap().at, 900);

        // events_after: after / limit / more / category toggles / trimmed_below.
        let (evs, more, trimmed) = st.events_after(0, 2, &AlertToggles::all_on());
        assert_eq!(evs.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![1, 2]);
        assert!(more);
        assert_eq!(trimmed, 1);
        let (evs, more, _) = st.events_after(2, 10, &AlertToggles::all_on());
        assert_eq!(evs.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![3, 4, 5]);
        assert!(!more);
        let (evs, more, _) = st.events_after(0, 0, &AlertToggles::all_on());
        assert!(evs.is_empty());
        assert!(more, "limit 0 still reports more when deliverable entries exist");
        // Category filter: deposit off → seq 1 and seq 5 are skipped.
        let mut t = AlertToggles::all_on();
        t.set(AlertKind::Deposit, false);
        let (evs, more, _) = st.events_after(0, 10, &t);
        assert_eq!(evs.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![2, 3, 4]);
        assert!(!more);
        let (evs, more, _) = st.events_after(0, 2, &t);
        assert_eq!(evs.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![2, 3]);
        assert!(more, "seq 4 deliverable beyond the cap");
        // after beyond all → empty, more false; trimmed_below is still the first retained seq.
        let (evs, more, trimmed) = st.events_after(100, 10, &AlertToggles::all_on());
        assert!(evs.is_empty() && !more);
        assert_eq!(trimmed, 1);
        // Master switch: deliverable_after returns nothing while notifications is off.
        assert!(!st.notifications);
        let (evs, more, trimmed) = st.deliverable_after(0, 10);
        assert!(evs.is_empty() && !more && trimmed == 1);
        st.notifications = true;
        let (evs, more, _) = st.deliverable_after(3, 10);
        assert_eq!(evs.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![4, 5]);
        assert!(!more);
        // pending_count: seq > acked_seq and enabled category.
        assert_eq!(st.pending_count(&AlertToggles::all_on()), 5);
        st.acked_seq = 3;
        assert_eq!(st.pending_count(&AlertToggles::all_on()), 2);
        assert_eq!(st.pending_count(&t), 1, "only seq 4 (staking) is non-deposit and > 3");
        // last_event_at.
        assert_eq!(st.last_event_at(), Some(900));
        // events_after tolerates manually unsorted storage: output is always ascending by seq.
        let mut shuffled = st.clone();
        shuffled.outbox.reverse();
        let (evs, more, trimmed) = shuffled.events_after(0, 3, &AlertToggles::all_on());
        assert_eq!(evs.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert!(more);
        assert_eq!(trimmed, 1);
    }

    #[test]
    fn outbox_history_seen_bounds_and_trimming() {
        let mut st = OutboxState::default();
        let total = 600u64;
        for i in 0..total {
            let c = Candidate::new(
                format!("deposit:{}:{:016x}", i + 1, i),
                AlertKind::Deposit,
                1_000 + i,
                Some("1".to_string()),
            );
            assert_eq!(st.ingest(vec![c], 2_000 + i), 1);
        }
        assert_eq!(st.seq, 600);
        assert_eq!(OUTBOX_MAX, 256);
        assert_eq!(HISTORY_MAX, 200);
        assert_eq!(SEEN_MAX, 512);
        assert_eq!(st.outbox.len(), 256, "outbox bounded to the newest 256");
        assert_eq!(st.outbox[0].seq, 345);
        assert_eq!(st.outbox.last().unwrap().seq, 600);
        assert_eq!(st.history.len(), 200, "history bounded to the newest 200");
        assert_eq!(st.history.last().unwrap().id, st.outbox.last().unwrap().id);
        assert_eq!(st.seen.len(), 512, "seen bounded to the newest 512");
        assert_eq!(st.seen.last().unwrap(), &st.outbox.last().unwrap().id);
        // trimmed_below = oldest retained seq.
        assert_eq!(st.trimmed_below(), 345);
        let (evs, more, trimmed) = st.events_after(0, 10, &AlertToggles::all_on());
        assert_eq!(evs.len(), 10);
        assert_eq!(evs[0].seq, 345);
        assert!(more);
        assert_eq!(trimmed, 345);
        assert!(0 + 1 < trimmed, "caller with after=0 missed trimmed events");
        // Reading everything after the last seq: empty, more=false.
        let (evs, more, _) = st.events_after(600, 10, &AlertToggles::all_on());
        assert!(evs.is_empty() && !more);
        // Empty outbox → trimmed_below = seq + 1.
        let empty = OutboxState::default();
        assert_eq!(empty.trimmed_below(), 1);
        // Survives a JSON round trip with the same bounds and cursor values.
        let back = OutboxState::from_json(&st.to_json()).unwrap();
        assert_eq!(back.outbox.len(), 256);
        assert_eq!(back.history.len(), 200);
        assert_eq!(back.seen.len(), 512);
        assert_eq!(back.seq, 600);
        assert_eq!(back.trimmed_below(), 345);
    }

    #[test]
    fn outbox_state_json_round_trip_and_v1_tolerance() {
        // Fully populated v2 state.
        let mut st = OutboxState::default();
        assert_eq!(st.version, 2);
        st.notifications = true;
        st.permission = "granted".to_string();
        st.system_blocked = false;
        st.permission_at = 1_700_000_050;
        st.toggles.set(AlertKind::Deposit, false);
        st.toggles.set(AlertKind::MonitorRecovered, false);
        st.seq = 2;
        st.acked_seq = 1;
        st.system_alerts = 1;
        st.duplicates = 2;
        st.outbox = vec![
            OutboxEvent { seq: 1, id: "deposit:58301:0123456789abcdef".to_string(), kind: AlertKind::Deposit, at: 1_700_000_000, amount_z0: Some("25".to_string()) },
            OutboxEvent { seq: 2, id: "monitor_failed:1:disconnected".to_string(), kind: AlertKind::MonitorFailed, at: 1_700_000_010, amount_z0: None },
        ];
        st.history = vec![
            AlertEvent { id: "deposit:58301:0123456789abcdef".to_string(), kind: AlertKind::Deposit, at: 1_700_000_000, amount_z0: Some("25".to_string()), address: None, txid: None, detail_extra: None },
            AlertEvent { id: "monitor_failed:1:disconnected".to_string(), kind: AlertKind::MonitorFailed, at: 1_700_000_010, amount_z0: None, address: None, txid: None, detail_extra: None },
        ];
        st.seen = vec!["deposit:58301:0123456789abcdef".to_string(), "monitor_failed:1:disconnected".to_string()];
        st.baseline_at = 1_700_000_000;
        st.observed = Some(ObservedLedger {
            scan_height: 58_301,
            snapshot_at: 1_700_000_000,
            deposits_atoms: 25 * Z0,
            spendable_atoms: 25 * Z0,
            ..ObservedLedger::default()
        });
        st.monitor = MonitorState { phase: "down".to_string(), failing: true, down_since: 1_700_000_000, episode: 1, reason: "disconnected".to_string() };
        st.autostake = AutostakeHw { proposal_hw: 7, result_hw: 6 };
        st.updated_at = 1_700_000_060;
        let json = st.to_json();
        // Exact deterministic framing/keys.
        for key in [
            "\"version\":2",
            "\"notifications\":true",
            "\"categories\":{",
            "\"permission\":\"granted\"",
            "\"system_blocked\":false",
            "\"permission_at\":1700000050",
            "\"system_alerts\":1",
            "\"duplicates\":2",
            "\"seq\":2",
            "\"acked_seq\":1",
            "\"outbox\":[",
            "\"history\":[",
            "\"seen\":[",
            "\"baseline_at\":1700000000",
            "\"observed\":{",
            "\"monitor\":{",
            "\"autostake\":{",
            "\"updated_at\":1700000060",
        ] {
            assert!(json.contains(key), "missing {key} in {json}");
        }
        assert!(json.contains("\"observed\":{\"scan_height\":58301,\"snapshot_at\":1700000000,\"deposits_atoms\":\"2500000000\""), "{json}");
        assert!(json.contains("\"categories\":{\"deposit\":false,\"mining_mature\":true"), "{json}");
        assert!(
            json.contains("{\"seq\":1,\"id\":\"deposit:58301:0123456789abcdef\",\"kind\":\"deposit\",\"at\":1700000000,\"amount_z0\":\"25\"}"),
            "{json}"
        );
        assert!(
            json.contains("{\"seq\":2,\"id\":\"monitor_failed:1:disconnected\",\"kind\":\"monitor_failed\",\"at\":1700000010,\"amount_z0\":null}"),
            "{json}"
        );
        assert!(
            json.contains("{\"id\":\"deposit:58301:0123456789abcdef\",\"kind\":\"deposit\",\"at\":1700000000,\"amount_z0\":\"25\"}"),
            "{json}"
        );
        assert!(json.contains("\"monitor\":{\"phase\":\"down\",\"failing\":true,\"down_since\":1700000000,\"episode\":1,\"reason\":\"disconnected\"}"), "{json}");
        assert!(json.contains("\"autostake\":{\"proposal_hw\":7,\"result_hw\":6}"), "{json}");
        assert!(!json.contains("address") && !json.contains("txid") && !json.contains("detail_extra"), "{json}");
        // Round trip exact and deterministic.
        let back = OutboxState::from_json(&json).unwrap();
        assert_eq!(back, st);
        assert_eq!(back.to_json(), json, "deterministic key order");
        assert_eq!(st.version, 2);

        // Minimal v1 doc (same shape as the existing main.rs test writes): defaults for missing fields.
        let v1 = r#"{"version":1,"notifications":false,"permission":"denied","system_blocked":true,"duplicates":2,"system_alerts":0,
            "history":[
              {"id":"evt-1","kind":"deposit","at":1700000000,"amount_z0":"123.45678901","title":"secret title","body":"secret body z0addr txid"},
              {"id":"evt-1","kind":"deposit","at":1700000001,"amount_z0":"9"},
              {"id":"evt-2","kind":"bond_confirmed","at":1700000002,"amount_z0":"100"},
              {"id":"evt-3","kind":"restart","at":1700000003},
              {"id":"evt-4","kind":"monitor_failed","at":1700000004}
            ]}"#;
        let s1 = OutboxState::from_json(v1).unwrap();
        assert_eq!(s1.version, 2);
        assert!(!s1.notifications);
        assert_eq!(s1.permission, "denied");
        assert!(s1.system_blocked);
        assert_eq!(s1.duplicates, 2);
        assert_eq!(s1.toggles, AlertToggles::all_on(), "v1 missing categories → all true");
        assert!(s1.outbox.is_empty());
        assert_eq!(s1.seq, 0);
        assert_eq!(s1.acked_seq, 0);
        assert_eq!(s1.baseline_at, 0, "v1 → silent baseline owed");
        assert!(s1.observed.is_none());
        assert_eq!(s1.monitor.phase, "off");
        assert_eq!(s1.history.len(), 4, "restart marker skipped; both stored evt-1 entries kept as stored");
        assert_eq!(s1.history[0].id, "evt-1");
        assert_eq!(s1.history[0].kind, AlertKind::Deposit);
        assert_eq!(s1.history[0].amount_z0.as_deref(), Some("123.45678901"));
        assert_eq!(s1.history[2].kind, AlertKind::BondConfirmed);
        assert_eq!(s1.history[3].kind, AlertKind::MonitorFailed);
        assert_eq!(s1.history[3].amount_z0, None);
        // Fields the v1 doc does not carry (title/body/address/txid) never survive re-serialization.
        let j1 = s1.to_json();
        assert!(!j1.contains("secret title") && !j1.contains("z0addr") && !j1.contains("evt-3"), "{j1}");
        assert!(j1.contains("\"amount_z0\":\"123.45678901\""));
        // A minimal non-versioned v1 doc (only notifications/permission) also loads.
        let s_min = OutboxState::from_json(r#"{"notifications":true,"permission":"GRANTED"}"#).unwrap();
        assert!(s_min.notifications);
        assert_eq!(s_min.permission, "granted");
        assert_eq!(s_min.toggles, AlertToggles::all_on());
        // Unknown permission → unknown; partial categories + non-bool → defaults.
        let s_odd = OutboxState::from_json(r#"{"permission":"bogus","categories":{"deposit":false,"staking_reward":"x","nope":false}}"#).unwrap();
        assert_eq!(s_odd.permission, "unknown");
        assert!(!s_odd.toggles.is_on(AlertKind::Deposit));
        assert!(s_odd.toggles.is_on(AlertKind::StakingReward));
        // Corrupt inputs → Err.
        assert!(OutboxState::from_json("not json").is_err());
        assert!(OutboxState::from_json("[]").is_err());
        assert!(OutboxState::from_json("null").is_err());
        assert!(OutboxState::from_json(r#"{"version":3}"#).is_err());
        assert!(OutboxState::from_json(r#"{"version":"2"}"#).is_err());
        assert!(OutboxState::from_json(r#"{"seq":1"#).is_err());
        assert!(ObservedLedger::from_json("[]").is_err());
        assert!(ObservedLedger::from_json(r#"{"deposits_atoms":"abc"}"#).is_err());
        assert!(ObservedLedger::from_json(r#"{"scan_height":"12"}"#).is_err());
        // Malformed observed inside a doc → None (silent re-baseline), never a fabricated delta;
        // acked_seq is clamped to seq.
        let s_badobs = OutboxState::from_json(r#"{"version":2,"baseline_at":5,"observed":{"deposits_atoms":"oops"},"acked_seq":99}"#).unwrap();
        assert!(s_badobs.observed.is_none());
        assert_eq!(s_badobs.acked_seq, 0, "acked_seq clamped to seq");
        // Malformed outbox entries skipped; duplicate seq kept once; order normalized ascending;
        // a stored seq beyond `seq` raises the issued cursor.
        let s_out = OutboxState::from_json(r#"{"version":2,"seq":1,"outbox":[
            {"seq":5,"id":"deposit:5:aaaaaaaaaaaaaaaa","kind":"deposit","at":5,"amount_z0":"1"},
            {"seq":3,"id":"bond_failed:intent:3","kind":"bond_failed","at":3,"amount_z0":null},
            {"seq":3,"id":"dup:3","kind":"deposit","at":3},
            {"seq":0,"id":"zero","kind":"deposit","at":0},
            {"seq":4,"id":"","kind":"deposit","at":4},
            {"seq":6,"id":"unknown:6","kind":"nope","at":6},
            {"seq":7,"id":"bad amount","kind":"deposit","at":7}
        ]}"#).unwrap();
        let seqs: Vec<u64> = s_out.outbox.iter().map(|e| e.seq).collect();
        assert_eq!(seqs, vec![3, 5]);
        assert_eq!(s_out.outbox[0].id, "bond_failed:intent:3");
        assert_eq!(s_out.outbox[0].amount_z0, None);
        assert_eq!(s_out.outbox[1].amount_z0.as_deref(), Some("1"));
        assert_eq!(s_out.seq, 5, "issued seq never moves backwards");
        // A partial `observed` (missing counters) is treated as absent → silent re-baseline on
        // the next Live tick; it can never fabricate a delta from zeros.
        let s_part = OutboxState::from_json(r#"{"version":2,"baseline_at":9,"observed":{"deposits_atoms":"1"}}"#).unwrap();
        assert!(s_part.observed.is_none(), "partial observed must not fabricate deltas from zeros");
        assert_eq!(s_part.baseline_at, 9);
        // A complete observed object loads; an empty one does not.
        let complete_obs = ObservedLedger::default().to_json();
        let s_complete = OutboxState::from_json(&format!(r#"{{"version":2,"observed":{}}}"#, complete_obs)).unwrap();
        assert_eq!(s_complete.observed, Some(ObservedLedger::default()));
        let s_empty_obs = OutboxState::from_json(r#"{"version":2,"observed":{}}"#).unwrap();
        assert!(s_empty_obs.observed.is_none());
        // A v2 monitor with phase off normalizes failing/down_since away; episode kept.
        let s_mon = OutboxState::from_json(r#"{"version":2,"monitor":{"phase":"off","failing":true,"down_since":5,"episode":3,"reason":"fork"}}"#).unwrap();
        assert_eq!(s_mon.monitor.phase, "off");
        assert!(!s_mon.monitor.failing);
        assert_eq!(s_mon.monitor.down_since, 0);
        assert_eq!(s_mon.monitor.episode, 3);
    }

    #[test]
    fn ack_accounting_idempotent() {
        let mut st = OutboxState::default();
        st.notifications = true;
        for i in 0..4u64 {
            let c = Candidate::new(format!("deposit:{}:{:016x}", i + 1, i), AlertKind::Deposit, 100 + i, Some("1".to_string()));
            assert_eq!(st.ingest(vec![c], 200), 1);
        }
        assert_eq!(st.seq, 4);
        // delivered [1,2], acked_seq 2 → system_alerts 2, duplicates 0.
        let r1 = st.apply_ack(
            &AckRequest { acked_seq: Some(2), delivered: vec![1, 2], permission: Some("granted".to_string()), system_blocked: Some(false), duplicates: Some(0) },
            1_000,
        );
        assert_eq!(r1.acked_seq, 2);
        assert_eq!(r1.seq, 4);
        assert_eq!(r1.system_alerts, 2);
        assert_eq!(r1.duplicates, 0);
        assert_eq!(r1.newly_delivered, 2);
        assert_eq!(r1.replayed, 0);
        assert_eq!(st.permission, "granted");
        assert_eq!(st.permission_at, 1_000);
        assert!(!st.system_blocked);
        // Retry the same ack → system_alerts unchanged, duplicates +2 (both replayed).
        let r2 = st.apply_ack(
            &AckRequest { acked_seq: Some(2), delivered: vec![1, 2], permission: Some("granted".to_string()), system_blocked: Some(false), duplicates: None },
            1_010,
        );
        assert_eq!(r2.system_alerts, 2);
        assert_eq!(r2.duplicates, 2);
        assert_eq!(r2.newly_delivered, 0);
        assert_eq!(r2.replayed, 2);
        assert_eq!(st.duplicates, 2);
        assert_eq!(st.permission_at, 1_010, "a present permission refreshes permission_at");
        // delivered [1,2,3] with acked_seq 3 → only 3 is new; 1,2 replayed again.
        let r3 = st.apply_ack(
            &AckRequest { acked_seq: Some(3), delivered: vec![1, 2, 3], permission: None, system_blocked: None, duplicates: Some(1) },
            1_020,
        );
        assert_eq!(r3.acked_seq, 3);
        assert_eq!(r3.system_alerts, 3);
        assert_eq!(r3.newly_delivered, 1);
        assert_eq!(r3.replayed, 2);
        assert_eq!(r3.duplicates, 5);
        assert_eq!(st.duplicates, 5);
        assert_eq!(st.permission_at, 1_010, "absent permission does not touch permission_at");
        // acked_seq clamps to seq; delivered seqs beyond the cursor are ignored until acked.
        let r4 = st.apply_ack(
            &AckRequest { acked_seq: Some(999), delivered: vec![3, 4, 4, 0, 5, 99], permission: None, system_blocked: None, duplicates: None },
            1_030,
        );
        assert_eq!(r4.acked_seq, 4, "clamped to seq");
        assert_eq!(r4.newly_delivered, 1, "only seq 4 is new (deduped, in range, > old)");
        assert_eq!(r4.replayed, 1, "seq 3 replayed; 0, 5, 99 ignored");
        assert_eq!(r4.system_alerts, 4);
        assert_eq!(st.acked_seq, 4);
        // Ack with delivered but no acked_seq → uses max(delivered).
        let mut st2 = OutboxState::default();
        st2.seq = 5;
        let r5 = st2.apply_ack(
            &AckRequest { acked_seq: None, delivered: vec![2, 5], permission: Some("denied".to_string()), system_blocked: Some(true), duplicates: Some(3) },
            2_000,
        );
        assert_eq!(r5.acked_seq, 5, "max(delivered)");
        assert_eq!(r5.newly_delivered, 2);
        assert_eq!(r5.system_alerts, 2);
        assert_eq!(r5.duplicates, 3);
        assert_eq!(st2.permission, "denied");
        assert_eq!(st2.permission_at, 2_000);
        assert!(st2.system_blocked);
        // Empty ack → no accounting change beyond updated_at.
        let before = st2.clone();
        let r6 = st2.apply_ack(&AckRequest::default(), 2_100);
        assert_eq!(r6.acked_seq, 5);
        assert_eq!(r6.newly_delivered, 0);
        assert_eq!(r6.replayed, 0);
        assert_eq!(st2.system_alerts, before.system_alerts);
        assert_eq!(st2.duplicates, before.duplicates);
        assert_eq!(st2.updated_at, 2_100);
        // Ack while master off still records permission/system_blocked (for #alertsBlocked).
        let mut st3 = OutboxState::default();
        assert!(!st3.notifications);
        let r7 = st3.apply_ack(
            &AckRequest { acked_seq: Some(10), delivered: vec![], permission: Some("denied".to_string()), system_blocked: Some(true), duplicates: Some(0) },
            3_000,
        );
        assert_eq!(r7.acked_seq, 0, "never beyond seq");
        assert_eq!(st3.permission, "denied");
        assert!(st3.system_blocked);
        assert_eq!(st3.permission_at, 3_000);
        assert_eq!(st3.system_alerts, 0);
    }

    #[test]
    fn parse_ack_request_validation() {
        let r = parse_ack_request(r#"{"acked_seq":14,"delivered":[13,14],"permission":"granted","system_blocked":false,"duplicates":0}"#).unwrap();
        assert_eq!(
            r,
            AckRequest { acked_seq: Some(14), delivered: vec![13, 14], permission: Some("granted".to_string()), system_blocked: Some(false), duplicates: Some(0) }
        );
        // Optional fields absent → None/empty; unknown keys ignored.
        let r = parse_ack_request(r#"{"extra":"ignored"}"#).unwrap();
        assert_eq!(r, AckRequest::default());
        let r = parse_ack_request(r#"{"permission":"DENIED","system_blocked":true}"#).unwrap();
        assert_eq!(r.permission.as_deref(), Some("denied"));
        assert_eq!(r.system_blocked, Some(true));
        assert!(r.acked_seq.is_none() && r.delivered.is_empty() && r.duplicates.is_none());
        // Explicit nulls are treated as absent.
        let r = parse_ack_request(r#"{"acked_seq":null,"delivered":null,"permission":null,"system_blocked":null,"duplicates":null}"#).unwrap();
        assert_eq!(r, AckRequest::default());
        // Bounds and types.
        assert!(parse_ack_request("not json").is_err());
        assert!(parse_ack_request("[]").is_err());
        assert!(parse_ack_request(r#"{"acked_seq":-1}"#).is_err());
        assert!(parse_ack_request(r#"{"acked_seq":1.5}"#).is_err());
        assert!(parse_ack_request(r#"{"acked_seq":"2"}"#).is_err());
        assert!(parse_ack_request(r#"{"acked_seq":1000000001}"#).is_err());
        assert!(parse_ack_request(r#"{"acked_seq":1000000000}"#).is_ok());
        assert!(parse_ack_request(r#"{"delivered":"1"}"#).is_err());
        assert!(parse_ack_request(r#"{"delivered":[1,-2]}"#).is_err());
        assert!(parse_ack_request(r#"{"delivered":[1,2.5]}"#).is_err());
        let too_many: Vec<String> = (0..129).map(|i| i.to_string()).collect();
        assert!(parse_ack_request(&format!("{{\"delivered\":[{}]}}", too_many.join(","))).is_err());
        let ok_many: Vec<String> = (0..128).map(|i| i.to_string()).collect();
        assert_eq!(parse_ack_request(&format!("{{\"delivered\":[{}]}}", ok_many.join(","))).unwrap().delivered.len(), 128);
        assert!(parse_ack_request(r#"{"permission":"maybe"}"#).is_err());
        assert!(parse_ack_request(r#"{"permission":1}"#).is_err());
        assert!(parse_ack_request(r#"{"system_blocked":"yes"}"#).is_err());
        assert!(parse_ack_request(r#"{"duplicates":1001}"#).is_err());
        assert!(parse_ack_request(r#"{"duplicates":-1}"#).is_err());
        assert!(parse_ack_request(r#"{"duplicates":1000}"#).is_ok());
    }

    #[test]
    fn no_sensitive_fields_in_outbox_serialization() {
        let mut st = OutboxState::default();
        st.notifications = true;
        st.permission = "granted".to_string();
        let c1 = Candidate::new("ledger:1:0123456789abcdef", AlertKind::Deposit, 1_800_000_000, Some("123.45678901".to_string()));
        let c2 = Candidate::new("bond_confirmed:intent:7", AlertKind::BondConfirmed, 1_800_000_001, Some("100".to_string()));
        let c3 = Candidate::new("monitor_failed:1:disconnected", AlertKind::MonitorFailed, 1_800_000_002, None);
        assert_eq!(st.ingest(vec![c1, c2, c3], 1_800_000_010), 3);
        // Candidates carry only id/kind/at/amount: address/txid/detail are never stored.
        for ev in &st.history {
            assert_eq!(ev.address, None);
            assert_eq!(ev.txid, None);
            assert_eq!(ev.detail_extra, None);
        }
        let json = st.to_json();
        let v = parse_json_value(&json).unwrap();
        let outbox = v.get("outbox").and_then(|x| x.as_arr()).unwrap();
        assert_eq!(outbox.len(), 3);
        for e in outbox {
            let keys: Vec<&str> = e.as_obj().unwrap().iter().map(|(k, _)| k.as_str()).collect();
            assert_eq!(keys, vec!["seq", "id", "kind", "at", "amount_z0"], "outbox entry is a strict whitelist");
        }
        let history = v.get("history").and_then(|x| x.as_arr()).unwrap();
        for e in history {
            let keys: Vec<&str> = e.as_obj().unwrap().iter().map(|(k, _)| k.as_str()).collect();
            assert_eq!(keys, vec!["id", "kind", "at", "amount_z0"], "history entry is a strict whitelist");
        }
        for forbidden in ["address", "txid", "detail_extra", "title", "body", "z0synth", "synthtxid", "status_text", "path"] {
            assert!(!json.contains(forbidden), "serialized state must not contain {forbidden}: {json}");
        }
        // The amount itself appears only as amount_z0.
        assert!(json.contains("\"amount_z0\":\"123.45678901\""));
        // Re-serializing after a round trip keeps the strict whitelist.
        let back = OutboxState::from_json(&json).unwrap();
        assert_eq!(back.to_json(), json);
    }

    #[test]
    fn lock_screen_redaction_for_all_ten_kinds() {
        // Every kind: locked content == generic public version == no sensitive leak, no digits.
        for k in ALL_KINDS {
            let ev = full_event(k, "evt-all-1");
            let public = public_version(&ev);
            assert_eq!(public.title, k.public_title());
            assert_eq!(public.body, k.public_body());
            assert!(!public.lockscreen_visible);
            assert!(!public.sensitive_detail_included);
            assert!(!public.delivered_system && !public.in_app_recorded && !public.duplicate);
            assert_eq!(public.channel_id, CHANNEL_ID);
            assert!(!contains_sensitive(&public.title, &ev), "public title leak {k:?}");
            assert!(!contains_sensitive(&public.body, &ev), "public body leak {k:?}");
            assert!(!public.title.chars().any(|c| c.is_ascii_digit()));
            assert!(!public.body.chars().any(|c| c.is_ascii_digit()));

            // Screen locked, permission granted: generic text, delivered, in-app recorded.
            let locked = notification_content(&ev, true, true);
            assert_eq!(locked.title, public.title);
            assert_eq!(locked.body, public.body);
            assert!(!locked.lockscreen_visible);
            assert!(!locked.sensitive_detail_included);
            assert!(locked.delivered_system);
            assert!(locked.in_app_recorded);
            assert!(!locked.duplicate);
            assert!(!contains_sensitive(&locked.title, &ev) && !contains_sensitive(&locked.body, &ev));

            // Unlocked, permission granted: detailed body but still VISIBILITY_SECRET.
            let unlocked = notification_content(&ev, false, true);
            assert!(!unlocked.lockscreen_visible, "VISIBILITY_SECRET even when unlocked {k:?}");
            assert!(unlocked.sensitive_detail_included, "detail for {k:?}");
            assert!(unlocked.delivered_system && unlocked.in_app_recorded);
            assert_eq!(unlocked.title, k.public_title());
            assert!(unlocked.body.contains("123.45678901"), "{k:?}: {}", unlocked.body);
            assert!(contains_sensitive(&unlocked.body, &ev));
            assert!(unlocked.body.starts_with(k.public_title()));

            // Unlocked, permission denied: in-app detail only, never delivered.
            let denied = notification_content(&ev, false, false);
            assert!(!denied.delivered_system);
            assert!(denied.in_app_recorded);
            assert!(denied.sensitive_detail_included);
            assert!(!denied.lockscreen_visible);
            assert!(denied.body.contains("123.45678901"));

            // Locked, permission denied: generic text, in-app only.
            let denied_locked = notification_content(&ev, true, false);
            assert!(!denied_locked.delivered_system);
            assert!(denied_locked.in_app_recorded);
            assert!(!denied_locked.sensitive_detail_included);
            assert_eq!(denied_locked.body, k.public_body());
        }

        // Full AlertLog path for all 10 kinds: locked + granted, then replay duplicates.
        let mut log = AlertLog::default();
        for k in ALL_KINDS {
            let ev = full_event(k, &format!("evt-all-locked-{}", k.as_str()));
            let c = log.dispatch(&ev, true, true, 10);
            assert!(!c.duplicate && c.delivered_system && c.in_app_recorded);
            assert!(!c.lockscreen_visible && !c.sensitive_detail_included);
            assert_eq!(c.title, k.public_title());
            assert_eq!(c.body, k.public_body());
            assert!(!contains_sensitive(&c.title, &ev) && !contains_sensitive(&c.body, &ev));
        }
        assert_eq!(log.unique_event_count(), 10);
        assert_eq!(log.system_alerts, 10);
        for k in ALL_KINDS {
            let ev = full_event(k, &format!("evt-all-locked-{}", k.as_str()));
            let c = log.dispatch(&ev, false, true, 11);
            assert!(c.duplicate && !c.delivered_system && !c.sensitive_detail_included);
            assert_eq!(c.body, k.public_body());
        }
        assert_eq!(log.duplicate_count(), 10);
        assert_eq!(log.system_alerts, 10);
        assert_eq!(log.history.len(), 10);

        // Monitor events carry no amount: unlocked content is still the plain public body.
        let ev_m = AlertEvent {
            id: "monitor_failed:1:disconnected".to_string(),
            kind: AlertKind::MonitorFailed,
            at: 5,
            amount_z0: None,
            address: None,
            txid: None,
            detail_extra: None,
        };
        let c_m = notification_content(&ev_m, false, true);
        assert!(!c_m.sensitive_detail_included);
        assert_eq!(c_m.body, AlertKind::MonitorFailed.public_body());
        // Autostake proposal unlocked detail carries the 100 Z0 amount; public version is generic.
        let ev_p = AlertEvent {
            id: "autostake_proposal:intent:7".to_string(),
            kind: AlertKind::AutostakeProposal,
            at: 6,
            amount_z0: Some("100".to_string()),
            address: None,
            txid: None,
            detail_extra: None,
        };
        let c_p = notification_content(&ev_p, false, true);
        assert!(c_p.sensitive_detail_included);
        assert_eq!(c_p.body, "Automatic staking proposal ready: 100 Z0");
        assert_eq!(public_version(&ev_p).body, "Open the app to review the proposal.");
        assert!(!contains_sensitive(&public_version(&ev_p).body, &ev_p));
    }

    #[test]
    fn denied_permission_history_for_new_kinds_and_ack() {
        // AlertLog: denied permission keeps history for every new kind, zero system alerts.
        let mut log = AlertLog::default();
        let new_kinds = [AlertKind::MiningReward, AlertKind::StakingReward, AlertKind::AutostakeProposal, AlertKind::MonitorRecovered];
        for (i, k) in new_kinds.iter().enumerate() {
            let ev = full_event(*k, &format!("evt-new-den-{}", i));
            let c = log.dispatch(&ev, false, false, 100 + i as u64);
            assert!(!c.delivered_system);
            assert!(c.in_app_recorded);
            assert!(!c.duplicate);
            assert!(!c.lockscreen_visible);
            assert!(c.sensitive_detail_included, "unlocked in-app detail composed even when denied");
        }
        assert_eq!(log.system_alerts, 0);
        assert_eq!(log.history.len(), 4);
        assert_eq!(log.unique_event_count(), 4);
        // Later grant: no retroactive delivery of the denied events; new events deliver.
        for ev in log.history.clone() {
            let c = log.dispatch(&ev, false, true, 200);
            assert!(c.duplicate && !c.delivered_system);
        }
        assert_eq!(log.system_alerts, 0);
        let ok = full_event(AlertKind::MonitorRecovered, "evt-new-ok-1");
        let c_ok = log.dispatch(&ok, true, true, 201);
        assert!(c_ok.delivered_system);
        assert_eq!(log.system_alerts, 1);

        // OutboxState: history recorded regardless of Android permission; a denied ack counts
        // no system alerts and leaves the events pending for the in-app view.
        let mut st = OutboxState::default();
        st.notifications = true;
        let cands: Vec<Candidate> = new_kinds
            .iter()
            .enumerate()
            .map(|(i, k)| Candidate::new(format!("{}:{}:aaaaaaaaaaaaaaaa", k.as_str(), i + 1), *k, 1_000 + i as u64, Some("1".to_string())))
            .collect();
        assert_eq!(st.ingest(cands, 1_100), 4);
        assert_eq!(st.history.len(), 4, "in-app history recorded regardless of permission");
        assert_eq!(st.outbox.len(), 4);
        let out = st.apply_ack(
            &AckRequest { acked_seq: None, delivered: vec![], permission: Some("denied".to_string()), system_blocked: Some(true), duplicates: Some(0) },
            1_200,
        );
        assert_eq!(out.acked_seq, 0);
        assert_eq!(out.system_alerts, 0, "nothing delivered → no system alert counted");
        assert_eq!(st.permission, "denied");
        assert!(st.system_blocked);
        assert_eq!(st.permission_at, 1_200);
        assert_eq!(st.history.len(), 4, "history untouched by denied ack");
        assert_eq!(st.pending_count(&st.toggles), 4, "still pending for the in-app view/status");
    }

    #[test]
    fn dedupe_ids_stable_across_restart() {
        // 1. Ledger: detect, ingest, serialize; reload and re-run detection from the persisted
        //    observed snapshot against the same current snapshot → 0 added.
        let mut prev = ledger(58_300, 1_700_000_000);
        prev.deposits_atoms = 25 * Z0;
        prev.spendable_atoms = 25 * Z0;
        prev.mining_rewards_immature_atoms = 4 * Z0;
        prev.immature_atoms = 4 * Z0;
        let mut cur = prev.clone();
        cur.scan_height = 58_301;
        cur.snapshot_at = 1_700_000_060;
        cur.deposits_atoms = 50 * Z0;
        cur.spendable_atoms = 50 * Z0;
        cur.mining_rewards_atoms = 3 * Z0;
        cur.mining_rewards_immature_atoms = 2 * Z0;
        cur.immature_atoms = 2 * Z0;
        let first = detect_ledger_events(&prev, &cur);
        let first_ids: Vec<String> = first.iter().map(|c| c.id.clone()).collect();
        assert_eq!(first.len(), 3, "deposit + mining_reward + mining_mature");
        let mut st = OutboxState::default();
        st.notifications = true;
        let mon_live = sample(true, true, false, "unreachable", 1_700_000_060);
        st.baseline(Some(&prev), &AutostakeView::default(), &mon_live, 1_700_000_000);
        let mut hw = st.autostake;
        assert!(detect_autostake_events(&AutostakeView::default(), &mut hw).is_empty());
        assert_eq!(st.ingest(first, 1_700_000_060), 3);
        let persisted = st.to_json();
        let mut st2 = OutboxState::from_json(&persisted).unwrap();
        assert_eq!(st2.observed.as_ref(), Some(&prev), "last observed snapshot survives the restart");
        assert_eq!(st2.seq, 3);
        // A restarted tick re-observes the same `cur`: same candidates, but ingest dedupes by `seen`.
        let again = detect_ledger_events(st2.observed.as_ref().unwrap(), &cur);
        assert_eq!(again.iter().map(|c| c.id.clone()).collect::<Vec<_>>(), first_ids, "ids are deterministic across restarts");
        assert_eq!(st2.ingest(again, 1_700_000_070), 0, "no duplicate event after restart");
        assert_eq!(st2.seq, 3);
        assert_eq!(st2.outbox.len(), 3);
        // Advance observed to cur: unchanged counters produce no events.
        st2.observed = Some(cur.clone());
        assert!(detect_ledger_events(st2.observed.as_ref().unwrap(), &cur).is_empty());

        // 2. Autostake: proposal + confirmed ids survive a restart through the persisted
        //    watermarks even after `seen` is cleared.
        let view1 = AutostakeView { pending: Some(pending(7, "proposed", 1_700_000_100, 100 * Z0)), history: vec![] };
        let mut hw1 = st2.autostake;
        let c_prop = detect_autostake_events(&view1, &mut hw1);
        assert_eq!(c_prop.len(), 1);
        st2.autostake = hw1;
        let view2 = AutostakeView { pending: None, history: vec![hist(7, "confirmed", 1_700_000_200, 100 * Z0)] };
        let c_conf = detect_autostake_events(&view2, &mut st2.autostake);
        assert_eq!(c_conf.len(), 1);
        let mut all = c_prop;
        all.extend(c_conf);
        assert_eq!(st2.ingest(all, 1_700_000_300), 2);
        let persisted2 = st2.to_json();
        let mut st3 = OutboxState::from_json(&persisted2).unwrap();
        // Clear the bounded seen set to prove the watermarks alone block repeats (the bounded
        // seen list would otherwise allow re-alerting after 512 events).
        st3.seen.clear();
        assert!(detect_autostake_events(&view1, &mut st3.autostake).is_empty());
        assert!(detect_autostake_events(&view2, &mut st3.autostake).is_empty());
        assert_eq!(st3.outbox.iter().filter(|e| e.kind == AlertKind::AutostakeProposal).count(), 1);
        assert_eq!(st3.outbox.iter().filter(|e| e.kind == AlertKind::BondConfirmed).count(), 1);

        // 3. Monitor: episode survives the restart; the failure event is not re-emitted and the
        //    recovery id is unique and accepted once.
        let mut m = MonitorState::default();
        m.apply_baseline(&sample(true, false, true, "disconnected", 10_000));
        let f = detect_monitor_event(&mut m, &sample(true, false, true, "disconnected", 10_010)).unwrap();
        let mut stm = OutboxState::default();
        stm.monitor = m;
        assert_eq!(stm.ingest(vec![f], 10_010), 1);
        let mut stm2 = OutboxState::from_json(&stm.to_json()).unwrap();
        assert_eq!(stm2.monitor.episode, 1);
        assert!(stm2.monitor.failing);
        assert!(detect_monitor_event(&mut stm2.monitor, &sample(true, false, true, "disconnected", 10_020)).is_none());
        let r = detect_monitor_event(&mut stm2.monitor, &sample(true, true, false, "unreachable", 10_030)).unwrap();
        assert_eq!(r.id, "monitor_recovered:1");
        assert_eq!(stm2.ingest(vec![r.clone()], 10_030), 1);
        assert_eq!(stm2.ingest(vec![r], 10_040), 0);
    }

    #[test]
    fn json_codec_round_trip_and_errors() {
        let v = parse_json_value(r#" {"a":1,"b":[true,false,null,-2.5e3,"x"],"c":{"d":"\u00e9\ud83d\ude00\"\\\/\n\t"}} "#).unwrap();
        assert_eq!(v.get("a").and_then(|x| x.as_u64()), Some(1));
        assert_eq!(v.get("b").and_then(|x| x.as_arr()).map(|a| a.len()), Some(5));
        assert_eq!(v.get("b").and_then(|x| x.as_arr()).and_then(|a| a[3].as_u64()), None, "negative/fraction numbers are not u64");
        assert_eq!(v.get("c").and_then(|x| x.get("d")).and_then(|x| x.as_str()), Some("é😀\"\\/\n\t"));
        // Duplicate object keys: last wins.
        let d = parse_json_value(r#"{"k":1,"k":2}"#).unwrap();
        assert_eq!(d.get("k").and_then(|x| x.as_u64()), Some(2));
        // Errors.
        for bad in [
            "",
            "{",
            r#"{"a":}"#,
            "[1,]",
            r#"{"a":1}x"#,
            "tru",
            "\"unterminated",
            "01",
            "1.",
            r#"{"a":"\q"}"#,
            r#"{"a":"\ud800"}"#,
        ] {
            assert!(parse_json_value(bad).is_err(), "{bad:?} should fail");
        }
        // Nesting guard.
        let deep = format!("{}1{}", "[".repeat(200), "]".repeat(200));
        assert!(parse_json_value(&deep).is_err());
        // String escaping round-trips through json_str.
        let s = "quote\" backslash\\ newline\n tab\t ctrl\u{01} unicode é😀";
        let js = json_str(s);
        assert_eq!(parse_json_value(&js).unwrap().as_str(), Some(s));
        assert_eq!(json_opt_str(None), "null");
        assert_eq!(json_opt_str(Some("a")), "\"a\"");
        // ObservedLedger JSON accepts strings and integers, emits strings.
        let o = ObservedLedger {
            scan_height: 12,
            snapshot_at: 34,
            deposits_atoms: 2_500_000_000,
            mining_rewards_atoms: 1,
            staking_rewards_atoms: 2,
            mining_rewards_immature_atoms: 3,
            staking_rewards_immature_atoms: 4,
            immature_atoms: 7,
            spendable_atoms: 8,
            bonded_atoms: 9,
            bond_count: 3,
        };
        let oj = o.to_json();
        assert!(oj.contains("\"deposits_atoms\":\"2500000000\""));
        assert_eq!(ObservedLedger::from_json(&oj).unwrap(), o);
        let o2 = ObservedLedger::from_json(r#"{"scan_height":12,"snapshot_at":34,"deposits_atoms":2500000000,"bond_count":3}"#).unwrap();
        assert_eq!(o2.deposits_atoms, 2_500_000_000);
        assert_eq!(o2.mining_rewards_atoms, 0);
        assert_eq!(o2.bond_count, 3);
        assert!(ObservedLedger::from_json(r#"{"bond_count":-1}"#).is_err());
        assert!(ObservedLedger::from_json(r#"{"deposits_atoms":-5}"#).is_err());
    }
}
