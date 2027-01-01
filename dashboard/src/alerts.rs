//! v3.2.0 wallet alert policy (pure std, no I/O, no external crates, no crate-internal imports).
//!
//! Private-by-default alert policy for deposits, matured mining/staking rewards, automatic bond
//! creation, failures and monitoring interruptions:
//! * Screen-locked (public) notification text is generic: it NEVER contains amounts, addresses,
//!   txids, heights or any other identifier.
//! * Every system notification is posted redacted (`lockscreen_visible = false`, i.e. Android
//!   `VISIBILITY_SECRET`), even when composed while the screen is unlocked; detailed text is
//!   only composed for the unlocked/in-app view.
//! * Events are deduplicated by event id: a replayed event is reported as `duplicate = true`
//!   and never delivered or recorded again.
//! * When POST_NOTIFICATIONS permission is denied no system alert is delivered or counted
//!   (`system_alerts` unchanged) but the in-app history is still recorded.
//! * Lifecycle markers (`restart`, `replay_same_events`) create no alert and are never counted
//!   as alert events.

/// Notification channel used for every wallet system alert.
pub const CHANNEL_ID: &str = "z0-wallet-alerts";
pub const CHANNEL_NAME: &str = "Wallet alerts";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlertKind {
    Deposit,
    MiningRewardMatured,
    StakingRewardMatured,
    BondConfirmed,
    BondFailed,
    MonitorFailed,
}

impl AlertKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            AlertKind::Deposit => "deposit",
            AlertKind::MiningRewardMatured => "mining_mature",
            AlertKind::StakingRewardMatured => "staking_mature",
            AlertKind::BondConfirmed => "bond_confirmed",
            AlertKind::BondFailed => "bond_failed",
            AlertKind::MonitorFailed => "monitor_failed",
        }
    }

    /// Parse an alert kind. Canonical names: `deposit`, `mining_mature`, `staking_mature`,
    /// `bond_confirmed`, `bond_failed`, `monitor_failed` (a few descriptive aliases are also
    /// accepted). Case-insensitive and trimmed.
    pub fn from_str(s: &str) -> Option<AlertKind> {
        match s.trim().to_ascii_lowercase().as_str() {
            "deposit" | "deposits" => Some(AlertKind::Deposit),
            "mining_mature" | "mining_reward_matured" | "mining_rewards_matured"
            | "mining_reward" => Some(AlertKind::MiningRewardMatured),
            "staking_mature" | "staking_reward_matured" | "staking_rewards_matured"
            | "staking_reward" => Some(AlertKind::StakingRewardMatured),
            "bond_confirmed" | "bond_created" | "confirm_bond" => Some(AlertKind::BondConfirmed),
            "bond_failed" | "auto_bond_failed" | "automatic_bond_failed" => {
                Some(AlertKind::BondFailed)
            }
            "monitor_failed" | "monitoring_failed" | "monitor_interrupted"
            | "monitoring_interrupted" => Some(AlertKind::MonitorFailed),
            _ => None,
        }
    }

    /// Generic public title: safe on a locked screen and in any public surface.
    pub fn public_title(&self) -> &'static str {
        match self {
            AlertKind::Deposit => "New deposit",
            AlertKind::MiningRewardMatured => "Mining reward matured",
            AlertKind::StakingRewardMatured => "Staking reward matured",
            AlertKind::BondConfirmed => "Bond created",
            AlertKind::BondFailed => "Automatic bond failed",
            AlertKind::MonitorFailed => "Balance monitoring interrupted",
        }
    }

    /// Generic public body: safe on a locked screen and in any public surface. Never contains
    /// amounts, addresses, txids, heights or identifiers.
    pub fn public_body(&self) -> &'static str {
        match self {
            AlertKind::Deposit
            | AlertKind::MiningRewardMatured
            | AlertKind::StakingRewardMatured => {
                "Open the app to view your updated balance."
            }
            AlertKind::BondConfirmed => "Open the app to view bond details.",
            AlertKind::BondFailed => "Open the app to review what happened.",
            AlertKind::MonitorFailed => "Open the app to check wallet monitoring.",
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

#[derive(Clone, Debug, PartialEq)]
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
            let content = AlertContent {
                event_id: ev.id.clone(),
                channel_id: CHANNEL_ID.to_string(),
                title: ev.kind.public_title().to_string(),
                body: ev.kind.public_body().to_string(),
                lockscreen_visible: false,
                sensitive_detail_included: false,
                delivered_system: false,
                in_app_recorded: false,
                duplicate: true,
            };
            self.contents.push(content.clone());
            return content;
        }
        self.seen.push(ev.id.clone());

        let (title, body, sensitive) = if screen_locked || !has_sensitive_fields(ev) {
            // Locked/public content, or an event with no sensitive field at all: generic text.
            (
                ev.kind.public_title().to_string(),
                ev.kind.public_body().to_string(),
                false,
            )
        } else {
            let extra = unlocked_extra(ev);
            let body = ev.kind.detail(ev.amount_z0.as_deref(), extra.as_deref());
            (
                ev.kind.public_title().to_string(),
                body,
                true,
            )
        };
        let delivered_system = permission_granted;
        let content = AlertContent {
            event_id: ev.id.clone(),
            channel_id: CHANNEL_ID.to_string(),
            title,
            body,
            lockscreen_visible: false,
            sensitive_detail_included: sensitive,
            delivered_system,
            in_app_recorded: true,
            duplicate: false,
        };
        if delivered_system {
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
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_KINDS: [AlertKind; 6] = [
        AlertKind::Deposit,
        AlertKind::MiningRewardMatured,
        AlertKind::StakingRewardMatured,
        AlertKind::BondConfirmed,
        AlertKind::BondFailed,
        AlertKind::MonitorFailed,
    ];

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
        let events: Vec<AlertEvent> = ALL_KINDS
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
}
