//! Wallet integration for the Gabara Z0 Node dashboard (Phase 17).
//!
//! The Android app bundles the official z0 wallet binaries (`z0-wallet`, `z0-wallet-rpc`,
//! `pa2-prover`, `sa2-prover`) and the official suite key packages live in `data/payment-suites`
//! and `data/stake-suites`. This module never re-implements wallet cryptography:
//!
//! * an unlocked **session** is the official `z0-wallet-rpc` process (HTTP JSON on
//!   127.0.0.1:9940, bearer token in `run/wallet-rpc-token`), started with the passphrase only in
//!   its child environment. The passphrase is also kept (zeroized on lock) in this process while
//!   the session is unlocked so one-shot official `z0-wallet` CLI operations can reuse the
//!   unlocked session; it is never written to disk or logged.
//! * one-shot operations that `z0-wallet-rpc` does not expose (create / restore / backup /
//!   show-phrase / stake / unstake / withdraw / recover-bonds / bonds / rewards / claim-rewards /
//!   voter pairing / view keys) run the official `z0-wallet` (and `z0-voter` for the pairing
//!   file) CLI as a child process with the passphrase in the environment (`Z0_WALLET_PASSPHRASE`),
//!   one job at a time; the RPC session is paused while the CLI runs so only one process touches
//!   the wallet file.
//! * the optional staking daemon is the official `z0-wallet staking-daemon` process (Phase 18:
//!   "restricted signing"). It is started while the wallet is unlocked and, by the official
//!   CLI's own design, keeps only the staking keystore key K_s in memory ("hot keys: attest, not
//!   spend") — not the spending keys and not the passphrase. Once it is running the bridge locks
//!   the spending session (stops `z0-wallet-rpc` and wipes the passphrase); the daemon keeps
//!   attesting and claiming until it is stopped or the wallet mode changes. Spending requires
//!   unlocking again. The user opts in explicitly when starting it (`consent: true`).
//!   Automatic attestations therefore do not depend on the spending wallet being unlocked: auto-
//!   lock and the Lock-wallet button lock only spending, and if the dashboard process itself is
//!   restarted (crash, watchdog, update of the dashboard) the new dashboard **adopts** the
//!   still-running daemon instead of killing it — it keeps attesting while the wallet shows
//!   "locked for spending" (`staking_locked: true`). Only Stop automatic attestations, a full
//!   lock used by mode changes, stopping the app service or an install end it.
//! * three operating modes (`run/wallet.mode`): `voting-only` (default, wallet endpoints off),
//!   `full` (signing wallet on the tablet) and `external` (watch-only file created from a view
//!   key; every signing operation is refused by the bridge).
//! * auto-lock: an unlocked spending session locks itself after `run/wallet.lock_minutes`
//!   (default 15, 0 = never) minutes without wallet activity; this applies while the staking
//!   daemon runs too (only the spending session is locked, the daemon continues). Idle counts
//!   only user actions: unlock, fresh authentication, value-moving or address-creating RPCs
//!   (`FRESH_RPC_METHODS`, `new_address`/`getnewaddress`), non-read-only CLI commands, job
//!   start/finalize and daemon start/stop. Read-only RPC polling and automatic or read-only
//!   CLI jobs (bonds, rewards, addresses, transfers, pending, balance, notes, sync, receive)
//!   never extend the idle timer, so a session left open locks itself after `lock_minutes`.
//! * fresh authentication: actions that move value, export key material, change the voter
//!   pairing, show the voter pairing code or start the daemon require the passphrase to be
//!   confirmed again within `FRESH_SECS`; `unlock` and `fresh_auth` open that window. The CLI
//!   commands that move value (send, stake, unstake and consolidate, like the RPC `consolidate`)
//!   need it unless the job really runs with the CLI's `--dry-run` flag. Dry-run previews are
//!   read-only on disk (no wallet, staking keystore, claim-key or stake-queue writes, nothing
//!   submitted) and do not pause the staking daemon; requesting a preview for a command without
//!   a CLI dry-run mode is refused instead of running the command for real.
//! * passphrase-confirmation throttle (F093): the in-memory confirmations (`fresh_auth` and
//!   `unlock` while the session is already unlocked) are throttled server-side — 5 free failures,
//!   then progressive 1/2/4/8 s delays, and a 300 s lockout after 10 failures within 10 minutes —
//!   persisted in `run/wallet.authguard.json` so a dashboard restart cannot reset it. A correct
//!   confirmation (or a full Argon2id unlock) clears it; delays sleep outside the wallet mutex,
//!   concurrent confirmations are serialized (fresh_gate) and the throttle/lockout is
//!   re-evaluated after each delay before the passphrase is compared; the file never contains a
//!   passphrase. Log excerpts embedded in wallet error messages are redacted (F091).

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::J;

pub const DEFAULT_LOCK_MINUTES: u64 = 15;
const RPC_ADDR: &str = "127.0.0.1:9940";
const RPC_PORT: u16 = 9940;
const PASS_ENV: &str = "Z0_WALLET_PASSPHRASE";
const PHRASE_ENV: &str = "Z0_RESTORE_PHRASE";
const MAX_JOB_OUT: usize = 24_000;
/// D5: a restored installation must not sign staking attestations until the owner confirmed
/// that the previous device is retired (run/restore.pending.json is removed by the native
/// activation through the Android device credential).
const RESTORE_PENDING_MSG: &str = "this installation was restored from a backup: signing is locked until you confirm the previous device is retired (Settings → Backup & recovery)";
/// A wallet balance whose scan height is this many blocks behind the node tip is stale
/// (10 blocks × 30 s ≈ 5 minutes of blocks).
const STALE_LAG_BLOCKS: u64 = 10;
/// A wallet session that has not completed a sync for this long is stale (the RPC syncs
/// every 10 s; this leaves room for a slow node).
const STALE_SYNC_SECS: u64 = 120;
/// Grace after the hot wallet starts before "no sync yet" counts as stale.
const SYNC_GRACE_SECS: u64 = 30;
/// Wallet RPC methods that move value or change what the wallet can spend: they need a recent
/// passphrase re-confirmation (fresh authentication) before they run.
const FRESH_RPC_METHODS: &[&str] = &["transfer", "transfer_many", "consolidate", "claim_rewards", "register_address", "register_addresses"];
/// Wallet RPC methods that count as user activity for the idle auto-lock even though they do
/// not move value: creating (and deriving) a new address.
const ACTIVITY_RPC_METHODS: &[&str] = &["new_address", "getnewaddress"];
/// Whether an RPC method is a user action for the idle auto-lock: value-moving / signing
/// methods and address creation. Read-only polling never extends the idle timer.
fn rpc_is_activity(m: &str) -> bool {
    FRESH_RPC_METHODS.contains(&m) || ACTIVITY_RPC_METHODS.contains(&m)
}
/// Whether a CLI command counts as user activity for the idle auto-lock. Automatic / read-only
/// lookups do not extend the idle timer; every other command (send, stake, new-address,
/// backup, voter pairing, ...) does.
fn cli_is_activity(cmd: &str) -> bool {
    !matches!(cmd, "bonds" | "rewards" | "addresses" | "transfers" | "pending" | "balance" | "notes" | "sync" | "receive")
}
/// Lifetime of a fresh passphrase confirmation (seconds).
pub const FRESH_SECS: u64 = 120;
/// Error returned by every protected operation until the passphrase is confirmed again; the UI
/// shows the re-authentication prompt when an operation fails with this prefix.
pub const REAUTH_MSG: &str = "reauth required: confirm your wallet passphrase to continue";
/// Consent required to start the staking daemon (it signs attestations unattended for the bonds).
pub const CONSENT_MSG: &str = "starting automatic attestations needs explicit consent (consent:true): the daemon signs attestations for your bonds while it runs";
/// Refusal while a guided vote-journal recovery holds the single-flight slot (`st.recovering`).
pub const RECOVERING_MSG: &str = "a vote-journal recovery is in progress; try again shortly";

/// F093: server-side throttle for the in-memory passphrase confirmations (`fresh_auth` and the
/// already-unlocked branch of `unlock`). 5 failures are free, then each further attempt waits a
/// progressive delay (1/2/4/8/8 s); 10 failures within 600 s lock the throttle for 300 s. The
/// state is persisted in `run/wallet.authguard.json` so a dashboard restart cannot reset it.
/// Concurrent confirmations are serialized by `WalletMon::fresh_gate` (the delay sleeps with the
/// wallet-state mutex released, so status/lock/RPC stay responsive), and the gate is re-evaluated
/// after the sleep before any passphrase is compared — a burst of parallel requests therefore
/// pays each progressive delay in turn and sees the lockout instead of all comparing at once.
const FRESH_MAX_FAILS: u32 = 5;
const FRESH_FAIL_WINDOW_SECS: u64 = 600;
const FRESH_LOCKOUT_FAILS: u32 = 10;
const FRESH_LOCKOUT_SECS: u64 = 300;
const FRESH_DELAY_BASE_MS: u64 = 1000;
const FRESH_DELAY_MAX_MS: u64 = 8000;
/// File holding the persisted confirmation throttle (counters only, never a passphrase).
const FRESH_GUARD_FILE: &str = "run/wallet.authguard.json";

/// Persisted failure counter / lockout for the in-memory passphrase confirmation.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct FreshThrottle {
    /// Unix time of the first failure in the current window (0 when there is none).
    window_start: u64,
    fails: u32,
    /// Unix time until which attempts are refused without comparing (0 = not locked out).
    locked_until: u64,
}

/// The decision of `FreshThrottle::delay_before_attempt`: proceed after `ms` milliseconds of
/// progressive delay, or refuse until the lockout expires in `secs` seconds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FreshGate {
    Proceed(u64),
    Locked(u64),
}

impl FreshThrottle {
    /// Drop an expired lockout (all state) or failures older than the window.
    fn prune(&mut self, now: u64) {
        if self.locked_until != 0 && now >= self.locked_until {
            *self = FreshThrottle::default();
        } else if self.locked_until == 0 && self.fails > 0 && now.saturating_sub(self.window_start) > FRESH_FAIL_WINDOW_SECS {
            self.fails = 0;
            self.window_start = 0;
        }
    }

    /// Gate an attempt: `Locked(secs)` when a lockout is active, otherwise `Proceed(ms)` with
    /// 0 for the first 5 failures and 1/2/4/8 s (capped at 8 s) after that.
    fn delay_before_attempt(&mut self, now: u64) -> FreshGate {
        self.prune(now);
        if self.locked_until > now {
            return FreshGate::Locked(self.locked_until - now);
        }
        if self.fails < FRESH_MAX_FAILS {
            return FreshGate::Proceed(0);
        }
        let shift = (self.fails - FRESH_MAX_FAILS).min(3);
        let ms = FRESH_DELAY_BASE_MS.saturating_mul(1u64 << shift).min(FRESH_DELAY_MAX_MS);
        FreshGate::Proceed(ms)
    }

    /// Count one failed comparison; the 10th failure within the window locks out for 300 s.
    fn record_failure(&mut self, now: u64) {
        self.prune(now);
        if self.fails == 0 {
            self.window_start = now;
        }
        self.fails = self.fails.saturating_add(1);
        if self.fails >= FRESH_LOCKOUT_FAILS {
            self.locked_until = now.saturating_add(FRESH_LOCKOUT_SECS);
        }
    }

    /// A correct confirmation clears the throttle completely.
    fn record_success(&mut self) {
        *self = FreshThrottle::default();
    }

    fn is_clean(&self) -> bool {
        self.fails == 0 && self.locked_until == 0
    }
}

/// Load the persisted confirmation throttle (`run/wallet.authguard.json`), pruned against `now`.
/// A corrupt/missing file yields a clean state; an expired state is removed from disk.
fn fresh_throttle_load(root: &Path, now: u64) -> FreshThrottle {
    let path = root.join(FRESH_GUARD_FILE);
    let mut t = FreshThrottle::default();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(j) = crate::parse_json(&raw) {
            let n = |k: &str| j.get(k).and_then(|v| v.f()).filter(|v| v.is_finite() && *v >= 0.0).map(|v| v as u64).unwrap_or(0);
            t.window_start = n("window_start");
            t.fails = n("fails").min(u32::MAX as u64) as u32;
            t.locked_until = n("locked_until");
        }
    }
    let before = t;
    t.prune(now);
    if before != t && t.is_clean() {
        let _ = fs::remove_file(&path);
    }
    t
}

/// Persist the confirmation throttle atomically (counters only, 0600 on unix); a clean state
/// removes the file.
fn fresh_throttle_save(root: &Path, t: &FreshThrottle) {
    let path = root.join(FRESH_GUARD_FILE);
    if t.is_clean() {
        let _ = fs::remove_file(&path);
        return;
    }
    let dir = root.join("run");
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let body = format!("{{\"window_start\":{},\"fails\":{},\"locked_until\":{}}}", t.window_start, t.fails, t.locked_until);
    let tmp = dir.join("wallet.authguard.json.tmp");
    if fs::write(&tmp, &body).is_err() || fs::rename(&tmp, &path).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
}

/// Read-only z0d RPC methods the UI proxy may call (signing/submitting methods are never
/// proxied: wallet operations go through the official wallet binaries).
const NODE_READ_METHODS: &[&str] = &[
    "getinfo", "getstakinginfo", "getepochinfo", "getbonds", "getbond", "getunbond", "getunbonds",
    "getendedset", "getepochroot", "getfinality", "getvotekeys", "getcheckpoint", "getvotetarget",
    "getrewardaccount", "getmininginfo", "getpeerinfo", "getmempool", "getsupply", "getissuance",
    "getregistry", "getpaymentsuites", "getstakesuites", "gettxstatus", "getvote",
    // z0 3.0.0 read-only methods: participation-weighted claims, free short-address registration
    // rules (the submission itself is a wallet operation) and the stake pool summary.
    "getparticipation", "getfreeregistration", "getstakepool",
];
// Not proxied: the explorer methods `getblocksummary` and `getblockinfo`. On 2026-12-28 a single
// `getblockinfo` call on the synced mainnet tablet held the node lock and kept z0d's RPC thread
// at 100 % CPU for 6+ minutes, stalling RPC and graceful shutdown (resolved by the watchdog /
// SIGKILL restart). The dashboard UI never calls them.

/// Wallet RPC methods allowed in `external` (watch-only) mode.
const EXTERNAL_RPC_METHODS: &[&str] = &[
    "refresh", "get_height", "get_balance", "get_address", "list_addresses", "get_transfers",
    "get_reward_account", "validate_address", "prove_payment", "verify_payment", "get_transfer_status",
    "list_jobs", "get_registration",
];

/// Every wallet RPC method the bridge proxies.
const ALL_RPC_METHODS: &[&str] = &[
    "refresh", "get_height", "get_balance", "get_address", "new_address", "getnewaddress",
    "list_addresses", "get_transfers", "transfer", "transfer_many", "consolidate",
    "get_transfer_status", "list_jobs", "prove_payment", "verify_payment", "validate_address",
    "register_address", "register_addresses", "get_registration", "get_reward_account",
    "claim_rewards",
];

struct St {
    pass: Option<SecretBytes>,
    rpc: Option<Child>,
    rpc_started: u64,
    rpc_prover: bool,
    last_activity: u64,
    generation: u64,
    daemon: Option<Child>,
    /// Pid of the staking daemon, including one adopted from a previous dashboard instance
    /// (after a dashboard restart the daemon is not our child, but keeps attesting).
    daemon_pid: Option<u32>,
    daemon_started: u64,
    daemon_starting: bool,
    /// Set by a manual daemon stop (or a new start) so an in-flight `start_daemon` aborts and
    /// terminates the child it spawned instead of publishing it.
    daemon_cancel: bool,
    /// True while a wallet signing job has temporarily paused a previously running staking
    /// daemon (it is restarted automatically when the job completes; a manual stop or a lock
    /// clears this so no daemon is started against the user's wish).
    daemon_paused: bool,
    /// v3.2.0 single-flight flag for a guided vote-journal recovery
    /// (`POST /api/wallet/vote-journal/recover`): while true, wallet RPC/CLI/unlock/daemon-start
    /// requests are refused and a concurrent recovery is answered with `writer_running`.
    /// Always cleared on every exit path (RAII guard in `vote_journal_recover`).
    recovering: bool,
    /// Byte offset in `logs/wallet-daemon.log` where the current daemon's output starts
    /// (recorded when the daemon is spawned or adopted; 0 when no daemon is tracked).
    daemon_log_offset: u64,
    /// Byte offset of the daemon log already parsed into `daemon_progress`.
    daemon_progress_parsed_upto: u64,
    /// Display-only attestation progress observed in the daemon log since that offset.
    daemon_progress: crate::vote_journal::DaemonProgress,
    /// Last known node parameters for the voter recovery helper (`staking.epoch_blocks`,
    /// `finality.params.key_period_blocks`), recorded from `/api/status`.
    staking_epoch_blocks: Option<u64>,
    key_period_blocks: Option<u64>,
    /// Unix time until which the passphrase counts as freshly confirmed (sensitive actions).
    fresh_until: u64,
    /// F093: failure counter / lockout of the in-memory passphrase confirmations.
    fresh_throttle: FreshThrottle,
    busy: Option<u64>,
    /// Name of the running CLI job (for clear "operation already running" errors).
    busy_name: String,
    last_balance: Option<String>,
    last_height: Option<String>,
    last_error: String,
    /// Height the last `get_balance` answer was computed at, and when it was fetched.
    balance_height: Option<u64>,
    balance_at: u64,
    /// Last `get_height` answer: the wallet's scan height, finalized height, the time of the
    /// last successful sync reported by wallet-rpc, and its `sync_error` (if the background
    /// sync is failing, e.g. a staking claim note the hot wallet cannot derive).
    sync_height: Option<u64>,
    sync_finalized: Option<u64>,
    synced_unix: Option<u64>,
    sync_error: Option<String>,
    sync_checked_at: u64,
    /// Last successful sync ever observed by this dashboard (persisted in run/wallet.sync.json
    /// so a restart or a locked session still shows how recent the last good sync was).
    last_sync_ok: Option<u64>,
    last_sync_error_at: Option<u64>,
    /// The last sync metadata written to disk (avoids rewriting the small file on every poll).
    sync_saved: String,
    /// Count of active read-only preview fingerprints (automatic staking prepare/re-plan). While
    /// non-zero the hot wallet RPC is not restarted (its start-up sync could rewrite the wallet
    /// file inside the fingerprint window); when the last hold ends the RPC is restarted if this
    /// route stopped it.
    preview_hold: u32,
    /// True when [`stop_rpc_for_preview`] stopped a running hot wallet RPC inside the current
    /// preview window, so [`preview_fingerprint_end`] restores the unlocked session's RPC.
    preview_rpc_was_running: bool,
    /// The preview hold closed while a dry-run job was still finishing, so the restart could
    /// not run then; the dry-job finalizer restarts the RPC once the hold is gone
    /// (`preview_deferred_restart`).
    preview_restart_pending: bool,
}

struct Job {
    id: u64,
    name: String,
    started: u64,
    ended: u64,
    running: bool,
    exit: Option<i32>,
    out: String,
    err: String,
    sensitive: bool,
    taken: bool,
    /// `--dry_run` preview: never recorded in the device's operation-time history.
    dry: bool,
    /// Number of bonds in the cached bond list when a stake job started (so the UI can show
    /// how many of the newly submitted bonds have since been confirmed); `None` when no cache.
    bonds_before: Option<u64>,
    /// v3.2.0 Phase 1: the `--birthday` height handed to a `create`/`restore` job. Written to
    /// `run/wallet.birthday` (0600) only when the job exits 0, so a later live-balance enrolment
    /// starts the isolated watch-only wallet from exactly the signing wallet's scan start.
    birthday: Option<u64>,
}

pub struct WalletMon {
    root: PathBuf,
    st: Mutex<St>,
    /// F093/F7: serializes the in-memory passphrase confirmations (`fresh_auth` and the
    /// already-unlocked branch of `unlock`) so concurrent requests cannot bypass the throttle or
    /// the lockout. Lock order everywhere: `fresh_gate` first, then `st` (never the reverse).
    /// The progressive delay sleeps while holding this gate but with `st` released.
    fresh_gate: Mutex<()>,
    jobs: Mutex<Vec<Job>>,
    next_id: AtomicU64,
    /// v3.2.0: cached read-only vote-journal probe (`z0-wallet vote-journal-status`). The key is
    /// both journals' size+mtime (ns) plus the daemon/voter running flags; the cached value is
    /// reused for up to `vote_journal::PROBE_TTL_SECS` until the key changes or a forced refresh.
    vote_probe: Mutex<Option<VoteProbeCache>>,
}

/// Raw (sanitized, contract-fields-only) probe objects from the last helper run; the
/// dashboard-computed fields (`recoverable`, `recovery_phase`, `recovery_at`) are re-derived
/// on every read so a state-file change shows up without waiting for the TTL.
struct VoteProbeCache {
    key: crate::vote_journal::ProbeKey,
    checked: u64,
    wallet: J,
    voter: J,
}

fn wipe_bytes(v: &mut Vec<u8>) {
    for b in v.iter_mut() {
        *b = 0;
    }
    v.clear();
}

/// A passphrase copy held in memory. It wipes itself when dropped and is deliberately not
/// `Clone`/`Copy`, so every temporary copy of the passphrase is explicitly scoped and wiped.
struct SecretBytes(Vec<u8>);

impl SecretBytes {
    fn new(v: Vec<u8>) -> SecretBytes {
        SecretBytes(v)
    }
    fn from_str(s: &str) -> SecretBytes {
        SecretBytes(s.as_bytes().to_vec())
    }
    fn as_slice(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for SecretBytes {
    fn drop(&mut self) {
        wipe_bytes(&mut self.0);
    }
}

fn now() -> u64 {
    crate::now_unix()
}

fn tail_from(path: &Path, from: u64, max: usize) -> String {
    use std::io::{Seek, SeekFrom};
    let mut s = String::new();
    if let Ok(mut f) = fs::File::open(path) {
        let _ = f.seek(SeekFrom::Start(from));
        let _ = f.read_to_string(&mut s);
    }
    let t = s.trim();
    if t.len() <= max {
        t.to_string()
    } else {
        t[t.len() - max..].to_string()
    }
}

/// F091/G8: current credential values reachable from the wallet bridge: the dashboard device
/// token, the node-RPC bearer token and the wallet-RPC bearer token. The dashboard CSRF token
/// and session cookies are in-memory/request-scoped and not known here; `redact_log`'s patterns
/// still mask `z0dash=`, `Bearer`, `token=` and `z0v1:` forms. Only token-shaped values
/// (>= 16 characters of token alphabet) are returned.
fn wallet_log_secrets(root: &Path) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for p in ["run/dashboard-token", "data/rpc-token", "run/wallet-rpc-token"] {
        if let Ok(t) = fs::read_to_string(root.join(p)) {
            let t = t.trim();
            if !t.is_empty() {
                v.push(t.to_string());
            }
        }
    }
    v.retain(|s| s.len() >= 16 && s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'~' | b'+' | b'/' | b'=' | b'-')));
    v
}

/// F091/G8: redact credential material from a wallet log excerpt before it is embedded in an
/// error string returned by the API or stored in `last_error` (status `wallet.last_error`).
fn redact_wallet_log(root: &Path, text: &str) -> String {
    crate::insights::redact_log(text, &wallet_log_secrets(root))
}

// ---------------------------------------------------------------------------------------------
// v3.2.0: stable public wallet identity for owner authorisations (automatic staking, live
// balances). The identity is a domain-separated SHA-256 prefix of the wallet file's PUBLIC v2
// header (network + KDF salt; never the encrypted payload, never a key or passphrase) and is
// persisted to run/wallet.identity on the first successful unlock. A different wallet file has
// a different salt, a corrupt/empty identity file or a missing wallet fails closed ("").
// ---------------------------------------------------------------------------------------------

const WALLET_IDENTITY_REL: &str = "run/wallet.identity";
const WALLET_IDENTITY_MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

fn wallet_identity_path(root: &Path) -> PathBuf {
    root.join(WALLET_IDENTITY_REL)
}

fn valid_wallet_identity(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty()
        && t.len() <= 128
        && t.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'.' | b'_' | b'-'))
}

/// Persisted identity: `None` = no file, `Some("")` = present but unreadable/invalid (fail closed).
fn read_wallet_identity_file(root: &Path) -> Option<String> {
    match fs::read_to_string(wallet_identity_path(root)) {
        Ok(raw) => {
            let t = raw.trim();
            if valid_wallet_identity(t) {
                Some(t.to_string())
            } else {
                Some(String::new())
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => Some(String::new()),
    }
}

/// Fingerprint derived from the wallet file's public v2 header (`format`/`version`/`network`/
/// `salt`). Returns None when the file is absent or not a v2 wallet header.
fn derive_wallet_identity(root: &Path) -> Option<String> {
    let p = root.join("data/wallet/z0-wallet.json");
    let md = fs::metadata(&p).ok()?;
    if !md.is_file() || md.len() == 0 || md.len() > WALLET_IDENTITY_MAX_FILE_BYTES {
        return None;
    }
    let raw = fs::read_to_string(&p).ok()?;
    let j = crate::parse_json(&raw).ok()?;
    if j.get("format").and_then(|v| v.s()) != Some("z0-wallet") {
        return None;
    }
    if j.get("version").and_then(|v| v.f()) != Some(2.0) {
        return None;
    }
    let salt = j.get("salt").and_then(|v| v.s()).map(|s| s.trim()).filter(|s| !s.is_empty() && s.len() <= 128)?;
    let network = j.get("network").and_then(|v| v.s()).unwrap_or("").trim();
    let mut basis = String::from("z0-wallet-identity-v1|");
    basis.push_str(network);
    basis.push('|');
    basis.push_str(salt);
    let hex = crate::sha256::sha256_hex(basis.as_bytes());
    Some(format!("z0w1:{}", &hex[..32]))
}

fn write_wallet_identity(root: &Path, id: &str) -> bool {
    if !valid_wallet_identity(id) {
        return false;
    }
    let dir = root.join("run");
    if fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let tmp = dir.join("wallet.identity.tmp");
    if fs::write(&tmp, format!("{}\n", id.trim())).is_err() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, wallet_identity_path(root)).is_ok()
}

/// Remove the cached identity file. Used when a new/restored wallet is created or a journal
/// recovery completes: the next identity is re-derived from the wallet header (same value for
/// the same wallet, a different value for a different wallet), and every existing authorisation
/// bound to another identity still fails closed.
fn clear_wallet_identity(root: &Path) {
    let _ = fs::remove_file(wallet_identity_path(root));
}

// ---------------------------------------------------------------------------------------------
// v3.2.0 Phase 1: recorded scan start height of the signing wallet (`run/wallet.birthday`).
// Written 0600 (atomic tmp+rename) by the dashboard when a `create` or `restore` CLI job exits 0
// with the exact `--birthday` value it handed to `z0-wallet`. Read by the live-balance enrolment
// so the isolated watch-only wallet starts from the same (lowest safe) height. A missing or
// unreadable file is ignored: enrolment then falls back to the hot wallet's transfer history.
// ---------------------------------------------------------------------------------------------

const WALLET_BIRTHDAY_REL: &str = "run/wallet.birthday";

fn write_wallet_birthday(root: &Path, birthday: u64) -> bool {
    let dir = root.join("run");
    if fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let tmp = dir.join("wallet.birthday.tmp");
    if fs::write(&tmp, format!("{birthday}\n")).is_err() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, dir.join("wallet.birthday")).is_ok()
}

fn read_wallet_birthday(root: &Path) -> Option<u64> {
    let raw = fs::read_to_string(root.join(WALLET_BIRTHDAY_REL)).ok()?;
    let t = raw.trim();
    if t.is_empty() || t.len() > 20 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse::<u64>().ok()
}

fn tail_text(path: &Path, max: usize) -> String {
    let s = fs::read_to_string(path).unwrap_or_default();
    let t = s.trim();
    if t.len() <= max {
        t.to_string()
    } else {
        t[t.len() - max..].to_string()
    }
}

/// Terminate a child: SIGTERM on Unix (lets the wallet processes stop cleanly), kill() elsewhere.
#[cfg(unix)]
fn terminate(child: &mut Child) {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    unsafe {
        kill(child.id() as i32, 15);
    }
    let t0 = Instant::now();
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        if t0.elapsed() > Duration::from_secs(4) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(not(unix))]
fn terminate(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn exe(base: &Path, name: &str) -> PathBuf {
    let p = base.join("bin").join(name);
    if p.exists() {
        return p;
    }
    let pe = base.join("bin").join(format!("{name}.exe"));
    if pe.exists() {
        return pe;
    }
    p
}

fn rand_hex(base: &Path) -> String {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut buf = [0u8; 16];
    let from_urandom = fs::File::open("/dev/urandom").ok().and_then(|mut f| f.read_exact(&mut buf).ok()).is_some();
    if !from_urandom {
        // No /dev/urandom (Windows): mix a process-wide counter and the sub-second clock into
        // the seed so two calls in the same second still differ (unique temp-file names).
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as u64).unwrap_or(0);
        let mut x = now()
            ^ ((std::process::id() as u64) << 32)
            ^ (base.as_os_str().len() as u64)
            ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ nanos.rotate_left(17);
        if x == 0 {
            x = 0x9E37_79B9_7F4A_7C15;
        }
        for b in buf.iter_mut() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *b = (x >> 24) as u8;
        }
    }
    crate::hex(&buf)
}

/// CLI operations that sign or rewrite staking/voter state. While the staking daemon is
/// running it is paused for the duration of one of these jobs (and restarted afterwards when
/// the wallet is still unlocked), so the CLI and the daemon never touch the same wallet side
/// files at once. Read-only refreshes (`bonds`, `rewards`, `balance`, ...) and dry-run previews
/// do not pause it.
fn pauses_daemon(cmd: &str) -> bool {
    matches!(
        cmd,
        "send" | "consolidate" | "stake" | "unstake" | "withdraw" | "claim-rewards" | "recover-bonds" | "voter-pair-local" | "voter-pair" | "voter-unpair" | "voter-setup" | "voter-request" | "voter-import"
    )
}

/// CLI commands whose official `z0-wallet` subcommand has a real `--dry-run` preview mode. A
/// request asking for `dry_run` on any other command is refused instead of running for real.
const DRY_RUN_CLI_CMDS: &[&str] = &["send", "stake", "unstake", "consolidate"];

/// Decide the preview mode of a CLI job from the exact argv handed to the CLI: `--dry-run` is
/// appended only for the commands that support it, and a requested preview on any other command
/// is refused. Returns whether the job runs as a dry run; `true` only when the args given to the
/// CLI contain `--dry-run`.
fn apply_dry_run_flag(cmd: &str, args: &mut Vec<String>, requested_dry: bool) -> Result<bool, String> {
    if !requested_dry {
        return Ok(args.iter().any(|a| a == "--dry-run"));
    }
    if !DRY_RUN_CLI_CMDS.contains(&cmd) {
        return Err(format!("{cmd} has no dry-run preview; remove dry_run to run it for real"));
    }
    if !args.iter().any(|a| a == "--dry-run") {
        args.push("--dry-run".into());
    }
    Ok(true)
}

/// CLI commands that need a fresh passphrase confirmation: the value-moving commands unless the
/// job really runs as a read-only CLI dry-run preview (then it signs, submits and writes
/// nothing), key exports, voter pairing (including showing the pairing code) and starting the
/// staking daemon. `consolidate` is in the list like the RPC method of the same name.
fn cmd_needs_fresh(cmd: &str, dry: bool) -> bool {
    match cmd {
        "send" | "stake" | "unstake" | "consolidate" => !dry,
        "withdraw" | "claim-rewards" | "backup" | "show-phrase" | "export-view-key" | "voter-pair-local" | "voter-pair" | "voter-unpair" | "voter-setup" | "voter-request" | "voter-import" | "voter-code" | "staking-daemon" => true,
        _ => false,
    }
}

/// Hard policy cap for the stake `--max-fee-atoms` flag: 10 Z0 in atoms (mirrors
/// `ACC_MAX_FEE_ATOMS` in main.rs). A request can never forward a higher cap to the CLI.
pub const STAKE_MAX_FEE_CAP_ATOMS: u64 = 10 * 100_000_000;

/// Server-fixed plan file names under `<root>/run/` that a stake request may name
/// (`--plan-json`). A request supplies one of these bare file names (never a path); anything
/// else (absolute paths, `..`, separators, arbitrary names) is refused.
pub const STAKE_PLAN_BASENAMES: &[&str] = &["autostake.plan.json", "autostake.commit.plan.json"];
/// Server-fixed result file names under `<root>/run/` that a stake request may name
/// (`--result-json`).
pub const STAKE_RESULT_BASENAMES: &[&str] = &["autostake.result.json"];

/// Map a server-fixed stake plan/result file name to `<root>/run/<name>`. Only the allowlisted
/// bare file names are accepted: absolute paths, parent components, separators and unknown names
/// are refused, so a request can never choose where the CLI writes (or reads) a JSON document.
fn stake_json_path_in(root: &Path, name: &str, allow: &[&str], what: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() || n.len() > 64 || !n.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'_' || c == b'-') {
        return Err(format!("bad {what} path: only a server-fixed file name under run/ is accepted (no paths)"));
    }
    let p = Path::new(n);
    if p.is_absolute() || p.components().count() != 1 || p.file_name().and_then(|x| x.to_str()) != Some(n) || n.contains("..") {
        return Err(format!("bad {what} path: absolute paths and parent components are not accepted"));
    }
    if !allow.contains(&n) {
        return Err(format!("bad {what} path: only the server-fixed autostake files under run/ are accepted"));
    }
    Ok(root.join("run").join(n).to_string_lossy().to_string())
}

/// Map a server-fixed stake plan file name to `<root>/run/<name>`.
pub fn stake_plan_json_path(root: &Path, name: &str) -> Result<String, String> {
    stake_json_path_in(root, name, STAKE_PLAN_BASENAMES, "plan_json")
}

/// Map a server-fixed stake result file name to `<root>/run/<name>`.
pub fn stake_result_json_path(root: &Path, name: &str) -> Result<String, String> {
    stake_json_path_in(root, name, STAKE_RESULT_BASENAMES, "result_json")
}

/// Strict stake fee value: a standard tier name (zero/low/normal/high) or an exact Z0 decimal
/// with up to 8 fractional digits (the same grammar the official CLI `parse_fee` accepts).
pub fn valid_stake_fee(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() || t.len() > 24 {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    if matches!(lower.as_str(), "zero" | "low" | "normal" | "high") {
        return true;
    }
    let (whole, frac) = match t.split_once('.') {
        Some((w, f)) => (w, f),
        None => (t, ""),
    };
    if whole.is_empty() && frac.is_empty() {
        return false;
    }
    if frac.len() > 8 {
        return false;
    }
    whole.bytes().chain(frac.bytes()).all(|c| c.is_ascii_digit())
}

/// Exact integer atoms from a JSON request value: a non-negative whole JSON number or a decimal
/// digit string. Floats, negatives, booleans and strings with anything else are refused.
fn stake_arg_u64(v: &J, what: &str) -> Result<u64, String> {
    match v {
        J::Num(n) if n.is_finite() && *n >= 0.0 && n.fract() == 0.0 && *n <= 9_007_199_254_740_991.0 => Ok(*n as u64),
        J::Str(s) if !s.is_empty() && s.len() <= 20 && s.bytes().all(|c| c.is_ascii_digit()) => s.parse::<u64>().map_err(|_| format!("bad {what}")),
        _ => Err(format!("bad {what}: expected a non-negative whole number of atoms")),
    }
}

/// The Phase 3 stake-only extra argv of `z0-wallet stake` (fee, send_fee, max_fee_atoms,
/// plan_json, result_json) with strict validation. Pure (no process is started), so the argv
/// forwarding and every rejection are unit-testable without the wallet binaries.
///
/// * `fee` / `send_fee`: a standard fee tier name or an exact Z0 decimal (<= 8 decimals).
/// * `max_fee_atoms`: integer atoms, at most [`STAKE_MAX_FEE_CAP_ATOMS`] (10 Z0).
/// * `plan_json` / `result_json`: a server-fixed file name from [`STAKE_JSON_BASENAMES`], mapped
///   to `<root>/run/<name>`; absolute paths, `..` and any other name are refused.
pub fn stake_extra_args(root: &Path, a: &J) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    let present = |k: &str| a.get(k).map_or(false, |v| !matches!(v, J::Null));
    for (key, flag) in [("fee", "--fee"), ("send_fee", "--send-fee")] {
        match a.get(key) {
            None | Some(J::Null) => {}
            Some(v) => {
                let s = v.s().ok_or_else(|| format!("bad {key}: expected a fee tier name or an exact Z0 amount"))?;
                let t = s.trim();
                if !valid_stake_fee(t) {
                    return Err(format!("bad {key}: expected a fee tier name (zero/low/normal/high) or an exact Z0 amount with up to 8 decimals"));
                }
                out.push(flag.into());
                out.push(t.to_string());
            }
        }
    }
    if present("max_fee_atoms") {
        let atoms = stake_arg_u64(a.get("max_fee_atoms").unwrap(), "max_fee_atoms")?;
        if atoms > STAKE_MAX_FEE_CAP_ATOMS {
            return Err(format!("bad max_fee_atoms: {} atoms is above the {} Z0 fee cap", atoms, STAKE_MAX_FEE_CAP_ATOMS / 100_000_000));
        }
        out.push("--max-fee-atoms".into());
        out.push(atoms.to_string());
    }
    for key in ["plan_json", "result_json"] {
        if present(key) {
            let name = a.get(key).and_then(|v| v.s()).ok_or_else(|| format!("bad {key}: expected a server-fixed file name under run/"))?;
            let p = if key == "plan_json" { stake_plan_json_path(root, name) } else { stake_result_json_path(root, name) }.map_err(|e| format!("bad {key}: {e}"))?;
            out.push(if key == "plan_json" { "--plan-json".to_string() } else { "--result-json".to_string() });
            out.push(p);
        }
    }
    Ok(out)
}

/// What a finished CLI job must restart, in the order the wallet file allows exactly one writer:
/// first a staking daemon this job paused (its start-up save completes before its ready line),
/// and only then the hot wallet RPC.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum RestartPlan {
    None,
    RpcOnly,
    DaemonThenRpc,
}

fn finalize_plan(gen_matches: bool, pass_some: bool, restart_daemon: bool, daemon_paused: bool, daemon_alive: bool) -> RestartPlan {
    if !(gen_matches && pass_some) {
        return RestartPlan::None;
    }
    if restart_daemon && daemon_paused && !daemon_alive {
        RestartPlan::DaemonThenRpc
    } else {
        RestartPlan::RpcOnly
    }
}

/// Tail of a file, at most `max` bytes (for live job progress).
fn tail_file_text(path: &Path, max: usize) -> String {
    let Ok(bytes) = fs::read(path) else { return String::new() };
    if bytes.len() <= max {
        String::from_utf8_lossy(&bytes).to_string()
    } else {
        String::from_utf8_lossy(&bytes[bytes.len() - max..]).to_string()
    }
}

/// Keep at most `max` characters from the end of `s` (char boundary safe).
fn tail_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        s.to_string()
    } else {
        s.chars().skip(n - max).collect()
    }
}

// ---------------------------------------------------------------------------------------------
// WP4 F068: wallet-job temporary files. Secrets written for a CLI job (exported view key, backup
// + recovery key, voter answer/pairing file) live in run/secrets/ (0700 dir, 0600 files) and,
// like the live progress files run/job-p<pid>-<id>.out|.err, carry the owning dashboard process
// id ("-p<pid>"). A crash can no longer leave them behind indefinitely: the next WalletMon::new
// sweeps files whose owning pid is gone, and any tagged or legacy (untagged) file older than
// 24 h. Files of a live process are never touched.
// ---------------------------------------------------------------------------------------------
const STALE_WALLET_TEMP_SECS: u64 = 24 * 60 * 60;

fn secrets_dir(root: &Path) -> PathBuf {
    root.join("run/secrets")
}

fn ensure_secrets_dir(root: &Path) -> PathBuf {
    let d = secrets_dir(root);
    let _ = fs::create_dir_all(&d);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&d, fs::Permissions::from_mode(0o700));
    }
    d
}

/// A unique secret temp file for this dashboard process inside run/secrets/.
fn secret_file(root: &Path, stem: &str, ext: &str) -> PathBuf {
    let d = ensure_secrets_dir(root);
    d.join(format!("{stem}-{}-{}-p{}.{ext}", now(), rand_hex(root), std::process::id()))
}

/// Write a secret temp file with 0600 permissions (unix; the 0700 run/secrets/ dir also guards
/// it elsewhere).
fn write_secret_file(path: &Path, data: &[u8]) -> std::io::Result<()> {
    fs::write(path, data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Live progress files of a non-sensitive job, tagged with the owning dashboard pid (F068).
fn job_stream_paths(root: &Path, id: u64) -> (PathBuf, PathBuf) {
    let dir = root.join("run");
    (dir.join(format!("job-p{}-{id}.out", std::process::id())), dir.join(format!("job-p{}-{id}.err", std::process::id())))
}

/// Whether a process with this pid is alive. On unix /proc/<pid> answers for foreign processes;
/// elsewhere only this process can own a live job of this dashboard (a foreign pid is treated
/// as gone, so a leftover from a crashed process is swept).
fn temp_pid_alive(pid: u32) -> bool {
    if pid == std::process::id() {
        return true;
    }
    #[cfg(unix)]
    {
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

/// The "-p<pid>" owner tag of a wallet-job temp file name (`...-p1234.json`, `...-p1234.out`),
/// or None for legacy untagged names.
fn temp_owner_pid(name: &str) -> Option<u32> {
    // Atomic private writes (`<name>.tmp-<childpid>`, e.g. store::write_private for a
    // viewkey export or a secret file) are owned by that child pid (review fix: the generic
    // "-p<pid>" scan below does not see through the ".tmp-<pid>" suffix and kept a killed
    // child's plaintext temp for 24 h).
    if let Some(i) = name.rfind(".tmp-") {
        let d = &name[i + 5..];
        if !d.is_empty() && d.len() <= 10 && d.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(pid) = d.parse::<u32>() {
                return Some(pid);
            }
        }
    }
    let stem = name.strip_suffix(".out").or_else(|| name.strip_suffix(".err")).unwrap_or(name);
    let stem = match stem.rfind('.') {
        Some(i) => &stem[..i],
        None => stem,
    };
    // "-p<pid>" either ends the stem (viewkey-...-p123.txt) or is followed by "-<id>"
    // (job-p123-7.err).
    let mut rest = stem;
    while let Some(i) = rest.find("-p") {
        let after = &rest[i + 2..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        let next = after[digits.len()..].chars().next();
        if !digits.is_empty() && digits.len() <= 10 && (next.is_none() || next == Some('-')) {
            if let Ok(pid) = digits.parse() {
                return Some(pid);
            }
        }
        rest = &rest[i + 2..];
    }
    None
}

/// True when a temp file is stale: its owning pid is not alive, or it is older than 24 h (covers
/// legacy untagged files and recycled pids). Files of this or another live process are kept.
fn stale_wallet_temp(path: &Path, name: &str, now_s: u64) -> bool {
    let age = fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| now_s.saturating_sub(d.as_secs()))
        .unwrap_or(u64::MAX);
    if age > STALE_WALLET_TEMP_SECS {
        return true;
    }
    match temp_owner_pid(name) {
        Some(pid) => !temp_pid_alive(pid),
        None => false,
    }
}

fn is_wallet_temp_name(name: &str) -> bool {
    name.starts_with("viewkey-")
        || name.starts_with("restore-")
        || name.starts_with("voter-answer-")
        || name.starts_with("voter-pairing-")
        || ((name.ends_with(".out") || name.ends_with(".err")) && name.starts_with("job-"))
}

/// WP4 F068: sweep stale wallet-job temporary secret files (run/secrets/*, legacy run/viewkey-*,
/// run/restore-*, run/voter-answer-*, run/voter-pairing-*, run/job-*.out|.err). Returns the number
/// of files removed. Never deletes a file of a live job (pid tag alive and younger than 24 h).
fn sweep_stale_wallet_temps(root: &Path) -> usize {
    let now_s = now();
    let mut removed = 0usize;
    let sweep = |dir: &Path, all_files: bool, removed: &mut usize| {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if !ft.is_file() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if !all_files && !is_wallet_temp_name(&name) {
                continue;
            }
            let p = e.path();
            if stale_wallet_temp(&p, &name, now_s) && fs::remove_file(&p).is_ok() {
                *removed += 1;
            }
        }
    };
    sweep(&secrets_dir(root), true, &mut removed);
    sweep(&root.join("run"), false, &mut removed);
    removed
}

/// WP4 F147: an app update was handed to Android's PackageInstaller and is waiting for the
/// confirmation / install. New wallet jobs, staking-daemon starts and signing RPC calls are
/// refused until the update completes (new process) or the install result/cancel clears it.
const UPDATE_PENDING_FILE: &str = "run/update.pending";
const UPDATE_PENDING_MSG: &str = "an app update is pending — the app is restarting to install it; wallet operations are paused until then";

fn update_pending(root: &Path) -> bool {
    root.join(UPDATE_PENDING_FILE).exists()
}

/// WP4 F147 review: the install-pending marker carries the nonce the native install guard wrote
/// into it. GET /api/wallet/busy echoes it as `update_pending_id` so the guard can tell its OWN
/// marker from a foreign/concurrent one: after writing the marker it re-checks only the wallet
/// busy/busy_job fields and ignores `update_pending` solely when the echoed id is its own nonce.
/// A marker without a usable id is echoed as null (the guard then fails closed).
fn update_pending_id(root: &Path) -> Option<String> {
    let raw = fs::read_to_string(root.join(UPDATE_PENDING_FILE)).ok()?;
    let id = raw.lines().next().unwrap_or("").trim();
    if id.is_empty() || id.len() > 128 { return None; }
    Some(id.to_string())
}

/// Live progress tail of a non-sensitive running job (`run/job-p<pid>-<id>.out|.err`, written by
/// the official wallet CLI; stdout first, then stderr). Sensitive jobs never expose a tail.
fn job_progress_text(root: &Path, id: u64) -> String {
    let (op, ep) = job_stream_paths(root, id);
    let o = tail_file_text(&op, 4000);
    let e = tail_file_text(&ep, 4000);
    let mut p = String::new();
    if !o.trim().is_empty() {
        p.push_str(o.trim_end());
    }
    if !e.trim().is_empty() {
        if !p.is_empty() {
            p.push('\n');
        }
        p.push_str(e.trim_end());
    }
    p
}

fn append_job_note(path: &Path, line: &str) {
    if let Ok(mut f) = fs::OpenOptions::new().append(true).open(path) {
        let _ = writeln!(f, "{line}");
    }
}

/// Map one line of official wallet output to a coarse progress stage. The CLI prints progress
/// lines as it prepares the witness, proves (`proving: …`, `proof: …`) and submits; the last
/// matching line wins so multi-bond/multi-step jobs move forward in the display.
fn stage_from_line(line: &str) -> Option<&'static str> {
    let l = line.trim().to_ascii_lowercase();
    if l.is_empty() {
        return None;
    }
    if l.contains("finalizing") || l.contains("restarting wallet service") || l.contains("restarting automatic attestations") {
        Some("finalizing")
    } else if l.contains("submitted") || l.contains("submitting") || l.contains("broadcast") || l.starts_with("proof:") || l.contains(" proof:") {
        Some("submitting")
    } else if l.contains("proving") || l.contains("building a new witness") || l.contains("generating proof") {
        Some("proving")
    } else if l.contains("merging small notes") || l.contains("preparing a note") {
        Some("preparing_funds")
    } else if l.contains("preparing")
        || l.contains("planning")
        || l.contains("synced to")
        || l.contains("syncing")
        || l.contains("another proof holds")
        || l.contains("waiting for the prover slot")
        || l.contains("checking")
    {
        Some("preparing")
    } else if l.contains("starting") {
        Some("starting")
    } else {
        None
    }
}

/// `bond <n> of <total>: <message>` notices printed by the official stake queue (`run_stake_queue`):
/// kind `funds` = preparing a note / merging small notes for that bond; kind `create` = the exact
/// note is ready and the bond creation (witness + proof + submit) starts.
fn parse_bond_notice(line: &str) -> Option<(u64, u64, &'static str)> {
    let rest = line.trim().strip_prefix("bond ")?;
    let (n_s, rest) = rest.split_once(" of ")?;
    let (t_s, rest) = rest.split_once(": ")?;
    let n = n_s.trim().parse::<u64>().ok()?;
    let total = t_s.trim().parse::<u64>().ok()?;
    if n == 0 || total == 0 || n > total {
        return None;
    }
    let kind = if rest.starts_with("preparing a note") || rest.starts_with("merging small notes") {
        "funds"
    } else if rest.ends_with(" Z0") {
        "create"
    } else {
        "other"
    };
    Some((n, total, kind))
}

/// `N bond(s) submitted` (the official stake command's final stdout line), or `in N bond(s)`
/// (the planned bond count printed at start: `<amount> Z0 in N bond(s): ...`).
fn parse_bonds_submitted_text(text: &str) -> Option<u64> {
    for line in text.lines() {
        if let Some(pos) = line.find("bond(s) submitted") {
            if let Some(tok) = line[..pos].split_whitespace().last() {
                if let Ok(n) = tok.parse::<u64>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn parse_bonds_total_text(text: &str) -> Option<u64> {
    for line in text.lines() {
        if let Some(pos) = line.find(" in ") {
            let after = &line[pos + 4..];
            if let Some(bpos) = after.find(" bond(s)") {
                if let Ok(n) = after[..bpos].trim().parse::<u64>() {
                    if n > 0 {
                        return Some(n);
                    }
                }
            }
        }
    }
    None
}

/// Genuine percent printed by the official prover progress callback: `proving... 1m30s (~42%)`.
/// Only that upstream estimate is reported; nothing is extrapolated or invented.
fn percent_from_line(line: &str) -> Option<f64> {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut last = None;
    while i < bytes.len() {
        if bytes[i] == b'~' {
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b'.') {
                j += 1;
            }
            if j > start && j < bytes.len() && bytes[j] == b'%' {
                if let Ok(v) = line[start..j].parse::<f64>() {
                    if v.is_finite() && (0.0..=100.0).contains(&v) {
                        last = Some(v);
                    }
                }
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    last
}

#[derive(Clone, Debug, Default)]
struct JobLive {
    stage: &'static str,
    percent: Option<f64>,
    bonds_total: Option<u64>,
    bond_current: Option<u64>,
    bonds_submitted: Option<u64>,
}

/// Parse the live state of a job from the official CLI text (stdout + stderr + live progress
/// tail): coarse stage, genuine prover percent when printed, and the multi-bond counters the
/// upstream stake queue reports (`bond N of M: …`, `in M bond(s)`, `N bond(s) submitted`).
fn job_live_from_text(running: bool, exit: Option<i32>, text: &str) -> JobLive {
    let lines: Vec<&str> = text.lines().collect();
    let mut stage = "starting";
    let mut percent = None;
    let mut bonds_total = parse_bonds_total_text(text);
    let mut bond_current = None;
    let mut create_events: Vec<(usize, u64)> = Vec::new();
    let mut funds_seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (idx, raw) in lines.iter().enumerate() {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        if let Some((n, total, kind)) = parse_bond_notice(t) {
            bonds_total = Some(bonds_total.map_or(total, |b| b.max(total)));
            bond_current = Some(n);
            match kind {
                "funds" => {
                    let c = funds_seen.entry(t.to_string()).or_insert(0);
                    *c += 1;
                    // The stake queue prints the same "preparing a note" notice on every outer
                    // poll while it waits for a note to be confirmed/spendable; a repeat is the
                    // CLI's own sign that it is waiting for confirmations, not a new proof.
                    stage = if *c >= 2 { "waiting_confirmations" } else { "preparing_funds" };
                }
                "create" => {
                    stage = "proving";
                    create_events.push((idx, n));
                }
                _ => {}
            }
            continue;
        }
        if let Some(s) = stage_from_line(t) {
            stage = s;
        }
        if let Some(p) = percent_from_line(t) {
            percent = Some(p);
        }
    }
    if !running {
        stage = if exit == Some(0) { "complete" } else { "failed" };
    }
    let listed = parse_bonds_submitted_text(text);
    let bonds_submitted = if !running {
        listed.or_else(|| (!create_events.is_empty()).then_some(create_events.len() as u64))
    } else if listed.is_some() {
        listed
    } else if create_events.is_empty() {
        bonds_total.map(|_| 0)
    } else {
        let mut submitted = 0u64;
        for (idx, _) in &create_events {
            let followed = lines.get(idx + 1..).unwrap_or(&[]).iter().any(|l| {
                let lt = l.trim();
                if lt.is_empty() {
                    return false;
                }
                let lo = lt.to_ascii_lowercase();
                // Lines printed while the bond proof is still running do not mean the creation
                // finished; any later notice/line after it does.
                !(lo.starts_with("proving") || lo.starts_with("dashboard:"))
            });
            if followed {
                submitted += 1;
            }
        }
        Some(submitted)
    };
    JobLive { stage, percent, bonds_total, bond_current, bonds_submitted }
}

fn job_text(j: &Job, progress: &str) -> String {
    let mut text = String::new();
    if !j.out.is_empty() {
        text.push_str(&j.out);
        text.push('\n');
    }
    if !j.err.is_empty() {
        text.push_str(&j.err);
        text.push('\n');
    }
    text.push_str(progress);
    text
}

fn job_live_for(j: &Job, progress: &str) -> JobLive {
    job_live_from_text(j.running, j.exit, &job_text(j, progress))
}

/// Coarse stage of a job from its (running, exit) state and text (for tests): `starting`,
/// `preparing`, `preparing_funds`, `proving`, `waiting_confirmations`, `submitting`,
/// `finalizing`, `complete` or `failed`.
#[cfg(test)]
fn job_stage(running: bool, exit: Option<i32>, text: &str) -> &'static str {
    job_live_from_text(running, exit, text).stage
}

const OPSTATS_FILE: &str = "run/wallet.opstats";

/// Append the duration of one completed signing job to the device's operation-time history
/// (`run/wallet.opstats`, one `name at secs bonds` line each, last 40 kept, mode 0600). Only real
/// successful non-dry `send` / `stake` jobs are recorded; previews and failures are never used
/// for estimates.
fn record_opstat(root: &Path, name: &str, at: u64, secs: u64, bonds: u64) {
    if !matches!(name, "send" | "stake") || secs == 0 || (name == "stake" && bonds == 0) {
        return;
    }
    let path = root.join(OPSTATS_FILE);
    let old = fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = old.lines().filter(|l| !l.trim().is_empty()).map(|s| s.to_string()).collect();
    lines.push(format!("{} {} {} {}", name, at, secs, bonds));
    if lines.len() > 40 {
        lines.drain(0..lines.len() - 40);
    }
    let tmp = root.join("run/wallet.opstats.tmp");
    let body = format!("{}\n", lines.join("\n"));
    if fs::write(&tmp, body).is_ok() && fs::rename(&tmp, &path).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
    } else {
        let _ = fs::remove_file(&tmp);
    }
}

fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

/// Rolling device-measured performance for the ETA display: median seconds for a completed send
/// and median seconds per submitted bond for a completed stake (from `run/wallet.opstats`).
fn opstats_summary(root: &Path) -> J {
    let txt = fs::read_to_string(root.join(OPSTATS_FILE)).unwrap_or_default();
    let mut send: Vec<f64> = Vec::new();
    let mut stake_per_bond: Vec<f64> = Vec::new();
    let mut stake_total: Vec<f64> = Vec::new();
    for line in txt.lines() {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() != 4 {
            continue;
        }
        let Ok(secs) = p[2].parse::<f64>() else { continue };
        let Ok(bonds) = p[3].parse::<f64>() else { continue };
        if !(secs.is_finite() && secs > 0.0) {
            continue;
        }
        match p[0] {
            "send" => send.push(secs),
            "stake" if bonds >= 1.0 => {
                stake_per_bond.push(secs / bonds);
                stake_total.push(secs);
            }
            _ => {}
        }
    }
    let send_med = median(&mut send);
    let stake_pb = median(&mut stake_per_bond);
    let stake_tot = median(&mut stake_total);
    let opt = |v: Option<f64>| v.filter(|x| x.is_finite()).map(J::Num).unwrap_or(J::Null);
    J::Obj(vec![
        ("send_secs".into(), opt(send_med)),
        ("send_samples".into(), J::Num(send.len() as f64)),
        ("stake_secs_per_bond".into(), opt(stake_pb)),
        ("stake_secs_total".into(), opt(stake_tot)),
        ("stake_samples".into(), J::Num(stake_pb_samples(&txt) as f64)),
    ])
}

fn stake_pb_samples(txt: &str) -> usize {
    txt.lines()
        .filter(|l| {
            let p: Vec<&str> = l.split_whitespace().collect();
            p.len() == 4 && p[0] == "stake" && p[3].parse::<f64>().map(|b| b >= 1.0).unwrap_or(false)
        })
        .count()
}

fn valid_amount(s: &str) -> bool {
    !s.is_empty() && s.len() <= 24 && s.chars().all(|c| c.is_ascii_digit() || c == '.') && s.chars().any(|c| c.is_ascii_digit())
}

enum Post {
    None,
    ReadFile(PathBuf),
    Backup(PathBuf, PathBuf),
}

/// Run one official `z0-wallet` CLI process. `stream` (two paths) makes stdout/stderr go to
/// files so the dashboard can show live progress while a long job (proving) runs; the files are
/// only used for non-sensitive jobs.
fn run_cli(root: &Path, args: &[String], envs: &[(String, SecretBytes)], post: Post, stream: Option<(&Path, &Path)>) -> (String, String, Option<i32>) {
    let bin = exe(root, "z0-wallet");
    let mut cmd = Command::new(&bin);
    cmd.args(args);
    cmd.env_remove(PASS_ENV);
    cmd.env_remove(PHRASE_ENV);
    for (k, n) in [("Z0_PA2_PROVER", "pa2-prover"), ("Z0_SA2_PROVER", "sa2-prover")] {
        let p = exe(root, n);
        if p.exists() {
            cmd.env(k, p);
        }
    }
    for (k, v) in envs {
        env_bytes(&mut cmd, k, v.as_slice());
    }
    cmd.stdin(Stdio::null());
    let mut streamed = None;
    if let Some((op, ep)) = stream {
        let open = |p: &Path| {
            fs::OpenOptions::new().write(true).create(true).truncate(true).open(p).map(|f| {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o600));
                }
                f
            })
        };
        if let (Ok(of), Ok(ef)) = (open(op), open(ep)) {
            cmd.stdout(Stdio::from(of));
            cmd.stderr(Stdio::from(ef));
            streamed = Some((op.to_path_buf(), ep.to_path_buf()));
        }
    }
    if streamed.is_none() {
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (String::new(), format!("cannot start {}: {e}", bin.display()), None),
    };
    let (mut so, mut se, code) = if let Some((op, ep)) = streamed {
        match child.wait() {
            Ok(status) => (fs::read_to_string(&op).unwrap_or_default(), fs::read_to_string(&ep).unwrap_or_default(), status.code()),
            Err(e) => (String::new(), format!("wait failed: {e}"), None),
        }
    } else {
        match child.wait_with_output() {
            Ok(o) => (String::from_utf8_lossy(&o.stdout).to_string(), String::from_utf8_lossy(&o.stderr).to_string(), o.status.code()),
            Err(e) => (String::new(), format!("wait failed: {e}"), None),
        }
    };
    match post {
        Post::None => {}
        Post::ReadFile(p) => {
            if let Ok(s) = fs::read_to_string(&p) {
                so.push_str(&s);
            }
            let _ = fs::remove_file(&p);
        }
        Post::Backup(b, k) => {
            let bk = fs::read_to_string(&b).unwrap_or_default();
            let rk = fs::read_to_string(&k).unwrap_or_default();
            let _ = fs::remove_file(&b);
            let _ = fs::remove_file(&k);
            if !bk.is_empty() || !rk.is_empty() {
                so = format!("---BACKUP-FILE---\n{}\n---RECOVERY-KEY---\n{}\n", bk.trim(), rk.trim());
            }
        }
    }
    if so.len() > MAX_JOB_OUT {
        so = so[so.len() - MAX_JOB_OUT..].to_string();
    }
    if se.len() > 8000 {
        se = se[se.len() - 8000..].to_string();
    }
    (so, se, code)
}

/// Result of one bounded-wait `z0-wallet` run ([`run_cli_timeout`]).
struct CliRun {
    out: String,
    err: String,
    code: Option<i32>,
    timed_out: bool,
}

/// Cap on each captured stdout/stderr pipe of a bounded CLI run (the watch-enrolment commands
/// print a single line; anything larger is discarded after the cap).
const CLI_RUN_CAP: usize = 64 * 1024;

fn read_capped<R: Read>(mut r: R, cap: usize) -> Vec<u8> {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match r.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len() < cap {
                    let take = n.min(cap - buf.len());
                    buf.extend_from_slice(&chunk[..take]);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    buf
}

/// Run one official `z0-wallet` CLI process with a bounded wait (v3.2.0 Phase 1 watch-only
/// enrolment; never used for the long-running signing jobs). The child environment never
/// inherits `Z0_WALLET_PASSPHRASE`, `Z0_RESTORE_PHRASE`, `Z0_WALLET_FILE` or the prover paths
/// from the dashboard process: `envs` is the complete set of secrets the child may receive.
/// On timeout the child is terminated (SIGTERM then SIGKILL on unix) and `timed_out` is set with
/// `code` None (never reported as success). stdout/stderr are captured with pipe readers so a
/// full pipe can never block the child, and both are capped.
fn run_cli_timeout(root: &Path, args: &[String], envs: &[(String, SecretBytes)], timeout: Duration) -> CliRun {
    let bin = exe(root, "z0-wallet");
    let mut cmd = Command::new(&bin);
    cmd.args(args);
    cmd.env_remove(PASS_ENV);
    cmd.env_remove(PHRASE_ENV);
    cmd.env_remove("Z0_WALLET_FILE");
    cmd.env_remove("Z0_PA2_PROVER");
    cmd.env_remove("Z0_SA2_PROVER");
    for (k, v) in envs {
        env_bytes(&mut cmd, k, v.as_slice());
    }
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return CliRun { out: String::new(), err: format!("cannot start z0-wallet: {e}"), code: None, timed_out: false };
        }
    };
    // Pipe readers send their capped output over a channel: collection after the wait is bounded
    // too, so a timed-out child (or a lingering descendant holding a pipe) can never hang the
    // enrolment on a join.
    let (tx, rx) = std::sync::mpsc::channel::<(u8, Vec<u8>)>();
    let mut expected = 0usize;
    if let Some(p) = child.stdout.take() {
        expected += 1;
        let tx1 = tx.clone();
        std::thread::spawn(move || {
            let _ = tx1.send((0, read_capped(p, CLI_RUN_CAP)));
        });
    }
    if let Some(p) = child.stderr.take() {
        expected += 1;
        let tx2 = tx.clone();
        std::thread::spawn(move || {
            let _ = tx2.send((1, read_capped(p, CLI_RUN_CAP)));
        });
    }
    drop(tx);
    let t0 = Instant::now();
    let mut timed_out = false;
    let mut code: Option<i32> = None;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                code = status.code();
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
        if t0.elapsed() >= timeout {
            timed_out = true;
            terminate(&mut child);
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if timed_out {
        // terminate() already reaped the child; a killed run is never a success.
        code = None;
    }
    let mut out = String::new();
    let mut err = String::new();
    let collect_deadline = Instant::now() + Duration::from_secs(2);
    let mut got = 0usize;
    while got < expected {
        let remain = collect_deadline.saturating_duration_since(Instant::now());
        if remain.is_zero() {
            break;
        }
        match rx.recv_timeout(remain) {
            Ok((0, b)) => {
                out = String::from_utf8_lossy(&b).to_string();
                got += 1;
            }
            Ok((_, b)) => {
                err = String::from_utf8_lossy(&b).to_string();
                got += 1;
            }
            Err(_) => break,
        }
    }
    CliRun { out, err, code, timed_out }
}

#[cfg(unix)]
pub(crate) fn env_bytes(cmd: &mut Command, k: &str, v: &[u8]) {
    use std::os::unix::ffi::OsStrExt;
    cmd.env(k, std::ffi::OsStr::from_bytes(v));
}

#[cfg(not(unix))]
pub(crate) fn env_bytes(cmd: &mut Command, k: &str, v: &[u8]) {
    cmd.env(k, String::from_utf8_lossy(v).as_ref());
}

/// Whether a process with this pid is still alive (a zombie's /proc/<pid>/cmdline is empty).
#[cfg(unix)]
fn pid_alive(pid: u32) -> bool {
    fs::read(format!("/proc/{pid}/cmdline")).map(|b| !b.is_empty()).unwrap_or(false)
}

#[cfg(not(unix))]
fn pid_alive(_pid: u32) -> bool {
    false
}

/// Stop a staking daemon that was adopted from a previous dashboard instance (not our child):
/// SIGTERM, wait up to 5 s, then SIGKILL.
#[cfg(unix)]
fn terminate_pid(pid: u32) {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    unsafe {
        kill(pid as i32, 15);
    }
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(5) && pid_alive(pid) {
        std::thread::sleep(Duration::from_millis(100));
    }
    if pid_alive(pid) {
        unsafe {
            kill(pid as i32, 9);
        }
    }
}

#[cfg(not(unix))]
fn terminate_pid(_pid: u32) {}

/// Whether a wallet process command line names this installation's SIGNING (hot) wallet file.
/// Used by the orphan cleanup to tell a leftover signing-wallet process (stopped/adopted) from
/// the v3.2.0 Phase 1 isolated read-only monitor processes, which must never be mistaken for
/// the hot wallet: the watch-only `z0-wallet-rpc` (`--wallet <base>/data/watch/z0-wallet.json
/// --token-file <base>/run/watch-rpc-token`), the scanner helpers and the watch enrolment CLI
/// (`create-watch`, `export-view-key` from `watch_enrol`) all point at `data/watch/` instead of
/// `data/wallet/`. The hot wallet path is matched as a whole path segment so a watch-wallet path
/// can never match it (and vice versa).
#[cfg_attr(not(unix), allow(dead_code))]
fn cmdline_is_hot_wallet(args: &[String], hot_wallet: &str) -> bool {
    if hot_wallet.is_empty() {
        return false;
    }
    // Watch-only scanner / enrolment commands are never the signing wallet, whatever base path.
    if args.iter().any(|a| {
        a.contains("watch-rpc-token")
            || a.contains("/data/watch/")
            || a.contains("\\data\\watch\\")
            || a.ends_with("/data/watch")
            || a.ends_with("\\data\\watch")
    }) {
        return false;
    }
    args.iter().any(|a| a.contains(hot_wallet))
}

/// Handle wallet processes left behind by a previous dashboard instance for this same base:
/// * an orphaned `z0-wallet-rpc` (hot wallet) or a `z0-wallet` CLI job still running is stopped
///   — it could hold the unlocked wallet / passphrase in memory with nobody left to control it;
/// * a running `z0-wallet ... staking-daemon` is **adopted instead of killed** (when
///   `allow_adopt`): the official daemon holds only the staking keystore key K_s ("hot keys:
///   attest, not spend"), so automatic attestations keep running across a dashboard restart
///   while the spending wallet stays locked. The new dashboard tracks its pid, reports it in
///   `/api/status` and can stop it with the same SIGTERM as one it spawned.
/// Returns the adopted daemon pid, if any. Strict match: the process must be a `z0-wallet-rpc`
/// or `z0-wallet` binary whose command line names this base's wallet file.
#[cfg(unix)]
fn adopt_or_kill_orphans(wallet: &Path, allow_adopt: bool) -> Option<u32> {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    let wallet_s = wallet.to_string_lossy().to_string();
    if wallet_s.is_empty() {
        return None;
    }
    let me = std::process::id() as i32;
    let mut victims: Vec<i32> = Vec::new();
    let mut daemons: Vec<u32> = Vec::new();
    if let Ok(rd) = fs::read_dir("/proc") {
        for e in rd.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            let pid = match name.parse::<i32>() {
                Ok(p) => p,
                Err(_) => continue,
            };
            if pid <= 1 || pid == me {
                continue;
            }
            let raw = match fs::read(e.path().join("cmdline")) {
                Ok(b) => b,
                Err(_) => continue,
            };
            if raw.is_empty() {
                continue;
            }
            let args: Vec<String> = raw.split(|b| *b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).to_string()).collect();
            let Some(a0) = args.first() else { continue };
            let base = a0.rsplit('/').next().unwrap_or("");
            if base != "z0-wallet-rpc" && base != "z0-wallet" {
                continue;
            }
            // v3.2.0 Phase 1: the isolated read-only watch-only wallet processes (`data/watch/`,
            // `run/watch-rpc-token`) belong to the live-balance monitor and are never treated as
            // hot-wallet orphans here.
            if !cmdline_is_hot_wallet(&args, &wallet_s) {
                continue;
            }
            if allow_adopt && base == "z0-wallet" && args.iter().any(|a| a == "staking-daemon") {
                daemons.push(pid as u32);
                continue;
            }
            victims.push(pid);
        }
    }
    daemons.sort_unstable();
    let adopted = daemons.first().copied();
    for extra in daemons.iter().skip(1) {
        victims.push(*extra as i32);
    }
    if !victims.is_empty() {
        for pid in &victims {
            unsafe {
                kill(*pid, 15);
            }
        }
        let alive = |p: &i32| fs::read(format!("/proc/{p}/cmdline")).map(|b| !b.is_empty()).unwrap_or(false);
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(2) && victims.iter().any(alive) {
            std::thread::sleep(Duration::from_millis(100));
        }
        for pid in victims.iter().filter(|p| alive(p)) {
            unsafe {
                kill(*pid, 9);
            }
        }
        eprintln!("z0-dashboard: stopped {} orphaned wallet process(es) from a previous session (keeping automatic attestations running)", victims.len());
    }
    if let Some(pid) = adopted {
        eprintln!("z0-dashboard: adopted running staking daemon pid {pid} (automatic attestations continue; spending stays locked)");
    }
    adopted
}

#[cfg(not(unix))]
fn adopt_or_kill_orphans(_wallet: &Path, _allow_adopt: bool) -> Option<u32> {
    None
}

// ---------------------------------------------------------------------------------------------
// v3.2.0 Phase 1: live-balance enrolment (`POST /api/watch/enroll`, WalletMon::watch_enrol).
//
// The signing wallet's FULL view key is exported with the official CLI into a 0600 temp file in
// run/secrets/ and immediately turned into an isolated watch-only wallet under data/watch/; the
// view key never reaches a job log, the API response or the WebView, and the temp files are
// deleted on every exit path. The watch-only wallet gets its own passphrase (generated on the
// device, 64 lowercase hex) which the dashboard only ever writes to a 0600 temp file for the
// `create-watch` child; the hot-wallet passphrase reaches only the `export-view-key` child's
// environment and never the `create-watch` child (its env has Z0_WALLET_PASSPHRASE,
// Z0_RESTORE_PHRASE and Z0_WALLET_FILE removed).
// ---------------------------------------------------------------------------------------------

const WATCH_DIR_REL: &str = "data/watch";
const WATCH_WALLET_REL: &str = "data/watch/z0-wallet.json";
/// Bound on each official CLI call during enrolment (two Argon2id opens of the signing wallet).
const WATCH_CLI_TIMEOUT_SECS: u64 = 60;

fn valid_watch_passphrase(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Exact non-negative integer below 2^53 from a parsed JSON number (`J::Num` is f64).
fn j_exact_u64(v: &J) -> Option<u64> {
    let n = v.f()?;
    if !n.is_finite() || n < 0.0 || n.fract() != 0.0 || n >= 9_007_199_254_740_992.0 {
        return None;
    }
    Some(n as u64)
}

/// Hot-wallet `get_transfers` summary used to choose the watch-only scan start: the lowest
/// incoming transfer height (if any) and the wallet's own persisted scan tip (`result.height`).
#[derive(Clone, Debug, PartialEq, Eq)]
struct WatchHistory {
    min_incoming: Option<u64>,
    wallet_tip: Option<u64>,
}

/// Choose the scan start (birthday) height for the watch-only wallet. Priority:
/// * the recorded `run/wallet.birthday` (the exact `--birthday` of create/restore), else
/// * the lowest incoming transfer height minus one (floor 1), else
/// * the hot wallet's own synced scan tip (`result.height`) when the transfer list is empty:
///   notes already on chain below that tip were scanned by the hot wallet and would have shown
///   up as transfers, so nothing below the tip can be missed; using the NODE height instead
///   would skip notes the hot wallet has not scanned yet (and the watch would then report
///   Live/Green with an understated balance). Without a wallet tip the birthday is unknown and
///   enrolment refuses (never guess node height).
/// The result is clamped to `[1, min(wallet_tip, node_height)]` (a too-high value would miss
/// notes; a too-low one is safe only when the node still serves the blocks).
fn watch_pick_birthday(file_birthday: Option<u64>, history: Option<WatchHistory>, node_height: u64) -> Option<u64> {
    let hist = match history {
        Some(h) => Some(h),
        None => None,
    };
    let hi = match hist.as_ref().and_then(|h| h.wallet_tip) {
        Some(t) => t.min(node_height.max(1)).max(1),
        None => node_height.max(1),
    };
    let raw = match file_birthday {
        Some(b) => b,
        None => {
            let h = hist?;
            match h.min_incoming {
                Some(min_h) => min_h.saturating_sub(1).max(1),
                None => match h.wallet_tip {
                    Some(t) => t.max(1),
                    None => return None,
                },
            }
        }
    };
    Some(raw.clamp(1, hi))
}

/// Parse a hot-wallet `get_transfers` reply into [`WatchHistory`]: the lowest positive `height`
/// among `result.transfers` and the wallet's scan tip `result.height` (required for choosing a
/// safe birthday when the history is empty). A malformed reply/entry is an error: the enrolment
/// refuses rather than guessing a birthday.
fn watch_parse_history(resp: &J) -> Result<WatchHistory, String> {
    let res = resp.get("result").ok_or_else(|| "the wallet service returned no result".to_string())?;
    let list = match res.get("transfers") {
        Some(J::Arr(a)) => a,
        _ => return Err("the wallet service reply has no transfer list".to_string()),
    };
    let wallet_tip = match res.get("height") {
        None | Some(J::Null) => None,
        Some(v) => Some(j_exact_u64(v).ok_or_else(|| "the wallet service reply has a malformed scan height".to_string())?),
    };
    let mut min_h: Option<u64> = None;
    for t in list {
        if !matches!(t, J::Obj(_)) {
            return Err("the wallet transfer list is malformed".to_string());
        }
        match t.get("height") {
            None | Some(J::Null) => continue,
            Some(v) => {
                let h = j_exact_u64(v).ok_or_else(|| "the wallet transfer list is malformed".to_string())?;
                min_h = Some(min_h.map_or(h, |m| m.min(h)));
            }
        }
    }
    Ok(WatchHistory { min_incoming: min_h, wallet_tip })
}

/// Verify the PUBLIC v2 header of the freshly created watch-only wallet and return its network.
/// Never reads or exposes the encrypted payload. Requires `format == "z0-wallet"`, `version == 2`,
/// a non-empty `salt` (the scanner derives the wallet identity from it) and a bounded `network`.
fn wallet_header_network(path: &Path) -> Result<String, String> {
    let md = fs::metadata(path).map_err(|_| "the watch-only wallet file was not created".to_string())?;
    if !md.is_file() || md.len() == 0 || md.len() > WALLET_IDENTITY_MAX_FILE_BYTES {
        return Err("the watch-only wallet file is empty or unreadable".to_string());
    }
    let raw = fs::read_to_string(path).map_err(|_| "the watch-only wallet file is unreadable".to_string())?;
    let j = crate::parse_json(&raw).map_err(|_| "the watch-only wallet file is not valid JSON".to_string())?;
    if j.get("format").and_then(|v| v.s()) != Some("z0-wallet") || j.get("version").and_then(|v| v.f()) != Some(2.0) {
        return Err("the watch-only wallet file is not a v2 z0-wallet".to_string());
    }
    let salt = j.get("salt").and_then(|v| v.s()).map(|s| s.trim()).filter(|s| !s.is_empty() && s.len() <= 128);
    if salt.is_none() {
        return Err("the watch-only wallet header has no salt".to_string());
    }
    let net = j.get("network").and_then(|v| v.s()).map(|s| s.trim()).unwrap_or("");
    if net.is_empty() || net.len() > 24 || !net.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        return Err("the watch-only wallet header has no valid network".to_string());
    }
    Ok(net.to_string())
}

/// Validate the exported view key file's format/level WITHOUT retaining, logging or returning
/// its content: JSON `format == "z0-view-key"` and `level == "full"` only. The file bytes are
/// wiped after the check.
fn view_key_file_is_full(path: &Path) -> bool {
    let md = match fs::metadata(path) {
        Ok(m) => m,
        Err(_) => return false,
    };
    if !md.is_file() || md.len() == 0 || md.len() > 1024 * 1024 {
        return false;
    }
    let mut raw = match fs::read(path) {
        Ok(b) => b,
        Err(_) => return false,
    };
    let ok = std::str::from_utf8(&raw)
        .ok()
        .and_then(|s| crate::parse_json(s).ok())
        .map(|j| {
            j.get("format").and_then(|v| v.s()) == Some("z0-view-key")
                && j.get("level").and_then(|v| v.s()) == Some("full")
        })
        .unwrap_or(false);
    wipe_bytes(&mut raw);
    ok
}

/// `<...> fingerprint <fp>` from the official `create-watch` stdout line -> a short sanitized
/// fingerprint token (public value; never a key or passphrase).
fn watch_fingerprint_from_stdout(out: &str) -> Option<String> {
    // The official line is `watch-only wallet <path> on <net>; fingerprint <fp>`; also accept a
    // line that starts with `fingerprint ` (the other CLI prints).
    let mut fp_raw: Option<&str> = None;
    for line in out.lines().rev() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("fingerprint ") {
            fp_raw = Some(rest);
            break;
        }
        if let Some(i) = t.rfind("; fingerprint ") {
            fp_raw = Some(&t[i + "; fingerprint ".len()..]);
            break;
        }
    }
    let fp = fp_raw?.trim();
    let fp: String = fp.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':')).take(64).collect();
    if fp.is_empty() {
        None
    } else {
        Some(fp)
    }
}

/// Short, secret-free error summary for a failed enrolment CLI run: redacts known credential
/// material, hides the dashboard base path, collapses whitespace and caps the length.
fn cli_error_summary(root: &Path, out: &str, err: &str, code: Option<i32>, timed_out: bool, what: &str) -> String {
    if timed_out {
        return format!("{what} timed out");
    }
    let raw = redact_wallet_log(root, if err.trim().is_empty() { out } else { err });
    let base = root.to_string_lossy().to_string();
    let mut t = if base.is_empty() { raw } else { raw.replace(&base, "<base>") };
    t = t.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" / ");
    if t.chars().count() > 200 {
        t = t.chars().take(200).collect::<String>();
    }
    match code {
        Some(c) => format!("{what} failed (exit {c}){}{}", if t.is_empty() { "" } else { ": " }, t),
        None => format!("{what} failed{}{}", if t.is_empty() { "" } else { ": " }, t),
    }
}

/// Node `getinfo` fields needed by the enrolment: the current height (birthday clamp) and the
/// network name (watch-wallet header check). Direct z0d RPC on the local port, like the
/// scanner; returns None when the node does not answer or the reply is unusable.
struct EnrolNodeInfo {
    height: u64,
    network: String,
}

/// RAII cleanup of a watch enrolment: removes the temp secrets and any `data/watch/*.tmp*`
/// leftovers, releases the reserved busy slot and restarts the hot signing RPC when the session
/// is still unlocked (mirrors the CLI job finalizer). `finish()` runs it explicitly before the
/// job is reported complete; `Drop` is the safety net for every early return.
struct WatchEnrolGuard<'a> {
    mon: &'a WalletMon,
    job_id: u64,
    clean: Vec<PathBuf>,
    finished: bool,
}

impl<'a> WatchEnrolGuard<'a> {
    fn new(mon: &'a WalletMon, job_id: u64) -> WatchEnrolGuard<'a> {
        WatchEnrolGuard { mon, job_id, clean: Vec::new(), finished: false }
    }

    fn finish(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        for p in &self.clean {
            let _ = fs::remove_file(p);
            // Also remove the private-write temp siblings `<name>.tmp-<childpid>`: a killed
            // export-view-key child can leave the plaintext full view key there (review fix).
            if let (Some(dir), Some(name)) = (p.parent(), p.file_name().and_then(|s| s.to_str())) {
                let pre = format!("{name}.tmp-");
                if let Ok(rd) = fs::read_dir(dir) {
                    for e in rd.flatten() {
                        let n = e.file_name().to_string_lossy().to_string();
                        if n.starts_with(&pre) {
                            let _ = fs::remove_file(e.path());
                        }
                    }
                }
            }
        }
        self.clean.clear();
        remove_watch_tmps(&self.mon.root);
        let mut st = self.mon.st.lock().unwrap_or_else(|e| e.into_inner());
        let was_ours = st.busy == Some(self.job_id);
        if was_ours {
            st.busy = None;
            st.busy_name.clear();
        }
        if was_ours && st.pass.is_some() && !st.daemon_starting && !st.recovering {
            if let Err(e) = self.mon.ensure_rpc(&mut st) {
                st.last_error = e;
                self.mon.stop_spending(&mut st);
            }
        }
    }
}

impl Drop for WatchEnrolGuard<'_> {
    fn drop(&mut self) {
        self.finish();
    }
}

/// Remove scanner/atomic temp leftovers under `data/watch/` (`*.tmp`, `*.tmp-*`); never touches
/// the wallet file itself.
fn remove_watch_tmps(root: &Path) {
    if let Ok(rd) = fs::read_dir(root.join(WATCH_DIR_REL)) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.contains(".tmp-") || name.ends_with(".tmp") {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

impl WalletMon {
    pub fn new(root: &Path) -> WalletMon {
        let wallet = root.join("data/wallet/z0-wallet.json");
        // Adopt a running staking daemon only in full wallet mode — the mode that owns it. In any
        // other mode a leftover daemon is treated like any other orphan and stopped.
        let full_mode = fs::read_to_string(root.join("run/wallet.mode")).map(|s| s.trim() == "full").unwrap_or(false);
        let adopted = adopt_or_kill_orphans(&wallet, full_mode);
        // WP4 F068: remove wallet-job temporary secret files left behind by a crashed session
        // (only files whose owning pid is gone, or untagged files older than 24 h).
        let swept = sweep_stale_wallet_temps(root);
        if swept > 0 {
            eprintln!("z0-dashboard: removed {swept} stale wallet-job temporary file(s) left by an earlier session");
        }
        let saved_sync = fs::read_to_string(root.join("run/wallet.sync.json")).ok().and_then(|s| crate::parse_json(&s).ok());
        let snum = |k: &str| saved_sync.as_ref().and_then(|j| j.get(k)).and_then(|v| v.f()).map(|v| v as u64);
        let sstr = |k: &str| saved_sync.as_ref().and_then(|j| j.get(k)).and_then(|v| v.s()).map(|s| s.to_string()).filter(|s| !s.is_empty());
        let saved_last_ok = snum("last_ok_unix");
        let sync_saved = saved_sync.as_ref().map(|j| j.to_json()).unwrap_or_default();
        // An adopted daemon keeps writing to logs/wallet-daemon.log: progress parsing starts at
        // the current end of the log (lines from the previous dashboard instance are not ours).
        let adopted_log_offset = if adopted.is_some() { fs::metadata(root.join("logs/wallet-daemon.log")).map(|m| m.len()).unwrap_or(0) } else { 0 };
        WalletMon {
            root: root.to_path_buf(),
            st: Mutex::new(St {
                pass: None,
                rpc: None,
                rpc_started: 0,
                rpc_prover: false,
                last_activity: 0,
                generation: 0,
                daemon: None,
                daemon_pid: adopted,
                daemon_started: if adopted.is_some() { now() } else { 0 },
                daemon_starting: false,
                daemon_cancel: false,
                daemon_paused: false,
                recovering: false,
                daemon_log_offset: adopted_log_offset,
                daemon_progress_parsed_upto: adopted_log_offset,
                daemon_progress: crate::vote_journal::DaemonProgress::default(),
                staking_epoch_blocks: None,
                key_period_blocks: None,
                fresh_until: 0,
                fresh_throttle: fresh_throttle_load(root, now()),
                busy: None,
                busy_name: String::new(),
                last_balance: None,
                last_height: None,
                last_error: String::new(),
                balance_height: snum("balance_height"),
                balance_at: 0,
                sync_height: snum("height"),
                sync_finalized: snum("finalized_height"),
                synced_unix: saved_last_ok,
                sync_error: sstr("sync_error"),
                sync_checked_at: 0,
                last_sync_ok: saved_last_ok,
                last_sync_error_at: snum("error_unix"),
                sync_saved,
                preview_hold: 0,
                preview_rpc_was_running: false,
                preview_restart_pending: false,
            }),
            fresh_gate: Mutex::new(()),
            jobs: Mutex::new(Vec::new()),
            next_id: AtomicU64::new(1),
            vote_probe: Mutex::new(None),
        }
    }

    /// Record a `get_balance` answer's height/time.
    fn note_balance(&self, st: &mut St, res: &J) {
        st.balance_at = now();
        if let Some(h) = res.get("height").and_then(|v| v.f()) {
            st.balance_height = Some(h as u64);
        }
        self.save_sync(st);
    }

    /// Record a `get_height` answer: the wallet's scan height, the last successful sync time
    /// (`synced_unix`, 0 = none since the RPC started) and `sync_error`. The last successful
    /// sync ever is kept across failures and persisted so the dashboard can show it while the
    /// wallet is locked or after a restart.
    fn note_height(&self, st: &mut St, res: &J) {
        if let Some(h) = res.get("height").and_then(|v| v.f()) {
            st.sync_height = Some(h as u64);
        }
        if let Some(f) = res.get("finalized_height").and_then(|v| v.f()) {
            st.sync_finalized = Some(f as u64);
        }
        let synced = res.get("synced_unix").and_then(|v| v.f()).map(|v| v as u64).unwrap_or(0);
        st.synced_unix = Some(synced);
        let err = res.get("sync_error").and_then(|v| v.s()).map(|s| s.to_string()).filter(|s| !s.is_empty());
        let nowu = now();
        match &err {
            Some(e) => {
                if st.sync_error.as_deref() != Some(e.as_str()) {
                    st.last_sync_error_at = Some(nowu);
                }
                st.sync_error = Some(e.clone());
                if synced > 0 {
                    st.last_sync_ok = Some(st.last_sync_ok.map_or(synced, |old| old.max(synced)));
                }
            }
            None => {
                st.sync_error = None;
                if synced > 0 {
                    st.last_sync_ok = Some(st.last_sync_ok.map_or(synced, |old| old.max(synced)));
                }
            }
        }
        st.sync_checked_at = nowu;
        self.save_sync(st);
    }

    /// Persist the sync metadata atomically (owner-only), only when it changed.
    fn save_sync(&self, st: &mut St) {
        let body = J::Obj(vec![
            ("last_ok_unix".into(), st.last_sync_ok.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
            ("height".into(), st.sync_height.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
            ("finalized_height".into(), st.sync_finalized.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
            ("sync_error".into(), st.sync_error.clone().map(J::Str).unwrap_or(J::Null)),
            ("error_unix".into(), st.last_sync_error_at.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
            ("balance_height".into(), st.balance_height.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ])
        .to_json();
        if body == st.sync_saved {
            return;
        }
        let dir = self.root.join("run");
        if fs::create_dir_all(&dir).is_err() {
            return;
        }
        let tmp = dir.join("wallet.sync.json.tmp");
        let dst = dir.join("wallet.sync.json");
        if fs::write(&tmp, &body).is_err() || fs::rename(&tmp, &dst).is_err() {
            return;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&dst, fs::Permissions::from_mode(0o600));
        }
        st.sync_saved = body;
    }

    fn wallet_path(&self) -> PathBuf {
        self.root.join("data/wallet/z0-wallet.json")
    }
    fn wallet_export_dir(&self) -> PathBuf {
        self.root.join("data/wallet/export")
    }
    /// True while a restored installation waits for the owner's activation confirmation
    /// (run/restore.pending.json planted by the app's backup restore).
    fn restore_pending(&self) -> bool {
        self.root.join("run/restore.pending.json").is_file()
    }

    pub fn wallet_exists(&self) -> bool {
        self.wallet_path().exists()
    }

    // ---------------------------------------------------------------- v3.2.0 accessors
    // Small read-only state accessors used by the automatic-staking (approval mode), live
    // balance and alert routes. They never change RPC/job/lock semantics and never expose or
    // log passphrases.

    /// True while the spending session is unlocked. Applies the normal idle auto-lock tick first
    /// (the same rule `/api/status` applies), then releases the state lock.
    pub fn is_unlocked(&self) -> bool {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        self.tick_locked(&mut st);
        st.pass.is_some()
    }

    /// True while the fresh-authentication window opened by `fresh_auth`/`unlock` is open on
    /// an unlocked session (sensitive routes: autostake enable/fee/approve, watch opt-in, alerts).
    pub fn fresh_ok(&self) -> bool {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        self.tick_locked(&mut st);
        st.pass.is_some() && now() <= st.fresh_until
    }

    /// True while a wallet CLI job holds the single busy slot.
    pub fn is_busy(&self) -> bool {
        self.st.lock().unwrap_or_else(|e| e.into_inner()).busy.is_some()
    }

    /// Stable public wallet identity fingerprint for binding owner authorisations (automatic
    /// staking, live balances). It is derived from the public v2 wallet header (see
    /// `derive_wallet_identity`) and persisted to `run/wallet.identity` on the first successful
    /// unlock. Fail closed: a missing wallet, a restored installation awaiting confirmation, a
    /// corrupt/empty identity file, or a persisted identity that differs from the wallet on disk
    /// all return "" (authorisations bound to another identity are then disabled).
    pub fn identity_basis(&self) -> String {
        if self.restore_pending() {
            return String::new();
        }
        if !self.wallet_path().is_file() {
            return String::new();
        }
        let derived = derive_wallet_identity(&self.root);
        match (read_wallet_identity_file(&self.root), derived) {
            (Some(s), _) if s.is_empty() => String::new(),
            (Some(s), Some(d)) if s == d => s,
            (Some(_), Some(_)) => String::new(),
            // Wallet present but header not derivable (legacy/unknown format): the persisted
            // identity written on an earlier unlock stays authoritative.
            (Some(s), None) => s,
            (None, Some(d)) => d,
            (None, None) => String::new(),
        }
    }

    /// Persist the derived wallet identity on the first successful unlock (never overwrites an
    /// existing identity file, so a tampered or mismatched file keeps failing closed).
    fn note_identity_on_unlock(&self) {
        if self.restore_pending() {
            return;
        }
        let Some(d) = derive_wallet_identity(&self.root) else { return };
        if read_wallet_identity_file(&self.root).is_none() {
            let _ = write_wallet_identity(&self.root, &d);
        }
    }

    /// `voting-only` (default), `full` or `external`.
    pub fn mode(&self) -> String {
        match fs::read_to_string(self.root.join("run/wallet.mode")).unwrap_or_default().trim().to_ascii_lowercase().as_str() {
            "full" => "full".into(),
            "external" => "external".into(),
            _ => "voting-only".into(),
        }
    }

    /// Network name recorded in the PUBLIC v2 wallet header (`data/wallet/z0-wallet.json`), if
    /// the file exists and carries a valid bounded name. Never reads or exposes the encrypted
    /// payload. Used to check the stake plan's `chain`/`wallet_network` against this wallet.
    pub fn wallet_network(&self) -> Option<String> {
        if self.restore_pending() {
            return None;
        }
        let raw = fs::read_to_string(self.wallet_path()).ok()?;
        let j = crate::parse_json(&raw).ok()?;
        let net = j.get("network").and_then(|v| v.s()).map(|s| s.trim()).unwrap_or("");
        if net.is_empty() || net.len() > 24 || !net.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            return None;
        }
        Some(net.to_string())
    }

    fn lock_minutes(&self) -> u64 {
        fs::read_to_string(self.root.join("run/wallet.lock_minutes"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|v| v.min(240))
            .unwrap_or(DEFAULT_LOCK_MINUTES)
    }

    /// Payment suite key directory for the prover (newest mainnet suite present, else the base).
    fn pa2_keys_dir(&self) -> Option<PathBuf> {
        for d in ["pa2-main-d2g8", "pa2-main-d2g", "pa2-main"] {
            let p = self.root.join("data/payment-suites").join(d);
            if p.join("manifest.txt").exists() {
                return Some(p);
            }
        }
        None
    }
    fn sa2_keys_dir(&self) -> Option<PathBuf> {
        let p = self.root.join("data/stake-suites/sa2-main");
        p.join("manifest.txt").exists().then_some(p)
    }
    fn prover_bin(&self, name: &str) -> Option<PathBuf> {
        let p = exe(&self.root, name);
        p.exists().then_some(p)
    }

    fn rpc_token(&self) -> String {
        let p = self.root.join("run/wallet-rpc-token");
        if let Ok(s) = fs::read_to_string(&p) {
            let t = s.trim().to_string();
            if t.len() >= 16 {
                return t;
            }
        }
        let t = rand_hex(&self.root);
        let _ = fs::write(&p, format!("{t}\n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o600));
        }
        t
    }

    fn node_rpc_token(&self) -> String {
        fs::read_to_string(self.root.join("data/rpc-token")).map(|s| s.trim().to_string()).unwrap_or_default()
    }

    fn voter_addr(&self) -> String {
        let s = fs::read_to_string(self.root.join("run/voter.addr")).unwrap_or_default();
        let t = s.trim();
        if !t.is_empty() && t.contains(':') && !t.contains(char::is_whitespace) {
            t.to_string()
        } else {
            "127.0.0.1:39771".into()
        }
    }

    // ---------------------------------------------------------------- HTTP

    fn http_post(addr: &str, token: &str, body: &str, read_ms: u64) -> Option<String> {
        let sa = addr.parse().ok()?;
        let mut s = TcpStream::connect_timeout(&sa, Duration::from_millis(1500)).ok()?;
        let _ = s.set_read_timeout(Some(Duration::from_millis(read_ms)));
        let _ = s.set_write_timeout(Some(Duration::from_millis(1500)));
        let req = format!(
            "POST / HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        s.write_all(req.as_bytes()).ok()?;
        let mut resp = Vec::new();
        let _ = s.read_to_end(&mut resp);
        let txt = String::from_utf8_lossy(&resp);
        let (head, rest) = txt.split_once("\r\n\r\n")?;
        let code = head.split_whitespace().nth(1).and_then(|c| c.parse::<u16>().ok()).unwrap_or(0);
        if code == 0 {
            return None;
        }
        let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") { crate::dechunk(rest)? } else { rest.to_string() };
        Some(body.trim().to_string())
    }

    // ---------------------------------------------------------------- session

    fn rpc_alive(&self, st: &mut St) -> bool {
        if let Some(c) = st.rpc.as_mut() {
            if let Ok(Some(_)) = c.try_wait() {
                st.rpc = None;
                return false;
            }
            true
        } else {
            false
        }
    }

    /// Start the official z0-wallet-rpc process with the given passphrase (child env only).
    fn start_rpc(&self, st: &mut St, pass: &[u8]) -> Result<(), String> {
        // Never start the hot wallet RPC inside a read-only preview fingerprint window: its
        // start-up sync can rewrite the wallet file (defence in depth for direct callers such
        // as the full unlock path; security-review fix).
        if st.preview_hold > 0 {
            return Err("a stake preview is in progress; try again shortly".into());
        }
        let wallet = self.wallet_path();
        if !wallet.exists() {
            return Err("no wallet file yet: create or import a wallet first".into());
        }
        let bin = exe(&self.root, "z0-wallet-rpc");
        if !bin.exists() {
            return Err(format!("{} not found (bundled wallet binary missing)", bin.display()));
        }
        let _ = self.rpc_token();
        let log = self.root.join("logs/wallet-rpc.log");
        let _ = fs::create_dir_all(self.root.join("logs"));
        let logf = fs::OpenOptions::new().create(true).append(true).open(&log).ok();
        let mut cmd = Command::new(&bin);
        cmd.arg("--wallet").arg(&wallet);
        cmd.arg("--passphrase-env").arg(PASS_ENV);
        cmd.arg("--listen").arg(RPC_ADDR);
        cmd.arg("--token-file").arg(self.root.join("run/wallet-rpc-token"));
        cmd.arg("--node").arg("http://127.0.0.1:9930");
        cmd.arg("--node-token-file").arg(self.root.join("data/rpc-token"));
        // The payment prover is only configured when the node actually accepts a payment-air
        // suite; otherwise the session still starts for balances/history (transfers disabled).
        let use_prover = self.prover_bin("pa2-prover").is_some() && self.pa2_keys_dir().is_some() && self.node_has_pa2_suite().unwrap_or(false);
        if use_prover {
            if let Some(p) = self.prover_bin("pa2-prover") {
                cmd.arg("--prover-kind").arg("pa2");
                cmd.arg("--pa2-prover").arg(p);
                if let Some(k) = self.pa2_keys_dir() {
                    cmd.arg("--pa2-keys").arg(k);
                }
                cmd.arg("--prover-device").arg("cpu");
                cmd.arg("--prover-slot").arg(self.root.join("run/prover.slot"));
            }
        }
        cmd.arg("--sync-every").arg("10");
        cmd.env_remove(PASS_ENV);
        cmd.env_remove("Z0_PA2_PROVER");
        cmd.env_remove("Z0_SA2_PROVER");
        if use_prover {
            if let Some(p) = self.prover_bin("pa2-prover") { cmd.env("Z0_PA2_PROVER", p); }
            if let Some(p) = self.prover_bin("sa2-prover") { cmd.env("Z0_SA2_PROVER", p); }
        }
        env_bytes(&mut cmd, PASS_ENV, pass);
        cmd.stdin(Stdio::null());
        match logf {
            Some(f) => {
                let f2 = f.try_clone().ok();
                cmd.stdout(Stdio::from(f));
                if let Some(f2) = f2 {
                    cmd.stderr(Stdio::from(f2));
                } else {
                    cmd.stderr(Stdio::null());
                }
            }
            None => {
                cmd.stdout(Stdio::null());
                cmd.stderr(Stdio::null());
            }
        }
        let log_start = fs::metadata(&log).map(|m| m.len()).unwrap_or(0);
        let mut child = cmd.spawn().map_err(|e| format!("cannot start z0-wallet-rpc: {e}"))?;
        let t0 = Instant::now();
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                // F091/G8: the excerpt is embedded in the error returned by the API and stored in
                // last_error — redact credential material before exposing it.
                let tail = redact_wallet_log(&self.root, &tail_from(&log, log_start, 300));
                let msg = if tail.is_empty() { format!("z0-wallet-rpc exited ({status})") } else { format!("z0-wallet-rpc exited ({status}): {tail}") };
                return Err(msg);
            }
            if TcpStream::connect_timeout(&format!("127.0.0.1:{RPC_PORT}").parse().unwrap(), Duration::from_millis(150)).is_ok() {
                st.rpc = Some(child);
                st.rpc_started = now();
                st.rpc_prover = use_prover;
                // A fresh RPC process starts its background sync from zero: the last successful
                // sync time it reports (synced_unix) is not known until the first check. The
                // historical last_sync_ok is kept for display.
                st.synced_unix = None;
                st.sync_checked_at = 0;
                return Ok(());
            }
            if t0.elapsed() > Duration::from_secs(25) {
                terminate(&mut child);
                return Err("z0-wallet-rpc did not start listening within 25 s".into());
            }
            std::thread::sleep(Duration::from_millis(120));
        }
    }

    fn stop_rpc(&self, st: &mut St) {
        self.stop_rpc_mode(st, true);
    }

    /// Stop the hot wallet-rpc. `flush_save`: ask it to refresh (which saves/re-encrypts the
    /// wallet file unconditionally). Dry-run previews stop the child WITHOUT a flush save
    /// (after the route has already flushed the synced state and fingerprinted the files), so
    /// the preview job itself leaves the wallet bytes unchanged; otherwise every prepare on a
    /// device with a running hot wallet-rpc would fail the fingerprint check (emulator finding).
    fn stop_rpc_mode(&self, st: &mut St, flush_save: bool) {
        if let Some(mut c) = st.rpc.take() {
            if flush_save && st.pass.is_some() {
                let tok = self.rpc_token();
                // Ask the server to sync and save now and wait for its answer: the explicit
                // refresh saves the wallet file unconditionally (patches/upstream-wallet-rpc-flush-save.patch),
                // so the synced state is on disk before the server is stopped. Best effort: an
                // unanswered request times out after 8 s and the child is terminated regardless.
                let _ = Self::http_post(RPC_ADDR, &tok, "{\"method\":\"refresh\",\"params\":{}}", 8000);
            }
            terminate(&mut c);
        }
    }

    /// Open a read-only preview fingerprint window: until [`preview_fingerprint_end`], the hot
    /// wallet RPC is neither restarted by finished dry jobs nor started on demand by an RPC
    /// request, so nothing can rewrite the wallet files inside the fingerprint comparison.
    pub fn preview_fingerprint_begin(&self) {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        if st.preview_hold == 0 {
            st.preview_rpc_was_running = false;
            st.preview_restart_pending = false;
        }
        st.preview_hold = st.preview_hold.saturating_add(1);
    }

    /// Close one preview fingerprint window (see [`preview_fingerprint_begin`]). When the last
    /// window closes, restore the hot wallet RPC that [`stop_rpc_for_preview`] stopped so the
    /// unlocked session is back in its normal state: the approval route re-evaluates the wallet
    /// facts right after the comparison window, and without a live RPC every preparation on a
    /// wallet without a live-balances watch snapshot was refused as stale (`rpc_running=false`).
    /// Best effort: if the RPC cannot start, the facts stay stale and the route fails closed.
    pub fn preview_fingerprint_end(&self) {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        st.preview_hold = st.preview_hold.saturating_sub(1);
        if st.preview_hold == 0 {
            if st.preview_rpc_was_running {
                st.preview_rpc_was_running = false;
                // Never start the hot RPC beside a running wallet CLI job (single-writer rule):
                // a dry run that outlived the caller's wait, or a job that started inside the
                // hold, keeps the busy slot. If the session is unlocked, remember the deferred
                // restart so the dry-job finalizer brings the RPC back as soon as the job ends
                // (security-review fix: a timed-out preview otherwise left approval stale until
                // an unrelated wallet RPC call).
                if st.rpc.is_none() && st.pass.is_some() && !st.daemon_starting && !st.recovering {
                    if st.busy.is_none() {
                        if let Some(p) = st.pass.as_ref() {
                            let pass = SecretBytes::new(p.as_slice().to_vec());
                            let _ = self.start_rpc(&mut st, pass.as_slice());
                        }
                    } else {
                        st.preview_restart_pending = true;
                    }
                }
            } else {
                st.preview_restart_pending = false;
            }
        }
    }

    /// Whether a finished dry-run job must restart the hot RPC that a preview hold stopped
    /// while the job was still running (see [`preview_fingerprint_end`]).
    fn preview_deferred_restart(st: &St, dry_job: bool) -> bool {
        dry_job && st.preview_restart_pending && st.preview_hold == 0 && st.rpc.is_none()
            && st.pass.is_some() && !st.daemon_starting && !st.recovering
    }

    /// Whether a preview fingerprint hold is open and the hot RPC that this session had running
    /// was flushed and stopped for it: its cached wallet facts are the ones verified before the
    /// window and may be evaluated as live inside the window (the commit route keeps the RPC
    /// down through its approval decision so no writer runs between the fingerprint check and
    /// the real stake job).
    pub fn preview_hold_rpc_flushed(&self) -> bool {
        let st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        st.preview_hold > 0 && st.preview_rpc_was_running
    }

    /// After a successful commit decision, keep the hot RPC down when the preview hold closes
    /// (the real stake job starts next; the job's own stop flushes/restarts as usual).
    pub fn keep_rpc_down_after_preview(&self) {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        if st.preview_hold > 0 {
            st.preview_rpc_was_running = false;
        }
    }

    /// Flush the hot wallet-rpc's synced state to disk and stop it (without a second
    /// flush-save) before a read-only preview fingerprints the wallet files. Stopping the rpc
    /// first closes the window in which its background sync thread could rewrite the wallet
    /// file between the fingerprint and the preview job (emulator finding). Best effort; no-op
    /// when the rpc is not running.
    pub fn stop_rpc_for_preview(&self) {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        if st.rpc.is_none() {
            return;
        }
        if st.pass.is_some() {
            let tok = self.rpc_token();
            let _ = Self::http_post(RPC_ADDR, &tok, "{\"method\":\"refresh\",\"params\":{}}", 8000);
        }
        st.preview_rpc_was_running = true;
        self.stop_rpc_mode(&mut st, false);
    }

    /// Lock the spending session: stop the hot wallet-rpc process, wipe the passphrase and drop
    /// the fresh-auth window. The staking daemon (restricted signing, see `start_daemon`) is
    /// NOT stopped: the official daemon keeps only the staking keystore key K_s in memory
    /// ("hot keys: attest, not spend"), so automatic attestations continue while no spending
    /// capability remains in this process. Cached balance/height stay for display.
    fn stop_spending(&self, st: &mut St) {
        self.stop_rpc(st);
        // SecretBytes wipes the passphrase when dropped.
        let _ = st.pass.take();
        st.generation = st.generation.wrapping_add(1);
        st.fresh_until = 0;
    }

    /// Stop the staking daemon whether this dashboard spawned it or adopted it after a restart.
    /// A manual stop also cancels the "paused for a wallet operation" intent so it is never
    /// started again automatically against the user's wish.
    fn stop_daemon(&self, st: &mut St) {
        if let Some(mut d) = st.daemon.take() {
            terminate(&mut d);
        }
        if let Some(pid) = st.daemon_pid.take() {
            terminate_pid(pid);
        }
        st.daemon_started = 0;
        st.daemon_paused = false;
        // v3.2.0: the daemon progress observation belongs to one daemon run only.
        st.daemon_progress = crate::vote_journal::DaemonProgress::default();
        st.daemon_log_offset = 0;
        st.daemon_progress_parsed_upto = 0;
    }

    /// Full stop (mode changes): stop the staking daemon as well and clear the cached balance.
    fn do_lock(&self, st: &mut St) {
        self.stop_daemon(st);
        self.stop_spending(st);
        st.last_balance = None;
        st.last_height = None;
    }

    fn daemon_alive(&self, st: &mut St) -> bool {
        if let Some(d) = st.daemon.as_mut() {
            match d.try_wait() {
                Ok(None) => return true,
                _ => {
                    st.daemon = None;
                    st.daemon_pid = None;
                    st.daemon_started = 0;
                    st.daemon_progress = crate::vote_journal::DaemonProgress::default();
                    st.daemon_log_offset = 0;
                    st.daemon_progress_parsed_upto = 0;
                }
            }
        }
        // A daemon adopted from a previous dashboard instance is not our child: check /proc.
        if let Some(pid) = st.daemon_pid {
            if pid_alive(pid) {
                return true;
            }
            st.daemon_pid = None;
            st.daemon_started = 0;
            st.daemon_progress = crate::vote_journal::DaemonProgress::default();
            st.daemon_log_offset = 0;
            st.daemon_progress_parsed_upto = 0;
        }
        false
    }

    fn tick_locked(&self, st: &mut St) {
        let _ = self.daemon_alive(st);
        let _ = self.rpc_alive(st);
        if st.pass.is_none() || st.busy.is_some() {
            return;
        }
        // An in-flight staking-daemon start is a user action in progress: do not auto-lock (and
        // thereby cancel the start through the generation bump) in the middle of it. An explicit
        // lock() still cancels a pending start.
        if st.daemon_starting {
            return;
        }
        // Auto-lock now applies while the staking daemon runs too: it locks the spending session
        // (wallet-rpc + passphrase) and leaves the restricted attestation daemon running.
        let mins = self.lock_minutes();
        if mins == 0 {
            return;
        }
        if now().saturating_sub(st.last_activity) > mins * 60 {
            self.stop_spending(st);
        }
    }

    fn require_fresh(st: &St) -> Result<(), String> {
        if now() <= st.fresh_until {
            Ok(())
        } else {
            Err(REAUTH_MSG.into())
        }
    }

    /// Fresh authentication: confirm the wallet passphrase again for sensitive actions (moving
    /// value, exporting key material, changing the voter pairing, showing the pairing code,
    /// starting the staking daemon). Compares against the passphrase held in memory for the
    /// unlocked session and opens a `FRESH_SECS` window. It never logs the passphrase and never
    /// writes it to disk. Wrong confirmations are throttled by `FreshThrottle` (F093): the
    /// progressive delay sleeps with the wallet-state mutex released so lock/status/RPC stay
    /// responsive, while `fresh_gate` serializes the in-memory confirmations so a burst of
    /// concurrent requests cannot bypass the delay or the lockout (F7/F14). The gate is
    /// re-evaluated after the sleep before the passphrase is compared; a locked wallet (or an
    /// active lockout) is refused before any comparison.
    pub fn fresh_auth(&self, pass: &str) -> Result<String, String> {
        // F093/F7: mutex order is always fresh_gate -> st.
        let _gate = self.fresh_gate.lock().unwrap_or_else(|e| e.into_inner());
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        self.tick_locked(&mut st);
        if st.pass.is_none() {
            return Err("wallet is locked: unlock it first".into());
        }
        // Progressive delay: sleep with `st` released and the gate held, then re-evaluate the
        // throttle (Locked -> refuse without comparing). `delay_before_attempt` only reads the
        // state, so with the gate held the delay normally stays the same after the sleep and the
        // loop ends after one wait; the loop is bounded (at most 4 sleeps) in case it changes.
        let mut slept_ms: u64 = 0;
        let mut rounds = 0u32;
        loop {
            let ms = match st.fresh_throttle.delay_before_attempt(now()) {
                FreshGate::Locked(secs) => return Err(format!("too many failed passphrase attempts; try again in {secs} s")),
                FreshGate::Proceed(ms) => ms,
            };
            if ms == 0 || ms <= slept_ms || rounds >= 4 {
                break;
            }
            rounds += 1;
            slept_ms = ms;
            drop(st);
            std::thread::sleep(Duration::from_millis(ms));
            st = self.st.lock().unwrap_or_else(|e| e.into_inner());
            self.tick_locked(&mut st);
            if st.pass.is_none() {
                return Err("wallet is locked: unlock it first".into());
            }
        }
        let matches = st.pass.as_ref().is_some_and(|held| crate::ct_eq_bytes(pass.as_bytes(), held.as_slice()));
        if !matches {
            st.last_error = "fresh authentication failed (wrong passphrase)".into();
            let nowu = now();
            st.fresh_throttle.record_failure(nowu);
            fresh_throttle_save(&self.root, &st.fresh_throttle);
            return Err("passphrase is incorrect".into());
        }
        st.last_error.clear();
        st.fresh_throttle.record_success();
        fresh_throttle_save(&self.root, &st.fresh_throttle);
        self.touch(&mut st);
        st.fresh_until = now() + FRESH_SECS;
        Ok(format!("{{\"ok\":true,\"seconds\":{FRESH_SECS}}}"))
    }

    /// Whether the local node's `getpaymentsuites` offers a payment-air (pa2) suite.
    fn node_has_pa2_suite(&self) -> Option<bool> {
        let tok = self.node_rpc_token();
        if tok.is_empty() {
            return None;
        }
        let resp = Self::http_post("127.0.0.1:9930", &tok, "{\"method\":\"getpaymentsuites\",\"params\":{}}", 2500)?;
        let j = crate::parse_json(&resp).ok()?;
        let suites = j.get("result")?.get("suites")?;
        let mut found = false;
        if let J::Arr(a) = suites {
            for s in a {
                if let Some(k) = s.get("kind").and_then(|v| v.s()) {
                    if k.starts_with("pa2") {
                        found = true;
                    }
                }
            }
        }
        Some(found)
    }

    /// The payment-air suite the node accepts in the next block (the newest active `pa2` suite):
    /// `(suite id, kind, manifest sha3-512)`. The CLI's `send`/`consolidate`/`stake --amount`
    /// prover options default to a historical suite, so the bridge passes the node's current
    /// suite, kind and key-manifest digest explicitly (the official binary requires the manifest
    /// whenever `--pa2-prover` is given).
    fn node_pa2_active(&self) -> Option<(u16, String, String)> {
        let tok = self.node_rpc_token();
        if tok.is_empty() {
            return None;
        }
        let resp = Self::http_post("127.0.0.1:9930", &tok, "{\"method\":\"getpaymentsuites\",\"params\":{}}", 2500)?;
        let j = crate::parse_json(&resp).ok()?;
        parse_active_suite(j.get("result")?, "pa2")
    }

    /// Network name reported by the local node (`z0-main` on mainnet), for wallet create/restore.
    fn node_network(&self) -> String {
        let tok = self.node_rpc_token();
        if let Ok(resp) = Self::http_post("127.0.0.1:9930", &tok, "{\"method\":\"getinfo\",\"params\":{}}", 2500).ok_or(()) {
            if let Ok(j) = crate::parse_json(&resp) {
                if let Some(n) = j.get("result").and_then(|r| r.get("network")).and_then(|v| v.s()) {
                    let n = n.trim();
                    if !n.is_empty() && n.len() <= 24 && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
                        return n.to_string();
                    }
                }
            }
        }
        "z0-main".to_string()
    }

    fn ensure_rpc(&self, st: &mut St) -> Result<(), String> {
        // Never (re)spawn or restart z0-wallet-rpc while a staking daemon start is in flight:
        // the daemon's start-up save and the hot wallet must not open the wallet file together.
        if st.daemon_starting {
            return Err("the staking daemon is starting; try again shortly".into());
        }
        if st.recovering {
            return Err(RECOVERING_MSG.into());
        }
        if st.preview_hold > 0 {
            return Err("a stake preview is in progress; try again shortly".into());
        }
        if self.rpc_alive(st) {
            // a session started while the node had no payment-air suite yet: upgrade it once the
            // node offers one, so transfers work without locking and unlocking again
            if !st.rpc_prover && self.prover_bin("pa2-prover").is_some() && self.pa2_keys_dir().is_some() && self.node_has_pa2_suite() == Some(true) {
                let pass = st.pass.as_ref().map(|p| SecretBytes::new(p.as_slice().to_vec()));
                if let Some(pass) = pass {
                    self.stop_rpc(st);
                    let _ = self.start_rpc(st, pass.as_slice());
                    // `pass` is wiped when dropped here.
                }
            }
            st.preview_restart_pending = false;
            return Ok(());
        }
        let pass = match st.pass.as_ref() {
            Some(p) => SecretBytes::new(p.as_slice().to_vec()),
            None => return Err("wallet is locked".into()),
        };
        let r = self.start_rpc(st, pass.as_slice());
        drop(pass);
        match r {
            Ok(()) => {
                st.preview_restart_pending = false;
                Ok(())
            }
            Err(e) => {
                st.last_error = e.clone();
                Err(e)
            }
        }
    }

    fn touch(&self, st: &mut St) {
        st.last_activity = now();
    }

    // ---------------------------------------------------------------- API: unlock / lock

    pub fn unlock(&self, pass: &str) -> Result<String, String> {
        if self.mode() == "voting-only" {
            return Err("wallet mode is voting-only (choose full or external wallet mode in Settings)".into());
        }
        if pass.len() < 8 {
            return Err("passphrase is too short (the wallet needs at least 8 bytes)".into());
        }
        // F093/F7: the in-memory confirmation branch shares the throttle with fresh_auth and is
        // serialized by the same gate (mutex order fresh_gate -> st). The full Argon2id path
        // (wallet not unlocked) keeps its behaviour; holding the gate while it starts the RPC is
        // acceptable.
        let _gate = self.fresh_gate.lock().unwrap_or_else(|e| e.into_inner());
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        self.tick_locked(&mut st);
        if st.daemon_starting {
            return Err("the staking daemon is starting; wait for it to finish".into());
        }
        if st.recovering {
            return Err(RECOVERING_MSG.into());
        }
        if st.busy.is_some() {
            return Err("a wallet operation is running; wait for it to finish".into());
        }
        // Checked under the state lock after the busy checks: while a create/restore job runs
        // no wallet file exists yet, and the caller learns that the operation is running.
        if !self.wallet_exists() {
            return Err("no wallet file yet: create or import a wallet first".into());
        }
        if st.pass.is_some() {
            // Already unlocked: verify the passphrase anyway — this is also how a fresh
            // confirmation works (an unlocked session alone never extends the fresh window).
            // F093: this in-memory check shares the FreshThrottle with fresh_auth (the official
            // full Argon2id unlock below is never blocked by it, and both paths run under the
            // fresh_gate). The progressive delay sleeps with `st` released and the gate held;
            // the gate is re-evaluated afterwards (Locked -> refuse without comparing; F7/F14).
            let mut slept_ms: u64 = 0;
            let mut rounds = 0u32;
            loop {
                let wait_ms = match st.fresh_throttle.delay_before_attempt(now()) {
                    FreshGate::Locked(secs) => return Err(format!("too many failed passphrase attempts; try again in {secs} s")),
                    FreshGate::Proceed(ms) => ms,
                };
                if wait_ms == 0 || wait_ms <= slept_ms || rounds >= 4 {
                    break;
                }
                rounds += 1;
                slept_ms = wait_ms;
                // Sleep outside the wallet mutex; re-check the session afterwards.
                drop(st);
                std::thread::sleep(Duration::from_millis(wait_ms));
                st = self.st.lock().unwrap_or_else(|e| e.into_inner());
                self.tick_locked(&mut st);
                if st.daemon_starting {
                    return Err("the staking daemon is starting; wait for it to finish".into());
                }
                if st.recovering {
                    return Err(RECOVERING_MSG.into());
                }
                if st.busy.is_some() {
                    return Err("a wallet operation is running; wait for it to finish".into());
                }
                // If the wallet was locked while waiting, `st.pass` is None now and the request
                // falls through to the normal full Argon2id unlock below.
            }
            if st.pass.is_some() {
                let matches = st.pass.as_ref().is_some_and(|held| crate::ct_eq_bytes(pass.as_bytes(), held.as_slice()));
                if !matches {
                    st.last_error = "wrong passphrase".into();
                    let nowu = now();
                    st.fresh_throttle.record_failure(nowu);
                    fresh_throttle_save(&self.root, &st.fresh_throttle);
                    return Err("passphrase is incorrect".into());
                }
                st.fresh_throttle.record_success();
                fresh_throttle_save(&self.root, &st.fresh_throttle);
                self.ensure_rpc(&mut st)?;
                self.touch(&mut st);
                st.fresh_until = now() + FRESH_SECS;
                st.last_error.clear();
                self.note_identity_on_unlock();
                return Ok("{\"ok\":true,\"unlocked\":true}".into());
            }
        }
        let mut bytes = pass.as_bytes().to_vec();
        match self.start_rpc(&mut st, &bytes) {
            Ok(()) => {
                st.pass = Some(SecretBytes::new(std::mem::take(&mut bytes)));
                st.generation = st.generation.wrapping_add(1);
                // A correct full unlock (slow Argon2id verification) clears any in-memory
                // confirmation throttle and is never blocked by it.
                st.fresh_throttle.record_success();
                fresh_throttle_save(&self.root, &st.fresh_throttle);
                self.touch(&mut st);
                st.fresh_until = now() + FRESH_SECS;
                st.last_error.clear();
                self.note_identity_on_unlock();
                Ok("{\"ok\":true,\"unlocked\":true}".into())
            }
            Err(e) => {
                wipe_bytes(&mut bytes);
                st.last_error = e.clone();
                Err(e)
            }
        }
    }

    /// Lock the spending session. A running staking daemon keeps attesting (it holds only the
    /// official restricted staking keystore key, never the spending keys or the passphrase).
    pub fn lock(&self) -> Result<String, String> {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        if st.recovering {
            return Err(RECOVERING_MSG.into());
        }
        if st.busy.is_some() {
            return Err("a wallet operation is running; wait for it to finish before locking".into());
        }
        self.stop_spending(&mut st);
        let daemon = self.daemon_alive(&mut st);
        Ok(format!("{{\"ok\":true,\"unlocked\":false,\"daemon_running\":{daemon}}}"))
    }

    // ---------------------------------------------------------------- API: RPC proxy

    pub fn rpc(&self, req: &J) -> Result<String, String> {
        let mode = self.mode();
        if mode == "voting-only" {
            return Err("wallet mode is voting-only".into());
        }
        let method = req.get("method").and_then(|v| v.s()).unwrap_or("").to_string();
        if !ALL_RPC_METHODS.contains(&method.as_str()) {
            return Err(format!("unknown wallet method {method}"));
        }
        if mode == "external" && !EXTERNAL_RPC_METHODS.contains(&method.as_str()) {
            return Err(format!("method {method} is disabled in external (watch-only) wallet mode"));
        }
        // WP4 F147: an update is pending (PackageInstaller confirmation open): signing/creating
        // RPC transfers are refused; read-only polling (get_balance/get_height/...) still works.
        if update_pending(&self.root) && (FRESH_RPC_METHODS.contains(&method.as_str()) || method == "new_address" || method == "getnewaddress") {
            return Err(UPDATE_PENDING_MSG.into());
        }
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        self.tick_locked(&mut st);
        if st.daemon_starting {
            return Err("the staking daemon is starting; try again shortly".into());
        }
        if st.recovering {
            return Err(RECOVERING_MSG.into());
        }
        if st.pass.is_none() {
            return Err("wallet is locked".into());
        }
        if st.busy.is_some() {
            return Err("a wallet operation is running; try again shortly".into());
        }
        if FRESH_RPC_METHODS.contains(&method.as_str()) {
            Self::require_fresh(&st)?;
        }
        self.ensure_rpc(&mut st)?;
        // Only user actions extend the idle auto-lock timer; read-only polling does not.
        if rpc_is_activity(&method) {
            self.touch(&mut st);
        }
        let params = req.get("params").cloned().unwrap_or(J::Obj(vec![]));
        let body = J::Obj(vec![("method".into(), J::Str(method.clone())), ("params".into(), params)]).to_json();
        let tok = self.rpc_token();
        let read_ms = if matches!(method.as_str(), "get_balance" | "get_height" | "get_address" | "list_addresses" | "get_transfers" | "get_reward_account" | "list_jobs" | "get_transfer_status" | "validate_address" | "get_registration") { 8000 } else { 20000 };
        let resp = Self::http_post(RPC_ADDR, &tok, &body, read_ms).ok_or_else(|| "wallet RPC did not answer".to_string())?;
        if let Ok(j) = crate::parse_json(&resp) {
            if let Some(res) = j.get("result").cloned() {
                if method == "get_balance" && res.get("balance").is_some() {
                    st.last_balance = Some(res.to_json());
                    self.note_balance(&mut st, &res);
                }
                if method == "get_height" && res.get("height").is_some() {
                    st.last_height = Some(res.to_json());
                    self.note_height(&mut st, &res);
                }
            }
        }
        Ok(resp)
    }

    /// Read-only z0d RPC proxy for the UI (whitelisted read methods only).
    pub fn node_rpc(&self, req: &J) -> Result<String, String> {
        let method = req.get("method").and_then(|v| v.s()).unwrap_or("").to_string();
        if !NODE_READ_METHODS.contains(&method.as_str()) {
            return Err(format!("method {method} is not available through this proxy"));
        }
        let tok = self.node_rpc_token();
        if tok.is_empty() {
            return Err("node RPC token not found".into());
        }
        let params = req.get("params").cloned().unwrap_or(J::Obj(vec![]));
        let body = J::Obj(vec![("method".into(), J::Str(method)), ("params".into(), params)]).to_json();
        Self::http_post("127.0.0.1:9930", &tok, &body, 8000).ok_or_else(|| "node RPC did not answer".to_string())
    }

    fn node_height(&self) -> Option<u64> {
        let tok = self.node_rpc_token();
        if tok.is_empty() {
            return None;
        }
        let resp = Self::http_post("127.0.0.1:9930", &tok, "{\"method\":\"getinfo\",\"params\":{}}", 3000)?;
        let j = crate::parse_json(&resp).ok()?;
        j.get("result").and_then(|r| r.get("height")).and_then(|h| h.f()).map(|v| v as u64)
    }

    // ---------------------------------------------------------------- API: one-shot CLI jobs

    fn new_job(&self, name: &str, sensitive: bool, dry: bool) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.jobs.lock().unwrap_or_else(|e| e.into_inner()).insert(0, Job { id, name: name.to_string(), started: now(), ended: 0, running: true, exit: None, out: String::new(), err: String::new(), sensitive, taken: false, dry, bonds_before: None, birthday: None });
        id
    }

    /// Record the birthday height of a create/restore job (written out on success only).
    fn set_job_birthday(&self, id: u64, birthday: u64) {
        let mut js = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(j) = js.iter_mut().find(|j| j.id == id) {
            j.birthday = Some(birthday);
        }
    }

    /// Count of bond rows in the cached `run/wallet.bonds.json` output (`#0 ...`, `#1 ...`).
    fn cached_bonds_count(root: &Path) -> Option<u64> {
        let raw = fs::read_to_string(root.join("run/wallet.bonds.json")).ok()?;
        let j = crate::parse_json(&raw).ok()?;
        let out = j.get("out").and_then(|v| v.s())?;
        let n = out.lines().filter(|l| l.trim_start().starts_with('#')).count() as u64;
        Some(n)
    }

    fn finish_job(&self, id: u64, out: (String, String, Option<i32>)) {
        let mut cached: Option<(String, String)> = None;
        let mut stat_rec: Option<(String, u64, u64, u64)> = None;
        let mut birthday_rec: Option<u64> = None;
        // A successful backup export carries the backup file marker; remember when it happened
        // (the files themselves are shown once and deleted).
        let backup_ok = out.2 == Some(0) && out.0.contains("---BACKUP-FILE---");
        {
            let mut js = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(j) = js.iter_mut().find(|j| j.id == id) {
                j.out = out.0;
                j.err = out.1;
                j.exit = out.2;
                j.running = false;
                j.ended = now();
                // Device-measured operation time for the ETA display: completed real (non-dry)
                // signing jobs only. The bond count comes from the official CLI's own final line.
                if j.exit == Some(0) && !j.dry && !j.sensitive && (j.name == "send" || j.name == "stake") {
                    let secs = j.ended.saturating_sub(j.started).max(1);
                    let bonds = if j.name == "stake" { parse_bonds_submitted_text(&j.out).unwrap_or(0) } else { 1 };
                    if j.name == "send" || bonds > 0 {
                        stat_rec = Some((j.name.clone(), j.ended, secs, bonds));
                    }
                }
                // Cache the last successful bond list (non-sensitive: amounts, epochs, statuses)
                // so the UI can keep showing the bonds while spending is locked and the
                // official CLI cannot run without the passphrase.
                if j.exit == Some(0) && j.name == "bonds" && !j.out.is_empty() {
                    let obj = J::Obj(vec![("at".into(), J::Num(now() as f64)), ("out".into(), J::Str(j.out.clone()))]);
                    cached = Some((self.root.join("run/wallet.bonds.json").to_string_lossy().to_string(), obj.to_json()));
                }
                // v3.2.0 Phase 1: record the scan start height of a successfully created or
                // restored signing wallet so the live-balance enrolment can start the isolated
                // watch-only wallet from the same height (no hot-wallet history lookup needed).
                if j.exit == Some(0) && (j.name == "create" || j.name == "restore") {
                    if let Some(b) = j.birthday {
                        birthday_rec = Some(b);
                    }
                }
            }
        }
        if let Some((name, at, secs, bonds)) = stat_rec {
            record_opstat(&self.root, &name, at, secs, bonds);
        }
        if let Some(b) = birthday_rec {
            let _ = write_wallet_birthday(&self.root, b);
        }
        if let Some((path, body)) = cached {
            let tmp = format!("{path}.tmp");
            if fs::write(&tmp, body).is_ok() {
                let _ = fs::rename(&tmp, &path);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
                }
            }
        }
        if backup_ok {
            let _ = fs::write(self.root.join("run/wallet.last-backup"), format!("{}\n", now()));
        }
    }

    fn node_args(&self) -> Vec<String> {
        vec!["--node".into(), "http://127.0.0.1:9930".into(), "--token-file".into(), self.root.join("data/rpc-token").to_string_lossy().into()]
    }

    fn stake_prover_args(&self) -> Vec<String> {
        let mut a: Vec<String> = Vec::new();
        if let Some(p) = self.prover_bin("sa2-prover") {
            a.extend(["--sa2-prover".into(), p.to_string_lossy().into()]);
        }
        if let Some(k) = self.sa2_keys_dir() {
            a.extend(["--sa2-keys".into(), k.to_string_lossy().into()]);
        }
        a.extend(["--sa2-suite".into(), "2".into(), "--prover-slot".into(), self.root.join("run/prover.slot").to_string_lossy().to_string()]);
        a
    }

    fn daemon_args(&self) -> Vec<String> {
        let mut d: Vec<String> = vec!["--wallet".into(), self.wallet_path().to_string_lossy().into(), "--passphrase-env".into(), PASS_ENV.into(), "staking-daemon".into()];
        d.extend(self.node_args());
        d.extend(self.stake_prover_args());
        d
    }

    /// Run one CLI job. `restart_daemon`: the staking daemon was paused for this job and is
    /// started again after it when the wallet is still unlocked. `stream`: non-sensitive jobs
    /// write stdout/stderr to `run/job-<id>.out|.err` so `job()` can show live progress.
    /// Returns an error only when the job thread itself could not be created.
    fn spawn_cli_thread(
        self: &Arc<WalletMon>,
        id: u64,
        args: Vec<String>,
        envs: Vec<(String, SecretBytes)>,
        clean: Vec<PathBuf>,
        post: Post,
        resume_gen: Option<u64>,
        restart_daemon: bool,
        activity: bool,
        stream: bool,
        dry_job: bool,
    ) -> std::io::Result<()> {
        let mon = Arc::clone(self);
        let clean_fail = clean.clone();
        let spawned = std::thread::Builder::new().name(format!("wallet-job-{id}")).spawn(move || {
            let files = if stream {
                Some(job_stream_paths(&mon.root, id))
            } else {
                None
            };
            let mut out = run_cli(&mon.root, &args, &envs, post, files.as_ref().map(|(a, b)| (a.as_path(), b.as_path())));
            // The passphrase copies in the child environment are no longer needed: wipe them.
            drop(envs);
            for p in &clean {
                let _ = fs::remove_file(p);
            }
            // Finalize BEFORE marking the job finished: restart a paused staking daemon first
            // (its start-up save completes before its ready line) and only then the hot wallet
            // RPC, so the two never write the wallet file together; then clear the busy lock.
            // The UI polls `job.running == false` and immediately refreshes /api/status +
            // balances + bonds; with this order it never observes a just-finished job behind a
            // stale busy flag or a still-down RPC, and the staking daemon is already back before
            // completion is reported. The busy flag stays set while finalizing so no second
            // operation (or duplicate submission) can start in the gap.
            let mut plan = RestartPlan::None;
            let mut gen_opt: Option<u64> = None;
            let mut pass = SecretBytes::new(Vec::new());
            let mut notes: Vec<String> = Vec::new();
            if let Some((_, b)) = &files {
                append_job_note(b, "dashboard: finalizing — restarting the wallet service and automatic attestations…");
            }
            if let Some(gen) = resume_gen {
                let mut st = mon.st.lock().unwrap_or_else(|e| e.into_inner());
                // Only auto-resume a daemon that this job paused (st.daemon_paused) while the
                // wallet is still unlocked in the same generation. A manual stop or a locked
                // wallet clears the intent, so the daemon stays stopped.
                let daemon_alive = mon.daemon_alive(&mut st);
                plan = finalize_plan(st.generation == gen, st.pass.is_some(), restart_daemon, st.daemon_paused, daemon_alive);
                if dry_job {
                    // A read-only preview must not restart the hot wallet RPC inside the
                    // fingerprint window: its start-up sync could rewrite the wallet file while
                    // the caller checks the preview changed nothing. If the hold closed while
                    // this dry job was still finishing, honour the deferred restart it recorded
                    // (security-review fix).
                    plan = if WalletMon::preview_deferred_restart(&st, dry_job) { RestartPlan::RpcOnly } else { RestartPlan::None };
                    st.preview_restart_pending = false;
                }
                match plan {
                    RestartPlan::DaemonThenRpc => {
                        pass = SecretBytes::new(st.pass.as_ref().map(|p| p.0.clone()).unwrap_or_default());
                        gen_opt = Some(gen);
                        // Mark the start window under this lock too, so a manual Stop between
                        // here and start_daemon's own lock records its cancel and is honoured.
                        st.daemon_starting = true;
                        st.daemon_cancel = false;
                    }
                    RestartPlan::RpcOnly => {
                        if let Err(e) = mon.ensure_rpc(&mut st) {
                            st.last_error = e.clone();
                            notes.push(format!("dashboard: wallet service did not restart after the operation: {e}"));
                            mon.stop_spending(&mut st);
                        }
                        st.daemon_paused = false;
                        if activity {
                            mon.touch(&mut st);
                        }
                    }
                    RestartPlan::None => {
                        st.daemon_paused = false;
                        if activity {
                            mon.touch(&mut st);
                        }
                    }
                }
            }
            if plan == RestartPlan::DaemonThenRpc {
                let gen = gen_opt.unwrap_or(0);
                if let Some((_, b)) = &files {
                    append_job_note(b, "dashboard: finalizing — restarting automatic attestations…");
                }
                let dargs = mon.daemon_args();
                let started = mon.start_daemon(&dargs, pass.as_slice(), gen, false);
                // Wipe the passphrase copy as soon as the daemon start has returned.
                drop(pass);
                let mut st = mon.st.lock().unwrap_or_else(|e| e.into_inner());
                match started {
                    Ok(_) => {
                        // Verify the daemon actually stayed up, not just that it printed its
                        // start-up line.
                        if mon.daemon_alive(&mut st) {
                            st.daemon_paused = false;
                        } else {
                            let msg = "automatic attestations did not stay running after the wallet operation".to_string();
                            st.last_error = msg.clone();
                            st.daemon_paused = false;
                            notes.push(format!("dashboard: {msg}"));
                        }
                    }
                    Err(e) => {
                        let msg = format!("automatic attestations did not restart after the wallet operation: {e}");
                        st.last_error = msg.clone();
                        st.daemon_paused = false;
                        notes.push(format!("dashboard: {msg}"));
                    }
                }
                // The daemon start-up save has completed (its ready line was printed after the
                // save) or the start failed and left no child: only now may the hot wallet RPC
                // open the wallet file, under the same generation.
                if st.generation == gen && st.pass.is_some() {
                    if let Err(e) = mon.ensure_rpc(&mut st) {
                        st.last_error = e.clone();
                        notes.push(format!("dashboard: wallet service did not restart after the operation: {e}"));
                        mon.stop_spending(&mut st);
                    }
                }
            }
            if !notes.is_empty() {
                if !out.1.is_empty() {
                    out.1.push('\n');
                }
                out.1.push_str(&notes.join("\n"));
            }
            {
                let mut st = mon.st.lock().unwrap_or_else(|e| e.into_inner());
                if st.busy == Some(id) {
                    st.busy = None;
                    st.busy_name.clear();
                }
                // Only jobs that represent a user action extend the idle auto-lock timer; a
                // finished read-only/automatic job (bonds, rewards, balance, ...) must not keep
                // an idle unlocked session alive.
                if resume_gen.is_some() && activity {
                    mon.touch(&mut st);
                }
            }
            if let Some((a, b)) = &files {
                let _ = fs::remove_file(a);
                let _ = fs::remove_file(b);
            }
            mon.finish_job(id, out);
        });
        if let Err(e) = spawned {
            // The job thread never started: finish the job with the error instead of leaving a
            // ghost "running" job, release the busy reservation and any paused-daemon intent,
            // and remove the temporary files (the passphrase copies in `envs` were dropped with
            // the closure and wiped by SecretBytes::drop).
            self.finish_job(id, (String::new(), format!("cannot start the wallet job: {e}"), None));
            {
                let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
                if st.busy == Some(id) {
                    st.busy = None;
                    st.busy_name.clear();
                }
                st.daemon_paused = false;
            }
            for p in &clean_fail {
                let _ = fs::remove_file(p);
            }
            return Err(e);
        }
        Ok(())
    }

    /// Clear the busy reservation of `id` (a job thread that could not be created).
    fn clear_busy(&self, id: u64) {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        if st.busy == Some(id) {
            st.busy = None;
            st.busy_name.clear();
        }
    }

    /// Start one official wallet CLI operation as a background job. Returns `{"id":N}`.
    pub fn cmd(self: &Arc<Self>, req: &J) -> Result<String, String> {
        let mode = self.mode();
        if mode == "voting-only" {
            return Err("wallet mode is voting-only".into());
        }
        // WP4 F147: an update is pending (APK handed to PackageInstaller, waiting for the
        // Android confirmation): no new wallet job may start and be killed mid-flight.
        if update_pending(&self.root) {
            return Err(UPDATE_PENDING_MSG.into());
        }
        // v3.2.0: no wallet CLI job (including create/restore) may run while a guided
        // vote-journal recovery holds the single-flight slot.
        if self.st.lock().unwrap_or_else(|e| e.into_inner()).recovering {
            return Err(RECOVERING_MSG.into());
        }
        let cmd = req.get("cmd").and_then(|v| v.s()).unwrap_or("").to_string();
        let a = req.get("args").cloned().unwrap_or(J::Obj(vec![]));
        let sarg = |k: &str| a.get(k).and_then(|v| v.s()).map(|s| s.to_string());
        let barg = |k: &str| a.get(k).and_then(|v| v.b()).unwrap_or(false);

        // A preview (`dry_run: true`) requested for a command without a CLI `--dry-run` mode is
        // refused before anything runs: no job, no daemon start and no temporary file is created
        // for a request that would otherwise execute for real marked as a preview. This covers
        // every command, including the ones handled before the unlocked-session checks
        // (create, create-watch, restore, voter-code) and the staking daemon start.
        if barg("dry_run") && !DRY_RUN_CLI_CMDS.contains(&cmd.as_str()) {
            return Err(format!("{cmd} has no dry-run preview; remove dry_run to run it for real"));
        }

        // ---- operations that create a wallet file (no unlocked session needed) ----
        if cmd == "create" || cmd == "create-watch" {
            if mode == "external" && cmd == "create" {
                return Err("external wallet mode accepts only a view key (create-watch), not a new signing wallet".into());
            }
            if mode == "full" && cmd == "create-watch" {
                return Err("use wallet mode external to import a watch-only view key".into());
            }
            if self.wallet_exists() {
                return Err("a wallet file already exists (remove data/wallet/z0-wallet.json first if you really want a new one)".into());
            }
            let pass = sarg("passphrase").unwrap_or_default();
            if pass.len() < 8 {
                return Err("passphrase must be at least 8 characters".into());
            }
            // v3.2.0: a new wallet is a new identity — drop any cached identity file so bound
            // owner authorisations (automatic staking, live balances) fail closed until re-bound.
            clear_wallet_identity(&self.root);
            // Fallible, file-system preparation happens BEFORE the busy reservation so a refusal
            // or a failed write never leaves the busy flag set.
            let mut clean: Vec<PathBuf> = vec![];
            let wallet = self.wallet_path();
            let birthday = self.node_height().unwrap_or(0);
            let (name, sensitive, stream, args): (&str, bool, bool, Vec<String>) = if cmd == "create" {
                let args = vec!["--wallet".into(), wallet.to_string_lossy().into(), "create".into(), "--network".into(), self.node_network(), "--birthday".into(), birthday.to_string()];
                ("create", true, false, args)
            } else {
                let vk = sarg("view_key").unwrap_or_default();
                if vk.trim().is_empty() {
                    return Err("paste the view key exported from the signing wallet".into());
                }
                // WP4 F068: unique per request in the 0700 run/secrets/ dir, 0600, tagged with
                // this dashboard pid so a crash leftover is swept at the next start. A concurrent
                // request refused by the busy reservation below cleans up only its own temp file.
                let tmp = secret_file(&self.root, "viewkey", "txt");
                write_secret_file(&tmp, vk.trim().as_bytes()).map_err(|e| e.to_string())?;
                let args = vec!["--wallet".into(), wallet.to_string_lossy().into(), "create-watch".into(), "--view-key".into(), tmp.to_string_lossy().into(), "--birthday".into(), birthday.to_string()];
                clean.push(tmp);
                ("create-watch", false, true, args)
            };
            let envs = vec![(PASS_ENV.to_string(), SecretBytes::from_str(&pass))];
            // ONE lock: re-check every precondition atomically (a concurrent create/restore can
            // no longer slip between the check and the reservation) and reserve the busy slot.
            let (id, refusal) = {
                let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
                if update_pending(&self.root) {
                    (0, Some(UPDATE_PENDING_MSG.to_string()))
                } else if st.busy.is_some() || st.pass.is_some() {
                    (0, Some("lock the wallet before creating a new wallet file".to_string()))
                } else if st.rpc.is_some() {
                    (0, Some("wallet service is busy".to_string()))
                } else if self.wallet_exists() {
                    (0, Some("a wallet file already exists (remove data/wallet/z0-wallet.json first if you really want a new one)".to_string()))
                } else {
                    let id = self.new_job(name, sensitive, false);
                    // v3.2.0 Phase 1: a successful `create` records its scan start height for
                    // the live-balance enrolment (`run/wallet.birthday`).
                    if cmd == "create" {
                        self.set_job_birthday(id, birthday);
                    }
                    st.busy = Some(id);
                    st.busy_name = name.to_string();
                    (id, None)
                }
            };
            if let Some(e) = refusal {
                for p in &clean {
                    let _ = fs::remove_file(p);
                }
                return Err(e);
            }
            if let Some(d) = wallet.parent() {
                let _ = fs::create_dir_all(d);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(d, fs::Permissions::from_mode(0o700));
                }
            }
            if let Err(e) = self.spawn_cli_thread(id, args, envs, clean.clone(), Post::None, None, false, true, stream, false) {
                self.clear_busy(id);
                for p in &clean {
                    let _ = fs::remove_file(p);
                }
                return Err(format!("cannot start the wallet job: {e}"));
            }
            return Ok(format!("{{\"id\":{id}}}"));
        }
        if cmd == "restore" {
            if mode == "external" {
                return Err("external wallet mode accepts only a view key (create-watch)".into());
            }
            if self.wallet_exists() {
                return Err("a wallet file already exists".into());
            }
            let pass = sarg("passphrase").unwrap_or_default();
            if pass.len() < 8 {
                return Err("passphrase must be at least 8 characters".into());
            }
            // v3.2.0: a restored wallet is a new identity — drop any cached identity file so
            // bound authorisations fail closed (also the next identity derives from the restored
            // wallet's own header salt and therefore differs from any previous binding).
            clear_wallet_identity(&self.root);
            let wallet = self.wallet_path();
            let mut args: Vec<String> = vec!["--wallet".into(), wallet.to_string_lossy().into(), "restore".into()];
            let mut envs: Vec<(String, SecretBytes)> = vec![(PASS_ENV.to_string(), SecretBytes::from_str(&pass))];
            let mut clean: Vec<PathBuf> = vec![];
            let birthday: u64 = sarg("birthday").unwrap_or_else(|| "0".into()).parse().unwrap_or(0);
            args.extend(["--network".into(), self.node_network(), "--birthday".into(), birthday.to_string()]);
            if let Some(phrase) = sarg("phrase") {
                let words = phrase.split_whitespace().count();
                if words != 24 {
                    return Err(format!("the recovery phrase must be 24 words (got {words})"));
                }
                args.extend(["--phrase-env".into(), PHRASE_ENV.into()]);
                envs.push((PHRASE_ENV.to_string(), SecretBytes::from_str(phrase.trim())));
            } else if let (Some(bk), Some(rk)) = (sarg("backup"), sarg("recovery_key")) {
                // WP4 F068: both the backup and its recovery key are secret material: 0600 files
                // in the 0700 run/secrets/ dir, tagged with this dashboard pid; unique per request
                // so a refused concurrent request cleans up only its own temp files.
                let ts = format!("{}-{}", now(), rand_hex(&self.root));
                let d = ensure_secrets_dir(&self.root);
                let b = d.join(format!("restore-{ts}-p{}.json", std::process::id()));
                let k = d.join(format!("restore-{ts}-p{}.key", std::process::id()));
                write_secret_file(&b, bk.as_bytes()).map_err(|e| e.to_string())?;
                if let Err(e) = write_secret_file(&k, rk.trim().as_bytes()) {
                    let _ = fs::remove_file(&b);
                    return Err(e.to_string());
                }
                clean.push(b.clone());
                clean.push(k.clone());
                args.extend(["--backup".into(), b.to_string_lossy().into(), "--recovery-key-file".into(), k.to_string_lossy().into()]);
            } else {
                return Err("give the 24-word recovery phrase, or the backup file and its recovery key".into());
            }
            // ONE lock: re-check every precondition atomically and reserve the busy slot.
            let (id, refusal) = {
                let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
                if update_pending(&self.root) {
                    (0, Some(UPDATE_PENDING_MSG.to_string()))
                } else if st.busy.is_some() || st.pass.is_some() {
                    (0, Some("lock the wallet before restoring into a new wallet file".to_string()))
                } else if st.rpc.is_some() {
                    (0, Some("wallet service is busy".to_string()))
                } else if self.wallet_exists() {
                    (0, Some("a wallet file already exists".to_string()))
                } else {
                    let id = self.new_job("restore", true, false);
                    // v3.2.0 Phase 1: the restored wallet's `--birthday` is recorded on success.
                    self.set_job_birthday(id, birthday);
                    st.busy = Some(id);
                    st.busy_name = "restore".to_string();
                    (id, None)
                }
            };
            if let Some(e) = refusal {
                for p in &clean {
                    let _ = fs::remove_file(p);
                }
                return Err(e);
            }
            if let Some(d) = wallet.parent() {
                let _ = fs::create_dir_all(d);
            }
            if let Err(e) = self.spawn_cli_thread(id, args, envs, clean.clone(), Post::None, None, false, true, false, false) {
                self.clear_busy(id);
                for p in &clean {
                    let _ = fs::remove_file(p);
                }
                return Err(format!("cannot start the wallet job: {e}"));
            }
            return Ok(format!("{{\"id\":{id}}}"));
        }

        // ---- operations of the unlocked session ----
        if mode == "external" {
            return Err("external (watch-only) wallet mode cannot sign or change the wallet; use the signing wallet on your PC".into());
        }

        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        self.tick_locked(&mut st);
        // WP4 F147: re-check the install-pending marker under the state lock (the early check
        // ran before taking it; an install may have started in between).
        if update_pending(&self.root) {
            return Err(UPDATE_PENDING_MSG.into());
        }
        if st.pass.is_none() {
            return Err("wallet is locked: unlock it first".into());
        }
        if st.busy.is_some() {
            let what = if st.busy_name.is_empty() { "a wallet operation" } else { st.busy_name.as_str() };
            return Err(format!("another wallet operation is already running ({what}); wait for it to finish and try again"));
        }
        if st.daemon_starting {
            return Err("the staking daemon is starting; wait for it to finish and try again".into());
        }
        if st.recovering {
            return Err(RECOVERING_MSG.into());
        }
        // F066: the voter pairing code is a pairing secret: it is only shown with an unlocked
        // wallet, no running job and a fresh passphrase confirmation. The state lock is
        // released before spawning z0-voter. `unlock()` opens the fresh window, so a
        // just-unlocked owner sees the code without a second prompt.
        if cmd == "voter-code" {
            if !self.root.join("data/voter/voter.key").exists() {
                return Err("no voter key on this device yet".into());
            }
            Self::require_fresh(&st)?;
            self.touch(&mut st);
            drop(st);
            let bin = exe(&self.root, "z0-voter");
            let addr = self.voter_addr();
            let out = Command::new(&bin).arg("--dir").arg(self.root.join("data/voter")).args(["code", "--address", &addr]).stdin(Stdio::null()).output().map_err(|e| format!("z0-voter: {e}"))?;
            if !out.status.success() {
                return Err(format!("z0-voter code failed: {}", redact_wallet_log(&self.root, String::from_utf8_lossy(&out.stderr).trim())));
            }
            let code = String::from_utf8_lossy(&out.stdout).trim().to_string();
            return Ok(J::Obj(vec![("code".into(), J::Str(code))]).to_json());
        }
        // One owned passphrase copy for this request (wiped when dropped); it moves into the
        // child environment of the job or is used for the daemon start.
        let secret = SecretBytes::new(st.pass.as_ref().map(|p| p.as_slice().to_vec()).unwrap_or_default());
        let wallet = self.wallet_path();
        let mut args: Vec<String> = vec!["--wallet".into(), wallet.to_string_lossy().into()];
        let mut clean: Vec<PathBuf> = vec![];
        let mut post = Post::None;
        let mut sensitive = false;
        let node_args: Vec<String> = vec!["--node".into(), "http://127.0.0.1:9930".into(), "--token-file".into(), self.root.join("data/rpc-token").to_string_lossy().into()];
        // Prover flags, matching each z0-wallet subcommand's option groups exactly (clap rejects
        // unknown flags):
        //   StakeProverOpts  --sa2-prover --sa2-keys --sa2-suite --prover-slot  (stake, unstake,
        //                    withdraw, staking-daemon)
        //   PayProverOpts    --pa2-prover --pa2-keys --pa2-suite --pa2-kind --pa2-manifest  (stake)
        //   ProverOpts       the Pay flags plus --prover-slot  (send, consolidate)
        //   RecoverBonds / Bonds / Rewards / ClaimRewards take only the node options.
        let pa2_active = if matches!(cmd.as_str(), "send" | "consolidate" | "stake") { self.node_pa2_active() } else { None };
        let slot = self.root.join("run/prover.slot").to_string_lossy().to_string();
        let mut stake_prover_args: Vec<String> = Vec::new();
        if let Some(p) = self.prover_bin("sa2-prover") {
            stake_prover_args.extend(["--sa2-prover".into(), p.to_string_lossy().into()]);
        }
        if let Some(k) = self.sa2_keys_dir() {
            stake_prover_args.extend(["--sa2-keys".into(), k.to_string_lossy().into()]);
        }
        stake_prover_args.extend(["--sa2-suite".into(), "2".into(), "--prover-slot".into(), slot.clone()]);
        let mut pay_args: Vec<String> = Vec::new();
        if let Some(p) = self.prover_bin("pa2-prover") {
            pay_args.extend(["--pa2-prover".into(), p.to_string_lossy().into()]);
            if let Some(k) = self.pa2_keys_dir() {
                pay_args.extend(["--pa2-keys".into(), k.to_string_lossy().into()]);
            }
            if let Some((suite, kind, manifest)) = &pa2_active {
                pay_args.extend(["--pa2-suite".into(), suite.to_string(), "--pa2-kind".into(), kind.clone(), "--pa2-manifest".into(), manifest.clone()]);
            }
        }
        let mut pay_prover_args: Vec<String> = pay_args.clone();
        if self.prover_bin("pa2-prover").is_some() {
            pay_prover_args.extend(["--prover-slot".into(), slot]);
        }

        match cmd.as_str() {
            "backup" => {
                let dir = self.wallet_export_dir();
                let _ = fs::create_dir_all(&dir);
                let b = dir.join("wallet-backup.json");
                let k = dir.join("wallet-recovery-key.txt");
                let _ = fs::remove_file(&b);
                let _ = fs::remove_file(&k);
                args.extend(["backup".into(), "--backup-out".into(), b.to_string_lossy().into(), "--recovery-key-out".into(), k.to_string_lossy().into()]);
                post = Post::Backup(b, k);
                sensitive = true;
            }
            "show-phrase" => {
                args.push("show-phrase".into());
                sensitive = true;
            }
            "stake" => {
                args.push("stake".into());
                args.extend(node_args.iter().cloned());
                args.extend(stake_prover_args.iter().cloned());
                args.extend(pay_args.iter().cloned());
                // The queue-resolution flags need --resume and exclude each other, exactly like
                // the CLI's clap constraints: refuse here so no invalid argv is ever spawned.
                if barg("reconcile_existing") && barg("resume_existing") {
                    return Err("reconcile_existing and resume_existing cannot be used together".into());
                }
                if (barg("reconcile_existing") || barg("resume_existing")) && !barg("resume") {
                    return Err("reconcile_existing and resume_existing require resume".into());
                }
                if let Some(d) = sarg("denomination") {
                    if barg("resume") {
                        return Err("resume applies to an amount stake, not a single denomination".into());
                    }
                    if !valid_amount(&d) {
                        return Err("bad denomination".into());
                    }
                    args.extend(["--denomination".into(), d]);
                } else if let Some(amt) = sarg("amount") {
                    if !valid_amount(&amt) {
                        return Err("bad amount".into());
                    }
                    args.extend(["--amount".into(), amt]);
                } else if !barg("resume") {
                    return Err("give an amount (Z0) or a denomination, or resume the queue".into());
                }
                if barg("resume") {
                    args.push("--resume".into());
                }
                if barg("reconcile_existing") {
                    args.push("--reconcile-existing".into());
                }
                if barg("resume_existing") {
                    args.push("--resume-existing".into());
                }
                if let Some(n) = sarg("max_bonds") {
                    if !n.chars().all(|c| c.is_ascii_digit()) {
                        return Err("bad max_bonds".into());
                    }
                    args.extend(["--max-bonds".into(), n]);
                }
                // v3.2.0 Phase 3 (native patch 11): forward fee, send_fee, max_fee_atoms,
                // plan_json and result_json with strict validation. plan_json/result_json are
                // server-fixed file names under <root>/run/ (never client paths); the argv
                // builder refuses absolute paths, parent components and any other name.
                args.extend(stake_extra_args(&self.root, &a)?);
            }
            "unstake" => {
                args.push("unstake".into());
                args.extend(node_args.iter().cloned());
                args.extend(stake_prover_args.iter().cloned());
                if barg("all") {
                    args.push("--all".into());
                } else if let Some(b) = sarg("bond") {
                    if !b.chars().all(|c| c.is_ascii_digit()) {
                        return Err("bad bond index".into());
                    }
                    args.extend(["--bond".into(), b]);
                } else if let Some(amt) = sarg("amount") {
                    if !valid_amount(&amt) {
                        return Err("bad amount".into());
                    }
                    args.extend(["--amount".into(), amt]);
                } else {
                    return Err("choose a bond index, all or an amount".into());
                }
            }
            "withdraw" => {
                args.push("withdraw".into());
                args.extend(node_args.iter().cloned());
                args.extend(stake_prover_args.iter().cloned());
            }
            "recover-bonds" => {
                args.push("recover-bonds".into());
                args.extend(node_args.iter().cloned());
                if barg("reconcile_existing") {
                    args.push("--reconcile-existing".into());
                }
            }
            "bonds" => {
                // v3.2.0 remediation: the bonds job also writes the public staking-claim
                // metadata cache (claim heights and amounts only) to a server-fixed private
                // path for the read-only watch scanner; the full view key cannot see staking
                // claim notes, so this is what makes staking-reward maturity observable.
                args.push("bonds".into());
                args.extend(node_args.iter().cloned());
                args.push("--staking-json".into());
                args.push(self.root.join("run/wallet.staking.json").to_string_lossy().into_owned());
            }
            "rewards" | "claim-rewards" => {
                args.push(cmd.clone());
                args.extend(node_args.iter().cloned());
            }
            "send" => {
                args.push("send".into());
                args.extend(node_args.iter().cloned());
                args.extend(pay_prover_args.iter().cloned());
                let to = sarg("to").unwrap_or_default();
                if to.trim().is_empty() {
                    return Err("recipient address is required".into());
                }
                args.extend(["--to".into(), to.trim().to_string()]);
                if let Some(amt) = sarg("amount") {
                    if !valid_amount(&amt) {
                        return Err("bad amount".into());
                    }
                    args.extend(["--amount".into(), amt]);
                }
                if let Some(fee) = sarg("fee") {
                    if fee.is_empty() || fee.len() > 16 || !fee.chars().all(|c| c.is_ascii_alphanumeric() || c == '.') {
                        return Err("bad fee".into());
                    }
                    args.extend(["--fee".into(), fee]);
                }
                if let Some(mi) = sarg("max_inputs") {
                    if !mi.chars().all(|c| c.is_ascii_digit()) {
                        return Err("bad max_inputs".into());
                    }
                    args.extend(["--max-inputs".into(), mi]);
                }
            }
            "export-view-key" => {
                let dir = self.wallet_export_dir();
                let _ = fs::create_dir_all(&dir);
                let f = dir.join("view-key.txt");
                let _ = fs::remove_file(&f);
                args.extend(["export-view-key".into(), "--out".into(), f.to_string_lossy().into()]);
                if barg("full") {
                    args.push("--full".into());
                }
                post = Post::ReadFile(f);
                sensitive = true;
            }
            "voter-pair-local" => {
                if !self.root.join("data/voter/voter.key").exists() {
                    return Err("no voter key on this device yet".into());
                }
                // WP4 F068: the pairing file carries pairing secret material: 0700 run/secrets/.
                let pf = secret_file(&self.root, "voter-pairing", "txt");
                let _ = fs::remove_file(&pf);
                let bin = exe(&self.root, "z0-voter");
                let addr = self.voter_addr();
                let out = Command::new(&bin).arg("--dir").arg(self.root.join("data/voter")).args(["pairing-file", "--address", &addr]).arg(&pf).stdin(Stdio::null()).output().map_err(|e| format!("z0-voter: {e}"))?;
                if !out.status.success() {
                    return Err(format!("z0-voter pairing-file failed: {}", redact_wallet_log(&self.root, String::from_utf8_lossy(&out.stderr).trim())));
                }
                clean.push(pf.clone());
                args.extend(["voter-pair".into(), format!("@{}", pf.display())]);
            }
            "voter-pair" => {
                let code = sarg("code").unwrap_or_default();
                if code.trim().is_empty() {
                    return Err("paste the pairing code".into());
                }
                args.extend(["voter-pair".into(), code.trim().to_string()]);
            }
            "voter-unpair" => {
                args.push("voter-unpair".into());
            }
            "voter-setup" => {
                if self.root.join("data/voter/voter.key").exists() {
                    return Err("this device already has a voter key; a new voter identity would replace your existing one".into());
                }
                let dir = self.root.join("data/voter");
                let _ = fs::create_dir_all(&dir);
                let f = dir.join("new-voter-setup.txt");
                args.extend(["voter-setup".into(), "--address".into(), self.voter_addr(), f.to_string_lossy().into()]);
                post = Post::ReadFile(f);
                sensitive = true;
            }
            "voter-request" => {
                // The offline key request is not secret: it is a public key request (pairing id,
                // bond commitments, MAC) meant to be carried to the voter as a file; the secret
                // stays in the pairing file. No fresh-auth/one-time-output handling: the result
                // keeps the normal Copy and Download buttons (voter-key-request.txt).
                args.push("voter-request".into());
                args.extend(node_args.iter().cloned());
                let f = self.root.join(format!("run/voter-request-{}.txt", now()));
                let _ = fs::remove_file(&f);
                args.push(f.to_string_lossy().into());
                clean.push(f.clone());
                post = Post::ReadFile(f);
            }
            "voter-import" => {
                let ans = sarg("answer").unwrap_or_default();
                if ans.trim().is_empty() {
                    return Err("paste the voter's answer".into());
                }
                // WP4 F068: the voter's answer is a secret: 0600 in run/secrets/, pid-tagged.
                let f = secret_file(&self.root, "voter-answer", "txt");
                write_secret_file(&f, ans.trim().as_bytes()).map_err(|e| e.to_string())?;
                clean.push(f.clone());
                args.extend(["voter-import".into(), f.to_string_lossy().into()]);
            }
            "staking-daemon" => {
                // Never start a wallet writer (the daemon's start-up save) inside a read-only
                // preview fingerprint window: this arm returns before the general non-dry
                // preview-hold guard below (security-review fix).
                if st.preview_hold > 0 {
                    return Err("a stake preview is in progress; try again shortly".into());
                }
                // Refuse a restored, not-yet-activated installation BEFORE consent/fresh auth or
                // any state change: marking daemon_starting and then failing in start_daemon
                // would wedge every wallet operation until the dashboard restarts.
                if self.restore_pending() {
                    return Err(RESTORE_PENDING_MSG.into());
                }
                // long-lived daemon (not a job); it signs attestations unattended, so the caller
                // must pass explicit consent in the request args
                if !barg("consent") {
                    return Err(CONSENT_MSG.into());
                }
                Self::require_fresh(&st)?;
                let gen = st.generation;
                let was_rpc = st.rpc.is_some();
                // Capture a fresh balance while the hot wallet is still open: once the daemon
                // runs, spending is locked and the UI shows this cached snapshot.
                if was_rpc {
                    let tok = self.rpc_token();
                    if let Some(resp) = Self::http_post(RPC_ADDR, &tok, "{\"method\":\"get_balance\",\"params\":{}}", 8000) {
                        if let Ok(j) = crate::parse_json(&resp) {
                            if j.get("result").and_then(|r| r.get("balance")).is_some() {
                                st.last_balance = Some(j.get("result").cloned().unwrap_or(J::Null).to_json());
                            }
                        }
                    }
                    self.stop_rpc(&mut st);
                }
                let mut dargs: Vec<String> = vec!["--wallet".into(), wallet.to_string_lossy().into(), "--passphrase-env".into(), PASS_ENV.into(), "staking-daemon".into()];
                dargs.extend(node_args.iter().cloned());
                dargs.extend(stake_prover_args.iter().cloned());
                // Mark the start under the state lock BEFORE dropping it, so the whole window
                // between here and start_daemon's own lock rejects rpc()/cmd()/unlock().
                st.daemon_starting = true;
                st.daemon_cancel = false;
                drop(st);
                // start_daemon clears daemon_starting under the state lock on every error path.
                let r = self.start_daemon(&dargs, secret.as_slice(), gen, was_rpc);
                if r.is_ok() {
                    // Official restricted signing: the staking daemon holds only the staking
                    // keystore key K_s ("hot keys: attest, not spend"). Lock the spending
                    // session and wipe the passphrase here, so the unlocked wallet-rpc and the
                    // passphrase do not stay in memory while automatic attestations run.
                    let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
                    self.stop_spending(&mut st);
                }
                // `secret` is wiped when this arm returns.
                return r;
            }
            // only `sync`, `receive` and `consolidate` take --node/--token-file; the others are
            // offline wallet-file operations (clap rejects node options on them)
            "sync" | "receive" => {
                args.push(cmd.clone());
                args.extend(node_args.iter().cloned());
            }
            "consolidate" => {
                args.push("consolidate".into());
                args.extend(node_args.iter().cloned());
                args.extend(pay_prover_args.iter().cloned());
            }
            "new-address" | "addresses" | "transfers" | "pending" | "balance" | "notes" => {
                args.push(cmd.clone());
                if cmd == "new-address" {
                    if let Some(l) = sarg("label") {
                        args.extend(["--label".into(), l]);
                    }
                }
            }
            other => return Err(format!("unknown wallet command {other}")),
        }

        // Fresh authentication for the actions that move value, expose key material or change the
        // voter pairing (read-only commands and real CLI dry-run previews need none). `dry` is
        // derived from the exact argv: `--dry-run` is appended only for the CLI commands that
        // support it (send, stake, unstake, consolidate); a preview requested on any other
        // command was already refused at the top of `cmd()`, before any arm ran. Every early
        // error return from here on removes the temporary files an arm may have written (the
        // voter pairing/answer files), because the job thread never starts to clean them up.
        let dry = match apply_dry_run_flag(&cmd, &mut args, barg("dry_run")) {
            Ok(d) => d,
            Err(e) => {
                for p in &clean {
                    let _ = fs::remove_file(p);
                }
                return Err(e);
            }
        };
        // Inside a read-only preview fingerprint window only the preview's own dry run may start:
        // a real wallet job in that window would hold the wallet file busy when the window
        // closes (and its finalizer would try to restart the RPC inside the hold).
        if !dry && st.preview_hold > 0 {
            for p in &clean {
                let _ = fs::remove_file(p);
            }
            return Err("a stake preview is in progress; try again shortly".into());
        }
        if cmd_needs_fresh(&cmd, dry) {
            if let Err(e) = Self::require_fresh(&st) {
                for p in &clean {
                    let _ = fs::remove_file(p);
                }
                return Err(e);
            }
        }
        // Signing jobs pause a running staking daemon for their duration (and restart it when
        // done) so the CLI and the daemon never write wallet/staking/voter files at the same
        // time. Dry-run previews are read-only on disk (wallet, staking keystore, claim keys,
        // stake queue) and do not disturb automatic attestations.
        let pause_daemon = pauses_daemon(&cmd) && !dry;
        let mut daemon_paused = false;
        if pause_daemon && self.daemon_alive(&mut st) {
            self.stop_daemon(&mut st);
            st.daemon_paused = true;
            daemon_paused = true;
        }
        let gen = st.generation;
        if st.rpc.is_some() {
            // Dry-run previews are read-only on disk: do not flush-save the wallet file while
            // stopping the rpc (the route already flushed + fingerprinted before starting).
            self.stop_rpc_mode(&mut st, !dry);
        }
        let id = self.new_job(&cmd, sensitive, dry);
        if cmd == "stake" {
            let before = Self::cached_bonds_count(&self.root);
            let mut js = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(j) = js.iter_mut().find(|j| j.id == id) {
                j.bonds_before = before;
            }
        }
        st.busy = Some(id);
        st.busy_name = cmd.clone();
        // Only user actions extend the idle auto-lock timer; automatic / read-only CLI jobs
        // (bonds, rewards, addresses, transfers, pending, balance, notes, sync, receive) do not
        // — neither when they start nor when they finish (finalize uses the same flag).
        let activity = cli_is_activity(&cmd);
        if activity {
            self.touch(&mut st);
        }
        drop(st);
        let envs: Vec<(String, SecretBytes)> = vec![(PASS_ENV.to_string(), secret)];
        if let Err(e) = self.spawn_cli_thread(id, args, envs, clean, post, Some(gen), daemon_paused, activity, !sensitive, dry) {
            self.clear_busy(id);
            return Err(format!("cannot start the wallet job: {e}"));
        }
        Ok(format!("{{\"id\":{id}}}"))
    }

    // ---------------------------------------------------------------- v3.2.0 live-balance enrolment

    /// Test-only helper for the dashboard route tests: arm an unlocked session with an open
    /// fresh-auth window (never compiled into the dashboard binary).
    #[cfg(test)]
    pub(crate) fn test_arm_session(&self, pass: &str) {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        st.pass = Some(SecretBytes::from_str(pass));
        st.last_activity = now();
        st.fresh_until = now() + FRESH_SECS;
    }

    /// Test-only helper: whether the single busy slot is held.
    #[cfg(test)]
    pub(crate) fn test_is_busy(&self) -> bool {
        self.st.lock().unwrap_or_else(|e| e.into_inner()).busy.is_some()
    }

    /// Node `getinfo` height + network for the enrolment (direct local z0d RPC).
    fn enrol_node_info(&self) -> Option<EnrolNodeInfo> {
        let tok = self.node_rpc_token();
        if tok.is_empty() {
            return None;
        }
        let resp = Self::http_post("127.0.0.1:9930", &tok, "{\"method\":\"getinfo\",\"params\":{}}", 3000)?;
        let j = crate::parse_json(&resp).ok()?;
        let r = j.get("result")?;
        let height = j_exact_u64(r.get("height")?)?;
        let net = r.get("network").and_then(|v| v.s()).map(|s| s.trim()).unwrap_or("");
        let network = if !net.is_empty() && net.len() <= 24 && net.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            net.to_string()
        } else {
            "z0-main".to_string()
        };
        Some(EnrolNodeInfo { height, network })
    }

    /// Hot-wallet history summary (lowest incoming height + the wallet's own scan tip) of the
    /// unlocked signing wallet, read over the hot-wallet RPC BEFORE the RPC is stopped for the
    /// enrolment. Never guesses: an unavailable RPC is an error telling the owner to unlock first.
    fn watch_history_min(&self, st: &mut St) -> Result<WatchHistory, String> {
        if !self.rpc_alive(st) {
            self.ensure_rpc(st)
                .map_err(|_| "unlock the wallet first: the wallet service is not available to read the scan start height".to_string())?;
        }
        let tok = self.rpc_token();
        let resp = Self::http_post(RPC_ADDR, &tok, "{\"method\":\"get_transfers\",\"params\":{\"in\":true,\"out\":false}}", 15000)
            .ok_or_else(|| "unlock the wallet first: the wallet service did not answer".to_string())?;
        let j = crate::parse_json(&resp).map_err(|_| "the wallet service returned an unreadable transfer list".to_string())?;
        if j.get("result").is_none() && j.get("error").is_some() {
            return Err("the wallet service could not list transfers to choose the scan start height".to_string());
        }
        watch_parse_history(&j)
    }

    /// Wipe every previous watch-only wallet artefact before a fresh enrolment: the watch wallet
    /// file, its temp files, the scanner snapshot/checkpoint and a stale watch RPC token.
    /// `run/watch.sealed` is owned by the device ViewVault and is never touched here.
    fn wipe_watch_material(&self) {
        let _ = fs::remove_file(self.root.join(WATCH_WALLET_REL));
        for rel in ["run/watch.snapshot.json", "run/watch.snapshot.json.tmp", "run/watch.scan.json", "run/watch.scan.json.tmp", "run/watch-rpc-token"] {
            let _ = fs::remove_file(self.root.join(rel));
        }
        remove_watch_tmps(&self.root);
    }

    /// v3.2.0 Phase 1: enrol the read-only live-balance scanner (`POST /api/watch/enroll`).
    /// Exports the signing wallet's FULL view key with the official CLI (the hot passphrase only
    /// in that child's environment) and creates an isolated watch-only wallet in `data/watch/`.
    /// `pass_hex` is the NEW watch-only wallet's passphrase (64 lowercase hex, generated on the
    /// device) — never the signing wallet's. All checks run before any file is touched; a busy
    /// reservation is taken under the state lock, the hot RPC is stopped while the CLI opens the
    /// wallet file, temp secrets are always deleted and the hot RPC is restored afterwards.
    /// Returns only non-secret JSON; errors are short and path-redacted.
    pub fn watch_enrol(&self, pass_hex: &str, fallback: u64) -> Result<String, String> {
        let fallback = if fallback == 0 {
            crate::viewwatch::DEFAULT_FALLBACK_SECONDS
        } else {
            fallback.clamp(crate::viewwatch::MIN_FALLBACK_SECONDS, crate::viewwatch::MAX_FALLBACK_SECONDS)
        };
        if !valid_watch_passphrase(pass_hex) {
            return Err("watch-wallet passphrase must be 64 lowercase hex characters".into());
        }
        if self.mode() != "full" {
            return Err("live-balance enrolment requires the full wallet mode".into());
        }
        if !self.wallet_exists() {
            return Err("no wallet file yet: create or import a wallet first".into());
        }
        if update_pending(&self.root) {
            return Err(UPDATE_PENDING_MSG.into());
        }
        if self.restore_pending() {
            return Err(RESTORE_PENDING_MSG.into());
        }
        let identity = self.identity_basis();
        if identity.is_empty() {
            return Err("wallet identity is not available; unlock the wallet with fresh authentication first".into());
        }
        // Every in-memory copy of the watch-wallet passphrase is wiped on drop.
        let pass_secret = SecretBytes::from_str(pass_hex);

        // ---- guards, busy reservation, birthday lookup and hot-RPC stop under the state lock --
        let (id, hot_pass, file_birthday, rpc_transfers) = {
            let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
            self.tick_locked(&mut st);
            if st.pass.is_none() || now() > st.fresh_until {
                return Err(REAUTH_MSG.into());
            }
            if self.mode() != "full" {
                return Err("live-balance enrolment requires the full wallet mode".into());
            }
            if update_pending(&self.root) {
                return Err(UPDATE_PENDING_MSG.into());
            }
            if st.recovering {
                return Err(RECOVERING_MSG.into());
            }
            if st.daemon_starting {
                return Err("the staking daemon is starting; wait for it to finish and try again".into());
            }
            if st.busy.is_some() {
                let what = if st.busy_name.is_empty() { "a wallet operation" } else { st.busy_name.as_str() };
                return Err(format!("another wallet operation is already running ({what}); wait for it to finish and try again"));
            }
            let id = self.new_job("watch-enroll", true, false);
            st.busy = Some(id);
            st.busy_name = "watch-enroll".to_string();
            let hot_pass = SecretBytes::new(st.pass.as_ref().map(|p| p.0.clone()).unwrap_or_default());
            // Preferred: the birthday recorded when the wallet was created/restored. Otherwise
            // ask the unlocked hot wallet for its lowest incoming height (before stopping it).
            let file_birthday = read_wallet_birthday(&self.root);
            let rpc_transfers = if file_birthday.is_some() { None } else { Some(self.watch_history_min(&mut st)) };
            // Stop the hot signing RPC while the CLI opens the wallet file (single writer).
            if st.rpc.is_some() {
                self.stop_rpc(&mut st);
            }
            (id, hot_pass, file_birthday, rpc_transfers)
        };
        let mut guard = WatchEnrolGuard::new(self, id);
        let result = self.watch_enrol_run(&mut guard, &hot_pass, file_birthday, rpc_transfers, fallback, &identity, &pass_secret);
        // Explicit cleanup BEFORE the job is reported finished (temp secrets deleted, busy
        // cleared, hot RPC restarted); Drop repeats it as a no-op safety net.
        guard.finish();
        let code = if result.is_ok() { Some(0) } else { Some(1) };
        self.finish_job(id, (String::new(), String::new(), code));
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn watch_enrol_run(
        &self,
        guard: &mut WatchEnrolGuard<'_>,
        hot_pass: &SecretBytes,
        file_birthday: Option<u64>,
        rpc_transfers: Option<Result<WatchHistory, String>>,
        fallback: u64,
        identity: &str,
        pass_secret: &SecretBytes,
    ) -> Result<String, String> {
        // 1. Scan start height. A hot-wallet history error wins: never guess a birthday.
        let transfers: Option<WatchHistory> = match rpc_transfers {
            Some(Ok(h)) => Some(h),
            Some(Err(e)) => return Err(e),
            None => None,
        };
        let node = self.enrol_node_info().ok_or_else(|| "the local node is not reachable; start the node and try again".to_string())?;
        let birthday = match watch_pick_birthday(file_birthday, transfers, node.height) {
            Some(b) => b,
            None => return Err("unlock the wallet first: the wallet history is not available to choose the scan start height".into()),
        };

        // 2. Wipe previous watch material and prepare data/watch (0700).
        self.wipe_watch_material();
        let watch_dir = self.root.join(WATCH_DIR_REL);
        fs::create_dir_all(&watch_dir).map_err(|_| "cannot create the watch wallet directory".to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&watch_dir, fs::Permissions::from_mode(0o700));
        }
        let wallet_hot = self.wallet_path();
        let watch_wallet = self.root.join(WATCH_WALLET_REL);

        // 3. Export the FULL view key to a 0600 run/secrets temp file (hot passphrase only in
        //    this child's environment). The content is never logged or returned.
        let vkfile = secret_file(&self.root, "viewkey", "json");
        let _ = fs::remove_file(&vkfile);
        guard.clean.push(vkfile.clone());
        {
            let args: Vec<String> = vec![
                "--wallet".into(),
                wallet_hot.to_string_lossy().into(),
                "export-view-key".into(),
                "--out".into(),
                vkfile.to_string_lossy().into(),
                "--full".into(),
            ];
            let envs = vec![(PASS_ENV.to_string(), SecretBytes::new(hot_pass.as_slice().to_vec()))];
            let run = run_cli_timeout(&self.root, &args, &envs, Duration::from_secs(WATCH_CLI_TIMEOUT_SECS));
            // `envs` (the hot-passphrase copy) is wiped when dropped here.
            drop(envs);
            if run.timed_out || run.code != Some(0) {
                return Err(cli_error_summary(&self.root, &run.out, &run.err, run.code, run.timed_out, "view-key export"));
            }
        }
        if !view_key_file_is_full(&vkfile) {
            return Err("view-key export did not produce a full view key".into());
        }

        // 4. Create the isolated watch-only wallet. The child environment carries neither the
        //    hot passphrase nor Z0_WALLET_FILE (run_cli_timeout removes them); the new wallet's
        //    passphrase is in a 0600 temp file (first line) under run/secrets.
        let passfile = secret_file(&self.root, "watchpass", "txt");
        let _ = fs::remove_file(&passfile);
        guard.clean.push(passfile.clone());
        write_secret_file(&passfile, pass_secret.as_slice()).map_err(|_| "cannot write the watch wallet passphrase file".to_string())?;
        let run = {
            let args: Vec<String> = vec![
                "--wallet".into(),
                watch_wallet.to_string_lossy().into(),
                "--passphrase-file".into(),
                passfile.to_string_lossy().into(),
                "create-watch".into(),
                "--view-key".into(),
                vkfile.to_string_lossy().into(),
                "--birthday".into(),
                birthday.to_string(),
            ];
            run_cli_timeout(&self.root, &args, &[], Duration::from_secs(WATCH_CLI_TIMEOUT_SECS))
        };
        if run.timed_out || run.code != Some(0) {
            return Err(cli_error_summary(&self.root, &run.out, &run.err, run.code, run.timed_out, "watch-only wallet creation"));
        }
        if !watch_wallet.is_file() {
            return Err("watch-only wallet creation did not produce a wallet file".into());
        }
        // Verify the public header only (format/version/network/salt): the watch-only wallet
        // must belong to the same network the local node reports.
        match wallet_header_network(&watch_wallet) {
            Ok(net) if net == node.network => {}
            Ok(_) => return Err("the watch-only wallet network does not match the local node".into()),
            Err(e) => return Err(e),
        }
        let fingerprint = watch_fingerprint_from_stdout(&run.out).unwrap_or_default();

        // 5. Non-secret result only: the device seals the watch-wallet passphrase in ViewVault;
        //    neither the passphrase nor the view key is ever returned here.
        Ok(J::Obj(vec![
            ("ok".into(), J::Bool(true)),
            ("identity".into(), J::Str(identity.to_string())),
            ("wallet_fingerprint".into(), J::Str(fingerprint)),
            ("birthday".into(), J::Num(birthday as f64)),
            ("view_level".into(), J::Str("full".into())),
            ("fallback_seconds".into(), J::Num(fallback as f64)),
        ])
        .to_json())
    }

    /// Spawn the official `z0-wallet staking-daemon` and wait (outside the state lock) until it
    /// has opened the wallet and its anti-double-sign journal. The daemon then keeps only the
    /// staking keystore key K_s in memory; its caller locks the spending session afterwards.
    fn start_daemon(&self, args: &[String], pass: &[u8], gen: u64, _was_rpc: bool) -> Result<String, String> {
        let r = self.start_daemon_inner(args, pass, gen, _was_rpc);
        // v3.2.0: a failed daemon start is a probe-cache invalidation event (the key does not
        // change when the daemon was never running, but a refusal may have written state).
        if r.is_err() {
            self.invalidate_vote_probe();
        }
        r
    }

    fn start_daemon_inner(&self, args: &[String], pass: &[u8], gen: u64, _was_rpc: bool) -> Result<String, String> {
        if self.restore_pending() {
            // Clear the start window under the state lock: the cmd arm and the auto-resume path
            // set daemon_starting before calling here, and this refusal must not leave it set
            // (every other error path inside the lock below clears it too).
            {
                let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
                st.daemon_starting = false;
            }
            return Err(RESTORE_PENDING_MSG.into());
        }
        let (mut child, log, log_start) = {
            let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
            if self.daemon_alive(&mut st) {
                // Already running — including a daemon adopted after a dashboard restart.
                st.daemon_starting = false;
                return Ok("{\"ok\":true,\"daemon_running\":true}".into());
            }
            if self.rpc_alive(&mut st) {
                // Single writer: the hot wallet service must not have the wallet file open while
                // the daemon starts and writes its start-up save.
                st.daemon_starting = false;
                return Err("the hot wallet service is still running; lock the wallet or retry".into());
            }
            if st.generation != gen {
                st.daemon_starting = false;
                return Err("wallet was locked while starting the daemon".into());
            }
            if st.daemon_cancel {
                // A manual Stop arrived between the caller marking the start window and this
                // lock: honour it instead of spawning an unattended signer.
                st.daemon_cancel = false;
                st.daemon_starting = false;
                return Err("staking daemon start cancelled".into());
            }
            if st.preview_hold > 0 {
                // Defence in depth (auto-resume and direct callers): never spawn the daemon
                // while a stake preview fingerprint window is open (security-review fix).
                st.daemon_starting = false;
                return Err("a stake preview is in progress; try again shortly".into());
            }
            let bin = exe(&self.root, "z0-wallet");
            let _ = fs::create_dir_all(self.root.join("logs"));
            let log = self.root.join("logs/wallet-daemon.log");
            let log_start = fs::metadata(&log).map(|m| m.len()).unwrap_or(0);
            let logf = match fs::OpenOptions::new().create(true).append(true).open(&log) {
                Ok(f) => f,
                Err(e) => {
                    st.daemon_starting = false;
                    return Err(format!("log: {e}"));
                }
            };
            let logf2 = logf.try_clone().ok();
            let mut cmd = Command::new(&bin);
            cmd.args(args);
            cmd.env_remove(PASS_ENV);
            if let Some(p) = self.prover_bin("pa2-prover") { cmd.env("Z0_PA2_PROVER", p); }
            if let Some(p) = self.prover_bin("sa2-prover") { cmd.env("Z0_SA2_PROVER", p); }
            env_bytes(&mut cmd, PASS_ENV, pass);
            cmd.stdin(Stdio::null());
            cmd.stdout(Stdio::from(logf));
            if let Some(f) = logf2 {
                cmd.stderr(Stdio::from(f));
            } else {
                cmd.stderr(Stdio::null());
            }
            let child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    st.daemon_starting = false;
                    return Err(format!("cannot start staking daemon: {e}"));
                }
            };
            // The cancel flag was checked (and cleared) under this same lock above: a Stop that
            // arrives after this point sets it again and is seen by the poll loop / final check.
            st.daemon_starting = true;
            st.last_error.clear();
            // v3.2.0: daemon progress is parsed only from lines written after this start.
            st.daemon_log_offset = log_start;
            st.daemon_progress_parsed_upto = log_start;
            st.daemon_progress = crate::vote_journal::DaemonProgress::default();
            (child, log, log_start)
        };
        // Wait for the start-up line the official CLI prints after opening the journal (ready to
        // attest). Poll outside the lock so status requests stay responsive.
        let ready = ["journal opened", "new anti-double-sign journal", "restore barrier"];
        let t0 = Instant::now();
        let mut failure: Option<String> = None;
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                // F091/G8: redact the daemon log excerpt before it reaches last_error / the API.
                let tail = redact_wallet_log(&self.root, &tail_from(&log, log_start, 700));
                failure = Some(if tail.is_empty() {
                    format!("staking daemon exited ({status})")
                } else {
                    format!("staking daemon exited ({status}): {tail}")
                });
                break;
            }
            let new_log = tail_from(&log, log_start, 6000);
            if new_log.lines().any(|l| ready.iter().any(|m| l.contains(m))) {
                break;
            }
            if t0.elapsed() > Duration::from_secs(75) {
                terminate(&mut child);
                failure = Some("staking daemon did not become ready within 75 s (see the daemon log)".into());
                break;
            }
            // A lock, a mode switch (generation bump) or a manual stop cancels the start.
            let cancelled = {
                let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
                if st.generation != gen || st.daemon_cancel {
                    st.daemon_cancel = false;
                    true
                } else {
                    false
                }
            };
            if cancelled {
                terminate(&mut child);
                failure = Some("staking daemon start cancelled".into());
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        st.daemon_starting = false;
        if let Some(e) = failure {
            st.daemon_cancel = false;
            st.last_error = e.clone();
            return Err(e);
        }
        if st.generation != gen || st.daemon_cancel {
            // Locked, mode-switched or stopped while starting: do not keep an unattended signer.
            // Re-checked under the final lock so a stop issued at the moment of readiness is not
            // lost.
            st.daemon_cancel = false;
            terminate(&mut child);
            let e = "wallet was locked or the start was cancelled while starting the daemon".to_string();
            st.last_error = e.clone();
            return Err(e);
        }
        st.daemon_pid = Some(child.id());
        st.daemon = Some(child);
        st.daemon_started = now();
        self.touch(&mut st);
        Ok("{\"ok\":true,\"daemon_running\":true}".into())
    }

    pub fn daemon_action(self: &Arc<Self>, req: &J) -> Result<String, String> {
        let action = req.get("action").and_then(|v| v.s()).unwrap_or("");
        match action {
            "stop" => {
                let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
                if st.daemon_starting {
                    // Abort an in-flight start: start_daemon's poll loop terminates its child.
                    st.daemon_cancel = true;
                }
                self.stop_daemon(&mut st);
                self.touch(&mut st);
                Ok("{\"ok\":true,\"daemon_running\":false}".into())
            }
            "start" => {
                // WP4 F147: never start the staking daemon while an app update is pending (the
                // install would kill it right away).
                if update_pending(&self.root) {
                    return Err(UPDATE_PENDING_MSG.into());
                }
                if self.restore_pending() {
                    return Err(RESTORE_PENDING_MSG.into());
                }
                if self.mode() != "full" {
                    return Err("automatic attestations need wallet mode full".into());
                }
                if req.get("consent").and_then(|v| v.b()) != Some(true) {
                    return Err(CONSENT_MSG.into());
                }
                {
                    let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
                    if st.recovering {
                        return Err(RECOVERING_MSG.into());
                    }
                    // Defence in depth with cmd()'s guard: no daemon start inside a read-only
                    // stake preview fingerprint window (security-review fix).
                    if st.preview_hold > 0 {
                        return Err("a stake preview is in progress; try again shortly".into());
                    }
                    // Already running (started here or adopted after a dashboard restart):
                    // nothing to start, and the fresh-auth window is not consumed.
                    if self.daemon_alive(&mut st) {
                        return Ok("{\"ok\":true,\"daemon_running\":true}".into());
                    }
                    if st.pass.is_none() {
                        return Err("wallet is locked: unlock it first".into());
                    }
                    if st.busy.is_some() {
                        return Err("a wallet operation is running; try again shortly".into());
                    }
                }
                let r = self.cmd(&J::Obj(vec![
                    ("cmd".into(), J::Str("staking-daemon".into())),
                    ("args".into(), J::Obj(vec![("consent".into(), J::Bool(true))])),
                ]));
                match r {
                    Ok(_) => Ok("{\"ok\":true,\"daemon_running\":true,\"spending_locked\":true}".into()),
                    Err(e) => Err(e),
                }
            }
            other => Err(format!("unknown daemon action {other}")),
        }
    }

    pub fn job(&self, id: u64) -> Result<String, String> {
        let mut js = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let Some(j) = js.iter_mut().find(|j| j.id == id) else { return Err("no such job".into()) };
        let mut out = j.out.clone();
        let mut err = j.err.clone();
        if j.sensitive && !j.running {
            if j.taken {
                out.clear();
                err.clear();
            } else {
                j.out.clear();
                j.err.clear();
                j.taken = true;
            }
        }
        // Live progress for non-sensitive jobs: stdout/stderr tails written by the CLI process.
        let progress = if j.running && !j.sensitive { job_progress_text(&self.root, id) } else { String::new() };
        let live = if j.sensitive {
            JobLive { stage: if j.running { "starting" } else if j.exit == Some(0) { "complete" } else { "failed" }, ..Default::default() }
        } else {
            job_live_for(j, &progress)
        };
        let num_opt = |v: Option<u64>| v.map(|x| J::Num(x as f64)).unwrap_or(J::Null);
        let obj = J::Obj(vec![
            ("id".into(), J::Num(j.id as f64)),
            ("name".into(), J::Str(j.name.clone())),
            ("running".into(), J::Bool(j.running)),
            ("exit".into(), j.exit.map(|c| J::Num(c as f64)).unwrap_or(J::Null)),
            ("started".into(), J::Num(j.started as f64)),
            ("ended".into(), J::Num(j.ended as f64)),
            ("sensitive".into(), J::Bool(j.sensitive)),
            ("dry".into(), J::Bool(j.dry)),
            ("out".into(), J::Str(out)),
            ("err".into(), J::Str(err)),
            ("progress".into(), J::Str(progress)),
            ("stage".into(), J::Str(live.stage.into())),
            ("percent".into(), live.percent.map(J::Num).unwrap_or(J::Null)),
            ("bonds_total".into(), num_opt(live.bonds_total)),
            ("bond_current".into(), num_opt(live.bond_current)),
            ("bonds_submitted".into(), num_opt(live.bonds_submitted)),
            ("bonds_before".into(), num_opt(j.bonds_before)),
        ]);
        Ok(obj.to_json())
    }

    pub fn jobs_list(&self) -> String {
        let js = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let arr: Vec<J> = js
            .iter()
            .map(|j| {
                let progress = if j.running && !j.sensitive { job_progress_text(&self.root, j.id) } else { String::new() };
                let live = if j.sensitive {
                    JobLive { stage: if j.running { "starting" } else if j.exit == Some(0) { "complete" } else { "failed" }, ..Default::default() }
                } else {
                    job_live_for(j, &progress)
                };
                let num_opt = |v: Option<u64>| v.map(|x| J::Num(x as f64)).unwrap_or(J::Null);
                J::Obj(vec![
                    ("id".into(), J::Num(j.id as f64)),
                    ("name".into(), J::Str(j.name.clone())),
                    ("running".into(), J::Bool(j.running)),
                    ("exit".into(), j.exit.map(|c| J::Num(c as f64)).unwrap_or(J::Null)),
                    ("started".into(), J::Num(j.started as f64)),
                    ("ended".into(), J::Num(j.ended as f64)),
                    ("sensitive".into(), J::Bool(j.sensitive)),
                    ("dry".into(), J::Bool(j.dry)),
                    ("stage".into(), J::Str(live.stage.into())),
                    ("percent".into(), live.percent.map(J::Num).unwrap_or(J::Null)),
                    ("bonds_total".into(), num_opt(live.bonds_total)),
                    ("bond_current".into(), num_opt(live.bond_current)),
                    ("bonds_submitted".into(), num_opt(live.bonds_submitted)),
                    ("bonds_before".into(), num_opt(j.bonds_before)),
                ])
            })
            .collect();
        J::Obj(vec![("jobs".into(), J::Arr(arr))]).to_json()
    }

    pub fn set_mode(&self, mode: &str) -> Result<String, String> {
        let m = match mode {
            "full" => "full",
            "external" => "external",
            "voting-only" => "voting-only",
            _ => return Err("mode must be full, external or voting-only".into()),
        };
        {
            let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
            if st.recovering {
                return Err(RECOVERING_MSG.into());
            }
            if st.busy.is_some() {
                return Err("a wallet operation is running; wait for it to finish".into());
            }
            self.do_lock(&mut st);
        }
        let tmp = self.root.join("run/wallet.mode.tmp");
        fs::write(&tmp, format!("{m}\n")).map_err(|e| e.to_string())?;
        fs::rename(&tmp, self.root.join("run/wallet.mode")).map_err(|e| e.to_string())?;
        Ok(format!("{{\"ok\":true,\"mode\":{}}}", crate::jstr(m)))
    }

    /// Wallet block for `/api/status` (mode, lock state, cached balance, sync state, prover
    /// readiness; light).
    pub fn summary_json(&self, node_height: Option<u64>, node_pa2: Option<(u16, String, String)>, node_sa2: Option<(u16, String, String)>, node_sync_state: &str) -> String {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        self.tick_locked(&mut st);
        // Refresh the sync state straight from the hot wallet when it is serving: get_height is
        // answered from memory (wallet-rpc syncs in the background) and carries sync_error, so
        // a failing background sync is visible even if the UI never asks for get_height.
        if st.pass.is_some() && self.rpc_alive(&mut st) {
            let tok = self.rpc_token();
            if let Some(resp) = Self::http_post(RPC_ADDR, &tok, "{\"method\":\"get_height\",\"params\":{}}", 1500) {
                if let Ok(j) = crate::parse_json(&resp) {
                    if let Some(res) = j.get("result").cloned() {
                        if res.get("height").is_some() {
                            st.last_height = Some(res.to_json());
                            self.note_height(&mut st, &res);
                        }
                    }
                }
            }
        }
        let nowu = now();
        let unlocked = st.pass.is_some();
        let rpc_running = self.rpc_alive(&mut st);
        let daemon_running = self.daemon_alive(&mut st);
        // v3.2.0: parse only the daemon-log lines written since this daemon started (a small
        // incremental read; nothing is read while the daemon is not running).
        if daemon_running {
            self.poll_daemon_progress(&mut st, nowu);
        }
        let daemon_starting = st.daemon_starting;
        let recovering = st.recovering;
        let fresh_left = st.fresh_until.saturating_sub(nowu);
        // v3.2.0: balance freshness after a guided vote-journal recovery. `balance_at` is the
        // time of the last successful `get_balance` answer in this process; the cached balance
        // stays "cached" until a scan happens at or after the recovery completion time.
        let recovery_at = crate::vote_journal::recovery_state(&self.root, "wallet").1;
        let balance_fresh_after_recovery = recovery_at.map_or(true, |r| st.balance_at >= r);
        let last_backup_at = fs::read_to_string(self.root.join("run/wallet.last-backup")).ok().and_then(|s| s.trim().parse::<u64>().ok()).map(|t| J::Num(t as f64)).unwrap_or(J::Null);
        let mode = self.mode();
        let parsed = st.last_balance.as_deref().and_then(|s| crate::parse_json(s).ok());
        let watch_only = parsed.as_ref().and_then(|j| j.get("watch_only")).cloned();
        let balance = parsed.as_ref().map(|j| {
            J::Obj(vec![
                ("balance".into(), j.get("balance").cloned().unwrap_or(J::Null)),
                ("unlocked".into(), j.get("unlocked").cloned().unwrap_or(J::Null)),
                ("immature".into(), j.get("immature").cloned().unwrap_or(J::Null)),
                ("confirming".into(), j.get("confirming").cloned().unwrap_or(J::Null)),
                ("pending_out".into(), j.get("pending_out").cloned().unwrap_or(J::Null)),
                ("payable_now".into(), j.get("payable_now").cloned().unwrap_or(J::Null)),
                ("by_role".into(), j.get("by_role").cloned().unwrap_or(J::Null)),
                ("height".into(), j.get("height").cloned().unwrap_or(J::Null)),
                ("finalized_height".into(), j.get("finalized_height").cloned().unwrap_or(J::Null)),
                ("watch_only".into(), j.get("watch_only").cloned().unwrap_or(J::Null)),
            ])
        });
        let pa2_bin_ok = self.prover_bin("pa2-prover").is_some();
        let pa2_keys = self.pa2_keys_dir();
        let sa2_bin_ok = self.prover_bin("sa2-prover").is_some();
        let sa2_keys = self.sa2_keys_dir();
        let pa2_ready = pa2_bin_ok && pa2_keys.is_some();
        let sa2_ready = sa2_bin_ok && sa2_keys.is_some();
        let dir_name = |p: &Option<PathBuf>| p.as_ref().and_then(|p| p.file_name()).map(|s| J::Str(s.to_string_lossy().to_string())).unwrap_or(J::Null);
        let suite_json = |s: &Option<(u16, String, String)>| match s {
            Some((suite, kind, _)) => J::Obj(vec![("suite".into(), J::Num(*suite as f64)), ("kind".into(), J::Str(kind.clone()))]),
            None => J::Null,
        };
        let detail = |name: &str, bin_ok: bool, keys_ok: bool, active: &Option<(u16, String, String)>| -> J {
            let s = if !bin_ok {
                format!("{name} binary missing")
            } else if !keys_ok {
                format!("{name} key directory or manifest missing")
            } else if let Some((suite, kind, _)) = active {
                format!("{name} ready (node active suite {suite} {kind})")
            } else {
                format!("{name} binaries ready; node reports no active suite")
            };
            J::Str(s)
        };
        let num_opt = |v: Option<u64>| v.map(|x| J::Num(x as f64)).unwrap_or(J::Null);
        let (busy_stage, busy_percent, busy_bonds_total, busy_bond_current, busy_bonds_submitted, busy_since, busy_progress) = {
            let mut vals = (J::Null, J::Null, J::Null, J::Null, J::Null, J::Null, J::Null);
            if let Some(id) = st.busy {
                let js = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(j) = js.iter().find(|j| j.id == id) {
                    let prog = if j.running && !j.sensitive { job_progress_text(&self.root, id) } else { String::new() };
                    let live = if j.sensitive {
                        JobLive { stage: if j.running { "starting" } else if j.exit == Some(0) { "complete" } else { "failed" }, ..Default::default() }
                    } else {
                        job_live_for(j, &prog)
                    };
                    vals = (
                        J::Str(live.stage.into()),
                        live.percent.map(J::Num).unwrap_or(J::Null),
                        num_opt(live.bonds_total),
                        num_opt(live.bond_current),
                        num_opt(live.bonds_submitted),
                        J::Num(j.started as f64),
                        J::Str(tail_chars(&job_text(j, &prog), 1200)),
                    );
                }
            }
            vals
        };
        let opstats = opstats_summary(&self.root);
        let obj = J::Obj(vec![
            ("mode".into(), J::Str(mode)),
            ("wallet_exists".into(), J::Bool(self.wallet_exists())),
            ("restore_pending".into(), J::Bool(self.restore_pending())),
            ("has_voter_pairing".into(), J::Bool(self.root.join("data/wallet/z0-wallet.voter").exists() || self.root.join("data/wallet/z0-wallet.json.voter").exists())),
            ("unlocked".into(), J::Bool(unlocked)),
            ("rpc_running".into(), J::Bool(rpc_running)),
            ("daemon_running".into(), J::Bool(daemon_running)),
            ("daemon_starting".into(), J::Bool(daemon_starting)),
            ("daemon_paused".into(), J::Bool(st.daemon_paused)),
            ("daemon_uptime_secs".into(), if daemon_running { J::Num(nowu.saturating_sub(st.daemon_started) as f64) } else { J::Null }),
            ("daemon_progress".into(), crate::vote_journal::daemon_progress_json(&st.daemon_progress)),
            ("recovering".into(), J::Bool(recovering)),
            ("update_pending".into(), J::Bool(update_pending(&self.root))),
            ("recovery_at".into(), recovery_at.map(|t| J::Num(t as f64)).unwrap_or(J::Null)),
            ("balance_fresh_after_recovery".into(), J::Bool(balance_fresh_after_recovery)),
            ("staking_locked".into(), J::Bool(daemon_running && !unlocked)),
            ("fresh_secs_left".into(), J::Num(fresh_left as f64)),
            ("last_backup_at".into(), last_backup_at),
            ("busy_job".into(), st.busy.map(|b| J::Num(b as f64)).unwrap_or(J::Null)),
            ("busy_name".into(), if st.busy_name.is_empty() { J::Null } else { J::Str(st.busy_name.clone()) }),
            ("busy_stage".into(), busy_stage),
            ("busy_percent".into(), busy_percent),
            ("busy_bonds_total".into(), busy_bonds_total),
            ("busy_bond_current".into(), busy_bond_current),
            ("busy_bonds_submitted".into(), busy_bonds_submitted),
            ("busy_since".into(), busy_since),
            ("busy_progress".into(), busy_progress),
            ("op_stats".into(), opstats),
            ("lock_minutes".into(), J::Num(self.lock_minutes() as f64)),
            ("idle_secs".into(), if unlocked { J::Num(nowu.saturating_sub(st.last_activity) as f64) } else { J::Null }),
            ("watch_only".into(), watch_only.unwrap_or(J::Null)),
            ("balance".into(), balance.unwrap_or(J::Null)),
            ("sync".into(), sync_summary(&st, unlocked, rpc_running, node_height, nowu, node_sync_state)),
            ("last_error".into(), if st.last_error.is_empty() { J::Null } else { J::Str(st.last_error.clone()) }),
            ("prover_pa2".into(), J::Bool(pa2_ready)),
            ("prover_sa2".into(), J::Bool(sa2_ready)),
            ("prover_key_dir".into(), self.pa2_keys_dir().map(|p| J::Str(p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())).unwrap_or(J::Null)),
            ("prover_pa2_ready".into(), J::Bool(pa2_ready)),
            ("prover_sa2_ready".into(), J::Bool(sa2_ready)),
            ("prover_pa2_bin".into(), J::Bool(pa2_bin_ok)),
            ("prover_pa2_keys".into(), J::Bool(pa2_keys.is_some())),
            ("prover_sa2_bin".into(), J::Bool(sa2_bin_ok)),
            ("prover_sa2_keys".into(), J::Bool(sa2_keys.is_some())),
            ("prover_pa2_keys_dir".into(), dir_name(&pa2_keys)),
            ("prover_sa2_keys_dir".into(), dir_name(&sa2_keys)),
            ("node_pa2_active".into(), suite_json(&node_pa2)),
            ("node_sa2_active".into(), suite_json(&node_sa2)),
            ("prover_pa2_detail".into(), detail("payment prover", pa2_bin_ok, pa2_keys.is_some(), &node_pa2)),
            ("prover_sa2_detail".into(), detail("staking prover", sa2_bin_ok, sa2_keys.is_some(), &node_sa2)),
        ]);
        obj.to_json()
    }

    /// WP4 F147/F148: tiny wallet-busy probe for the native install guard (AppUpdateManager) and
    /// the PC deploy script. Reads only the in-memory summary state — no node RPC, no wallet
    /// RPC, no filesystem scan (only the pending-marker file's nonce) — so it answers in
    /// milliseconds even while /api/status waits on a slow z0d. busy is true whenever a wallet
    /// job (including create/create-watch/restore) holds the busy slot; update_pending reports a
    /// pending app update (F147) and update_pending_id echoes the marker's nonce (or null), so
    /// the in-app install guard ignores only the marker it wrote itself (F147 review).
    pub fn busy_json(&self) -> String {
        let st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        let pending = update_pending(&self.root);
        let pending_id = if pending { update_pending_id(&self.root) } else { None };
        J::Obj(vec![
            ("busy".into(), J::Bool(st.busy.is_some())),
            ("busy_job".into(), st.busy.map(|b| J::Num(b as f64)).unwrap_or(J::Null)),
            ("busy_name".into(), if st.busy_name.is_empty() { J::Null } else { J::Str(st.busy_name.clone()) }),
            ("update_pending".into(), J::Bool(pending)),
            ("update_pending_id".into(), pending_id.map(J::Str).unwrap_or(J::Null)),
        ])
        .to_json()
    }

    /// Last successful `z0-wallet bonds` output (cached by `finish_job`): `{"at": unix, "out":
    /// text}` or `null`. Non-sensitive (amounts, epochs, statuses) and kept so the bond cards
    /// still render while spending is locked and the CLI cannot run.
    pub fn bonds_cache(&self) -> String {
        match fs::read_to_string(self.root.join("run/wallet.bonds.json")) {
            Ok(s) if crate::parse_json(&s).is_ok() => s,
            _ => "null".into(),
        }
    }

    pub fn daemon_log_tail(&self, max: usize) -> String {
        tail_text(&self.root.join("logs/wallet-daemon.log"), max)
    }

    pub fn rpc_log_tail(&self, max: usize) -> String {
        tail_text(&self.root.join("logs/wallet-rpc.log"), max)
    }

    // ---------------------------------------------------------------------------------------
    // v3.2.0 guided vote-journal recovery: probe cache, status/prepare/recover endpoints
    // ---------------------------------------------------------------------------------------

    /// Drop the cached vote-journal probe; the next status re-runs the read-only probe.
    fn invalidate_vote_probe(&self) {
        *self.vote_probe.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Remember the node parameters the voter recovery helper needs (`staking.epoch_blocks`,
    /// `finality.params.key_period_blocks`) from the last `/api/status` evaluation.
    pub fn note_vote_params(&self, epoch_blocks: Option<u64>, key_period_blocks: Option<u64>) {
        if epoch_blocks.is_none() && key_period_blocks.is_none() {
            return;
        }
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = epoch_blocks {
            if v > 0 {
                st.staking_epoch_blocks = Some(v);
            }
        }
        if let Some(v) = key_period_blocks {
            if v > 0 {
                st.key_period_blocks = Some(v);
            }
        }
    }

    /// Parse the daemon log lines written since the previous poll into `st.daemon_progress`.
    /// Incremental (only the new bytes are read) and bounded; only complete lines are consumed
    /// so a line still being written is parsed once its newline arrives.
    fn poll_daemon_progress(&self, st: &mut St, nowu: u64) {
        use std::io::{Seek, SeekFrom};
        let log = self.root.join("logs/wallet-daemon.log");
        let len = match fs::metadata(&log) {
            Ok(m) if m.is_file() => m.len(),
            _ => return,
        };
        if len < st.daemon_log_offset {
            // The log was rotated/truncated below the current daemon's start offset.
            st.daemon_log_offset = 0;
            st.daemon_progress_parsed_upto = 0;
        }
        let mut from = st.daemon_progress_parsed_upto.max(st.daemon_log_offset);
        if len <= from {
            return;
        }
        const MAX_READ: u64 = 256 * 1024;
        let mut skipped = false;
        if len - from > MAX_READ {
            from = len - MAX_READ;
            skipped = true;
        }
        let mut f = match fs::File::open(&log) {
            Ok(f) => f,
            Err(_) => return,
        };
        if f.seek(SeekFrom::Start(from)).is_err() {
            return;
        }
        let mut buf = Vec::new();
        if f.take(MAX_READ).read_to_end(&mut buf).is_err() {
            return;
        }
        let Some(last_nl) = buf.iter().rposition(|b| *b == b'\n') else { return };
        let mut consumed = &buf[..=last_nl];
        if skipped {
            // The read began mid-file: drop the partial first line.
            if let Some(p) = consumed.iter().position(|b| *b == b'\n') {
                consumed = &consumed[p + 1..];
            }
        }
        let text = String::from_utf8_lossy(consumed);
        crate::vote_journal::daemon_progress_apply(&mut st.daemon_progress, &text, nowu);
        st.daemon_progress_parsed_upto = from + last_nl as u64 + 1;
    }

    /// Cached (wallet, voter) probe objects with the dashboard-computed fields. The cache key is
    /// both journals' size+mtime, daemon_running and voter_running; a hit is reused for up to
    /// `vote_journal::PROBE_TTL_SECS` unless `force` is set. The probe spawn happens without
    /// holding the wallet-state lock and is bounded by the 2 s probe timeout.
    fn vote_journal_payload(&self, node_chain: Option<&str>, voter_running: bool, force: bool) -> (J, J) {
        use crate::vote_journal as vj;
        let nowu = now();
        let daemon_running = {
            let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
            self.daemon_alive(&mut st)
        };
        let key = vj::probe_key(&self.root, daemon_running, voter_running);
        let cached = {
            let g = self.vote_probe.lock().unwrap_or_else(|e| e.into_inner());
            match &*g {
                Some(c) if vj::probe_cache_fresh(force, c.key == key, nowu.saturating_sub(c.checked)) => Some((c.wallet.clone(), c.voter.clone())),
                _ => None,
            }
        };
        let (raw_w, raw_v) = match cached {
            Some(x) => x,
            None => {
                let (wc, vc) = vj::expected_chains(&self.root, node_chain);
                let bin = exe(&self.root, "z0-wallet");
                let (w, v) = vj::probe_journals(&self.root, &bin, wc.as_deref(), vc.as_deref(), nowu);
                let mut g = self.vote_probe.lock().unwrap_or_else(|e| e.into_inner());
                *g = Some(VoteProbeCache { key, checked: nowu, wallet: w.clone(), voter: v.clone() });
                (w, v)
            }
        };
        (
            vj::with_dashboard_fields("wallet", raw_w, &self.root),
            vj::with_dashboard_fields("voter", raw_v, &self.root),
        )
    }

    /// `POST /api/wallet/vote-journal/status` payload: `{"ok":true,"wallet":...,"voter":...,
    /// "backup":...}`. `refresh` forces a new probe; otherwise the cache rules apply.
    pub fn vote_journal_status(&self, node_chain: Option<&str>, voter_running: bool, refresh: bool) -> String {
        let (wallet, voter) = self.vote_journal_payload(node_chain, voter_running, refresh);
        J::Obj(vec![
            ("ok".into(), J::Bool(true)),
            ("wallet".into(), wallet),
            ("voter".into(), voter),
            ("backup".into(), crate::vote_journal::backup_status(&self.root)),
        ])
        .to_json()
    }

    /// `POST /api/wallet/vote-journal/prepare`: probe refresh for the kind, then the read-only
    /// helper preflight (`--prepare-only`). Wallet kind needs the unlocked passphrase in memory
    /// and the node; voter kind needs the node. Never requires the fresh-auth window.
    pub fn vote_journal_prepare(&self, req: &J, node_up: bool, node_chain: Option<&str>, voter_running: bool) -> String {
        use crate::vote_journal as vj;
        let kind = req.get("kind").and_then(|v| v.s()).unwrap_or("");
        if kind != "wallet" && kind != "voter" {
            return refusal_json(None, "invalid_request", "kind must be wallet or voter");
        }
        if self.st.lock().unwrap_or_else(|e| e.into_inner()).recovering {
            return refusal_json(Some(kind), "writer_running", "another recovery is already in progress");
        }
        // Probe refresh for this kind (one forced spawn covers both journals).
        let (wj, vp) = self.vote_journal_payload(node_chain, voter_running, true);
        let probe = if kind == "wallet" { &wj } else { &vp };
        let Some(expect_digest) = vj::review_digest(probe) else {
            return refusal_json(Some(kind), "digest_unavailable", "the voting history cannot be read right now; refresh the status and try again");
        };
        let (wallet_chain, voter_chain) = vj::expected_chains(&self.root, node_chain);
        let chain = if kind == "wallet" { wallet_chain } else { voter_chain };
        let Some(chain) = chain else {
            return refusal_json(Some(kind), "chain_unavailable", "the voting chain could not be determined");
        };
        if !node_up {
            return refusal_json(Some(kind), "node_unavailable", "the node is not reachable; start it and try again");
        }
        let journal = self.root.join(if kind == "wallet" { vj::WALLET_JOURNAL_REL } else { vj::VOTER_JOURNAL_REL });
        let state_dir = self.root.join(vj::RECOVERY_DIR_REL);
        let token_file = self.root.join(vj::RPC_TOKEN_REL);
        let wallet_path = self.wallet_path();
        let voter_dir = self.root.join("data/voter");
        let pass: Option<SecretBytes>;
        let (epoch_blocks, key_period_blocks) = {
            let st = self.st.lock().unwrap_or_else(|e| e.into_inner());
            if kind == "wallet" {
                match st.pass.as_ref() {
                    Some(p) => pass = Some(SecretBytes::new(p.as_slice().to_vec())),
                    None => return refusal_json(Some(kind), "wallet_locked", "wallet is locked: unlock it first"),
                }
            } else {
                pass = None;
            }
            (st.staking_epoch_blocks, st.key_period_blocks)
        };
        let spec = vj::MigrateSpec {
            kind,
            journal: &journal,
            chain: &chain,
            expect_digest: &expect_digest,
            state_dir: &state_dir,
            wallet_path: if kind == "wallet" { Some(wallet_path.as_path()) } else { None },
            voter_dir: if kind == "voter" { Some(voter_dir.as_path()) } else { None },
            epoch_blocks: if kind == "voter" { epoch_blocks } else { None },
            key_period_blocks: if kind == "voter" { key_period_blocks } else { None },
            node: Some((vj::NODE_URL, token_file.as_path())),
            prepare_only: true,
            confirm_previous_stopped: false,
        };
        let args = vj::migrate_args(&spec);
        let bin = exe(&self.root, "z0-wallet");
        let run = vj::run_helper_process(&bin, &args, pass.as_ref().map(|p| p.as_slice()), vj::HELPER_TIMEOUT);
        drop(pass);
        prepare_result_json(kind, &run)
    }

    /// `POST /api/wallet/vote-journal/recover`: the guarded write path. Every refusal happens
    /// under the wallet-state lock before anything is spawned; a successful reservation sets
    /// the single-flight `st.recovering` flag (cleared by an RAII guard on every exit path).
    /// Wallet kind: unlocked full-mode wallet with a fresh confirmation window and a fresh
    /// wallet sync; the staking daemon is stopped, then the helper runs with the passphrase in
    /// its own child environment only. Voter kind: the Java side has quiesced the node/voter;
    /// no passphrase and no node options are passed. The passphrase and stderr never appear in
    /// the response.
    pub fn vote_journal_recover(&self, req: &J, node_chain: Option<&str>, voter_running: bool) -> String {
        use crate::vote_journal as vj;
        let kind = req.get("kind").and_then(|v| v.s()).unwrap_or("");
        if kind != "wallet" && kind != "voter" {
            return refusal_json(None, "invalid_request", "kind must be wallet or voter");
        }
        let expect_digest = req.get("expect_digest").and_then(|v| v.s()).unwrap_or("");
        if !vj::valid_digest_hex(expect_digest) {
            return refusal_json(Some(kind), "invalid_request", "expect_digest must be 64 lowercase hex characters");
        }
        if req.get("confirm").and_then(|v| v.b()) != Some(true) {
            return refusal_json(Some(kind), "confirmation_required", "confirm that the previous signer has stopped and cannot restart automatically");
        }
        let nowu = now();
        let (chain, pass, epoch_blocks, key_period_blocks) = {
            let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
            if self.restore_pending() {
                return refusal_json(Some(kind), "restore_pending", RESTORE_PENDING_MSG);
            }
            if update_pending(&self.root) {
                return refusal_json(Some(kind), "update_pending", UPDATE_PENDING_MSG);
            }
            if st.busy.is_some() {
                return refusal_json(Some(kind), "busy", "a wallet operation is running; try again shortly");
            }
            if st.daemon_starting {
                return refusal_json(Some(kind), "daemon_starting", "the staking daemon is starting; try again shortly");
            }
            if st.recovering {
                return refusal_json(Some(kind), "writer_running", "another recovery is already in progress");
            }
            let (wallet_chain, voter_chain) = vj::expected_chains(&self.root, node_chain);
            let chain = if kind == "wallet" {
                if st.pass.is_none() {
                    return refusal_json(Some(kind), "wallet_locked", "wallet is locked: unlock it first");
                }
                if self.mode() != "full" {
                    return refusal_json(Some(kind), "wallet_not_full", "vote-journal recovery needs wallet mode full");
                }
                if nowu > st.fresh_until {
                    return refusal_json(Some(kind), "reauth_required", REAUTH_MSG);
                }
                if !wallet_sync_fresh(&st, nowu) {
                    return refusal_json(Some(kind), "wallet_sync_stale", "the wallet has not synced recently; wait for a successful scan and try again");
                }
                match wallet_chain {
                    Some(c) => c,
                    None => return refusal_json(Some(kind), "chain_unavailable", "the voting chain could not be determined"),
                }
            } else {
                match voter_chain {
                    Some(c) => c,
                    None => return refusal_json(Some(kind), "chain_unavailable", "the voting chain could not be determined"),
                }
            };
            // Single-flight reservation under the state lock: every check above passed.
            st.recovering = true;
            let pass = if kind == "wallet" { Some(SecretBytes::new(st.pass.as_ref().map(|p| p.as_slice().to_vec()).unwrap_or_default())) } else { None };
            if kind == "wallet" {
                // The wallet staking daemon holds the wallet's vote journal: stop it first.
                self.stop_daemon(&mut st);
            }
            (chain, pass, st.staking_epoch_blocks, st.key_period_blocks)
        };
        let guard = RecoveringGuard { w: self };
        let journal = self.root.join(if kind == "wallet" { vj::WALLET_JOURNAL_REL } else { vj::VOTER_JOURNAL_REL });
        let state_dir = self.root.join(vj::RECOVERY_DIR_REL);
        let token_file = self.root.join(vj::RPC_TOKEN_REL);
        let wallet_path = self.wallet_path();
        let voter_dir = self.root.join("data/voter");
        let spec = vj::MigrateSpec {
            kind,
            journal: &journal,
            chain: &chain,
            expect_digest,
            state_dir: &state_dir,
            wallet_path: if kind == "wallet" { Some(wallet_path.as_path()) } else { None },
            voter_dir: if kind == "voter" { Some(voter_dir.as_path()) } else { None },
            epoch_blocks: if kind == "voter" { epoch_blocks } else { None },
            key_period_blocks: if kind == "voter" { key_period_blocks } else { None },
            node: if kind == "wallet" { Some((vj::NODE_URL, token_file.as_path())) } else { None },
            prepare_only: false,
            confirm_previous_stopped: true,
        };
        let args = vj::migrate_args(&spec);
        let bin = exe(&self.root, "z0-wallet");
        let mut run = vj::run_helper_process(&bin, &args, pass.as_ref().map(|p| p.as_slice()), vj::HELPER_TIMEOUT);
        // The journal lock is released asynchronously when the stopped writer exits: retry
        // briefly while the helper's own verdict is `writer_locked` (up to 4 retries, 250 ms).
        if vj::helper_code(&run).as_deref() == Some("writer_locked") {
            for _ in 0..4 {
                std::thread::sleep(Duration::from_millis(250));
                run = vj::run_helper_process(&bin, &args, pass.as_ref().map(|p| p.as_slice()), vj::HELPER_TIMEOUT);
                if vj::helper_code(&run).as_deref() != Some("writer_locked") {
                    break;
                }
            }
        }
        drop(pass);
        // Refresh the probe cache after the attempt (the recovery_at / recovery_phase fields
        // are derived fresh from the state file the helper wrote).
        let (wallet_probe, voter_probe) = self.vote_journal_payload(node_chain, voter_running, true);
        drop(guard);
        let out = recover_result_json(kind, &run, wallet_probe, voter_probe);
        // v3.2.0: a completed wallet journal recovery invalidates the cached identity file; the
        // identity itself is re-derived from the wallet header (unchanged for the same wallet),
        // and automatic staking stays paused after a completed recovery until re-authorised
        // (the engine compares authorised_at with the recovery completion time).
        if kind == "wallet" && crate::parse_json(&out).ok().and_then(|j| j.get("ok").and_then(|v| v.b())).unwrap_or(false) {
            clear_wallet_identity(&self.root);
        }
        out
    }
}

/// Clears the single-flight `st.recovering` flag on every exit path of `vote_journal_recover`
/// (including an early return or a panic in the helper runner).
struct RecoveringGuard<'a> {
    w: &'a WalletMon,
}

impl Drop for RecoveringGuard<'_> {
    fn drop(&mut self) {
        let mut st = self.w.st.lock().unwrap_or_else(|e| e.into_inner());
        st.recovering = false;
    }
}

/// Whether the unlocked wallet's sync is fresh enough for a wallet-journal recovery: no
/// active `sync_error` and a successful sync within `STALE_SYNC_SECS`.
fn wallet_sync_fresh(st: &St, nowu: u64) -> bool {
    if st.sync_error.as_ref().is_some_and(|e| !e.is_empty()) {
        return false;
    }
    match st.synced_unix {
        Some(s) if s > 0 => nowu.saturating_sub(s) <= STALE_SYNC_SECS,
        _ => false,
    }
}

/// Refusal shape of the vote-journal endpoints:
/// `{"ok":false,"result":null,"error":"<short message>","code":"<code>","kind":...}`.
fn refusal_json(kind: Option<&str>, code: &str, message: &str) -> String {
    J::Obj(vec![
        ("ok".into(), J::Bool(false)),
        ("result".into(), J::Null),
        ("error".into(), J::Str(message.to_string())),
        ("code".into(), J::Str(code.to_string())),
        ("kind".into(), kind.map(|k| J::Str(k.to_string())).unwrap_or(J::Null)),
    ])
    .to_json()
}

/// `(error, code)` of a finished helper run: null on success; the helper's own short
/// code/message for a refusal; a fixed short message for a spawn/timeout/parse failure.
fn helper_status_fields(run: &crate::vote_journal::HelperRun) -> (Option<String>, Option<String>) {
    use crate::vote_journal as vj;
    if let Some(f) = run.failure {
        return (Some(vj::helper_failure_message(f).to_string()), Some(f.to_string()));
    }
    if run.ok {
        return (None, None);
    }
    match vj::helper_error(run) {
        Some((c, m)) => (if m.is_empty() { None } else { Some(m) }, if c.is_empty() { None } else { Some(c) }),
        None => (Some(vj::helper_failure_message("invalid_output").to_string()), Some("invalid_output".into())),
    }
}

/// `POST /api/wallet/vote-journal/prepare` response:
/// `{"ok":<helper ok>,"result":<helper JSON or null>,"error":<short or null>,"code":...,"kind":...}`.
fn prepare_result_json(kind: &str, run: &crate::vote_journal::HelperRun) -> String {
    let (error, code) = helper_status_fields(run);
    J::Obj(vec![
        ("ok".into(), J::Bool(run.ok)),
        ("result".into(), run.json.clone().unwrap_or(J::Null)),
        ("error".into(), error.map(J::Str).unwrap_or(J::Null)),
        ("code".into(), code.map(J::Str).unwrap_or(J::Null)),
        ("kind".into(), J::Str(kind.to_string())),
    ])
    .to_json()
}

/// `POST /api/wallet/vote-journal/recover` response:
/// `{"ok":<helper ok>,"result":<helper JSON or null>,"error":<short or null>,"code":...,
/// "kind":...,"wallet":<fresh probe>,"voter":<fresh probe>}`. Never carries the passphrase or
/// raw stderr (the helper's stdout JSON is the single source of truth).
fn recover_result_json(kind: &str, run: &crate::vote_journal::HelperRun, wallet: J, voter: J) -> String {
    let (error, code) = helper_status_fields(run);
    J::Obj(vec![
        ("ok".into(), J::Bool(run.ok)),
        ("result".into(), run.json.clone().unwrap_or(J::Null)),
        ("error".into(), error.map(J::Str).unwrap_or(J::Null)),
        ("code".into(), code.map(J::Str).unwrap_or(J::Null)),
        ("kind".into(), J::Str(kind.to_string())),
        ("wallet".into(), wallet),
        ("voter".into(), voter),
    ])
    .to_json()
}

/// The `sync` object of `/api/status`'s wallet block: wallet-rpc's last `get_height` answer
/// (scan height, last successful sync, `sync_error`), the last successful sync ever observed
/// (persisted across restarts), and whether the displayed balance is stale or a cached snapshot.
/// A sync error is *active* only while the wallet is unlocked and its hot wallet is serving; a
/// past error kept after locking is reported as history (`error_active: false`, `error_age_secs`,
/// `sync_error` retained) without marking the cached snapshot stale.
/// `node_sync_state` is the dashboard's D1 synchronisation state; `node_catching_up` is its
/// negation (true for every state except "synced": offline/replaying/starting/paused/no_peers/
/// stalled/unknown/catching_up), so wallet block lag is only judged while the node is synced.
fn sync_summary(st: &St, unlocked: bool, rpc_running: bool, node_height: Option<u64>, nowu: u64, node_sync_state: &str) -> J {
    let node_catching_up = node_sync_state != "synced";
    let has_err = st.sync_error.as_ref().is_some_and(|e| !e.is_empty());
    let error_active = has_err && unlocked && rpc_running;
    // The freshest wallet height: a `get_height` scan height can be ahead of the last balance.
    let observed_height = match (st.balance_height, st.sync_height) {
        (Some(b), Some(s)) => Some(b.max(s)),
        (a, b) => a.or(b),
    };
    let lag_blocks = node_height.zip(observed_height).map(|(n, h)| n.saturating_sub(h));
    let mut stale = false;
    let mut reason: Option<String> = None;
    if error_active {
        stale = true;
        reason = Some("wallet sync failed".into());
    } else if unlocked && rpc_running {
        match st.synced_unix {
            Some(0) | None if st.rpc_started > 0 && nowu.saturating_sub(st.rpc_started) > SYNC_GRACE_SECS => {
                stale = true;
                reason = Some("no successful sync since the wallet session started".into());
            }
            Some(s) if s > 0 && nowu.saturating_sub(s) > STALE_SYNC_SECS => {
                stale = true;
                reason = Some(format!("last successful sync was {}s ago", nowu.saturating_sub(s)));
            }
            _ => {}
        }
        // Block lag only means something while the node itself is caught up: while the node is
        // catching up, every wallet looks behind it. Time-based staleness above still applies.
        if !stale && !node_catching_up {
            if let Some(l) = lag_blocks {
                if l > STALE_LAG_BLOCKS {
                    stale = true;
                    reason = Some(format!("balance is {} blocks behind the node", l));
                }
            }
        }
    }
    let last_ok = st.last_sync_ok.or(st.synced_unix.filter(|s| *s > 0));
    J::Obj(vec![
        ("height".into(), st.sync_height.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ("finalized_height".into(), st.sync_finalized.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ("synced_unix".into(), st.synced_unix.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ("last_ok_unix".into(), last_ok.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ("sync_error".into(), st.sync_error.clone().map(J::Str).unwrap_or(J::Null)),
        ("error_unix".into(), st.last_sync_error_at.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ("error_active".into(), J::Bool(error_active)),
        ("error_age_secs".into(), st.last_sync_error_at.map(|t| J::Num(nowu.saturating_sub(t) as f64)).unwrap_or(J::Null)),
        ("checked_at".into(), if st.sync_checked_at > 0 { J::Num(st.sync_checked_at as f64) } else { J::Null }),
        ("balance_height".into(), st.balance_height.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ("balance_at".into(), if st.balance_at > 0 { J::Num(st.balance_at as f64) } else { J::Null }),
        ("node_height".into(), node_height.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ("node_catching_up".into(), J::Bool(node_catching_up)),
        ("node_sync_state".into(), J::Str(node_sync_state.to_string())),
        ("lag_blocks".into(), lag_blocks.map(|v| J::Num(v as f64)).unwrap_or(J::Null)),
        ("balance_stale".into(), J::Bool(stale)),
        ("stale_reason".into(), reason.map(J::Str).unwrap_or(J::Null)),
        ("balance_cached".into(), J::Bool(!unlocked)),
    ])
}

/// The newest suite whose `active_next` is true, of a payment/stake-air family (`pa2`/`sa2`):
/// `(suite id, kind, manifest sha3-512)`. Shared by the CLI job builder and the status prover
/// readiness display.
pub fn parse_active_suite(result: &J, family: &str) -> Option<(u16, String, String)> {
    let arr = match result.get("suites")? {
        J::Arr(a) => a,
        _ => return None,
    };
    let mut best: Option<(u16, String, String)> = None;
    for s in arr {
        if !matches!(s.get("active_next"), Some(J::Bool(true))) {
            continue;
        }
        let Some(kind) = s.get("kind").and_then(|v| v.s()) else { continue };
        let kind = kind.to_string();
        if !kind.starts_with(family) || kind.len() > 32 || !kind.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            continue;
        }
        let Some(suite) = s.get("suite").and_then(|v| v.f()).filter(|v| (1.0..=65535.0).contains(v)) else { continue };
        let Some(manifest) = s.get("manifest_sha3_512").and_then(|v| v.s()) else { continue };
        let manifest = manifest.trim().to_ascii_lowercase();
        if manifest.len() != 128 || !manifest.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        if best.as_ref().map(|(b, _, _)| suite as u16 > *b).unwrap_or(true) {
            best = Some((suite as u16, kind, manifest));
        }
    }
    best
}

// ------------------------------------------------------------------------------------------------
// QR codes (official algorithm: addresses upper-cased in alphanumeric mode, ECC L, up to v40)
// ------------------------------------------------------------------------------------------------

pub fn qr_svg(text: &str, byte_mode: bool) -> Result<String, String> {
    use qrcodegen::{QrCode, QrCodeEcc, QrSegment, Version};
    let segs: Vec<QrSegment> = if byte_mode {
        vec![QrSegment::make_bytes(text.as_bytes())]
    } else {
        let upper = text.to_ascii_uppercase();
        if !QrSegment::is_alphanumeric(&upper) {
            return Err("text has characters outside the QR alphanumeric set".into());
        }
        vec![QrSegment::make_alphanumeric(&upper)]
    };
    let qr = QrCode::encode_segments_advanced(&segs, QrCodeEcc::Low, Version::MIN, Version::MAX, None, true).map_err(|_| "text does not fit a QR code".to_string())?;
    let n = qr.size() as usize;
    let q = 4usize;
    let dim = n + 2 * q;
    let mut svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {dim} {dim}\" shape-rendering=\"crispEdges\" width=\"260\" height=\"260\"><rect width=\"{dim}\" height=\"{dim}\" fill=\"#ffffff\"/><path fill=\"#000000\" d=\"");
    for y in 0..n {
        let mut x = 0;
        while x < n {
            if qr.get_module(x as i32, y as i32) {
                let x0 = x;
                while x < n && qr.get_module(x as i32, y as i32) {
                    x += 1;
                }
                svg.push_str(&format!("M{},{}h{}v1h-{}z", x0 + q, y + q, x - x0, x - x0));
            } else {
                x += 1;
            }
        }
    }
    svg.push_str("\"/></svg>");
    Ok(svg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amount_validation() {
        assert!(valid_amount("100"));
        assert!(valid_amount("12.5"));
        assert!(!valid_amount(""));
        assert!(!valid_amount("1e3"));
        assert!(!valid_amount("-5"));
        assert!(!valid_amount("1; rm -rf"));
    }

    #[test]
    fn qr_address_style_and_byte_mode() {
        let s = qr_svg("z0dev1qyqszqgpqyqszqgpqyqszqgp", false).unwrap();
        assert!(s.starts_with("<svg") && s.contains("<path"));
        assert!(qr_svg("z0:z0dev1abc?amount=1.5", true).is_ok());
        assert!(qr_svg("lower-case-not-alnum!", false).is_err());
        assert!(qr_svg(&"q".repeat(4400), false).is_err());
    }

    #[test]
    fn mode_defaults_to_voting_only_and_validates() {
        let dir = std::env::temp_dir().join(format!("z0wallet-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        assert_eq!(w.mode(), "voting-only");
        assert!(w.set_mode("full").is_ok());
        assert_eq!(w.mode(), "full");
        assert!(w.set_mode("bogus").is_err());
        assert!(w.set_mode("external").is_ok());
        assert_eq!(w.mode(), "external");
        let _ = fs::remove_dir_all(&dir);
    }

    /// D5: a restored installation (run/restore.pending.json present) reports restore_pending
    /// and never starts the staking daemon — neither through start_daemon (the only spawner)
    /// nor through the daemon start action — until the owner activates signing.
    #[test]
    fn restored_installation_refuses_the_staking_daemon_and_reports_restore_pending() {
        let dir = std::env::temp_dir().join(format!("z0wallet-restorepending-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("restore_pending").and_then(|v| v.b()), Some(false));
        fs::write(dir.join("run/restore.pending.json"), "{\"v\":1,\"activation_required\":true}\n").unwrap();
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("restore_pending").and_then(|v| v.b()), Some(true));
        let gen = w.st.lock().unwrap().generation;
        let err = w.start_daemon(&w.daemon_args(), b"password123", gen, false).unwrap_err();
        assert!(err.contains("restored from a backup"), "{err}");
        assert!(err.contains("Backup & recovery"), "{err}");
        {
            let st = w.st.lock().unwrap();
            assert!(st.daemon.is_none() && st.daemon_pid.is_none(), "no staking daemon was spawned on a restored installation");
        }
        let err = w.daemon_action(&crate::parse_json(r#"{"action":"start","consent":true}"#).unwrap()).unwrap_err();
        assert!(err.contains("restored from a backup") && err.contains("Backup & recovery"), "{err}");
        // F14: the cmd arm itself refuses a restored installation with an unlocked fresh
        // session, BEFORE marking daemon_starting: the refusal must not wedge the wallet.
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
            st.fresh_until = now() + FRESH_SECS;
            st.last_activity = now();
        }
        let err = w.cmd(&crate::parse_json(r#"{"cmd":"staking-daemon","args":{"consent":true}}"#).unwrap()).unwrap_err();
        assert!(err.contains("restored from a backup") && err.contains("Backup & recovery"), "{err}");
        {
            let st = w.st.lock().unwrap();
            assert!(!st.daemon_starting, "the refused staking-daemon cmd must not leave daemon_starting set");
            assert!(st.daemon.is_none() && st.daemon_pid.is_none(), "no staking daemon was spawned by the refused cmd");
        }
        // A following wallet command is not refused with "the staking daemon is starting".
        let next = w.cmd(&crate::parse_json(r#"{"cmd":"bonds","args":{}}"#).unwrap());
        assert!(!matches!(&next, Err(e) if e.contains("staking daemon is starting")), "wallet wedged after the refused start: {next:?}");
        // start_daemon's restore-pending refusal also clears a start window marked by a caller
        // (e.g. the paused-daemon auto-resume path) under the state lock.
        {
            let mut st = w.st.lock().unwrap();
            st.daemon_starting = true;
        }
        let gen2 = w.st.lock().unwrap().generation;
        let err = w.start_daemon(&w.daemon_args(), b"password123", gen2, false).unwrap_err();
        assert!(err.contains("restored from a backup"), "{err}");
        assert!(!w.st.lock().unwrap().daemon_starting, "start_daemon clears daemon_starting on the restore-pending refusal");
        // Without the pending marker the report returns to false (activation removes it).
        fs::remove_file(dir.join("run/restore.pending.json")).unwrap();
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("restore_pending").and_then(|v| v.b()), Some(false));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn voting_only_refuses_wallet_operations() {
        let dir = std::env::temp_dir().join(format!("z0wallet-test2-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        assert!(w.unlock("password123").is_err());
        let r = crate::parse_json("{\"method\":\"get_balance\",\"params\":{}}").unwrap();
        assert!(w.rpc(&r).is_err());
        assert!(w.cmd(&crate::parse_json("{\"cmd\":\"bonds\",\"args\":{}}").unwrap()).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_state_reports_errors_last_success_and_stale_balances() {
        let dir = std::env::temp_dir().join(format!("z0wallet-sync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        let err = crate::parse_json(r#"{"height":49652,"finalized_height":0,"synced_unix":0,"sync_error":"bad data: this wallet's address has the d2 owner binding"}"#).unwrap();
        {
            let mut st = w.st.lock().unwrap();
            w.note_height(&mut st, &err);
        }
        let j = crate::parse_json(&w.summary_json(Some(49662), None, None, "synced")).unwrap();
        let sy = j.get("sync").unwrap();
        assert!(sy.get("sync_error").and_then(|v| v.s()).is_some_and(|e| e.contains("d2 owner binding")));
        // The wallet is locked (no unlocked session here): the recorded error stays visible as
        // history (error_active false, age exposed) and does not mark the cached snapshot stale.
        assert_eq!(sy.get("error_active").and_then(|v| v.b()), Some(false));
        assert!(sy.get("error_age_secs").and_then(|v| v.f()).is_some());
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(false));
        assert!(sy.get("stale_reason").and_then(|v| v.s()).is_none());
        assert_eq!(sy.get("height").and_then(|v| v.f()), Some(49652.0));
        assert_eq!(sy.get("lag_blocks").and_then(|v| v.f()), Some(10.0));
        assert!(sy.get("last_ok_unix").unwrap().f().is_none(), "no success yet");
        assert_eq!(sy.get("synced_unix").and_then(|v| v.f()), Some(0.0));
        assert_eq!(sy.get("balance_cached").and_then(|v| v.b()), Some(true));

        // A successful get_height clears the error and records the last successful sync.
        let t = now() - 1;
        let ok = crate::parse_json(&format!(r#"{{"height":49669,"finalized_height":0,"synced_unix":{t},"sync_error":null}}"#)).unwrap();
        {
            let mut st = w.st.lock().unwrap();
            w.note_height(&mut st, &ok);
        }
        let j = crate::parse_json(&w.summary_json(Some(49670), None, None, "synced")).unwrap();
        let sy = j.get("sync").unwrap();
        assert!(sy.get("sync_error").and_then(|v| v.s()).is_none());
        assert_eq!(sy.get("error_active").and_then(|v| v.b()), Some(false));
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(false));
        assert_eq!(sy.get("last_ok_unix").and_then(|v| v.f()), Some(t as f64));
        assert_eq!(sy.get("height").and_then(|v| v.f()), Some(49669.0));
        assert_eq!(sy.get("lag_blocks").and_then(|v| v.f()), Some(1.0));

        // Last successful sync survives a dashboard restart (run/wallet.sync.json).
        assert!(dir.join("run/wallet.sync.json").exists());
        drop(w);
        let w2 = Arc::new(WalletMon::new(&dir));
        let j = crate::parse_json(&w2.summary_json(None, None, None, "synced")).unwrap();
        let sy = j.get("sync").unwrap();
        assert_eq!(sy.get("last_ok_unix").and_then(|v| v.f()), Some(t as f64));
        assert_eq!(sy.get("height").and_then(|v| v.f()), Some(49669.0));

        // Stale rules for a serving wallet: blocks behind, old sync time, no sync since start.
        let nowu = now();
        let mut st = w2.st.lock().unwrap();
        st.sync_error = None;
        st.rpc_started = nowu - 300;
        st.last_sync_ok = Some(t);
        st.sync_height = Some(49669);
        st.synced_unix = Some(nowu - 5);
        st.balance_height = Some(49669);
        st.balance_at = nowu - 5;
        let sy = sync_summary(&st, true, true, Some(49690), nowu, "synced");
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(true));
        assert_eq!(sy.get("stale_reason").and_then(|v| v.s()), Some("balance is 21 blocks behind the node"));
        assert_eq!(sy.get("lag_blocks").and_then(|v| v.f()), Some(21.0));
        assert_eq!(sy.get("balance_cached").and_then(|v| v.b()), Some(false));
        let sy = sync_summary(&st, true, true, Some(49670), nowu, "synced");
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(false));
        assert!(sy.get("stale_reason").and_then(|v| v.s()).is_none());

        st.synced_unix = Some(nowu - STALE_SYNC_SECS - 5);
        let sy = sync_summary(&st, true, true, Some(49670), nowu, "synced");
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(true));
        assert!(sy.get("stale_reason").and_then(|v| v.s()).is_some_and(|r| r.contains("last successful sync was")));

        st.synced_unix = Some(0);
        st.rpc_started = nowu - SYNC_GRACE_SECS - 5;
        let sy = sync_summary(&st, true, true, Some(49670), nowu, "synced");
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(true));
        assert_eq!(sy.get("stale_reason").and_then(|v| v.s()), Some("no successful sync since the wallet session started"));

        // Locked: the snapshot is labelled cached and never stale. A sync error recorded while
        // the wallet was unlocked stays visible as history (sync_error kept, error_active false,
        // error_age_secs exposed) instead of flagging the cached snapshot stale.
        let sy = sync_summary(&st, false, false, Some(49999), nowu, "synced");
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(false));
        assert_eq!(sy.get("balance_cached").and_then(|v| v.b()), Some(true));
        st.sync_error = Some("bad data: d2 owner binding".into());
        st.last_sync_error_at = Some(nowu - 3600);
        let sy = sync_summary(&st, false, false, Some(49999), nowu, "synced");
        assert!(sy.get("sync_error").and_then(|v| v.s()).is_some_and(|e| e.contains("d2 owner binding")), "the error stays visible while locked");
        assert_eq!(sy.get("error_active").and_then(|v| v.b()), Some(false));
        assert!(sy.get("error_age_secs").and_then(|v| v.f()).is_some_and(|a| a >= 3600.0));
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(false));
        assert!(sy.get("stale_reason").and_then(|v| v.s()).is_none());
        assert_eq!(sy.get("balance_cached").and_then(|v| v.b()), Some(true));
        drop(st);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_mode_refuses_signing_rpc_methods_and_cli() {
        let dir = std::env::temp_dir().join(format!("z0wallet-test3-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("external").unwrap();
        let r = crate::parse_json("{\"method\":\"transfer\",\"params\":{}}").unwrap();
        assert!(w.rpc(&r).unwrap_err().contains("disabled in external"));
        let c = crate::parse_json("{\"cmd\":\"bonds\",\"args\":{}}").unwrap();
        assert!(w.cmd(&c).unwrap_err().contains("watch-only"));
        let c = crate::parse_json("{\"cmd\":\"show-phrase\",\"args\":{}}").unwrap();
        assert!(w.cmd(&c).unwrap_err().contains("watch-only"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn active_suite_picks_the_newest_matching_family() {
        let j = crate::parse_json(
            r#"{"suites":[
                {"suite":1,"kind":"openvm","active_next":false,"manifest_sha3_512":null},
                {"suite":2,"kind":"pa2-d2-pqzk","active_next":true,"manifest_sha3_512":"aa"},
                {"suite":4,"kind":"pa2-d2g-pqzk","active_next":true,"manifest_sha3_512":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"},
                {"suite":5,"kind":"pa2-d2g-pqzk","active_next":false,"manifest_sha3_512":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"},
                {"suite":6,"kind":"sa2-pqzk","active_next":true,"manifest_sha3_512":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}
            ]}"#,
        )
        .unwrap();
        let (suite, kind, _) = parse_active_suite(&j, "pa2").unwrap();
        assert_eq!((suite, kind.as_str()), (4, "pa2-d2g-pqzk"));
        let (suite, kind, _) = parse_active_suite(&j, "sa2").unwrap();
        assert_eq!((suite, kind.as_str()), (6, "sa2-pqzk"));
        assert!(parse_active_suite(&j, "zz").is_none());
    }

    #[test]
    fn summary_reports_prover_readiness_and_active_suites() {
        let dir = std::env::temp_dir().join(format!("z0wallet-prover-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::create_dir_all(dir.join("data/payment-suites/pa2-main-d2g8")).unwrap();
        fs::create_dir_all(dir.join("data/stake-suites/sa2-main")).unwrap();
        for f in ["bin/pa2-prover", "bin/sa2-prover", "data/payment-suites/pa2-main-d2g8/manifest.txt", "data/stake-suites/sa2-main/manifest.txt"] {
            fs::write(dir.join(f), "x").unwrap();
        }
        let w = Arc::new(WalletMon::new(&dir));
        let man = "ab".repeat(64);
        let j = crate::parse_json(&w.summary_json(None, Some((4, "pa2-d2g-pqzk".into(), man.clone())), Some((2, "sa2-pqzk".into(), man)), "synced")).unwrap();
        assert_eq!(j.get("prover_pa2_ready").and_then(|v| v.b()), Some(true));
        assert_eq!(j.get("prover_sa2_ready").and_then(|v| v.b()), Some(true));
        assert_eq!(j.get("prover_pa2_keys_dir").and_then(|v| v.s()), Some("pa2-main-d2g8"));
        assert_eq!(j.get("prover_sa2_keys_dir").and_then(|v| v.s()), Some("sa2-main"));
        assert_eq!(j.get("node_pa2_active").and_then(|v| v.get("suite")).and_then(|v| v.f()), Some(4.0));
        assert_eq!(j.get("node_pa2_active").and_then(|v| v.get("kind")).and_then(|v| v.s()), Some("pa2-d2g-pqzk"));
        assert_eq!(j.get("node_sa2_active").and_then(|v| v.get("suite")).and_then(|v| v.f()), Some(2.0));
        assert!(j.get("prover_pa2_detail").and_then(|v| v.s()).is_some_and(|s| s.contains("ready") && s.contains("suite 4")));
        // Without the binaries/keys: not ready and the detail says what is missing.
        let _ = fs::remove_file(dir.join("bin/sa2-prover"));
        let w2 = Arc::new(WalletMon::new(&dir));
        let j = crate::parse_json(&w2.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("prover_sa2_ready").and_then(|v| v.b()), Some(false));
        assert_eq!(j.get("prover_sa2_bin").and_then(|v| v.b()), Some(false));
        assert!(j.get("prover_sa2_detail").and_then(|v| v.s()).is_some_and(|s| s.contains("binary missing")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn job_live_tracks_stages_bonds_and_genuine_percent() {
        let note = "bond 1 of 2: preparing a note of exactly 100.00000000 Z0 (a payment to this wallet)";
        let live = job_live_from_text(true, None, note);
        assert_eq!(live.stage, "preparing_funds");
        assert_eq!((live.bonds_total, live.bond_current, live.bonds_submitted), (Some(2), Some(1), Some(0)));
        // The upstream stake queue repeats the same notice every poll while it waits for the
        // note to be confirmed/spendable: that is the CLI's own waiting-for-confirmations sign.
        let live = job_live_from_text(true, None, &format!("{note}\n{note}\n{note}"));
        assert_eq!(live.stage, "waiting_confirmations");
        // Bond creation starts with `bond N of M: <amount> Z0`; the prover's genuine `~NN%`
        // estimate is taken only from the upstream progress line.
        let live = job_live_from_text(true, None, &format!("{note}\n{note}\nbond 1 of 2: 100.00000000 Z0\n  proving... 1m30s (~42%)"));
        assert_eq!(live.stage, "proving");
        assert_eq!(live.percent, Some(42.0));
        assert_eq!(live.bonds_submitted, Some(0));
        let after_one = "bond 1 of 2: 100.00000000 Z0\n  proving... 1m00s (~50%)\nbond 2 of 2: preparing a note of exactly 100.00000000 Z0 (a payment to this wallet)";
        let live = job_live_from_text(true, None, after_one);
        assert_eq!(live.bonds_submitted, Some(1));
        assert_eq!(live.bond_current, Some(2));
        assert_eq!(live.stage, "preparing_funds");
        // Send progress lines.
        let send = "proving with pa2-prover for payment suite 4\nproving: this takes about 20 minutes\n  proving... 2m00s (~15%)\n";
        let live = job_live_from_text(true, None, send);
        assert_eq!((live.stage, live.percent), ("proving", Some(15.0)));
        assert_eq!(job_live_from_text(true, None, "proof: 123 bytes in 100 s").stage, "submitting");
        assert_eq!(job_live_from_text(true, None, "submitted payment abc").stage, "submitting");
        assert_eq!(job_live_from_text(true, None, "dashboard: finalizing — restarting the wallet service…").stage, "finalizing");
        // Final output of a multi-bond stake.
        let done = "synced to height 49960\n400.00000000 Z0 in 4 bond(s): 4 x 100.00000000 Z0\n4 bond(s) submitted; run `z0-wallet staking-daemon`";
        let live = job_live_from_text(false, Some(0), done);
        assert_eq!((live.stage, live.bonds_total, live.bonds_submitted), ("complete", Some(4), Some(4)));
        assert_eq!(job_live_from_text(false, Some(1), "error").stage, "failed");
        // No percentage is invented when the CLI prints none.
        assert_eq!(job_live_from_text(true, None, "bond 1 of 2: 100.00000000 Z0").percent, None);
    }

    #[test]
    fn opstats_record_only_real_successful_signing_jobs_and_use_medians() {
        let dir = std::env::temp_dir().join(format!("z0wallet-opstats-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        // A dry run and a failed job must not enter the device's timing history.
        let id = w.new_job("send", false, true);
        w.finish_job(id, ("dry run: not proving, nothing submitted".into(), String::new(), Some(0)));
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("op_stats").and_then(|o| o.get("send_samples")).and_then(|v| v.f()), Some(0.0));
        let id = w.new_job("stake", false, false);
        w.finish_job(id, ("error".into(), "failed".into(), Some(1)));
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("op_stats").and_then(|o| o.get("stake_samples")).and_then(|v| v.f()), Some(0.0));
        // Real successful jobs are recorded; stake timing is per submitted bond.
        let id = w.new_job("stake", false, false);
        w.finish_job(id, ("100.00000000 Z0 in 1 bond(s): 1 x 100.00000000 Z0\n1 bond(s) submitted".into(), String::new(), Some(0)));
        let id = w.new_job("stake", false, false);
        w.finish_job(id, ("400.00000000 Z0 in 4 bond(s): 4 x 100.00000000 Z0\n4 bond(s) submitted".into(), String::new(), Some(0)));
        let id = w.new_job("send", false, false);
        w.finish_job(id, ("submitted payment abc".into(), String::new(), Some(0)));
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        let st = j.get("op_stats").unwrap();
        assert_eq!(st.get("send_samples").and_then(|v| v.f()), Some(1.0));
        assert_eq!(st.get("stake_samples").and_then(|v| v.f()), Some(2.0));
        // Median of known device samples (one-bond 471 s, four-bond 1800 s = 450 s/bond).
        fs::write(dir.join("run/wallet.opstats"), "").unwrap();
        record_opstat(&dir, "stake", 100, 471, 1);
        record_opstat(&dir, "stake", 101, 1800, 4);
        record_opstat(&dir, "send", 102, 300, 1);
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        let st = j.get("op_stats").unwrap();
        assert_eq!(st.get("send_samples").and_then(|v| v.f()), Some(1.0));
        assert_eq!(st.get("send_secs").and_then(|v| v.f()), Some(300.0));
        assert_eq!(st.get("stake_samples").and_then(|v| v.f()), Some(2.0));
        assert_eq!(st.get("stake_secs_per_bond").and_then(|v| v.f()), Some(460.5));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn summary_reports_busy_progress_and_paused_daemon() {
        let dir = std::env::temp_dir().join(format!("z0wallet-busy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        let id = w.new_job("stake", false, false);
        let (_, jerr) = job_stream_paths(&dir, id);
        fs::write(&jerr, "bond 1 of 4: preparing a note of exactly 100.00000000 Z0 (a payment to this wallet)\nbond 1 of 4: preparing a note of exactly 100.00000000 Z0 (a payment to this wallet)\n").unwrap();
        {
            let mut st = w.st.lock().unwrap();
            st.busy = Some(id);
            st.busy_name = "stake".into();
            st.daemon_paused = true;
        }
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("daemon_paused").and_then(|v| v.b()), Some(true));
        assert_eq!(j.get("busy_job").and_then(|v| v.f()), Some(id as f64));
        assert_eq!(j.get("busy_name").and_then(|v| v.s()), Some("stake"));
        assert_eq!(j.get("busy_stage").and_then(|v| v.s()), Some("waiting_confirmations"));
        assert_eq!(j.get("busy_bonds_total").and_then(|v| v.f()), Some(4.0));
        assert_eq!(j.get("busy_bond_current").and_then(|v| v.f()), Some(1.0));
        assert_eq!(j.get("busy_bonds_submitted").and_then(|v| v.f()), Some(0.0));
        assert!(j.get("busy_progress").and_then(|v| v.s()).is_some_and(|s| s.contains("preparing a note")));
        let jj = crate::parse_json(&w.job(id).unwrap()).unwrap();
        assert_eq!(jj.get("stage").and_then(|v| v.s()), Some("waiting_confirmations"));
        assert_eq!(jj.get("bonds_total").and_then(|v| v.f()), Some(4.0));
        assert_eq!(jj.get("bond_current").and_then(|v| v.f()), Some(1.0));
        assert_eq!(jj.get("dry").and_then(|v| v.b()), Some(false));
        let list = crate::parse_json(&w.jobs_list()).unwrap();
        let first = list.get("jobs").and_then(|v| match v { J::Arr(a) => a.first(), _ => None }).unwrap();
        assert_eq!(first.get("running").and_then(|v| v.b()), Some(true));
        assert_eq!(first.get("stage").and_then(|v| v.s()), Some("waiting_confirmations"));
        // Manual stop clears the paused intent (never auto-resumed).
        {
            let mut st = w.st.lock().unwrap();
            w.stop_daemon(&mut st);
        }
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("daemon_paused").and_then(|v| v.b()), Some(false));
        let _ = fs::remove_dir_all(&dir);
    }

    // ---------------------------------------------------------------------------------------
    // WP1 (wallet auto-lock, polling, sync freshness, busy windows, daemon/rpc ordering)
    // ---------------------------------------------------------------------------------------

    /// Serializes the tests that bind the fixed wallet-RPC loopback port 127.0.0.1:9940.
    static RPC_TEST_PORT: Mutex<()> = Mutex::new(());

    /// A dummy long-running child process for `st.rpc` (the RPC path only needs a live child).
    fn dummy_child() -> Child {
        #[cfg(windows)]
        {
            Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("spawn ping")
        }
        #[cfg(not(windows))]
        {
            Command::new("sleep").arg("30").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("spawn sleep")
        }
    }

    fn kill_child(mut c: Child) {
        let _ = c.kill();
        let _ = c.wait();
    }

    /// Tiny HTTP wallet-RPC stub on 127.0.0.1:9940: answers `connections` requests with a JSON
    /// result and closes each connection after the response.
    fn rpc_stub(connections: usize, delay: Duration) -> std::thread::JoinHandle<()> {
        let listener = std::net::TcpListener::bind(RPC_ADDR).expect("bind wallet RPC stub");
        std::thread::spawn(move || {
            // Bounded wait: if a request never arrives the stub thread ends after the deadline
            // and the test fails on the count below instead of hanging on join().
            listener.set_nonblocking(true).expect("nonblocking wallet RPC stub");
            let deadline = Instant::now() + Duration::from_secs(20);
            let mut served = 0usize;
            while served < connections && Instant::now() < deadline {
                let (mut s, _) = match listener.accept() {
                    Ok(x) => x,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(20));
                        continue;
                    }
                    Err(_) => break,
                };
                let _ = s.set_nonblocking(false);
                let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
                let mut buf = [0u8; 2048];
                let mut seen = 0usize;
                loop {
                    if seen == buf.len() {
                        break;
                    }
                    match s.read(&mut buf[seen..]) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            seen += n;
                            let txt = String::from_utf8_lossy(&buf[..seen]).to_string();
                            if let Some(hp) = txt.find("\r\n\r\n") {
                                let cl = txt[..hp]
                                    .lines()
                                    .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()))
                                    .unwrap_or(0);
                                if seen >= hp + 4 + cl {
                                    break;
                                }
                            }
                        }
                    }
                }
                if !delay.is_zero() {
                    std::thread::sleep(delay);
                }
                let body = r#"{"result":{"balance":1,"unlocked":0,"immature":0,"confirming":0,"pending_out":0,"payable_now":0,"by_role":{},"height":100,"finalized_height":0,"synced_unix":0,"sync_error":null}}"#;
                let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = s.write_all(resp.as_bytes());
                let _ = s.flush();
                served += 1;
            }
            assert_eq!(served, connections, "the wallet RPC stub expected {connections} requests and served {served}");
        })
    }

    /// An executable `/bin/sh` stub `bin/z0-wallet` (unix tests only).
    #[cfg(unix)]
    fn write_sh_stub(dir: &Path, body: &str) -> PathBuf {
        fs::create_dir_all(dir.join("bin")).unwrap();
        let p = dir.join("bin/z0-wallet");
        fs::write(&p, body).unwrap();
        let ok = std::process::Command::new("chmod").args(["755", p.to_str().unwrap()]).status().map(|s| s.success()).unwrap_or(false);
        assert!(ok, "chmod the z0-wallet stub");
        p
    }

    /// Waits until the job reports `running: false` (bounded).
    #[cfg(unix)]
    fn wait_job_done(w: &Arc<WalletMon>, id: u64, ms: u64) -> bool {
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_millis(ms) {
            if let Ok(s) = w.job(id) {
                if crate::parse_json(&s).ok().and_then(|j| j.get("running").and_then(|v| v.b())) == Some(false) {
                    return true;
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    /// F002: read-only RPC polling and automatic/read-only CLI jobs never extend the idle
    /// auto-lock timer; user actions (fresh_auth, new_address) do; an idle unlocked session
    /// locks itself on the next status tick.
    #[test]
    fn auto_lock_fires_after_idle_and_readonly_jobs_do_not_touch() {
        for m in [
            "get_height", "get_balance", "get_address", "list_addresses", "get_transfers", "get_reward_account", "get_registration", "list_jobs", "get_transfer_status",
            "validate_address", "prove_payment", "verify_payment", "refresh",
        ] {
            assert!(!rpc_is_activity(m), "{m} is read-only polling, not user activity");
        }
        for m in FRESH_RPC_METHODS {
            assert!(rpc_is_activity(m), "{m} moves value and is user activity");
        }
        assert!(rpc_is_activity("new_address") && rpc_is_activity("getnewaddress"));
        for c in ["bonds", "rewards", "addresses", "transfers", "pending", "balance", "notes", "sync", "receive"] {
            assert!(!cli_is_activity(c), "{c} is an automatic/read-only job");
        }
        for c in ["send", "stake", "unstake", "withdraw", "consolidate", "claim-rewards", "recover-bonds", "new-address", "backup", "export-view-key", "voter-pair"] {
            assert!(cli_is_activity(c), "{c} is a user action");
        }
        let dir = std::env::temp_dir().join(format!("z0wallet-idle-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::write(dir.join("run/wallet.lock_minutes"), "0\n").unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        let _guard = RPC_TEST_PORT.lock().unwrap_or_else(|e| e.into_inner());
        let stub = rpc_stub(4, Duration::ZERO);
        let t0 = now().saturating_sub(61);
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
            st.rpc = Some(dummy_child());
            st.generation = 7;
            st.last_activity = t0;
        }
        let call = |m: &str| crate::parse_json(&format!("{{\"method\":\"{m}\",\"params\":{{}}}}")).unwrap();
        assert!(w.rpc(&call("get_balance")).is_ok());
        assert_eq!(w.st.lock().unwrap().last_activity, t0, "get_balance polling must not extend the idle timer");
        assert!(w.rpc(&call("get_height")).is_ok());
        assert_eq!(w.st.lock().unwrap().last_activity, t0, "get_height polling must not extend the idle timer");
        // Creating an address is a user action and extends the idle timer.
        assert!(w.rpc(&call("new_address")).is_ok());
        assert!(w.st.lock().unwrap().last_activity > t0, "new_address extends the idle timer");

        // Idle beyond lock_minutes: the next status tick locks spending (its refresh request is
        // the stub's last connection).
        let gen_before = {
            let mut st = w.st.lock().unwrap();
            st.last_activity = t0;
            st.generation
        };
        fs::write(dir.join("run/wallet.lock_minutes"), "1\n").unwrap();
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("unlocked").and_then(|v| v.b()), Some(false));
        {
            let st = w.st.lock().unwrap();
            assert!(st.pass.is_none(), "auto-lock wiped the passphrase");
            assert_eq!(st.generation, gen_before + 1, "auto-lock bumped the generation");
        }
        stub.join().unwrap();

        // fresh_auth is user activity.
        fs::write(dir.join("run/wallet.lock_minutes"), "0\n").unwrap();
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
            st.last_activity = t0;
        }
        assert!(w.fresh_auth("password123").is_ok());
        assert!(w.st.lock().unwrap().last_activity > t0, "fresh_auth extends the idle timer");

        // A read-only CLI job (bonds) does not touch synchronously when it starts (unix stub).
        #[cfg(unix)]
        {
            write_sh_stub(&dir, "#!/bin/sh\nsleep 1\n");
            let t1 = now().saturating_sub(61);
            {
                let mut st = w.st.lock().unwrap();
                st.pass = Some(SecretBytes::new(b"password123".to_vec()));
                st.last_activity = t1;
                st.rpc = None;
            }
            let r = w.cmd(&crate::parse_json("{\"cmd\":\"bonds\",\"args\":{}}").unwrap()).unwrap();
            let id = crate::parse_json(&r).unwrap().get("id").and_then(|v| v.f()).unwrap() as u64;
            {
                let st = w.st.lock().unwrap();
                assert_eq!(st.busy, Some(id));
                assert_eq!(st.last_activity, t1, "starting the read-only bonds job must not extend the idle timer");
            }
            assert!(wait_job_done(&w, id, 8000), "the bonds stub job finishes");
            // Finalizing the read-only job must not extend the idle timer either: the automatic
            // bonds refresh when a tab is opened is not user activity (F002).
            assert_eq!(w.st.lock().unwrap().last_activity, t1, "finishing the read-only bonds job must not extend the idle timer");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// F064/F109: a sync error is active only while the wallet is unlocked and serving; after a
    /// lock the same error stays visible as history (age exposed, error_active false, snapshot
    /// cached and not stale). A healthy get_height clears it.
    #[test]
    fn sync_error_is_historical_when_locked_and_age_exposed() {
        let dir = std::env::temp_dir().join(format!("z0wallet-histerr-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        let nowu = now();
        let mut st = w.st.lock().unwrap();
        st.sync_error = Some("bad data: this wallet's address has the d2 owner binding".into());
        st.last_sync_error_at = Some(nowu - 7200);
        st.sync_height = Some(49900);
        st.synced_unix = Some(0);
        let active = sync_summary(&st, true, true, Some(49900), nowu, "synced");
        assert!(active.get("sync_error").and_then(|v| v.s()).is_some_and(|e| e.contains("d2 owner binding")));
        assert_eq!(active.get("error_active").and_then(|v| v.b()), Some(true));
        assert!(active.get("error_age_secs").and_then(|v| v.f()).is_some_and(|a| a >= 3600.0));
        assert_eq!(active.get("balance_stale").and_then(|v| v.b()), Some(true));
        assert_eq!(active.get("stale_reason").and_then(|v| v.s()), Some("wallet sync failed"));
        assert_eq!(active.get("balance_cached").and_then(|v| v.b()), Some(false));
        let hist = sync_summary(&st, false, false, Some(49900), nowu, "synced");
        assert!(hist.get("sync_error").and_then(|v| v.s()).is_some(), "the error is not suppressed while locked");
        assert_eq!(hist.get("error_active").and_then(|v| v.b()), Some(false));
        assert!(hist.get("error_age_secs").and_then(|v| v.f()).is_some_and(|a| a >= 3600.0));
        assert_eq!(hist.get("balance_stale").and_then(|v| v.b()), Some(false));
        assert!(hist.get("stale_reason").and_then(|v| v.s()).is_none());
        assert_eq!(hist.get("balance_cached").and_then(|v| v.b()), Some(true));
        // A healthy get_height clears sync_error and error_active.
        let t = nowu - 2;
        let ok = crate::parse_json(&format!(r#"{{"height":49900,"finalized_height":0,"synced_unix":{t},"sync_error":null}}"#)).unwrap();
        w.note_height(&mut st, &ok);
        let healthy = sync_summary(&st, true, true, Some(49900), nowu, "synced");
        assert!(healthy.get("sync_error").and_then(|v| v.s()).is_none());
        assert_eq!(healthy.get("error_active").and_then(|v| v.b()), Some(false));
        assert_eq!(healthy.get("balance_stale").and_then(|v| v.b()), Some(false));
        drop(st);
        let _ = fs::remove_dir_all(&dir);
    }

    /// F110: the block lag uses the freshest wallet height (max of balance and scan height) and
    /// is suppressed while the node itself catches up; time-based staleness is unchanged.
    #[test]
    fn lag_uses_freshest_wallet_height_and_suppresses_lag_during_node_catchup() {
        let dir = std::env::temp_dir().join(format!("z0wallet-lag-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        let nowu = now();
        let mut st = w.st.lock().unwrap();
        st.sync_error = None;
        st.synced_unix = Some(nowu - 5);
        st.rpc_started = nowu - 300;
        st.balance_at = nowu - 5;
        let h = 50_000u64;
        st.balance_height = Some(h);
        st.sync_height = Some(h + 12);
        let sy = sync_summary(&st, true, true, Some(h + 12), nowu, "synced");
        assert_eq!(sy.get("lag_blocks").and_then(|v| v.f()), Some(0.0), "lag uses the freshest wallet height");
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(false));
        assert!(sy.get("stale_reason").and_then(|v| v.s()).is_none());
        assert_eq!(sy.get("node_catching_up").and_then(|v| v.b()), Some(false));

        // While the node is catching up a large lag does not mark the wallet stale.
        st.balance_height = Some(h);
        st.sync_height = Some(h);
        let sy = sync_summary(&st, true, true, Some(h + 40), nowu, "catching_up");
        assert_eq!(sy.get("lag_blocks").and_then(|v| v.f()), Some(40.0));
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(false));
        assert!(sy.get("stale_reason").and_then(|v| v.s()).is_none());
        assert_eq!(sy.get("node_catching_up").and_then(|v| v.b()), Some(true));
        // Time-based staleness is not suppressed by node catch-up.
        st.synced_unix = Some(nowu - STALE_SYNC_SECS - 5);
        let sy = sync_summary(&st, true, true, Some(h + 40), nowu, "catching_up");
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(true));
        assert!(sy.get("stale_reason").and_then(|v| v.s()).is_some_and(|r| r.contains("last successful sync was")));

        // Steady state (node caught up): 21 blocks behind is still stale.
        st.synced_unix = Some(nowu - 5);
        st.balance_height = Some(49_669);
        st.sync_height = Some(49_669);
        let sy = sync_summary(&st, true, true, Some(49_690), nowu, "synced");
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(true));
        assert_eq!(sy.get("stale_reason").and_then(|v| v.s()), Some("balance is 21 blocks behind the node"));
        assert_eq!(sy.get("lag_blocks").and_then(|v| v.f()), Some(21.0));
        assert_eq!(sy.get("balance_cached").and_then(|v| v.b()), Some(false));

        // Stopped sync: an old synced_unix is stale even with no block lag.
        st.synced_unix = Some(nowu - STALE_SYNC_SECS - 5);
        let sy = sync_summary(&st, true, true, Some(49_669), nowu, "synced");
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(true));
        assert!(sy.get("stale_reason").and_then(|v| v.s()).is_some_and(|r| r.contains("last successful sync was")));

        // No sync since the session started, after the grace period: stale.
        st.synced_unix = Some(0);
        st.rpc_started = nowu - SYNC_GRACE_SECS - 5;
        let sy = sync_summary(&st, true, true, Some(49_669), nowu, "synced");
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(true));
        assert_eq!(sy.get("stale_reason").and_then(|v| v.s()), Some("no successful sync since the wallet session started"));
        drop(st);
        let _ = fs::remove_dir_all(&dir);
    }

    /// WP2 C1 (D1): the wallet summary's node_catching_up is the negation of the one sync state
    /// ("synced" only), the state is exposed as node_sync_state, and block lag is judged only
    /// while the node is synced (suppressed for every other state, e.g. no_peers/unknown/paused).
    #[test]
    fn node_sync_state_drives_node_catching_up() {
        let dir = std::env::temp_dir().join(format!("z0wallet-syncstate-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        let nowu = now();
        let mut st = w.st.lock().unwrap();
        st.sync_error = None;
        st.synced_unix = Some(nowu - 5);
        st.rpc_started = nowu - 300;
        st.balance_at = nowu - 5;
        let h = 50_000u64;
        for state in ["offline", "replaying", "starting", "paused", "no_peers", "stalled", "unknown", "catching_up"] {
            st.balance_height = Some(h);
            st.sync_height = Some(h);
            let sy = sync_summary(&st, true, true, Some(h + 40), nowu, state);
            assert_eq!(sy.get("node_sync_state").and_then(|v| v.s()), Some(state), "{state}");
            assert_eq!(sy.get("node_catching_up").and_then(|v| v.b()), Some(true), "{state} is not synced");
            assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(false), "{state}: 40-block lag is suppressed while the node is not synced");
            assert!(sy.get("stale_reason").and_then(|v| v.s()).is_none(), "{state}");
        }
        // synced: the same 40-block lag marks the balance stale; the state is reported.
        st.balance_height = Some(h);
        st.sync_height = Some(h);
        let sy = sync_summary(&st, true, true, Some(h + 40), nowu, "synced");
        assert_eq!(sy.get("node_sync_state").and_then(|v| v.s()), Some("synced"));
        assert_eq!(sy.get("node_catching_up").and_then(|v| v.b()), Some(false));
        assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(true));
        assert_eq!(sy.get("stale_reason").and_then(|v| v.s()), Some("balance is 40 blocks behind the node"));
        // Time-based staleness still applies in every state.
        st.synced_unix = Some(nowu - STALE_SYNC_SECS - 5);
        for state in ["no_peers", "paused", "unknown", "synced"] {
            let sy = sync_summary(&st, true, true, Some(h + 40), nowu, state);
            assert_eq!(sy.get("balance_stale").and_then(|v| v.b()), Some(true), "{state}: time-based staleness is not suppressed");
            assert_eq!(sy.get("node_sync_state").and_then(|v| v.s()), Some(state));
        }
        drop(st);
        let _ = fs::remove_dir_all(&dir);
    }

    /// F129: voter setup/request/import rewrite the voter side file and pause the staking daemon.
    #[test]
    fn pauses_daemon_covers_voter_setup_request_import() {
        for c in [
            "send", "consolidate", "stake", "unstake", "withdraw", "claim-rewards", "recover-bonds", "voter-pair-local", "voter-pair", "voter-unpair", "voter-setup", "voter-request",
            "voter-import",
        ] {
            assert!(pauses_daemon(c), "{c} must pause the staking daemon");
        }
        for c in ["bonds", "rewards", "balance", "sync", "addresses", "transfers", "pending", "notes", "receive", "new-address", "voter-code"] {
            assert!(!pauses_daemon(c), "{c} must not pause the staking daemon");
        }
    }

    /// F127/F072: a paused staking daemon is restarted before the hot wallet RPC (single writer),
    /// and start_daemon refuses while the hot wallet service is still running.
    #[test]
    fn finalize_plan_and_single_writer_precondition() {
        assert_eq!(finalize_plan(true, true, true, true, false), RestartPlan::DaemonThenRpc);
        assert_eq!(finalize_plan(true, true, true, true, true), RestartPlan::RpcOnly);
        assert_eq!(finalize_plan(false, true, true, true, false), RestartPlan::None);
        assert_eq!(finalize_plan(true, false, true, true, false), RestartPlan::None);
        assert_eq!(finalize_plan(true, true, false, true, false), RestartPlan::RpcOnly);
        assert_eq!(finalize_plan(true, true, true, false, false), RestartPlan::RpcOnly);
        assert_eq!(finalize_plan(false, false, false, false, false), RestartPlan::None);

        // Source order in the finalize code: inside the DaemonThenRpc block the daemon starts
        // (its start-up save completes before the ready line) before ensure_rpc runs.
        let src = include_str!("wallet.rs");
        let start = src.find("fn spawn_cli_thread").unwrap();
        let end = src[start..].find("fn clear_busy").unwrap() + start;
        let body = &src[start..end];
        let block_at = body.find("if plan == RestartPlan::DaemonThenRpc").expect("DaemonThenRpc finalize block");
        let block = &body[block_at..];
        let p_daemon = block.find("mon.start_daemon").expect("start_daemon in the DaemonThenRpc block");
        let p_rpc = block.find("mon.ensure_rpc").expect("ensure_rpc after the daemon start");
        assert!(p_daemon < p_rpc, "the paused staking daemon is restarted before the hot wallet RPC");

        // Single-writer precondition: start_daemon refuses while a hot wallet child is alive.
        let dir = std::env::temp_dir().join(format!("z0wallet-finalize-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        let gen;
        {
            let mut st = w.st.lock().unwrap();
            st.rpc = Some(dummy_child());
            st.generation = 4;
            gen = st.generation;
        }
        let err = w.start_daemon(&w.daemon_args(), b"password123", gen, false).unwrap_err();
        assert!(err.contains("hot wallet service is still running"), "{err}");
        {
            let mut st = w.st.lock().unwrap();
            assert!(!st.daemon_starting);
            assert!(st.daemon.is_none() && st.daemon_pid.is_none(), "no daemon was spawned or published");
            if let Some(c) = st.rpc.take() {
                kill_child(c);
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// F073/F128: a Stop that arrives after the caller marked the start window (and before
    /// start_daemon's own lock) is honoured: start_daemon refuses without spawning or publishing a
    /// daemon, consumes the cancel flag and closes the start window.
    #[test]
    fn daemon_start_cancelled_before_spawn_is_refused_without_starting() {
        let dir = std::env::temp_dir().join(format!("z0wallet-dcancel-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        let gen = {
            let mut st = w.st.lock().unwrap();
            st.generation = 9;
            st.daemon_starting = true;
            st.daemon_cancel = true; // daemon_action stop ran between cmd's drop(st) and here
            st.generation
        };
        let err = w.start_daemon(&w.daemon_args(), b"password123", gen, false).unwrap_err();
        assert!(err.contains("cancelled"), "{err}");
        {
            let st = w.st.lock().unwrap();
            assert!(!st.daemon_starting, "the start window is closed on the cancel path");
            assert!(!st.daemon_cancel, "the cancel flag is consumed");
            assert!(st.daemon.is_none() && st.daemon_pid.is_none(), "no daemon was spawned or published");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// F073/F128: while the daemon start window is open (`daemon_starting`, the flag cmd() sets
    /// under the state lock before it drops the lock and start_daemon publishes the child), the
    /// server-side handlers refuse RPC, CLI commands and unlock with "staking daemon is
    /// starting". Runs on every host: no child process is spawned (the window flag is set
    /// directly, exactly as cmd() sets it); the in-flight-spawn / stop-cancels-start half stays
    /// in the cfg(unix) `daemon_start_window_is_busy_and_cancellable`, which needs a shell stub
    /// binary for the daemon.
    #[test]
    fn daemon_start_window_refuses_rpc_cmd_and_unlock_without_a_child() {
        let dir = std::env::temp_dir().join(format!("z0wallet-dstartflag-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("data/wallet")).unwrap();
        fs::write(dir.join("data/wallet/z0-wallet.json"), "{}").unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
            st.last_activity = now();
            st.fresh_until = now() + 100;
            st.daemon_starting = true;
        }
        // The summary reports the open start window.
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("daemon_starting").and_then(|v| v.b()), Some(true));
        // RPC (read-only and value-moving), CLI commands (read-only and a second daemon start)
        // and unlock are all refused while the start window is open.
        let e_rpc = w.rpc(&crate::parse_json("{\"method\":\"get_balance\",\"params\":{}}").unwrap()).unwrap_err();
        assert!(e_rpc.contains("staking daemon is starting"), "{e_rpc}");
        let e_transfer = w.rpc(&crate::parse_json("{\"method\":\"transfer\",\"params\":{}}").unwrap()).unwrap_err();
        assert!(e_transfer.contains("staking daemon is starting"), "{e_transfer}");
        let e_cmd = w.cmd(&crate::parse_json("{\"cmd\":\"bonds\",\"args\":{}}").unwrap()).unwrap_err();
        assert!(e_cmd.contains("staking daemon is starting"), "{e_cmd}");
        let e_start = w.cmd(&crate::parse_json("{\"cmd\":\"staking-daemon\",\"args\":{\"consent\":true}}").unwrap()).unwrap_err();
        assert!(e_start.contains("staking daemon is starting"), "{e_start}");
        let e_unlock = w.unlock("password123").unwrap_err();
        assert!(e_unlock.contains("staking daemon is starting"), "{e_unlock}");
        // The refused requests did not open a job or publish a daemon; the window stays open.
        {
            let st = w.st.lock().unwrap();
            assert!(st.busy.is_none(), "no job was reserved while the start window is open");
            assert!(st.daemon.is_none() && st.daemon_pid.is_none(), "no daemon was published");
            assert!(st.daemon_starting, "the start window is still open");
        }
        // Once start_daemon clears the flag the same requests are no longer refused for it: RPC
        // and a second daemon start then fail only because no z0-wallet binaries exist in the
        // temp dir, and the failed start leaves the window closed again.
        {
            let mut st = w.st.lock().unwrap();
            st.daemon_starting = false;
        }
        let after_rpc = w.rpc(&crate::parse_json("{\"method\":\"get_balance\",\"params\":{}}").unwrap()).unwrap_err();
        assert!(!after_rpc.contains("staking daemon is starting"), "{after_rpc}");
        let after_start = w.cmd(&crate::parse_json("{\"cmd\":\"staking-daemon\",\"args\":{\"consent\":true}}").unwrap()).unwrap_err();
        assert!(!after_start.contains("staking daemon is starting"), "{after_start}");
        assert!(!w.st.lock().unwrap().daemon_starting, "a failed start_daemon closes the start window again");
        let _ = fs::remove_dir_all(&dir);
    }

    /// F065: create / create-watch / restore reserve the busy slot atomically and block every
    /// concurrent wallet operation until the job finishes, which also clears the busy slot.
    #[cfg(unix)]
    #[test]
    fn create_restore_jobs_reserve_busy_and_block_concurrent_ops() {
        let dir = std::env::temp_dir().join(format!("z0wallet-createbusy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        write_sh_stub(&dir, "#!/bin/sh\nsleep 2\n");
        let status = |w: &Arc<WalletMon>| crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        let has_busy = |j: &J, id: u64, name: &str| {
            j.get("busy_job").and_then(|v| v.f()) == Some(id as f64) && j.get("busy_name").and_then(|v| v.s()) == Some(name)
        };
        let busy_cleared = |w: &Arc<WalletMon>| {
            let j = status(w);
            j.get("busy_job").map_or(false, |v| matches!(v, J::Null)) && j.get("busy_name").map_or(false, |v| matches!(v, J::Null))
        };
        let create_req = || crate::parse_json("{\"cmd\":\"create\",\"args\":{\"passphrase\":\"password123\"}}").unwrap();
        let phrase = format!("{}art", "abandon ".repeat(23));
        let restore_req = || {
            crate::parse_json(&format!("{{\"cmd\":\"restore\",\"args\":{{\"passphrase\":\"password123\",\"phrase\":\"{}\"}}}}", phrase.trim())).unwrap()
        };

        // ---- create (full mode) ----
        let id = crate::parse_json(&w.cmd(&create_req()).unwrap()).unwrap().get("id").and_then(|v| v.f()).unwrap() as u64;
        {
            let st = w.st.lock().unwrap();
            assert_eq!(st.busy, Some(id));
            assert_eq!(st.busy_name, "create");
        }
        assert!(has_busy(&status(&w), id, "create"), "summary reports the reserved create job");
        assert!(w.unlock("password123").unwrap_err().contains("a wallet operation is running"));
        assert!(w.set_mode("voting-only").unwrap_err().contains("a wallet operation is running"));
        assert!(w.lock().unwrap_err().contains("a wallet operation is running"));
        assert!(w.cmd(&create_req()).unwrap_err().contains("lock the wallet before creating"));
        assert!(w.cmd(&restore_req()).unwrap_err().contains("lock the wallet before restoring"));
        assert_eq!(w.mode(), "full", "the refused mode switch changed nothing");
        assert!(wait_job_done(&w, id, 8000), "the create stub job finishes");
        assert!(busy_cleared(&w), "busy_job and busy_name are cleared after the job");
        assert!(!dir.join("data/wallet/z0-wallet.json").exists(), "the stub created no wallet file");

        // ---- create-watch (external mode) ----
        w.set_mode("external").unwrap();
        let watch_req = || crate::parse_json("{\"cmd\":\"create-watch\",\"args\":{\"passphrase\":\"password123\",\"view_key\":\"z0viewfixturekey\"}}").unwrap();
        let id2 = crate::parse_json(&w.cmd(&watch_req()).unwrap()).unwrap().get("id").and_then(|v| v.f()).unwrap() as u64;
        {
            let st = w.st.lock().unwrap();
            assert_eq!(st.busy, Some(id2));
            assert_eq!(st.busy_name, "create-watch");
        }
        assert!(has_busy(&status(&w), id2, "create-watch"), "summary reports the reserved create-watch job");
        assert!(w.unlock("password123").unwrap_err().contains("a wallet operation is running"));
        assert!(w.set_mode("full").unwrap_err().contains("a wallet operation is running"));
        assert!(w.lock().unwrap_err().contains("a wallet operation is running"));
        // The refused second create-watch must not have deleted the running job's view-key file
        // (WP4 F068: the view key lives in the 0700 run/secrets/ directory).
        let viewkey_files = || fs::read_dir(dir.join("run/secrets")).map(|rd| rd.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("viewkey-")).count()).unwrap_or(0);
        assert_eq!(viewkey_files(), 1, "the running job's temp view-key file is still there");
        assert!(w.cmd(&watch_req()).unwrap_err().contains("lock the wallet before creating"));
        assert_eq!(viewkey_files(), 1, "the refused request cleaned only its own temp file");
        assert_eq!(w.mode(), "external", "the refused mode switch changed nothing");
        assert!(wait_job_done(&w, id2, 8000), "the create-watch stub job finishes");
        assert!(busy_cleared(&w), "busy_job and busy_name are cleared after create-watch");
        let key_left = fs::read_dir(dir.join("run/secrets")).map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().starts_with("viewkey-"))).unwrap_or(false);
        assert!(!key_left, "the temp view-key file is removed after the job");

        // ---- restore (full mode) ----
        w.set_mode("full").unwrap();
        let id3 = crate::parse_json(&w.cmd(&restore_req()).unwrap()).unwrap().get("id").and_then(|v| v.f()).unwrap() as u64;
        {
            let st = w.st.lock().unwrap();
            assert_eq!(st.busy, Some(id3));
            assert_eq!(st.busy_name, "restore");
        }
        assert!(has_busy(&status(&w), id3, "restore"), "summary reports the reserved restore job");
        assert!(w.unlock("password123").unwrap_err().contains("a wallet operation is running"));
        assert!(w.set_mode("voting-only").unwrap_err().contains("a wallet operation is running"));
        assert!(w.lock().unwrap_err().contains("a wallet operation is running"));
        assert!(w.cmd(&create_req()).unwrap_err().contains("lock the wallet before creating"));
        assert!(w.cmd(&restore_req()).unwrap_err().contains("lock the wallet before restoring"));
        assert!(wait_job_done(&w, id3, 8000), "the restore stub job finishes");
        assert!(busy_cleared(&w), "busy_job and busy_name are cleared after restore");
        assert!(!dir.join("data/wallet/z0-wallet.json").exists(), "the stub created no wallet file");

        // ---- unlock during an unlocked-session job (wallet file present) ----
        fs::create_dir_all(dir.join("data/wallet")).unwrap();
        fs::write(dir.join("data/wallet/z0-wallet.json"), "{}").unwrap();
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
            st.last_activity = now();
        }
        let idb = crate::parse_json(&w.cmd(&crate::parse_json("{\"cmd\":\"bonds\",\"args\":{}}").unwrap()).unwrap()).unwrap().get("id").and_then(|v| v.f()).unwrap() as u64;
        assert!(w.unlock("password123").unwrap_err().contains("a wallet operation is running"));
        assert!(w.lock().unwrap_err().contains("a wallet operation is running"));
        assert!(wait_job_done(&w, idb, 8000), "the bonds stub job finishes");
        let _ = fs::remove_dir_all(&dir);
    }

    /// F073/F128: the daemon start window is busy (rpc/cmd/unlock refused), a manual stop or a
    /// lock cancels an in-flight start and terminates its child.
    #[cfg(unix)]
    #[test]
    fn daemon_start_window_is_busy_and_cancellable() {
        let dir = std::env::temp_dir().join(format!("z0wallet-daemonstart-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("data/wallet")).unwrap();
        fs::write(dir.join("data/wallet/z0-wallet.json"), "{}").unwrap();
        write_sh_stub(&dir, "#!/bin/sh\nsleep 2\necho \"journal opened\"\n");
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        let gen;
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
            st.last_activity = now();
            st.fresh_until = now() + 100;
            gen = st.generation;
        }
        let dargs = w.daemon_args();
        // Single writer: a live hot wallet process blocks the daemon start.
        {
            let mut st = w.st.lock().unwrap();
            st.rpc = Some(dummy_child());
        }
        let err = w.start_daemon(&dargs, b"password123", gen, false).unwrap_err();
        assert!(err.contains("hot wallet service is still running"), "{err}");
        {
            let mut st = w.st.lock().unwrap();
            assert!(!st.daemon_starting);
            assert!(!w.daemon_alive(&mut st));
            if let Some(c) = st.rpc.take() {
                kill_child(c);
            }
        }
        let wait_starting = || {
            for _ in 0..60 {
                let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
                if j.get("daemon_starting").and_then(|v| v.b()) == Some(true) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            false
        };

        // ---- start, then manual stop while the daemon is still starting ----
        let wa = Arc::clone(&w);
        let starter = std::thread::spawn(move || wa.daemon_action(&crate::parse_json("{\"action\":\"start\",\"consent\":true}").unwrap()));
        assert!(wait_starting(), "summary_json reports daemon_starting while the start is in flight");
        let e_rpc = w.rpc(&crate::parse_json("{\"method\":\"get_balance\",\"params\":{}}").unwrap()).unwrap_err();
        assert!(e_rpc.contains("staking daemon is starting"), "{e_rpc}");
        let e_cmd = w.cmd(&crate::parse_json("{\"cmd\":\"bonds\",\"args\":{}}").unwrap()).unwrap_err();
        assert!(e_cmd.contains("staking daemon is starting"), "{e_cmd}");
        let e_unlock = w.unlock("password123").unwrap_err();
        assert!(e_unlock.contains("staking daemon is starting"), "{e_unlock}");
        let stop_at = Instant::now();
        let r = w.daemon_action(&crate::parse_json("{\"action\":\"stop\"}").unwrap()).unwrap();
        assert!(r.contains("\"daemon_running\":false"), "{r}");
        let res = starter.join().unwrap();
        let elapsed = stop_at.elapsed();
        let msg = res.unwrap_err();
        assert!(msg.contains("cancelled") || msg.contains("locked"), "{msg}");
        assert!(elapsed < Duration::from_millis(1500), "the cancelled start terminates its child promptly ({elapsed:?})");
        {
            let mut st = w.st.lock().unwrap();
            assert!(!st.daemon_starting);
            assert!(!w.daemon_alive(&mut st), "no daemon is published after the cancel");
            assert!(st.daemon.is_none() && st.daemon_pid.is_none());
        }
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("daemon_starting").and_then(|v| v.b()), Some(false));
        assert_eq!(j.get("daemon_running").and_then(|v| v.b()), Some(false));

        // ---- start, then lock() while starting: the generation bump cancels the start ----
        let wa2 = Arc::clone(&w);
        let starter2 = std::thread::spawn(move || wa2.cmd(&crate::parse_json("{\"cmd\":\"staking-daemon\",\"args\":{\"consent\":true}}").unwrap()));
        assert!(wait_starting(), "the second start is in flight");
        let lock_at = Instant::now();
        let rl = w.lock().unwrap();
        assert!(rl.contains("\"unlocked\":false"), "{rl}");
        let res2 = starter2.join().unwrap();
        let elapsed2 = lock_at.elapsed();
        let msg2 = res2.unwrap_err();
        assert!(msg2.contains("cancelled") || msg2.contains("locked"), "{msg2}");
        assert!(elapsed2 < Duration::from_millis(1500), "lock cancels the start promptly ({elapsed2:?})");
        {
            let mut st = w.st.lock().unwrap();
            assert!(!st.daemon_starting);
            assert!(st.pass.is_none(), "the lock wiped the passphrase");
            assert!(!w.daemon_alive(&mut st));
            assert!(st.daemon.is_none() && st.daemon_pid.is_none());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// F130 (dashboard side): stop_rpc waits for the refresh answer (8 s read timeout) before
    /// terminating the child, with no fixed 400 ms sleep; a silent server is bounded by the
    /// timeout and the child is still terminated. Runs on every host: `dummy_child()` is a
    /// long-running `sleep 30` on Unix and `ping -n 30` on Windows, and `terminate()` kills and
    /// reaps the child on both (`pid_alive` reads /proc on Unix; on Windows it is the documented
    /// false stub and the `st.rpc` taken / `try_wait` reaped assertions carry the check).
    #[test]
    fn stop_rpc_waits_for_refresh_answer_before_sigterm() {
        let dir = std::env::temp_dir().join(format!("z0wallet-stoprpc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        let _guard = RPC_TEST_PORT.lock().unwrap_or_else(|e| e.into_inner());

        // 1) The server answers the refresh after 60 ms. The pre-change code (a fixed 400 ms
        // sleep after a 2 s-timeout request) cannot finish under 460 ms; stop_rpc waits for the
        // answer (60 ms) and then terminates the child (at most one 100 ms poll iteration).
        let listener = std::net::TcpListener::bind(RPC_ADDR).expect("bind wallet RPC stub");
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            std::thread::sleep(Duration::from_millis(60));
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
            let _ = s.flush();
        });
        let child = dummy_child();
        let pid = child.id();
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
            st.rpc = Some(child);
        }
        let t0 = Instant::now();
        {
            let mut st = w.st.lock().unwrap();
            w.stop_rpc(&mut st);
            assert!(st.rpc.is_none(), "the child was taken and terminated");
        }
        let elapsed = t0.elapsed();
        server.join().unwrap();
        assert!(elapsed >= Duration::from_millis(55), "stop_rpc waits for the refresh answer ({elapsed:?})");
        assert!(elapsed < Duration::from_millis(400), "no fixed 400 ms sleep after the answer ({elapsed:?})");
        assert!(!pid_alive(pid), "the child is terminated and reaped");
        // terminate() reaps the child (try_wait reports the exit status).
        let mut c2 = dummy_child();
        terminate(&mut c2);
        assert!(matches!(c2.try_wait(), Ok(Some(_))), "terminate waits for the child to exit");

        // 2) A server that never answers: the 8 s read timeout bounds the wait.
        let listener = std::net::TcpListener::bind(RPC_ADDR).expect("bind silent wallet RPC stub");
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            // Hold the connection open without answering until the client closes it.
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(15) {
                match s.read(&mut buf) {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {}
                    Err(_) => break,
                }
            }
        });
        let child = dummy_child();
        let pid = child.id();
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
            st.rpc = Some(child);
        }
        let t0 = Instant::now();
        {
            let mut st = w.st.lock().unwrap();
            w.stop_rpc(&mut st);
            assert!(st.rpc.is_none(), "the child was taken and terminated after the timeout");
        }
        let elapsed = t0.elapsed();
        server.join().unwrap();
        assert!(elapsed >= Duration::from_millis(7900), "the refresh request times out after 8 s ({elapsed:?})");
        assert!(elapsed < Duration::from_millis(11_000), "stop_rpc is bounded by the read timeout + terminate ({elapsed:?})");
        assert!(!pid_alive(pid), "the child is terminated after the timeout");
        let _ = fs::remove_dir_all(&dir);
    }

    /// Automatic staking prepare/commit: the read-only preview fingerprint window stops the hot
    /// wallet RPC and closing the last hold restarts it, so the approval route right after the
    /// window evaluates live wallet facts again. Without the restart, a wallet without a
    /// live-balances watch snapshot read `rpc_running=false` after the window and refused every
    /// preparation as stale (prepare returned approval_required=false / can_commit=false). The
    /// restart never runs beside a busy wallet job, and a successful commit can keep the RPC down
    /// for the real stake job that starts next.
    #[cfg(unix)]
    #[test]
    fn preview_hold_restores_the_hot_rpc_that_it_stopped() {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::atomic::AtomicBool;
        let dir = std::env::temp_dir().join(format!("z0wallet-previewhold-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("data/wallet")).unwrap();
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::write(dir.join("data/wallet/z0-wallet.json"), b"{}").unwrap();
        // A stand-in z0-wallet-rpc that only has to exist and stay alive: this test process
        // answers the refresh POST and accepts the readiness probe on RPC_ADDR (closing each
        // connection after its answer so the refresh does not wait for the read timeout).
        let bin = dir.join("bin/z0-wallet-rpc");
        fs::write(&bin, "#!/bin/sh\nexec sleep 30\n").unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        let _guard = RPC_TEST_PORT.lock().unwrap_or_else(|e| e.into_inner());
        let listener = std::net::TcpListener::bind(RPC_ADDR).expect("bind wallet RPC stub");
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = Arc::clone(&stop);
        let server = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(30);
            while !stop2.load(Ordering::Relaxed) && Instant::now() < deadline {
                match listener.accept() {
                    Ok((mut s, _)) => {
                        let _ = s.set_read_timeout(Some(Duration::from_millis(80)));
                        let mut buf = [0u8; 512];
                        if let Ok(n) = s.read(&mut buf) {
                            if n > 0 {
                                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
                                let _ = s.flush();
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(5)),
                    Err(_) => break,
                }
            }
        });
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
        }
        // 1) A hold that never stopped an RPC starts nothing when it ends, even with the
        //    passphrase present (so the `preview_rpc_was_running` gate is what prevents it).
        w.preview_fingerprint_begin();
        w.stop_rpc_for_preview();
        w.preview_fingerprint_end();
        assert!(w.st.lock().unwrap().rpc.is_none(), "no RPC is started for a hold that stopped none");
        // 2) Nested holds: the RPC comes back only when the LAST hold closes.
        {
            let mut st = w.st.lock().unwrap();
            st.rpc = Some(dummy_child());
        }
        w.preview_fingerprint_begin();
        w.preview_fingerprint_begin();
        w.stop_rpc_for_preview();
        {
            let st = w.st.lock().unwrap();
            assert!(st.rpc.is_none(), "the hot RPC is stopped inside the fingerprint window");
            assert!(st.preview_rpc_was_running, "the hold remembers that it stopped a running RPC");
            assert!(st.busy.is_none());
        }
        w.preview_fingerprint_end();
        assert!(w.st.lock().unwrap().rpc.is_none(), "still held: the RPC is not restarted yet");
        w.preview_fingerprint_end();
        {
            let mut st = w.st.lock().unwrap();
            assert!(!st.preview_rpc_was_running, "the restore flag is cleared once the hold ends");
            assert!(w.rpc_alive(&mut st), "the hot RPC is restarted when the last preview hold ends");
            if let Some(c) = st.rpc.take() {
                kill_child(c);
            }
        }
        // 3) A busy wallet CLI job keeps the RPC down when the hold closes (single writer); the
        //    RPC restarts on demand once the busy slot is free.
        {
            let mut st = w.st.lock().unwrap();
            st.rpc = Some(dummy_child());
            st.busy = Some(4242);
            st.busy_name = "stake".into();
        }
        w.preview_fingerprint_begin();
        w.stop_rpc_for_preview();
        w.preview_fingerprint_end();
        {
            let mut st = w.st.lock().unwrap();
            assert!(st.rpc.is_none(), "the RPC is not restarted beside a running wallet job");
            assert!(!st.preview_rpc_was_running);
            st.busy = None;
            w.ensure_rpc(&mut st).expect("the RPC restarts on demand once the job is done");
            assert!(w.rpc_alive(&mut st), "the RPC is running again after the busy slot clears");
            if let Some(c) = st.rpc.take() {
                kill_child(c);
            }
        }
        // 4) Keep-down for a committed plan: a successful commit clears the restore flag so the
        //    real stake job starts with the hot RPC still down; facts inside the hold count the
        //    flushed RPC as running for the freshness check.
        {
            let mut st = w.st.lock().unwrap();
            st.rpc = Some(dummy_child());
        }
        w.preview_fingerprint_begin();
        w.stop_rpc_for_preview();
        assert!(w.preview_hold_rpc_flushed(), "the hold reports the flushed RPC inside the window");
        w.keep_rpc_down_after_preview();
        assert!(!w.preview_hold_rpc_flushed(), "the keep-down clears the flushed-RPC flag");
        w.preview_fingerprint_end();
        {
            let mut st = w.st.lock().unwrap();
            assert!(st.rpc.is_none(), "the RPC stays down when the hold closes after a committed plan");
            st.busy = None;
            let _ = st.pass.take();
        }
        // 5) Inside a hold, a real wallet command (with a temporary secret file) and a staking
        //    daemon start through cmd()/daemon_action() are refused before any job, daemon start
        //    window or temp file is left behind (security-review fix).
        fs::write(dir.join("run/wallet.mode"), "full").unwrap();
        rearm_unlocked(&w, true);
        {
            let mut st = w.st.lock().unwrap();
            st.rpc = None;
            st.busy = None;
            st.preview_rpc_was_running = false;
        }
        w.preview_fingerprint_begin();
        {
            let mut st = w.st.lock().unwrap();
            let e = w.start_rpc(&mut st, b"password123").unwrap_err();
            assert!(e.contains("a stake preview is in progress"), "{e}");
        }
        let e = w.cmd(&crate::parse_json(r#"{"cmd":"voter-import","args":{"answer":"x"}}"#).unwrap()).unwrap_err();
        assert!(e.contains("a stake preview is in progress"), "{e}");
        assert_eq!(jobs_len(&w), 0, "no job was created during the preview hold");
        let leftover = fs::read_dir(dir.join("run/secrets")).map(|it| it.count()).unwrap_or(0);
        assert_eq!(leftover, 0, "the refused command removed its temporary secret file");
        let e = w.cmd(&crate::parse_json(r#"{"cmd":"staking-daemon","args":{"consent":true}}"#).unwrap()).unwrap_err();
        assert!(e.contains("a stake preview is in progress"), "{e}");
        let e = w.daemon_action(&crate::parse_json(r#"{"action":"start","consent":true}"#).unwrap()).unwrap_err();
        assert!(e.contains("a stake preview is in progress"), "{e}");
        assert!(!w.st.lock().unwrap().daemon_starting, "daemon start was refused before marking the start window");
        w.preview_fingerprint_end();
        // 6) A hold closing beside a busy dry-run job remembers a deferred restart; the dry-job
        //    finalizer restarts the RPC once the hold is gone (security-review fix).
        {
            let mut st = w.st.lock().unwrap();
            st.rpc = Some(dummy_child());
            st.busy = Some(777);
            st.busy_name = "stake".into();
            st.preview_restart_pending = false;
        }
        w.preview_fingerprint_begin();
        w.stop_rpc_for_preview();
        w.preview_fingerprint_end();
        {
            let mut st = w.st.lock().unwrap();
            assert!(st.rpc.is_none(), "no RPC start beside the busy dry-run job");
            assert!(st.preview_restart_pending, "the deferred restart is remembered");
            assert!(WalletMon::preview_deferred_restart(&st, true), "the dry-job finalizer sees the pending restart");
            assert!(!WalletMon::preview_deferred_restart(&st, false), "a real job uses its own restart path");
            st.busy = None;
            assert!(WalletMon::preview_deferred_restart(&st, true));
            w.ensure_rpc(&mut st).expect("deferred restart starts the RPC");
            assert!(!st.preview_restart_pending, "the pending flag is cleared after the restart");
            assert!(w.rpc_alive(&mut st));
            if let Some(c) = st.rpc.take() {
                kill_child(c);
            }
        }
        stop.store(true, Ordering::Relaxed);
        let _ = std::net::TcpStream::connect(RPC_ADDR);
        server.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    // ---------------------------------------------------------------------------------------
    // WP1 (consolidation preview/fresh-auth, side-effect-free previews, stake queue resume)
    // ---------------------------------------------------------------------------------------

    /// An unlocked full-mode wallet fixture for CLI bridge tests: `run/` and a wallet file
    /// exist, the session holds a passphrase and the idle timer is current (so `tick_locked`
    /// does not auto-lock before `cmd` inspects the fresh window, which starts closed).
    fn unlocked_wallet_fixture(tag: &str) -> (Arc<WalletMon>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("z0wallet-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("data/wallet")).unwrap();
        fs::write(dir.join("data/wallet/z0-wallet.json"), "{}").unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
            st.fresh_until = 0;
            st.last_activity = now();
        }
        (w, dir)
    }

    /// Re-arm the unlocked session for another `cmd()` call: the finalize of a finished job
    /// clears the passphrase when wallet-rpc cannot start in the test root. `fresh` reopens
    /// (or closes) the fresh-auth window.
    fn rearm_unlocked(w: &Arc<WalletMon>, fresh: bool) {
        let mut st = w.st.lock().unwrap();
        st.pass = Some(SecretBytes::new(b"password123".to_vec()));
        st.last_activity = now();
        st.fresh_until = if fresh { now() + FRESH_SECS } else { 0 };
    }

    /// Waits until CLI job `id` reports `running: false` (bounded).
    fn wait_job(w: &Arc<WalletMon>, id: u64) -> bool {
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(10) {
            if let Ok(s) = w.job(id) {
                if crate::parse_json(&s).ok().and_then(|j| j.get("running").and_then(|v| v.b())).is_some_and(|r| !r) {
                    return true;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    fn cmd_job_id(resp: &str) -> u64 {
        crate::parse_json(resp).unwrap().get("id").and_then(|v| v.f()).unwrap() as u64
    }

    fn jobs_len(w: &Arc<WalletMon>) -> usize {
        match crate::parse_json(&w.jobs_list()).unwrap().get("jobs") {
            Some(J::Arr(a)) => a.len(),
            _ => 0,
        }
    }

    fn job_field(w: &Arc<WalletMon>, id: u64, key: &str) -> J {
        crate::parse_json(&w.job(id).unwrap()).unwrap().get(key).cloned().unwrap_or(J::Null)
    }

    /// The dry-run decision comes only from the argv handed to the CLI, and every value-moving
    /// CLI command (including `consolidate`) needs fresh auth unless it is a real preview.
    #[test]
    fn dry_run_flag_helper_and_fresh_table() {
        for cmd in ["send", "stake", "unstake", "consolidate"] {
            let mut args: Vec<String> = vec!["--wallet".into(), "w.json".into(), cmd.into()];
            assert_eq!(apply_dry_run_flag(cmd, &mut args, true), Ok(true));
            assert_eq!(args.iter().filter(|a| *a == "--dry-run").count(), 1, "{cmd}: exactly one --dry-run");
            assert_eq!(args.last().map(String::as_str), Some("--dry-run"), "{cmd}: appended at the end");
            // Asking again never duplicates the flag.
            assert_eq!(apply_dry_run_flag(cmd, &mut args, true), Ok(true));
            assert_eq!(args.iter().filter(|a| *a == "--dry-run").count(), 1, "{cmd}");
        }
        for cmd in ["withdraw", "claim-rewards", "recover-bonds", "voter-pair", "backup", "show-phrase", "staking-daemon"] {
            let mut args: Vec<String> = vec![cmd.into()];
            let e = apply_dry_run_flag(cmd, &mut args, true).unwrap_err();
            assert!(e.contains("no dry-run preview") && e.contains("remove dry_run to run it for real"), "{e}");
            assert_eq!(args, vec![cmd.to_string()], "a refused preview leaves the args unchanged");
        }
        // Not requested: false (unless the argv already carries the flag) and args untouched.
        let mut args: Vec<String> = vec!["--wallet".into(), "w.json".into(), "withdraw".into()];
        let before = args.clone();
        assert_eq!(apply_dry_run_flag("withdraw", &mut args, false), Ok(false));
        assert_eq!(apply_dry_run_flag("send", &mut args, false), Ok(false));
        assert_eq!(args, before);
        let mut args: Vec<String> = vec!["send".into(), "--dry-run".into()];
        assert_eq!(apply_dry_run_flag("send", &mut args, true), Ok(true));
        assert_eq!(args, vec!["send".to_string(), "--dry-run".to_string()]);
        assert_eq!(apply_dry_run_flag("send", &mut args, false), Ok(true), "derived from the argv only");
        // Fresh-auth table: consolidate joins the value-moving CLI commands.
        for cmd in ["send", "stake", "unstake", "consolidate"] {
            assert!(cmd_needs_fresh(cmd, false), "{cmd} moves value");
            assert!(!cmd_needs_fresh(cmd, true), "{cmd} preview is read-only");
        }
        for cmd in [
            "withdraw", "claim-rewards", "backup", "show-phrase", "export-view-key", "voter-pair-local", "voter-pair", "voter-unpair", "voter-setup", "voter-request", "voter-import", "voter-code", "staking-daemon",
        ] {
            assert!(cmd_needs_fresh(cmd, false) && cmd_needs_fresh(cmd, true), "{cmd} always needs fresh auth");
        }
        for cmd in ["recover-bonds", "bonds", "rewards", "balance", "notes", "addresses", "transfers", "pending", "sync", "receive", "new-address"] {
            assert!(!cmd_needs_fresh(cmd, false) && !cmd_needs_fresh(cmd, true), "{cmd} never needs fresh auth");
        }
    }

    /// F019+F037: CLI `consolidate` needs fresh authentication like the RPC method; its dry-run
    /// preview starts without it and no job exists after a refusal.
    #[test]
    fn cli_consolidate_requires_fresh_auth_and_previews_need_none() {
        let (w, dir) = unlocked_wallet_fixture("consol-fresh");
        // Fresh window closed: refused with the reauth error, no job created.
        let e = w.cmd(&crate::parse_json(r#"{"cmd":"consolidate","args":{}}"#).unwrap()).unwrap_err();
        assert!(e.contains(REAUTH_MSG), "{e}");
        assert_eq!(jobs_len(&w), 0, "a refused consolidate created no job");
        // Fresh window open: the real job starts, not a dry run.
        rearm_unlocked(&w, true);
        let id = cmd_job_id(&w.cmd(&crate::parse_json(r#"{"cmd":"consolidate","args":{}}"#).unwrap()).unwrap());
        assert_eq!(job_field(&w, id, "dry"), J::Bool(false));
        assert!(wait_job(&w, id));
        // Fresh window closed again, preview requested: the dry-run job starts without fresh auth.
        rearm_unlocked(&w, false);
        let id = cmd_job_id(&w.cmd(&crate::parse_json(r#"{"cmd":"consolidate","args":{"dry_run":true}}"#).unwrap()).unwrap());
        assert_eq!(job_field(&w, id, "dry"), J::Bool(true));
        assert!(wait_job(&w, id));
        assert_eq!(jobs_len(&w), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    /// F069: a preview requested for a command without a CLI dry-run mode is refused instead of
    /// running for real marked as a preview; no job is created.
    #[test]
    fn dry_run_without_preview_mode_is_refused() {
        let (w, dir) = unlocked_wallet_fixture("no-preview");
        rearm_unlocked(&w, true);
        for (req, name) in [
            (r#"{"cmd":"withdraw","args":{"dry_run":true}}"#, "withdraw"),
            (r#"{"cmd":"claim-rewards","args":{"dry_run":true}}"#, "claim-rewards"),
            (r#"{"cmd":"recover-bonds","args":{"dry_run":true}}"#, "recover-bonds"),
            (r#"{"cmd":"voter-pair","args":{"code":"x","dry_run":true}}"#, "voter-pair"),
        ] {
            let e = w.cmd(&crate::parse_json(req).unwrap()).unwrap_err();
            assert!(e.contains(name) && e.contains("has no dry-run preview; remove dry_run to run it for real"), "{name}: {e}");
            assert_eq!(jobs_len(&w), 0, "{name}: no job was created");
        }
        // The same commands without dry_run are still accepted (fresh window is open).
        rearm_unlocked(&w, true);
        let id = cmd_job_id(&w.cmd(&crate::parse_json(r#"{"cmd":"withdraw","args":{}}"#).unwrap()).unwrap());
        assert_eq!(job_field(&w, id, "dry"), J::Bool(false));
        assert!(wait_job(&w, id));
        let _ = fs::remove_dir_all(&dir);
    }

    fn run_dir_files(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir.join("run")).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        v.retain(|f| f != "wallet.mode");
        v.sort();
        v
    }

    /// Review finding (dry-run bridge): the refusal covers EVERY command, including the ones
    /// handled before the unlocked-session checks (`create`, `create-watch`, `restore`,
    /// `voter-code`), the staking daemon start and read-only commands — and it runs before any
    /// arm, so no job, no daemon, no wallet directory and no temporary/export file is touched.
    #[test]
    fn dry_run_on_any_command_without_a_preview_is_refused_before_side_effects() {
        // A fresh root without a wallet file: create/create-watch/restore would otherwise create
        // data/wallet, write the view-key/restore temp files and start a job.
        let dir = std::env::temp_dir().join(format!("z0wallet-nopreview-top-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        for (req, name) in [
            (r#"{"cmd":"create","args":{"passphrase":"password123","dry_run":true}}"#, "create"),
            (r#"{"cmd":"create-watch","args":{"view_key":"z0view1x","dry_run":true}}"#, "create-watch"),
            (r#"{"cmd":"restore","args":{"passphrase":"password123","phrase":"a b c","dry_run":true}}"#, "restore"),
            (r#"{"cmd":"restore","args":{"passphrase":"password123","backup":"{}","recovery_key":"k","dry_run":true}}"#, "restore"),
            (r#"{"cmd":"voter-code","args":{"dry_run":true}}"#, "voter-code"),
        ] {
            let e = w.cmd(&crate::parse_json(req).unwrap()).unwrap_err();
            assert_eq!(e, format!("{name} has no dry-run preview; remove dry_run to run it for real"), "{name}");
            assert_eq!(jobs_len(&w), 0, "{name}: no job was created");
        }
        assert!(!dir.join("data/wallet").exists(), "a refused preview must not create the wallet directory");
        assert!(run_dir_files(&dir).is_empty(), "no temporary file may be written for a refused preview: {:?}", run_dir_files(&dir));
        let _ = fs::remove_dir_all(&dir);

        // The unlocked-session commands. The arms would start the daemon (and lock the spending
        // session), write voter pairing/answer files, or delete the previous backup/view-key
        // export before failing: none of that may happen.
        let (w, dir) = unlocked_wallet_fixture("nopreview-top");
        rearm_unlocked(&w, true);
        fs::create_dir_all(w.wallet_export_dir()).unwrap();
        fs::write(w.wallet_export_dir().join("wallet-backup.json"), "old-backup").unwrap();
        fs::write(w.wallet_export_dir().join("view-key.txt"), "old-view-key").unwrap();
        fs::create_dir_all(dir.join("data/voter")).unwrap();
        fs::write(dir.join("data/voter/voter.key"), "voter-key").unwrap();
        for (req, name) in [
            (r#"{"cmd":"staking-daemon","args":{"consent":true,"dry_run":true}}"#, "staking-daemon"),
            (r#"{"cmd":"voter-pair-local","args":{"dry_run":true}}"#, "voter-pair-local"),
            (r#"{"cmd":"voter-request","args":{"dry_run":true}}"#, "voter-request"),
            (r#"{"cmd":"voter-import","args":{"answer":"x","dry_run":true}}"#, "voter-import"),
            (r#"{"cmd":"voter-setup","args":{"dry_run":true}}"#, "voter-setup"),
            (r#"{"cmd":"backup","args":{"dry_run":true}}"#, "backup"),
            (r#"{"cmd":"export-view-key","args":{"dry_run":true}}"#, "export-view-key"),
            (r#"{"cmd":"bonds","args":{"dry_run":true}}"#, "bonds"),
        ] {
            let e = w.cmd(&crate::parse_json(req).unwrap()).unwrap_err();
            assert_eq!(e, format!("{name} has no dry-run preview; remove dry_run to run it for real"), "{name}");
            assert_eq!(jobs_len(&w), 0, "{name}: no job was created");
        }
        {
            let mut st = w.st.lock().unwrap();
            assert!(st.pass.is_some(), "the refused staking-daemon preview must not lock the spending session");
            assert!(st.daemon_pid.is_none() && st.daemon_started == 0 && !st.daemon_starting, "no daemon may be started for a refused preview");
            assert!(st.busy.is_none(), "no busy reservation may be left behind");
        }
        assert_eq!(fs::read_to_string(w.wallet_export_dir().join("wallet-backup.json")).unwrap(), "old-backup", "backup must not delete the previous export");
        assert_eq!(fs::read_to_string(w.wallet_export_dir().join("view-key.txt")).unwrap(), "old-view-key", "export-view-key must not delete the previous export");
        assert!(run_dir_files(&dir).is_empty(), "no temporary file may be written for a refused preview: {:?}", run_dir_files(&dir));
        let _ = fs::remove_dir_all(&dir);
    }

    /// Review finding (dry-run bridge): the top-of-command refusal only targets commands without
    /// a CLI preview mode; `send`, `stake`, `unstake` and `consolidate` with `dry_run: true` get
    /// past it and reach the normal session checks (here: the locked-wallet error).
    #[test]
    fn dry_run_preview_commands_reach_the_session_check() {
        let dir = std::env::temp_dir().join(format!("z0wallet-nopreview-locked-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("data/wallet")).unwrap();
        fs::write(dir.join("data/wallet/z0-wallet.json"), "{}").unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        for (req, name) in [
            (r#"{"cmd":"send","args":{"to":"self","amount":"1","dry_run":true}}"#, "send"),
            (r#"{"cmd":"stake","args":{"amount":"100","dry_run":true}}"#, "stake"),
            (r#"{"cmd":"stake","args":{"resume":true,"dry_run":true}}"#, "stake resume"),
            (r#"{"cmd":"unstake","args":{"bond":"0","dry_run":true}}"#, "unstake"),
            (r#"{"cmd":"consolidate","args":{"dry_run":true}}"#, "consolidate"),
        ] {
            let e = w.cmd(&crate::parse_json(req).unwrap()).unwrap_err();
            assert_eq!(e, "wallet is locked: unlock it first", "{name}: {e}");
            assert_eq!(jobs_len(&w), 0, "{name}: no job was created while locked");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// Review finding (legacy drifted stake queue): `reconcile_existing` / `resume_existing` are
    /// refused unless `resume` is true and are mutually exclusive, mirroring the CLI's clap
    /// constraints, so the dashboard never spawns an invalid command line.
    #[test]
    fn stake_queue_resolution_flags_are_validated() {
        let (w, dir) = unlocked_wallet_fixture("stake-flags");
        rearm_unlocked(&w, true);
        for (req, what) in [
            (r#"{"cmd":"stake","args":{"reconcile_existing":true,"dry_run":true}}"#, "require resume"),
            (r#"{"cmd":"stake","args":{"resume_existing":true,"dry_run":true}}"#, "require resume"),
            (r#"{"cmd":"stake","args":{"amount":"100","resume_existing":true,"dry_run":true}}"#, "require resume"),
            (r#"{"cmd":"stake","args":{"resume":true,"reconcile_existing":true,"resume_existing":true,"dry_run":true}}"#, "cannot be used together"),
            (r#"{"cmd":"stake","args":{"denomination":"100","resume":true,"reconcile_existing":true,"dry_run":true}}"#, "resume applies to an amount stake"),
        ] {
            let e = w.cmd(&crate::parse_json(req).unwrap()).unwrap_err();
            assert!(e.contains(what), "{req}: {e}");
            assert_eq!(jobs_len(&w), 0, "{req}: no job was created");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// Phase 3 (native patch 11): the stake argv builder forwards fee, send_fee, max_fee_atoms,
    /// plan_json and result_json with strict validation and server-fixed paths under run/.
    #[test]
    fn stake_extra_args_forwards_fee_cap_and_fixed_paths() {
        let dir = std::env::temp_dir().join(format!("z0wallet-stake-args-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let args = |s: &str| crate::parse_json(s).unwrap();
        // Nothing given -> no extra argv.
        assert_eq!(stake_extra_args(&dir, &args(r#"{"amount":"100"}"#)).unwrap(), Vec::<String>::new());
        assert_eq!(stake_extra_args(&dir, &args(r#"{"amount":"100","fee":null,"plan_json":null}"#)).unwrap(), Vec::<String>::new());
        // Full forwarding: plan_json/result_json become <root>/run/<fixed name>, never client paths.
        let e = stake_extra_args(
            &dir,
            &args(r#"{"amount":"100","max_bonds":"1","fee":"0","send_fee":"zero","max_fee_atoms":"400000","plan_json":"autostake.plan.json","result_json":"autostake.result.json"}"#),
        )
        .unwrap();
        let plan = dir.join("run").join("autostake.plan.json").to_string_lossy().to_string();
        let result = dir.join("run").join("autostake.result.json").to_string_lossy().to_string();
        assert_eq!(
            e,
            vec!["--fee", "0", "--send-fee", "zero", "--max-fee-atoms", "400000", "--plan-json", plan.as_str(), "--result-json", result.as_str()]
        );
        // Commit re-plan plan name and numeric max_fee_atoms (whole JSON number) are accepted.
        let e = stake_extra_args(&dir, &args(r#"{"fee":"low","send_fee":"0.00001","max_fee_atoms":1000000000,"plan_json":"autostake.commit.plan.json"}"#)).unwrap();
        assert!(e.contains(&"--fee".to_string()) && e.contains(&"low".to_string()), "{e:?}");
        assert!(e.contains(&"--max-fee-atoms".to_string()) && e.contains(&"1000000000".to_string()), "{e:?}");
        assert!(e.iter().any(|x| x.ends_with("autostake.commit.plan.json")), "{e:?}");
        let e = stake_extra_args(&dir, &args(r#"{"max_fee_atoms":400000}"#)).unwrap();
        assert_eq!(e, vec!["--max-fee-atoms", "400000"]);
        // Fee grammar: tier names and exact Z0 decimals up to 8 places; nothing else.
        for good in ["zero", "LOW", "normal", "high", "0", "0.004", "10", "0.12345678"] {
            assert!(stake_extra_args(&dir, &args(&format!(r#"{{"fee":"{good}","send_fee":"{good}"}}"#))).is_ok(), "{good}");
        }
        for bad in ["", "abc", "1.2.3", "1e5", "0.123456789", ".", "-1", "0.004 Z0", "zero ", "zero extra", "0x10"] {
            let err = if bad == "zero " { String::new() } else { stake_extra_args(&dir, &args(&format!(r#"{{"fee":"{bad}"}}"#))).unwrap_err() };
            if err.is_empty() {
                continue;
            }
            assert!(err.contains("bad fee"), "{bad:?}: {err}");
            assert!(stake_extra_args(&dir, &args(&format!(r#"{{"send_fee":"{bad}"}}"#))).unwrap_err().contains("bad send_fee"), "{bad:?}");
        }
        for bad in [r#""-1""#, r#""1.5""#, r#""abc""#, r#"true"#, r#""1000000001""#, "1000000001", "-5", "1.5"] {
            let err = stake_extra_args(&dir, &args(&format!(r#"{{"max_fee_atoms":{bad}}}"#))).unwrap_err();
            assert!(err.contains("max_fee_atoms"), "{bad}: {err}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// Phase 3: client-supplied paths / plan or result file names are refused by the stake argv
    /// builder (and therefore by wallet.cmd) before any job is created.
    #[test]
    fn stake_extra_args_refuses_client_paths_and_names() {
        let (w, dir) = unlocked_wallet_fixture("stake-paths");
        for bad in [
            r#""run/autostake.plan.json""#,
            r#""../autostake.plan.json""#,
            r#""..\\autostake.plan.json""#,
            r#""/etc/autostake.plan.json""#,
            r#""C:\\Temp\\autostake.plan.json""#,
            r#""autostake.plan.json/..""#,
            r#""autostake.result.json""#,
            r#""other.json""#,
            r#""""#,
            "123",
            "true",
            "[]",
        ] {
            let a = crate::parse_json(&format!(r#"{{"amount":"100","plan_json":{bad}}}"#)).unwrap();
            let e = stake_extra_args(&dir, &a).unwrap_err();
            assert!(e.contains("bad plan_json"), "{bad}: {e}");
        }
        for bad in [r#""run/autostake.result.json""#, r#""../autostake.result.json""#, r#""autostake.plan.json""#, r#""other.json""#, "7"] {
            let a = crate::parse_json(&format!(r#"{{"amount":"100","result_json":{bad}}}"#)).unwrap();
            let e = stake_extra_args(&dir, &a).unwrap_err();
            assert!(e.contains("bad result_json"), "{bad}: {e}");
        }
        // Through wallet.cmd with an open fresh window: refused before any job is created and no
        // temp file is written.
        rearm_unlocked(&w, true);
        for (req, needle) in [
            (r#"{"cmd":"stake","args":{"amount":"100","plan_json":"../autostake.plan.json","dry_run":true}}"#, "bad plan_json"),
            (r#"{"cmd":"stake","args":{"amount":"100","result_json":"/tmp/autostake.result.json","dry_run":true}}"#, "bad result_json"),
            (r#"{"cmd":"stake","args":{"amount":"100","max_fee_atoms":"1000000001","dry_run":true}}"#, "bad max_fee_atoms"),
            (r#"{"cmd":"stake","args":{"amount":"100","fee":"abc","dry_run":true}}"#, "bad fee"),
            (r#"{"cmd":"stake","args":{"amount":"100","send_fee":"1e9","dry_run":true}}"#, "bad send_fee"),
            (r#"{"cmd":"stake","args":{"amount":"100","plan_json":"autostake.other.json","dry_run":true}}"#, "bad plan_json"),
        ] {
            let e = w.cmd(&crate::parse_json(req).unwrap()).unwrap_err();
            assert!(e.contains(needle), "{req}: {e}");
            assert_eq!(jobs_len(&w), 0, "{req}: no job was created");
        }
        assert!(run_dir_files(&dir).is_empty(), "no temp/plan file written: {:?}", run_dir_files(&dir));
        // The server-fixed allowlisted names are accepted by wallet.cmd's argv builder.
        for (req, name) in [
            (r#"{"cmd":"stake","args":{"amount":"100","fee":"0","send_fee":"0","max_fee_atoms":"400000","plan_json":"autostake.plan.json","result_json":"autostake.result.json","dry_run":true}}"#, "autostake.plan.json"),
            (r#"{"cmd":"stake","args":{"amount":"100","fee":"0","send_fee":"0","max_fee_atoms":"400000","plan_json":"autostake.commit.plan.json","dry_run":true}}"#, "autostake.commit.plan.json"),
        ] {
            assert!(stake_extra_args(&dir, crate::parse_json(req).unwrap().get("args").unwrap()).unwrap().iter().any(|x| x.ends_with(name)));
        }
        // The wallet network is read from the public v2 header (None when absent/invalid).
        assert_eq!(w.wallet_network(), None);
        fs::write(dir.join("data/wallet/z0-wallet.json"), r#"{"format":"z0-wallet","version":2,"network":"z0-main","salt":"0011","nonce":"00","ciphertext":""}"#).unwrap();
        assert_eq!(w.wallet_network().as_deref(), Some("z0-main"));
        fs::write(dir.join("data/wallet/z0-wallet.json"), r#"{"format":"z0-wallet","version":2,"network":"BAD NET","salt":"0011"}"#).unwrap();
        assert_eq!(w.wallet_network(), None);
        let _ = fs::remove_dir_all(&dir);
    }

    /// F019: the `--dry-run` flag is actually handed to the CLI for `consolidate`, and the job
    /// runs without a fresh window.
    #[cfg(unix)]
    #[test]
    fn consolidate_dry_run_forwards_flag_to_cli() {
        let (w, dir) = unlocked_wallet_fixture("consol-argv");
        write_sh_stub(&dir, &format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}/run/argv.txt\"\necho \"dry run: nothing proven or submitted\"\n", dir.display()));
        let id = cmd_job_id(&w.cmd(&crate::parse_json(r#"{"cmd":"consolidate","args":{"dry_run":true}}"#).unwrap()).unwrap());
        assert!(wait_job(&w, id), "the consolidate stub job finishes");
        let argv: Vec<String> = fs::read_to_string(dir.join("run/argv.txt")).unwrap().lines().map(str::to_string).collect();
        assert!(argv.iter().any(|a| a == "consolidate"), "{argv:?}");
        assert!(argv.iter().any(|a| a == "--dry-run"), "consolidate --dry-run reaches the CLI: {argv:?}");
        assert_eq!(job_field(&w, id, "dry"), J::Bool(true));
        let out = job_field(&w, id, "out").s().unwrap_or_default().to_string();
        assert!(out.contains("dry run: nothing proven or submitted"), "{out}");
        let _ = fs::remove_dir_all(&dir);
    }

    /// v3.2.0 remediation: the `bonds` job also writes the public staking-claim metadata cache
    /// to the server-fixed private path run/wallet.staking.json (never a client path).
    #[cfg(unix)]
    #[test]
    fn bonds_job_passes_private_staking_cache_path() {
        let (w, dir) = unlocked_wallet_fixture("bonds-staking-argv");
        write_sh_stub(&dir, &format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}/run/argv.txt\"\necho \"no bonds\"\n", dir.display()));
        let id = cmd_job_id(&w.cmd(&crate::parse_json(r#"{"cmd":"bonds","args":{}}"#).unwrap()).unwrap());
        assert!(wait_job(&w, id), "the bonds stub job finishes");
        let argv: Vec<String> = fs::read_to_string(dir.join("run/argv.txt")).unwrap().lines().map(str::to_string).collect();
        let pos = argv.iter().position(|a| a == "--staking-json").unwrap_or_else(|| panic!("missing --staking-json: {argv:?}"));
        assert_eq!(argv.get(pos + 1).map(String::as_str), Some(dir.join("run/wallet.staking.json").to_string_lossy().as_ref()), "{argv:?}");
        assert!(argv.iter().any(|a| a == "bonds"), "{argv:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    /// F023: `resume` reaches the CLI as `--resume` (with or without `--amount`), and the
    /// dry-run flag is added only when requested.
    #[cfg(unix)]
    #[test]
    fn stake_resume_and_dry_run_flags_reach_cli() {
        let (w, dir) = unlocked_wallet_fixture("stake-argv");
        write_sh_stub(&dir, &format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}/run/argv.txt\"\necho \"dry run: nothing created\"\n", dir.display()));
        let argv_now = || -> Vec<String> { fs::read_to_string(dir.join("run/argv.txt")).unwrap().lines().map(str::to_string).collect() };
        // resume + preview, no fresh window.
        assert!(now() > w.st.lock().unwrap().fresh_until, "the fixture starts with the fresh window closed");
        let id = cmd_job_id(&w.cmd(&crate::parse_json(r#"{"cmd":"stake","args":{"resume":true,"dry_run":true}}"#).unwrap()).unwrap());
        assert!(wait_job(&w, id));
        let argv = argv_now();
        assert!(argv.iter().any(|a| a == "stake"), "{argv:?}");
        assert!(argv.iter().any(|a| a == "--resume"), "{argv:?}");
        assert!(argv.iter().any(|a| a == "--dry-run"), "{argv:?}");
        assert_eq!(job_field(&w, id, "dry"), J::Bool(true));
        // resume only, fresh window open: a real job without --dry-run.
        rearm_unlocked(&w, true);
        let id = cmd_job_id(&w.cmd(&crate::parse_json(r#"{"cmd":"stake","args":{"resume":true}}"#).unwrap()).unwrap());
        assert!(wait_job(&w, id));
        let argv = argv_now();
        assert!(argv.iter().any(|a| a == "--resume"), "{argv:?}");
        assert!(!argv.iter().any(|a| a == "--dry-run"), "no --dry-run unless requested: {argv:?}");
        assert_eq!(job_field(&w, id, "dry"), J::Bool(false));
        // amount + resume + preview.
        rearm_unlocked(&w, false);
        let id = cmd_job_id(&w.cmd(&crate::parse_json(r#"{"cmd":"stake","args":{"amount":"100","resume":true,"dry_run":true}}"#).unwrap()).unwrap());
        assert!(wait_job(&w, id));
        let argv = argv_now();
        let pos = |flag: &str| argv.iter().position(|a| a == flag).unwrap_or_else(|| panic!("missing {flag}: {argv:?}"));
        let p_amt = pos("--amount");
        assert_eq!(argv.get(p_amt + 1).map(String::as_str), Some("100"), "{argv:?}");
        assert!(p_amt < pos("--resume") && pos("--resume") < pos("--dry-run"), "{argv:?}");
        assert_eq!(job_field(&w, id, "dry"), J::Bool(true));
        assert_eq!(argv.iter().filter(|a| *a == "--resume").count(), 1);
        // resume + reconcile-existing preview: the chosen resolution flag reaches the CLI.
        rearm_unlocked(&w, false);
        let id = cmd_job_id(&w.cmd(&crate::parse_json(r#"{"cmd":"stake","args":{"resume":true,"reconcile_existing":true,"dry_run":true}}"#).unwrap()).unwrap());
        assert!(wait_job(&w, id));
        let argv = argv_now();
        assert!(argv.iter().any(|a| a == "--resume"), "{argv:?}");
        assert!(argv.iter().any(|a| a == "--reconcile-existing"), "{argv:?}");
        assert!(!argv.iter().any(|a| a == "--resume-existing"), "only the chosen resolution flag: {argv:?}");
        assert!(argv.iter().any(|a| a == "--dry-run"), "{argv:?}");
        assert_eq!(job_field(&w, id, "dry"), J::Bool(true));
        // resume + resume-existing preview.
        rearm_unlocked(&w, false);
        let id = cmd_job_id(&w.cmd(&crate::parse_json(r#"{"cmd":"stake","args":{"resume":true,"resume_existing":true,"dry_run":true}}"#).unwrap()).unwrap());
        assert!(wait_job(&w, id));
        let argv = argv_now();
        assert!(argv.iter().any(|a| a == "--resume"), "{argv:?}");
        assert!(argv.iter().any(|a| a == "--resume-existing"), "{argv:?}");
        assert!(!argv.iter().any(|a| a == "--reconcile-existing"), "only the chosen resolution flag: {argv:?}");
        assert_eq!(job_field(&w, id, "dry"), J::Bool(true));
        // resume + denomination is refused before any job.
        rearm_unlocked(&w, false);
        let e = w.cmd(&crate::parse_json(r#"{"cmd":"stake","args":{"denomination":"100","resume":true,"dry_run":true}}"#).unwrap()).unwrap_err();
        assert!(e.contains("resume applies to an amount stake"), "{e}");
        // recover-bonds: --reconcile-existing reaches the CLI only when requested.
        rearm_unlocked(&w, false);
        let id = cmd_job_id(&w.cmd(&crate::parse_json(r#"{"cmd":"recover-bonds","args":{"reconcile_existing":true}}"#).unwrap()).unwrap());
        assert!(wait_job(&w, id));
        let argv = argv_now();
        assert!(argv.iter().any(|a| a == "recover-bonds"), "{argv:?}");
        assert!(argv.iter().any(|a| a == "--reconcile-existing"), "{argv:?}");
        assert_eq!(job_field(&w, id, "dry"), J::Bool(false));
        rearm_unlocked(&w, false);
        let id = cmd_job_id(&w.cmd(&crate::parse_json(r#"{"cmd":"recover-bonds","args":{}}"#).unwrap()).unwrap());
        assert!(wait_job(&w, id));
        let argv = argv_now();
        assert!(argv.iter().any(|a| a == "recover-bonds"), "{argv:?}");
        assert!(!argv.iter().any(|a| a == "--reconcile-existing"), "no flag unless requested: {argv:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    // ---------------------------------------------------------------------------------------
    // WP1 security hardening (F066 voter pairing code, F093 fresh-auth throttle)
    // ---------------------------------------------------------------------------------------

    /// F066: showing the voter pairing code requires an unlocked wallet, no running job and a
    /// fresh passphrase confirmation (the code contains the pairing secret).
    #[test]
    fn voter_code_requires_unlocked_wallet_and_fresh_auth() {
        let dir = std::env::temp_dir().join(format!("z0wallet-votercode-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("data/wallet")).unwrap();
        fs::create_dir_all(dir.join("data/voter")).unwrap();
        fs::write(dir.join("data/wallet/z0-wallet.json"), "{}").unwrap();
        fs::write(dir.join("data/voter/voter.key"), "fixture-voter-key").unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        let req = || crate::parse_json(r#"{"cmd":"voter-code","args":{}}"#).unwrap();
        // Locked wallet: the existing locked error, never a z0-voter spawn attempt.
        let e = w.cmd(&req()).unwrap_err();
        assert_eq!(e, "wallet is locked: unlock it first", "a locked wallet refuses the pairing code first: {e}");
        // Unlocked but the fresh window is closed: the existing reauth error.
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
            st.fresh_until = 0;
            st.last_activity = now();
        }
        let e = w.cmd(&req()).unwrap_err();
        assert_eq!(e, REAUTH_MSG, "voter-code requires a fresh passphrase confirmation: {e}");
        // Unlocked with a fresh window: the gate passes and z0-voter is invoked (no binary in
        // this fixture root, so the error names z0-voter — not locked / reauth). The request is
        // user activity and extends the idle timer.
        {
            let mut st = w.st.lock().unwrap();
            st.fresh_until = now() + 60;
            st.last_activity = now() - 30;
        }
        let before = w.st.lock().unwrap().last_activity;
        let e = w.cmd(&req()).unwrap_err();
        assert!(e.contains("z0-voter"), "with an open fresh window the request reaches the CLI: {e}");
        assert!(!e.contains("wallet is locked") && !e.contains(REAUTH_MSG), "{e}");
        assert!(w.st.lock().unwrap().last_activity > before, "showing the pairing code is user activity");
        // cmd_needs_fresh lists voter-code too (defence if the branch ever moves).
        assert!(cmd_needs_fresh("voter-code", false) && cmd_needs_fresh("voter-code", true));
        let _ = fs::remove_dir_all(&dir);
    }

    /// F093: the in-memory passphrase confirmation (fresh_auth and unlock-when-already-unlocked)
    /// is throttled (5 free failures, then 1/2/4/8 s delays, lockout at 10 failures for 300 s),
    /// persisted to run/wallet.authguard.json across dashboard restarts, and cleared by a
    /// correct confirmation.
    #[test]
    fn fresh_auth_and_reunlock_are_throttled_and_persisted() {
        let dir = std::env::temp_dir().join(format!("z0wallet-throttle-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::write(dir.join("run/wallet.mode"), "full\n").unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"correcthorse".to_vec()));
            st.fresh_until = 0;
            st.last_activity = now();
        }
        // 5 free failures: immediate "passphrase is incorrect".
        for i in 1..=5 {
            let e = w.fresh_auth("wrongpass").unwrap_err();
            assert_eq!(e, "passphrase is incorrect", "failure {i}: {e}");
        }
        // The 6th wrong call pays the first 1 s progressive delay.
        let t6 = Instant::now();
        let e = w.fresh_auth("wrongpass").unwrap_err();
        let d6 = t6.elapsed();
        assert_eq!(e, "passphrase is incorrect");
        assert!(d6 >= Duration::from_millis(900), "the 6th failure after 5 free ones is delayed (took {d6:?})");
        // Failures 7..10 pay 2/4/8/8 s delays; the 10th failure locks out for 300 s.
        for i in 7..=10 {
            let e = w.fresh_auth("wrongpass").unwrap_err();
            assert_eq!(e, "passphrase is incorrect", "failure {i}: {e}");
        }
        // The 11th call is refused without comparing, even with the correct passphrase.
        let t11 = Instant::now();
        let e = w.fresh_auth("correcthorse").unwrap_err();
        assert!(e.contains("too many failed passphrase attempts"), "the 11th call is locked out without comparing: {e}");
        assert!(t11.elapsed() < Duration::from_millis(500), "a locked-out attempt returns immediately: {:?}", t11.elapsed());
        // Persisted: the auth guard file holds the counters, never a passphrase.
        let guard = fs::read_to_string(dir.join("run/wallet.authguard.json")).expect("run/wallet.authguard.json is written on failure");
        assert!(guard.contains("\"fails\":10"), "{guard}");
        assert!(!guard.contains("wrongpass") && !guard.contains("correcthorse"), "the throttle file never contains a passphrase: {guard}");
        // A dashboard restart (new WalletMon on the same root) still refuses.
        let w2 = Arc::new(WalletMon::new(&dir));
        {
            let mut st = w2.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"correcthorse".to_vec()));
            st.fresh_until = 0;
            st.last_activity = now();
        }
        let e = w2.fresh_auth("correcthorse").unwrap_err();
        assert!(e.contains("too many failed passphrase attempts"), "the lockout survives a dashboard restart: {e}");
        let _ = fs::remove_dir_all(&dir);

        // A wrong attempt followed by the correct passphrase succeeds and clears the counter/file.
        let dir = std::env::temp_dir().join(format!("z0wallet-throttle-ok-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::write(dir.join("run/wallet.mode"), "full\n").unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"correcthorse".to_vec()));
            st.fresh_until = 0;
            st.last_activity = now();
        }
        assert_eq!(w.fresh_auth("wrongpass").unwrap_err(), "passphrase is incorrect");
        assert!(dir.join("run/wallet.authguard.json").exists(), "the failed attempt was persisted");
        assert!(w.fresh_auth("correcthorse").is_ok());
        assert!(!dir.join("run/wallet.authguard.json").exists(), "the persisted throttle is cleared on success");
        // The counter is clean again: the next failure is free (no progressive delay).
        let t_free = Instant::now();
        assert_eq!(w.fresh_auth("wrongpass").unwrap_err(), "passphrase is incorrect");
        assert!(t_free.elapsed() < Duration::from_millis(500), "a cleared throttle starts from zero failures: {:?}", t_free.elapsed());
        let _ = fs::remove_dir_all(&dir);

        // unlock() on an already-unlocked wallet shares the same throttle.
        let (w, dir) = unlocked_wallet_fixture("throttle-unlock");
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"correcthorse".to_vec()));
            st.fresh_until = 0;
            st.last_activity = now();
        }
        for i in 1..=5 {
            let e = w.unlock("wrongpass").unwrap_err();
            assert_eq!(e, "passphrase is incorrect", "unlock failure {i}: {e}");
        }
        let t6 = Instant::now();
        let e = w.unlock("wrongpass").unwrap_err();
        let d6 = t6.elapsed();
        assert_eq!(e, "passphrase is incorrect");
        assert!(d6 >= Duration::from_millis(900), "the 6th wrong unlock pays the shared progressive delay (took {d6:?})");
        let _ = fs::remove_dir_all(&dir);
    }

    /// F093: FreshThrottle state machine against a synthetic clock: 5 free failures, then
    /// 1/2/4/8/8 s delays, lockout at 10 failures for 300 s, 600 s failure window, success reset.
    #[test]
    fn fresh_auth_throttle_state_machine() {
        let t = 1_000_000u64;
        let mut th = FreshThrottle::default();
        assert!(th.is_clean());
        // 5 free failures.
        for i in 0..5u64 {
            assert_eq!(th.delay_before_attempt(t + i), FreshGate::Proceed(0), "free failure {}", i + 1);
            th.record_failure(t + i);
        }
        assert_eq!(th.fails, 5);
        // After 5 failures: 1 s, 2 s, 4 s, 8 s, 8 s.
        let mut now = t + 5;
        for want in [1000u64, 2000, 4000, 8000, 8000] {
            assert_eq!(th.delay_before_attempt(now), FreshGate::Proceed(want), "delay for fails={}", th.fails);
            th.record_failure(now);
            now += 1;
        }
        // The 10th failure locked the throttle for 300 s.
        assert_eq!(th.fails, 10);
        assert_eq!(th.locked_until, t + 9 + 300);
        assert_eq!(th.delay_before_attempt(now), FreshGate::Locked(300 - (now - (t + 9))));
        assert_eq!(th.delay_before_attempt(t + 9 + 299), FreshGate::Locked(1));
        // Once the lockout expires the state is reset and attempts proceed freely.
        assert_eq!(th.delay_before_attempt(t + 9 + 300), FreshGate::Proceed(0));
        assert!(th.is_clean() && th.fails == 0 && th.locked_until == 0 && th.window_start == 0);
        // Failures older than the 600 s window are forgotten.
        let mut th = FreshThrottle::default();
        th.record_failure(t);
        th.record_failure(t + 1);
        assert_eq!(th.fails, 2);
        assert_eq!(th.delay_before_attempt(t + 601), FreshGate::Proceed(0));
        assert_eq!(th.fails, 0, "failures outside the 600 s window are cleared");
        th.record_failure(t + 602);
        assert_eq!(th.fails, 1);
        assert_eq!(th.window_start, t + 602, "a new window starts with the first failure");
        // record_success resets everything.
        let mut th = FreshThrottle { window_start: t, fails: 9, locked_until: t + 300 };
        th.record_success();
        assert_eq!(th, FreshThrottle::default());
        assert!(th.is_clean());
    }

    /// F7/F14: concurrent in-memory confirmations cannot bypass the FreshThrottle. `fresh_gate`
    /// serializes them: with fails=5 the first wrong fresh_auth pays 1 s and the second (which
    /// sees fails=6) pays 2 s — ~3 s in total, not ~1 s with both comparing in parallel; with
    /// fails=9 the first sleeps 8 s and its wrong comparison locks out, so a request that arrived
    /// during that sleep gets the lockout error without comparing (even with the right pass).
    #[test]
    fn fresh_auth_concurrent_requests_are_serialized_by_the_throttle() {
        let dir = std::env::temp_dir().join(format!("z0wallet-throttle-conc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::write(dir.join("run/wallet.mode"), "full\n").unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"correcthorse".to_vec()));
            st.fresh_until = 0;
            st.last_activity = now();
            st.fresh_throttle = FreshThrottle { window_start: now(), fails: 5, locked_until: 0 };
        }
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let t0 = Instant::now();
        let mut handles = Vec::new();
        for _ in 0..2 {
            let w2 = Arc::clone(&w);
            let b2 = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                b2.wait();
                let t = Instant::now();
                let e = w2.fresh_auth("wrongpass").unwrap_err();
                (e, t.elapsed())
            }));
        }
        let results: Vec<(String, Duration)> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let elapsed = t0.elapsed();
        for (e, d) in &results {
            assert_eq!(e, "passphrase is incorrect", "{e}");
            assert!(*d >= Duration::from_millis(900), "every delayed confirmation actually waits: {d:?}");
        }
        assert!(elapsed >= Duration::from_millis(2800), "second concurrent request waits 1 s + 2 s (total {elapsed:?})");
        assert!(elapsed < Duration::from_millis(6000), "only the serialized delays, no extra wait (total {elapsed:?})");
        let mut durs: Vec<Duration> = results.iter().map(|(_, d)| *d).collect();
        durs.sort();
        assert!(durs[0] < Duration::from_millis(2200), "first request: 1 s delay then compare ({:?})", durs[0]);
        assert!(durs[1] >= Duration::from_millis(2800), "second request: queued behind the gate, then 2 s ({:?})", durs[1]);
        {
            let st = w.st.lock().unwrap();
            assert_eq!(st.fresh_throttle.fails, 7, "both comparisons recorded their failure");
            assert_eq!(st.fresh_throttle.locked_until, 0);
        }
        drop(w);
        let _ = fs::remove_dir_all(&dir);

        // fails=9: the first attempt sleeps 8 s, then its wrong comparison is the 10th failure
        // and sets the 300 s lockout. A request that arrived during the sleep must receive the
        // lockout error WITHOUT comparing the (here correct) passphrase.
        let dir = std::env::temp_dir().join(format!("z0wallet-throttle-conc-lock-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::write(dir.join("run/wallet.mode"), "full\n").unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"correcthorse".to_vec()));
            st.fresh_until = 0;
            st.last_activity = now();
            st.fresh_throttle = FreshThrottle { window_start: now(), fails: 9, locked_until: 0 };
        }
        let t0 = Instant::now();
        let w1 = Arc::clone(&w);
        let h1 = std::thread::spawn(move || w1.fresh_auth("wrongpass"));
        std::thread::sleep(Duration::from_millis(250));
        let t2 = Instant::now();
        let e2 = w.fresh_auth("correcthorse").unwrap_err();
        let d2 = t2.elapsed();
        let e1 = h1.join().unwrap().unwrap_err();
        let elapsed = t0.elapsed();
        assert_eq!(e1, "passphrase is incorrect", "the 10th failure is the comparison that locks out: {e1}");
        assert!(e2.contains("too many failed passphrase attempts"), "a request arriving during the delay gets the lockout without comparing: {e2}");
        assert!(d2 >= Duration::from_millis(7000), "the second request waited behind the gate: {d2:?}");
        assert!(elapsed >= Duration::from_millis(7800), "one 8 s progressive delay in total: {elapsed:?}");
        assert!(elapsed < Duration::from_millis(12000), "no extra wait: {elapsed:?}");
        {
            let st = w.st.lock().unwrap();
            assert_eq!(st.fresh_throttle.fails, 10, "the correct passphrase was not compared after the lockout");
            assert!(st.fresh_until == 0, "no fresh window was opened");
            assert!(st.fresh_throttle.locked_until > now(), "the 300 s lockout is active");
        }
        assert!(!fs::read_to_string(dir.join("run/wallet.authguard.json")).map(|s| s.contains("correcthorse")).unwrap_or(false));
        let _ = fs::remove_dir_all(&dir);
    }

    /// F091/F18/G8: wallet log excerpts embedded in error strings (start_rpc / start_daemon
    /// tails, z0-voter stderr) are redacted with the tokens reachable from the wallet bridge
    /// before they reach last_error / the API.
    #[test]
    fn wallet_log_excerpts_are_redacted_before_reaching_errors() {
        let dir = std::env::temp_dir().join(format!("z0wallet-redact-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("data")).unwrap();
        let dash = "d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5d4a5";
        let rpc = "a1b2c3d4e5f60718293a4b5c6d7e8f90";
        let wrpc = "99887766554433221100ffeeddccbbaa";
        fs::write(dir.join("run/dashboard-token"), format!("{dash}\n")).unwrap();
        fs::write(dir.join("data/rpc-token"), format!("{rpc}\n")).unwrap();
        fs::write(dir.join("run/wallet-rpc-token"), format!("{wrpc}\n")).unwrap();
        let secrets = wallet_log_secrets(&dir);
        assert_eq!(secrets.len(), 3, "{secrets:?}");
        let bearer = "AbCdEf0123456789AbCdEf0123456789AbCdEf0123456789AbCdEf0123456789";
        let cookie = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let secret = "Q".repeat(80);
        let raw = format!(
            "z0-wallet-rpc: listen error: z0dash={cookie}\n\
             z0-wallet-rpc: rpc auth Bearer {bearer} failed\n\
             z0-wallet-rpc: node token {rpc} wallet token {wrpc} dash {dash}\n\
             z0-wallet-rpc: pairing code z0v1:[fd00::1%wlan0]:39771:00112233445566778899aabbccddeeff:{secret}\n"
        );
        let out = redact_wallet_log(&dir, &raw);
        for s in [dash, rpc, wrpc, bearer, cookie, secret.as_str()] {
            assert!(!out.contains(s), "secret leaked from wallet log excerpt: {s}: {out}");
        }
        assert!(out.contains("z0dash=[redacted]") && out.contains("Bearer [redacted]") && out.contains("z0v1:[redacted]"), "{out}");
        assert!(!out.contains("fd00::1%wlan0]:39771") && !out.contains("39771:0011223344556677"), "{out}");
        // Short / non-token files are ignored by the secrets helper; ordinary lines are unchanged.
        fs::write(dir.join("run/dashboard-token"), "short").unwrap();
        assert_eq!(wallet_log_secrets(&dir).len(), 2);
        let normal = "z0-wallet: balance 1.0 Z0\n";
        assert_eq!(redact_wallet_log(&dir, normal), normal);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Owner verification (process recreation): a dashboard process restart (a new WalletMon
    /// over the same data dir) restores no spending state — the session is locked, the fresh
    /// window is closed and every sensitive operation is refused until the owner unlocks with
    /// the passphrase; the persisted confirmation throttle stays in force across the restart,
    /// and unlocking goes through the official wallet-rpc binary (no in-memory shortcut).
    #[test]
    fn process_restart_starts_locked_and_sensitive_ops_need_unlock_and_fresh() {
        let dir = std::env::temp_dir().join(format!("z0wallet-restart-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("data/wallet")).unwrap();
        fs::write(dir.join("data/wallet/z0-wallet.json"), "{\"fixture\":true}").unwrap();
        // Left behind by the previous instance: 7 wrong in-memory confirmations within the window.
        let t0 = now().saturating_sub(10);
        fs::write(dir.join("run/wallet.authguard.json"), format!("{{\"window_start\":{t0},\"fails\":7,\"locked_until\":0}}")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("unlocked").and_then(|v| v.b()), Some(false), "a restarted dashboard starts locked");
        assert_eq!(j.get("fresh_secs_left").and_then(|v| v.f()), Some(0.0), "no fresh window survives a restart");
        assert_eq!(j.get("daemon_starting").and_then(|v| v.b()), Some(false));
        {
            let mut st = w.st.lock().unwrap();
            assert!(st.pass.is_none() && st.fresh_until == 0 && st.rpc.is_none(), "no spending state is restored");
            assert_eq!(st.fresh_throttle.fails, 7, "the persisted confirmation throttle is loaded");
            assert!(matches!(st.fresh_throttle.delay_before_attempt(now()), FreshGate::Proceed(ms) if ms >= 4000), "persisted failures still delay confirmations after a restart");
        }
        // Every sensitive operation is refused on the locked session before anything runs.
        for c in ["send", "stake", "unstake", "consolidate", "withdraw", "claim-rewards", "backup", "show-phrase", "export-view-key", "voter-code", "voter-pair", "staking-daemon"] {
            let req = crate::parse_json(&format!("{{\"cmd\":\"{c}\",\"args\":{{\"consent\":true}}}}")).unwrap();
            let e = w.cmd(&req).unwrap_err();
            assert_eq!(e, "wallet is locked: unlock it first", "{c} on a restarted locked wallet: {e}");
        }
        assert_eq!(w.fresh_auth("password123").unwrap_err(), "wallet is locked: unlock it first");
        assert_eq!(w.rpc(&crate::parse_json("{\"method\":\"get_balance\",\"params\":{}}").unwrap()).unwrap_err(), "wallet is locked");
        // Unlocking is the official wallet-rpc path (Argon2id in the bundled binary); with no
        // binary in this fixture it fails and the session stays locked.
        let e = w.unlock("wrongpass1").unwrap_err();
        assert!(e.contains("z0-wallet-rpc"), "{e}");
        assert!(w.st.lock().unwrap().pass.is_none(), "a failed unlock leaves the session locked");
        let _ = fs::remove_dir_all(&dir);
    }

    /// Owner verification (restricted automatic staking): locking the spending session — the
    /// auto-lock after lock_minutes idle and an explicit lock() — stops wallet-rpc and wipes the
    /// passphrase but leaves the restricted staking daemon (`z0-wallet staking-daemon`, holding
    /// only the staking keystore key K_s) alive and reported as running. Only the explicit
    /// daemon stop (mode change / manual stop / a signing job that restarts it after) ends it.
    #[test]
    fn lock_and_auto_lock_keep_a_running_restricted_staking_daemon() {
        let dir = std::env::temp_dir().join(format!("z0wallet-daemonlock-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::write(dir.join("run/wallet.lock_minutes"), "0\n").unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        let daemon = dummy_child();
        let pid = daemon.id();
        {
            let mut st = w.st.lock().unwrap();
            st.daemon = Some(daemon);
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
            st.fresh_until = now() + FRESH_SECS;
            st.last_activity = now().saturating_sub(61);
        }
        fs::write(dir.join("run/wallet.lock_minutes"), "1\n").unwrap();
        // The status tick sees the idle session and auto-locks only the spending side.
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("unlocked").and_then(|v| v.b()), Some(false), "auto-lock locked the spending session");
        assert_eq!(j.get("fresh_secs_left").and_then(|v| v.f()), Some(0.0));
        assert_eq!(j.get("daemon_running").and_then(|v| v.b()), Some(true), "restricted staking continues while spending is locked");
        {
            let mut st = w.st.lock().unwrap();
            assert!(st.pass.is_none(), "the passphrase was wiped by the auto-lock");
            assert_eq!(st.daemon.as_ref().map(|d| d.id()), Some(pid), "the staking daemon process is still attached");
            assert!(w.daemon_alive(&mut st), "the restricted daemon is still alive after auto-lock");
        }
        let e = w.cmd(&crate::parse_json(r#"{"cmd":"backup","args":{}}"#).unwrap()).unwrap_err();
        assert_eq!(e, "wallet is locked: unlock it first", "a sensitive operation is refused while the daemon keeps running: {e}");
        // An explicit lock() reports the daemon running and does not stop it either.
        let r = crate::parse_json(&w.lock().unwrap()).unwrap();
        assert_eq!(r.get("unlocked").and_then(|v| v.b()), Some(false));
        assert_eq!(r.get("daemon_running").and_then(|v| v.b()), Some(true), "lock() keeps the restricted daemon running");
        {
            let mut st = w.st.lock().unwrap();
            assert!(w.daemon_alive(&mut st) && st.daemon.as_ref().map(|d| d.id()) == Some(pid));
            // Only the explicit stop (mode change, manual stop, signing job) ends the daemon.
            w.stop_daemon(&mut st);
            assert!(!w.daemon_alive(&mut st), "stop_daemon ends the restricted daemon");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// WP4 F068: wallet-job temp secrets live in 0700 run/secrets/ with 0600 files, carry the
    /// owning dashboard pid, and stale leftovers are swept at the next WalletMon::new: files
    /// tagged with a dead pid and legacy untagged files older than 24 h are removed; files of a
    /// live process and fresh untagged files are kept.
    #[test]
    fn stale_wallet_temp_secrets_are_swept_and_live_files_kept() {
        let dir = std::env::temp_dir().join(format!("z0wallet-sweep-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run/secrets")).unwrap();
        let me = std::process::id();
        // A pid that is certainly not this process (dead on unix; foreign pids count as gone on
        // non-unix hosts).
        let dead: u32 = if me == 999_999 { 999_998 } else { 999_999 };
        let sec = dir.join("run/secrets");
        let dead_viewkey = sec.join(format!("viewkey-1-aa-p{dead}.txt"));
        let dead_restore_key = sec.join(format!("restore-1-bb-p{dead}.key"));
        let dead_restore_json = sec.join(format!("restore-1-bb-p{dead}.json"));
        let dead_answer = sec.join(format!("voter-answer-1-p{dead}.txt"));
        let dead_job_err = dir.join(format!("run/job-p{dead}-7.err"));
        let live_viewkey = sec.join(format!("viewkey-2-cc-p{me}.txt"));
        let live_job_out = dir.join(format!("run/job-p{me}-3.out"));
        let legacy_old_viewkey = dir.join("run/viewkey-1700000000.txt");
        let legacy_old_restore = dir.join("run/restore-1700000000.key");
        let legacy_old_job = dir.join("run/job-9.out");
        let legacy_fresh = dir.join("run/voter-answer-1700000001.txt");
        let unrelated_old = dir.join("run/state.json");
        for p in [
            &dead_viewkey,
            &dead_restore_key,
            &dead_restore_json,
            &dead_answer,
            &dead_job_err,
            &live_viewkey,
            &live_job_out,
            &legacy_old_viewkey,
            &legacy_old_restore,
            &legacy_old_job,
            &legacy_fresh,
            &unrelated_old,
        ] {
            fs::write(p, "temp").unwrap();
        }
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 24 * 3600);
        for p in [&legacy_old_viewkey, &legacy_old_restore, &legacy_old_job, &unrelated_old] {
            fs::OpenOptions::new().write(true).open(p).unwrap().set_modified(old).unwrap();
        }
        // New secret files are written 0600 in the 0700 dir.
        let fresh = secret_file(&dir, "probe", "txt");
        write_secret_file(&fresh, b"x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&sec).unwrap().permissions().mode() & 0o777, 0o700, "run/secrets is 0700");
            assert_eq!(fs::metadata(&fresh).unwrap().permissions().mode() & 0o777, 0o600, "secret file is 0600");
        }
        assert_eq!(temp_owner_pid(&format!("viewkey-1-aa-p{dead}.txt")), Some(dead));
        assert_eq!(temp_owner_pid(&format!("job-p{dead}-7.err")), Some(dead));
        assert_eq!(temp_owner_pid("viewkey-1700000000.txt"), None);

        let w = Arc::new(WalletMon::new(&dir));
        // Dead-pid crash leftovers are gone immediately (including a fresh untagged live file
        // check below: the fresh probe was created by THIS live process, so it is kept).
        assert!(!dead_viewkey.exists(), "dead-pid view key swept");
        assert!(!dead_restore_key.exists(), "dead-pid recovery key swept");
        assert!(!dead_restore_json.exists(), "dead-pid backup swept");
        assert!(!dead_answer.exists(), "dead-pid voter answer swept");
        assert!(!dead_job_err.exists(), "dead-pid job progress file swept");
        assert!(!legacy_old_viewkey.exists(), "legacy view key older than 24 h swept");
        assert!(!legacy_old_restore.exists(), "legacy recovery key older than 24 h swept");
        assert!(!legacy_old_job.exists(), "legacy job progress file older than 24 h swept");
        assert!(live_viewkey.exists(), "this live process's view key is kept");
        assert!(live_job_out.exists(), "this live process's job file is kept");
        assert!(fresh.exists(), "this live process's fresh secret is kept");
        assert!(legacy_fresh.exists(), "a fresh untagged legacy file is kept until it ages out");
        assert!(unrelated_old.exists(), "unrelated files are never touched");
        let _ = w;
        let _ = fs::remove_dir_all(&dir);
    }

    /// WP4 F147/F148: the tiny busy probe answers from the in-memory summary state only, and an
    /// update-pending marker refuses new wallet jobs, daemon starts and signing RPC transfers
    /// (read-only RPC still answers / fails on the lock as before) until it is cleared.
    #[test]
    fn update_pending_marker_blocks_wallet_work_and_busy_probe_is_light() {
        let dir = std::env::temp_dir().join(format!("z0wallet-pending-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        let bj = crate::parse_json(&w.busy_json()).unwrap();
        assert_eq!(bj.get("busy").and_then(|v| v.b()), Some(false));
        assert!(bj.get("busy_job").map_or(false, |v| matches!(v, J::Null)));
        assert_eq!(bj.get("update_pending").and_then(|v| v.b()), Some(false));
        assert!(bj.get("update_pending_id").map_or(false, |v| matches!(v, J::Null)), "no marker -> null pending id");
        {
            let mut st = w.st.lock().unwrap();
            st.busy = Some(7);
            st.busy_name = "create".into();
        }
        let bj = crate::parse_json(&w.busy_json()).unwrap();
        assert_eq!(bj.get("busy").and_then(|v| v.b()), Some(true));
        assert_eq!(bj.get("busy_job").and_then(|v| v.f()), Some(7.0));
        assert_eq!(bj.get("busy_name").and_then(|v| v.s()), Some("create"));
        {
            let mut st = w.st.lock().unwrap();
            st.busy = None;
            st.busy_name.clear();
        }
        // Pending install marker.
        fs::write(dir.join("run/update.pending"), format!("{}\n", now())).unwrap();
        let e = w.cmd(&crate::parse_json(r#"{"cmd":"create","args":{"passphrase":"password123"}}"#).unwrap()).unwrap_err();
        assert!(e.contains("an app update is pending"), "{e}");
        let e = w.cmd(&crate::parse_json(r#"{"cmd":"bonds","args":{}}"#).unwrap()).unwrap_err();
        assert!(e.contains("an app update is pending"), "{e}");
        let e = w.daemon_action(&crate::parse_json(r#"{"action":"start","consent":true}"#).unwrap()).unwrap_err();
        assert!(e.contains("an app update is pending"), "{e}");
        let e = w.rpc(&crate::parse_json(r#"{"method":"transfer","params":{}}"#).unwrap()).unwrap_err();
        assert!(e.contains("an app update is pending"), "{e}");
        let e = w.rpc(&crate::parse_json(r#"{"method":"getnewaddress","params":{}}"#).unwrap()).unwrap_err();
        assert!(e.contains("an app update is pending"), "{e}");
        // Read-only RPC is not refused for the pending update (it fails later on the lock).
        let e = w.rpc(&crate::parse_json(r#"{"method":"get_balance","params":{}}"#).unwrap()).unwrap_err();
        assert!(e.contains("wallet is locked"), "{e}");
        let bj = crate::parse_json(&w.busy_json()).unwrap();
        assert_eq!(bj.get("update_pending").and_then(|v| v.b()), Some(true));
        // F147 review: the probe echoes the marker's nonce so the native guard can recognise its
        // own marker (the timestamp written above here); the id follows the file content.
        let want_id = now().to_string();
        assert_eq!(bj.get("update_pending_id").and_then(|v| v.s()), Some(want_id.as_str()));
        fs::write(dir.join("run/update.pending"), "nonce-abc123\nsecond-line\n").unwrap();
        let bj = crate::parse_json(&w.busy_json()).unwrap();
        assert_eq!(bj.get("update_pending_id").and_then(|v| v.s()), Some("nonce-abc123"), "first line trimmed is the id");
        fs::write(dir.join("run/update.pending"), "\n").unwrap();
        let bj = crate::parse_json(&w.busy_json()).unwrap();
        assert_eq!(bj.get("update_pending").and_then(|v| v.b()), Some(true));
        assert!(bj.get("update_pending_id").map_or(false, |v| matches!(v, J::Null)), "an empty id is echoed as null (guard fails closed)");
        // Clearing the marker (install result / cancel) lifts the refusal.
        fs::remove_file(dir.join("run/update.pending")).unwrap();
        let bj = crate::parse_json(&w.busy_json()).unwrap();
        assert_eq!(bj.get("update_pending").and_then(|v| v.b()), Some(false));
        assert!(bj.get("update_pending_id").map_or(false, |v| matches!(v, J::Null)), "marker cleared -> null pending id");
        let e = w.rpc(&crate::parse_json(r#"{"method":"transfer","params":{}}"#).unwrap()).unwrap_err();
        assert!(e.contains("wallet is locked"), "after clearing the marker the normal lock refusal applies: {e}");
        let _ = fs::remove_dir_all(&dir);
    }

    // ---------------------------------------------------------------------------------------
    // v3.2.0 guided vote-journal recovery (dashboard backend)
    // ---------------------------------------------------------------------------------------

    const VJ_DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    /// `chain_id_for_network("z0-main")`: "z0-main" + 25 zero bytes.
    #[cfg(unix)]
    const VJ_CHAIN: &str = "7a302d6d61696e00000000000000000000000000000000000000000000000000";
    #[cfg(unix)]
    const VJ_VOTER_CHAIN: &str = "7777777777777777777777777777777777777777777777777777777777777777";

    fn vj_recover_body(kind: &str, digest: &str, confirm: bool) -> J {
        crate::parse_json(&format!(r#"{{"kind":"{kind}","expect_digest":"{digest}","confirm":{confirm}}}"#)).unwrap()
    }

    fn vj_call(w: &Arc<WalletMon>, body: &str, node_chain: Option<&str>) -> J {
        crate::parse_json(&w.vote_journal_recover(&crate::parse_json(body).unwrap(), node_chain, false)).unwrap()
    }

    fn vj_code(r: &J) -> Option<String> {
        r.get("code").and_then(|v| v.s()).map(|s| s.to_string())
    }

    /// A full-mode unlocked wallet with a fresh passphrase window and a fresh wallet sync;
    /// the wallet header names the z0-main network so the expected chain is determinable.
    fn vj_ready_wallet(tag: &str) -> (Arc<WalletMon>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("z0wallet-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("data/wallet")).unwrap();
        fs::write(dir.join("data/wallet/z0-wallet.json"), r#"{"format":"z0-wallet","version":2,"network":"z0-main"}"#).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        w.set_mode("full").unwrap();
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
            st.last_activity = now();
            st.fresh_until = now() + FRESH_SECS;
            st.synced_unix = Some(now());
            st.sync_error = None;
        }
        (w, dir)
    }

    /// Every recover refusal happens under the state lock before any helper spawn: nothing is
    /// written, the single-flight flag is never left set, and the response is the refusal shape.
    #[test]
    fn vote_journal_recover_request_validation_and_precondition_refusals() {
        let (w, dir) = vj_ready_wallet("vj-refusals");
        let refusal = |r: &J, want: &str| {
            assert_eq!(r.get("ok").and_then(|v| v.b()), Some(false), "{r:?}");
            assert_eq!(r.get("result"), Some(&J::Null), "{r:?}");
            assert!(r.get("error").and_then(|v| v.s()).is_some_and(|e| !e.is_empty()), "{r:?}");
            assert_eq!(vj_code(r).as_deref(), Some(want), "{r:?}");
            assert!(!w.st.lock().unwrap().recovering, "refusal must not leave the recovering flag set");
        };
        // Invalid kind / digest.
        let r = vj_call(&w, r#"{"kind":"both","expect_digest":"digest","confirm":true}"#, None);
        refusal(&r, "invalid_request");
        assert_eq!(r.get("kind"), Some(&J::Null));
        for bad in ["", "abc", &"A".repeat(64), &"a".repeat(63), &"g".repeat(64), &format!("{} ", "a".repeat(64))] {
            let r = vj_call(&w, &vj_recover_body("wallet", bad, true).to_json(), None);
            refusal(&r, "invalid_request");
            assert_eq!(r.get("kind").and_then(|v| v.s()), Some("wallet"));
        }
        let r = vj_call(&w, &vj_recover_body("voter", "nothex", true).to_json(), None);
        refusal(&r, "invalid_request");
        // Explicit previous-signer confirmation is required.
        let r = vj_call(&w, &vj_recover_body("wallet", VJ_DIGEST, false).to_json(), None);
        refusal(&r, "confirmation_required");
        let r = vj_call(&w, r#"{"kind":"voter","expect_digest":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}"#, None);
        refusal(&r, "confirmation_required");
        let r = vj_call(&w, &format!(r#"{{"kind":"voter","expect_digest":"{VJ_DIGEST}","confirm":"yes"}}"#), None);
        refusal(&r, "confirmation_required");
        // Restore / update pending, busy job, daemon starting, concurrent recovery.
        fs::write(dir.join("run/restore.pending.json"), "{}").unwrap();
        refusal(&vj_call(&w, &vj_recover_body("wallet", VJ_DIGEST, true).to_json(), None), "restore_pending");
        fs::remove_file(dir.join("run/restore.pending.json")).unwrap();
        fs::write(dir.join("run/update.pending"), "nonce\n").unwrap();
        refusal(&vj_call(&w, &vj_recover_body("wallet", VJ_DIGEST, true).to_json(), None), "update_pending");
        refusal(&vj_call(&w, &vj_recover_body("voter", VJ_DIGEST, true).to_json(), None), "update_pending");
        fs::remove_file(dir.join("run/update.pending")).unwrap();
        w.st.lock().unwrap().busy = Some(7);
        refusal(&vj_call(&w, &vj_recover_body("wallet", VJ_DIGEST, true).to_json(), None), "busy");
        w.st.lock().unwrap().busy = None;
        w.st.lock().unwrap().daemon_starting = true;
        refusal(&vj_call(&w, &vj_recover_body("wallet", VJ_DIGEST, true).to_json(), None), "daemon_starting");
        w.st.lock().unwrap().daemon_starting = false;
        w.st.lock().unwrap().recovering = true;
        let r = vj_call(&w, &vj_recover_body("wallet", VJ_DIGEST, true).to_json(), None);
        assert_eq!(r.get("ok").and_then(|v| v.b()), Some(false));
        assert_eq!(r.get("result"), Some(&J::Null));
        assert_eq!(vj_code(&r).as_deref(), Some("writer_running"));
        assert!(w.st.lock().unwrap().recovering, "a refused concurrent call does not clear another recovery's reservation");
        w.st.lock().unwrap().recovering = false;
        // Wallet kind: locked, not full, reauth window expired, wallet sync stale/errored.
        w.st.lock().unwrap().pass = None;
        refusal(&vj_call(&w, &vj_recover_body("wallet", VJ_DIGEST, true).to_json(), None), "wallet_locked");
        w.st.lock().unwrap().pass = Some(SecretBytes::new(b"password123".to_vec()));
        w.set_mode("voting-only").unwrap();
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
            st.fresh_until = now() + FRESH_SECS;
            st.synced_unix = Some(now());
        }
        refusal(&vj_call(&w, &vj_recover_body("wallet", VJ_DIGEST, true).to_json(), None), "wallet_not_full");
        w.set_mode("full").unwrap();
        {
            let mut st = w.st.lock().unwrap();
            st.pass = Some(SecretBytes::new(b"password123".to_vec()));
            st.synced_unix = Some(now());
            st.fresh_until = now() - 1;
        }
        let r = vj_call(&w, &vj_recover_body("wallet", VJ_DIGEST, true).to_json(), None);
        refusal(&r, "reauth_required");
        assert_eq!(r.get("error").and_then(|v| v.s()), Some(REAUTH_MSG), "an expired fresh window returns the REAUTH message");
        w.st.lock().unwrap().fresh_until = now() + FRESH_SECS;
        w.st.lock().unwrap().synced_unix = None;
        refusal(&vj_call(&w, &vj_recover_body("wallet", VJ_DIGEST, true).to_json(), None), "wallet_sync_stale");
        w.st.lock().unwrap().synced_unix = Some(now().saturating_sub(STALE_SYNC_SECS + 5));
        refusal(&vj_call(&w, &vj_recover_body("wallet", VJ_DIGEST, true).to_json(), None), "wallet_sync_stale");
        w.st.lock().unwrap().synced_unix = Some(now());
        w.st.lock().unwrap().sync_error = Some("bad data".into());
        refusal(&vj_call(&w, &vj_recover_body("wallet", VJ_DIGEST, true).to_json(), None), "wallet_sync_stale");
        w.st.lock().unwrap().sync_error = None;
        // No determinable chain (no node answer, no network file): fail closed.
        fs::write(dir.join("data/wallet/z0-wallet.json"), "{}").unwrap();
        refusal(&vj_call(&w, &vj_recover_body("wallet", VJ_DIGEST, true).to_json(), None), "chain_unavailable");
        fs::write(dir.join("data/wallet/z0-wallet.json"), r#"{"format":"z0-wallet","version":2,"network":"z0-main"}"#).unwrap();
        // Nothing was spawned or written by any refusal: no recovery state directory exists.
        assert!(!dir.join("run/vote-journal-recovery").exists(), "refusals never create recovery state");
        let _ = fs::remove_dir_all(&dir);
    }

    /// Voter kind needs no unlocked wallet, no fresh window and no wallet sync: with a locked
    /// voting-only wallet the request reaches the helper and fails only because this fixture has
    /// no helper binary (spawn failure), never with a wallet refusal.
    #[test]
    fn vote_journal_recover_voter_kind_needs_no_wallet_freshness_or_mode() {
        let (w, dir) = vj_ready_wallet("vj-voter");
        w.set_mode("voting-only").unwrap();
        {
            let mut st = w.st.lock().unwrap();
            st.pass = None;
            st.fresh_until = 0;
            st.synced_unix = None;
            st.sync_error = Some("stale".into());
        }
        let resp = w.vote_journal_recover(&vj_recover_body("voter", VJ_DIGEST, true), None, false);
        let r = crate::parse_json(&resp).unwrap();
        assert_eq!(r.get("ok").and_then(|v| v.b()), Some(false));
        assert_eq!(r.get("result"), Some(&J::Null));
        assert_eq!(vj_code(&r).as_deref(), Some("spawn_failed"), "{resp}");
        assert_eq!(r.get("kind").and_then(|v| v.s()), Some("voter"));
        assert!(r.get("wallet").is_some() && r.get("voter").is_some(), "the response carries the fresh probe objects");
        assert!(!w.st.lock().unwrap().recovering);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Full wallet path with every precondition met reaches the helper spawn (missing binary
    /// here -> spawn_failed), returns the failure shape, clears `recovering` and never leaks
    /// the passphrase.
    #[test]
    fn vote_journal_recover_wallet_path_spawn_failure_shape_and_cleanup() {
        let (w, dir) = vj_ready_wallet("vj-spawnfail");
        let resp = w.vote_journal_recover(&vj_recover_body("wallet", VJ_DIGEST, true), None, false);
        assert!(!resp.contains("password123"), "the passphrase must never appear in a response: {resp}");
        let r = crate::parse_json(&resp).unwrap();
        assert_eq!(r.get("ok").and_then(|v| v.b()), Some(false));
        assert_eq!(r.get("result"), Some(&J::Null));
        assert_eq!(vj_code(&r).as_deref(), Some("spawn_failed"));
        assert_eq!(r.get("error").and_then(|v| v.s()), Some("the recovery helper could not be started"));
        assert_eq!(r.get("kind").and_then(|v| v.s()), Some("wallet"));
        let wj = r.get("wallet").unwrap();
        let vj = r.get("voter").unwrap();
        assert_eq!(wj.get("status").and_then(|v| v.s()), Some("unavailable"));
        assert_eq!(vj.get("status").and_then(|v| v.s()), Some("unavailable"));
        assert_eq!(wj.get("recoverable").and_then(|v| v.b()), Some(false));
        assert!(wj.get("recovery_phase").is_some() && wj.get("recovery_at").is_some());
        assert!(!w.st.lock().unwrap().recovering, "the single-flight flag is cleared on the failure path");
        assert!(w.st.lock().unwrap().pass.is_some(), "the unlocked passphrase is untouched");
        let _ = fs::remove_dir_all(&dir);
    }

    /// `st.recovering` refuses wallet RPC, CLI jobs, unlock, lock, mode changes and daemon
    /// starts with the recovery message while the single-flight slot is held.
    #[test]
    fn recovering_flag_refuses_wallet_operations_while_a_recovery_is_in_flight() {
        let (w, dir) = vj_ready_wallet("vj-guard");
        w.st.lock().unwrap().recovering = true;
        let e = w.rpc(&crate::parse_json(r#"{"method":"get_balance","params":{}}"#).unwrap()).unwrap_err();
        assert!(e.contains("vote-journal recovery is in progress"), "{e}");
        let e = w.unlock("password123").unwrap_err();
        assert!(e.contains("vote-journal recovery is in progress"), "{e}");
        let e = w.lock().unwrap_err();
        assert!(e.contains("vote-journal recovery is in progress"), "{e}");
        let e = w.cmd(&crate::parse_json(r#"{"cmd":"bonds","args":{}}"#).unwrap()).unwrap_err();
        assert!(e.contains("vote-journal recovery is in progress"), "{e}");
        let e = w.daemon_action(&crate::parse_json(r#"{"action":"start","consent":true}"#).unwrap()).unwrap_err();
        assert!(e.contains("vote-journal recovery is in progress"), "{e}");
        let e = w.set_mode("external").unwrap_err();
        assert!(e.contains("vote-journal recovery is in progress"), "{e}");
        // A concurrent recover call is answered with writer_running.
        let r = vj_call(&w, &vj_recover_body("wallet", VJ_DIGEST, true).to_json(), None);
        assert_eq!(vj_code(&r).as_deref(), Some("writer_running"));
        // After the flag is cleared the same RPC passes the guard (and fails later only
        // because this fixture has no wallet-rpc binary).
        w.st.lock().unwrap().recovering = false;
        let e = w.rpc(&crate::parse_json(r#"{"method":"get_balance","params":{}}"#).unwrap()).unwrap_err();
        assert!(!e.contains("vote-journal recovery is in progress"), "{e}");
        let _ = fs::remove_dir_all(&dir);
    }

    /// `/api/status` wallet additions: `update_pending`, the default `daemon_progress` shape,
    /// `recovery_at` from the completed wallet state file and `balance_fresh_after_recovery`
    /// (no recovery yet -> true; after recovery only a `get_balance` at/after `recovery_at`).
    #[test]
    fn summary_reports_update_pending_recovery_at_and_balance_freshness() {
        let dir = std::env::temp_dir().join(format!("z0wallet-vj-summary-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("logs")).unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("update_pending").and_then(|v| v.b()), Some(false));
        assert_eq!(j.get("recovering").and_then(|v| v.b()), Some(false));
        assert_eq!(j.get("recovery_at"), Some(&J::Null));
        assert_eq!(j.get("balance_fresh_after_recovery").and_then(|v| v.b()), Some(true));
        let dp = j.get("daemon_progress").expect("daemon_progress object");
        assert_eq!(dp.get("last_attested_epoch"), Some(&J::Null));
        assert_eq!(dp.get("last_attested_at"), Some(&J::Null));
        assert_eq!(dp.get("registration_pending").and_then(|v| v.b()), Some(false));
        assert_eq!(dp.get("last_message"), Some(&J::Null));
        fs::write(dir.join("run/update.pending"), "nonce\n").unwrap();
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("update_pending").and_then(|v| v.b()), Some(true));
        fs::remove_file(dir.join("run/update.pending")).unwrap();
        // Completed wallet recovery: recovery_at = completed_at; the cached balance stays
        // "not fresh" until a get_balance at or after that time.
        fs::create_dir_all(dir.join("run/vote-journal-recovery")).unwrap();
        fs::write(dir.join("run/vote-journal-recovery/state-wallet.json"), r#"{"v":1,"kind":"wallet","phase":"completed","completed_at":1700000000}"#).unwrap();
        w.st.lock().unwrap().balance_at = 0;
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("recovery_at").and_then(|v| v.f()), Some(1700000000.0));
        assert_eq!(j.get("balance_fresh_after_recovery").and_then(|v| v.b()), Some(false));
        w.st.lock().unwrap().balance_at = 1700000000;
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("balance_fresh_after_recovery").and_then(|v| v.b()), Some(true));
        w.st.lock().unwrap().balance_at = 1699999999;
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("balance_fresh_after_recovery").and_then(|v| v.b()), Some(false));
        // Only the wallet state file sets wallet.recovery_at; a voter recovery does not.
        fs::remove_file(dir.join("run/vote-journal-recovery/state-wallet.json")).unwrap();
        fs::write(dir.join("run/vote-journal-recovery/state-voter.json"), r#"{"v":1,"kind":"voter","phase":"completed","completed_at":1700000000}"#).unwrap();
        let j = crate::parse_json(&w.summary_json(None, None, None, "synced")).unwrap();
        assert_eq!(j.get("recovery_at"), Some(&J::Null));
        assert_eq!(j.get("balance_fresh_after_recovery").and_then(|v| v.b()), Some(true));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn daemon_progress_is_parsed_incrementally_from_the_current_daemon_log_only() {
        use std::io::Write as _;
        use crate::vote_journal::DaemonProgress;
        let dir = std::env::temp_dir().join(format!("z0wallet-vj-progress-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("logs")).unwrap();
        let log = dir.join("logs/wallet-daemon.log");
        let append = |s: &str| {
            let mut f = fs::OpenOptions::new().create(true).append(true).open(&log).unwrap();
            f.write_all(s.as_bytes()).unwrap();
        };
        // Lines from an earlier daemon run (before this run's start offset) are ignored.
        append("height 1: attested bond #9 for epoch 1 (claim 0 Z0)\n");
        let w = Arc::new(WalletMon::new(&dir));
        let start = fs::metadata(&log).unwrap().len();
        {
            let mut st = w.st.lock().unwrap();
            st.daemon_log_offset = start;
            st.daemon_progress_parsed_upto = start;
            w.poll_daemon_progress(&mut st, 100);
            assert_eq!(st.daemon_progress, DaemonProgress::default(), "lines before the start offset are not this daemon's");
        }
        // A registration note sets registration_pending and the short message.
        append("height 50: bond #1 key period 5: node refused the registration\n");
        let len1 = fs::metadata(&log).unwrap().len();
        {
            let mut st = w.st.lock().unwrap();
            w.poll_daemon_progress(&mut st, 200);
            assert!(st.daemon_progress.registration_pending);
            assert_eq!(st.daemon_progress.last_message.as_deref(), Some("height 50: bond #1 key period 5: node refused the registration"));
            assert_eq!(st.daemon_progress.last_attested_epoch, None);
            assert_eq!(st.daemon_progress_parsed_upto, len1);
        }
        // A partially written line (no newline yet) is not consumed until it is complete.
        append("height 51: attested bond #1 for epoch 2 (clai");
        {
            let mut st = w.st.lock().unwrap();
            w.poll_daemon_progress(&mut st, 210);
            assert_eq!(st.daemon_progress.last_attested_epoch, None);
            assert_eq!(st.daemon_progress_parsed_upto, len1, "the partial line stays unread");
        }
        append("m 0.5 Z0)\n");
        let len2 = fs::metadata(&log).unwrap().len();
        {
            let mut st = w.st.lock().unwrap();
            w.poll_daemon_progress(&mut st, 220);
            assert_eq!(st.daemon_progress.last_attested_epoch, Some(2));
            assert_eq!(st.daemon_progress.last_attested_at, Some(220));
            assert!(!st.daemon_progress.registration_pending, "an attested line clears the pending note");
            assert_eq!(st.daemon_progress.last_message.as_deref(), Some("height 51: attested bond #1 for epoch 2 (claim 0.5 Z0)"));
            assert_eq!(st.daemon_progress_parsed_upto, len2);
            // Reading again with no new bytes is a no-op (same observation time kept).
            w.poll_daemon_progress(&mut st, 999);
            assert_eq!(st.daemon_progress.last_attested_at, Some(220));
        }
        // A plain progress line updates last_message only.
        append("height 60: bond #1 vote: voted\n");
        {
            let mut st = w.st.lock().unwrap();
            w.poll_daemon_progress(&mut st, 230);
            assert_eq!(st.daemon_progress.last_message.as_deref(), Some("height 60: bond #1 vote: voted"));
            assert_eq!(st.daemon_progress.last_attested_epoch, Some(2));
            assert_eq!(st.daemon_progress.last_attested_at, Some(220));
        }
        // Long messages are truncated for display.
        append(&format!("height 61: bond #1 epoch 9: {}\n", "x".repeat(400)));
        {
            let mut st = w.st.lock().unwrap();
            w.poll_daemon_progress(&mut st, 240);
            assert_eq!(st.daemon_progress.last_message.as_ref().map(|m| m.chars().count()), Some(160));
            assert!(!st.daemon_progress.registration_pending);
        }
        // A literal "not registered by this installation" line sets registration_pending.
        append("height 62: bond #1 vote: not registered by this installation\n");
        {
            let mut st = w.st.lock().unwrap();
            w.poll_daemon_progress(&mut st, 250);
            assert!(st.daemon_progress.registration_pending);
            assert_eq!(st.daemon_progress.last_message.as_deref(), Some("height 62: bond #1 vote: not registered by this installation"));
        }
        // Stopping the daemon resets the observation and the offsets.
        {
            let mut st = w.st.lock().unwrap();
            w.stop_daemon(&mut st);
            assert_eq!(st.daemon_progress, DaemonProgress::default());
            assert_eq!((st.daemon_log_offset, st.daemon_progress_parsed_upto), (0, 0));
        }
        // A truncated/rotated log restarts cleanly from the new content.
        fs::write(&log, "height 7: attested bond #1 for epoch 3 (claim 0 Z0)\n").unwrap();
        {
            let mut st = w.st.lock().unwrap();
            st.daemon_log_offset = 500;
            st.daemon_progress_parsed_upto = 500;
            w.poll_daemon_progress(&mut st, 300);
            assert_eq!(st.daemon_progress.last_attested_epoch, Some(3));
            assert_eq!(st.daemon_progress.last_attested_at, Some(300));
            assert_eq!(st.daemon_log_offset, 0);
            assert_eq!(st.daemon_progress_parsed_upto, fs::metadata(&log).unwrap().len());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn vote_journal_helper_responses_map_results_failures_and_never_leak() {
        use crate::vote_journal::{helper_failure_message, HelperRun};
        let ok_json = crate::parse_json(r#"{"v":1,"ok":true,"kind":"wallet","status":"migrated","records":3,"floor":12,"old_digest":"aa","new_digest":"bb","aside":"created","resumed":false,"at":77}"#).unwrap();
        let ok = HelperRun { json: Some(ok_json), ok: true, exit: Some(0), failure: None };
        let r = crate::parse_json(&recover_result_json("wallet", &ok, J::Null, J::Null)).unwrap();
        assert_eq!(r.get("ok").and_then(|v| v.b()), Some(true));
        assert_eq!(r.get("error"), Some(&J::Null));
        assert_eq!(r.get("code"), Some(&J::Null));
        assert_eq!(r.get("kind").and_then(|v| v.s()), Some("wallet"));
        assert_eq!(r.get("result").and_then(|x| x.get("status")).and_then(|v| v.s()), Some("migrated"));
        assert!(r.get("wallet").is_some() && r.get("voter").is_some());
        let p = crate::parse_json(&prepare_result_json("voter", &ok)).unwrap();
        assert_eq!(p.get("ok").and_then(|v| v.b()), Some(true));
        assert_eq!(p.get("kind").and_then(|v| v.s()), Some("voter"));
        assert!(p.get("result").is_some() && p.get("error").is_some());
        assert!(p.get("wallet").is_none(), "the prepare response has the contract shape only");
        // Helper refusal: the helper's own short code/message, result kept.
        let blocked_json = crate::parse_json(r#"{"v":1,"ok":false,"kind":"wallet","status":"blocked","error":{"code":"stale_history","message":"This voting history is behind the chain."},"details":{"records":3,"floor":12,"phase":null}}"#).unwrap();
        let blocked = HelperRun { json: Some(blocked_json), ok: false, exit: Some(1), failure: None };
        let r = crate::parse_json(&recover_result_json("wallet", &blocked, J::Null, J::Null)).unwrap();
        assert_eq!(r.get("ok").and_then(|v| v.b()), Some(false));
        assert_eq!(r.get("code").and_then(|v| v.s()), Some("stale_history"));
        assert_eq!(r.get("error").and_then(|v| v.s()), Some("This voting history is behind the chain."));
        assert_eq!(r.get("result").and_then(|x| x.get("error")).and_then(|e| e.get("code")).and_then(|v| v.s()), Some("stale_history"));
        // Spawn/timeout/parse failures: result null, fixed short error, code = failure kind.
        for f in ["spawn_failed", "timeout", "usage_error", "invalid_output"] {
            let run = HelperRun { json: None, ok: false, exit: None, failure: Some(f) };
            let r = crate::parse_json(&recover_result_json("voter", &run, J::Null, J::Null)).unwrap();
            assert_eq!(r.get("ok").and_then(|v| v.b()), Some(false));
            assert_eq!(r.get("result"), Some(&J::Null));
            assert_eq!(r.get("error").and_then(|v| v.s()), Some(helper_failure_message(f)));
            assert_eq!(r.get("code").and_then(|v| v.s()), Some(f));
            let p = crate::parse_json(&prepare_result_json("voter", &run)).unwrap();
            assert_eq!(p.get("result"), Some(&J::Null));
            assert_eq!(p.get("error").and_then(|v| v.s()), Some(helper_failure_message(f)));
        }
        // Refusal shape.
        let r = crate::parse_json(&refusal_json(Some("wallet"), "confirmation_required", "confirm first")).unwrap();
        assert_eq!(r.get("ok").and_then(|v| v.b()), Some(false));
        assert_eq!(r.get("result"), Some(&J::Null));
        assert_eq!(r.get("error").and_then(|v| v.s()), Some("confirm first"));
        assert_eq!(r.get("code").and_then(|v| v.s()), Some("confirmation_required"));
        assert_eq!(r.get("kind").and_then(|v| v.s()), Some("wallet"));
        assert_eq!(refusal_json(None, "invalid_request", "x").contains("\"kind\":null"), true);
    }

    #[test]
    fn wallet_sync_fresh_requires_recent_success_and_no_error() {
        let dir = std::env::temp_dir().join(format!("z0wallet-vj-syncfresh-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        let w = WalletMon::new(&dir);
        let mut st = w.st.lock().unwrap();
        let nowu = 1_000_000u64;
        st.sync_error = None;
        st.synced_unix = Some(nowu - 10);
        assert!(wallet_sync_fresh(&st, nowu));
        st.synced_unix = Some(nowu - STALE_SYNC_SECS);
        assert!(wallet_sync_fresh(&st, nowu), "exactly STALE_SYNC_SECS is still fresh");
        st.synced_unix = Some(nowu - STALE_SYNC_SECS - 1);
        assert!(!wallet_sync_fresh(&st, nowu));
        st.synced_unix = Some(0);
        assert!(!wallet_sync_fresh(&st, nowu));
        st.synced_unix = None;
        assert!(!wallet_sync_fresh(&st, nowu));
        st.synced_unix = Some(nowu);
        st.sync_error = Some("bad data".into());
        assert!(!wallet_sync_fresh(&st, nowu), "an active sync error is never fresh");
        st.sync_error = Some(String::new());
        assert!(wallet_sync_fresh(&st, nowu), "an empty sync_error is no error");
        drop(st);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn vote_journal_probe_cache_spawns_once_until_forced_or_the_key_changes() {
        let d = std::env::temp_dir().join(format!("z0wallet-vj-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("run")).unwrap();
        fs::create_dir_all(d.join("data/wallet")).unwrap();
        fs::create_dir_all(d.join("data/voter")).unwrap();
        let stub = r#"#!/bin/sh
d="@DIR@"
echo x >> "$d/run/probe-count"
printf '%s\n' '{"v":1,"kind":"wallet","status":"ok","confirmed":false,"reason":"","size":1,"records":0,"floor":null,"bond_tagged":0,"untagged":0,"chain_matches":true,"host_state":"matches","writer_locked":false,"digest":null,"aside":{"present":false,"status":"absent","identical_to_live":null,"host_state":null,"records":null,"floor":null,"digest":null},"checked_at":1}'
printf '%s\n' '{"v":1,"kind":"voter","status":"ok","confirmed":false,"reason":"","size":1,"records":0,"floor":null,"bond_tagged":0,"untagged":0,"chain_matches":true,"host_state":"matches","writer_locked":false,"digest":null,"aside":{"present":false,"status":"absent","identical_to_live":null,"host_state":null,"records":null,"floor":null,"digest":null},"checked_at":1}'
exit 0
"#
        .replace("@DIR@", &d.to_string_lossy());
        write_sh_stub(&d, &stub);
        let w = Arc::new(WalletMon::new(&d));
        let count = || fs::read_to_string(d.join("run/probe-count")).map(|s| s.lines().count()).unwrap_or(0);
        let chain = "a".repeat(64);
        let a = w.vote_journal_status(Some(&chain), false, false);
        assert_eq!(count(), 1, "first status runs the probe once");
        let b = w.vote_journal_status(Some(&chain), false, false);
        assert_eq!(count(), 1, "the cached probe is reused while the key and TTL hold");
        assert_eq!(a, b);
        let ja = crate::parse_json(&a).unwrap();
        assert_eq!(ja.get("ok").and_then(|v| v.b()), Some(true));
        assert_eq!(ja.get("wallet").and_then(|x| x.get("status")).and_then(|v| v.s()), Some("ok"));
        assert_eq!(ja.get("voter").and_then(|x| x.get("status")).and_then(|v| v.s()), Some("ok"));
        assert_eq!(ja.get("backup").and_then(|x| x.get("last")), Some(&J::Null));
        // Forced refresh (POST status {"refresh":true}) re-probes.
        w.vote_journal_status(Some(&chain), false, true);
        assert_eq!(count(), 2);
        // A journal size change alters the key -> new probe.
        fs::write(d.join("data/wallet/z0-wallet.votes"), "journal").unwrap();
        w.vote_journal_status(Some(&chain), false, false);
        assert_eq!(count(), 3);
        w.vote_journal_status(Some(&chain), false, false);
        assert_eq!(count(), 3, "the new key is cached too");
        // The voter_running flag is part of the key.
        w.vote_journal_status(Some(&chain), true, false);
        assert_eq!(count(), 4);
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn vote_journal_recover_unix_stub_passes_passphrase_only_to_the_child_and_parses_success() {
        let (w, dir) = vj_ready_wallet("vj-unix-recover");
        let stub = r#"#!/bin/sh
d="@DIR@"
for a in "$@"; do case "$a" in vote-journal-status|vote-journal-migrate) sub="$a";; esac; done
if [ "$sub" = "vote-journal-status" ]; then
  printf '%s\n' "$@" > "$d/run/status-argv.txt"
  printf '%s\n' '{"v":1,"kind":"wallet","status":"host_mismatch","confirmed":true,"reason":"","size":9,"records":1,"floor":2,"bond_tagged":1,"untagged":0,"chain_matches":true,"host_state":"differs","writer_locked":false,"digest":"@DIGEST@","aside":{"present":false,"status":"absent","identical_to_live":null,"host_state":null,"records":null,"floor":null,"digest":null},"checked_at":99}'
  printf '%s\n' '{"v":1,"kind":"voter","status":"ok","confirmed":false,"reason":"","size":9,"records":1,"floor":null,"bond_tagged":1,"untagged":0,"chain_matches":true,"host_state":"matches","writer_locked":false,"digest":null,"aside":{"present":false,"status":"absent","identical_to_live":null,"host_state":null,"records":null,"floor":null,"digest":null},"checked_at":99}'
  exit 0
fi
printf '%s\n' "$@" > "$d/run/migrate-argv.txt"
printf '%s' "${Z0_WALLET_PASSPHRASE-unset}" > "$d/run/migrate-pass.txt"
echo '{"v":1,"ok":true,"kind":"wallet","status":"migrated","records":3,"floor":12,"old_digest":"@DIGEST@","new_digest":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","new_installation":"cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc","aside":"created","resumed":false,"at":77,"continuity":{"mode":"node","checked_periods":3,"unchecked_periods":0,"links_checked":2}}'
exit 0
"#
        .replace("@DIR@", &dir.to_string_lossy())
        .replace("@DIGEST@", VJ_DIGEST);
        write_sh_stub(&dir, &stub);
        let resp = w.vote_journal_recover(&vj_recover_body("wallet", VJ_DIGEST, true), Some(VJ_CHAIN), false);
        assert!(!resp.contains("password123"), "{resp}");
        let r = crate::parse_json(&resp).unwrap();
        assert_eq!(r.get("ok").and_then(|v| v.b()), Some(true), "{resp}");
        assert_eq!(r.get("error"), Some(&J::Null));
        assert_eq!(r.get("result").and_then(|x| x.get("status")).and_then(|v| v.s()), Some("migrated"));
        assert_eq!(r.get("result").and_then(|x| x.get("old_digest")).and_then(|v| v.s()), Some(VJ_DIGEST));
        // Fresh probe after the recovery (forced): the wallet journal is now the stub's object.
        assert_eq!(r.get("wallet").and_then(|x| x.get("status")).and_then(|v| v.s()), Some("host_mismatch"));
        assert_eq!(r.get("wallet").and_then(|x| x.get("recoverable")).and_then(|v| v.b()), Some(true));
        assert_eq!(r.get("voter").and_then(|x| x.get("status")).and_then(|v| v.s()), Some("ok"));
        // The child received the passphrase only in its own environment.
        assert_eq!(fs::read_to_string(dir.join("run/migrate-pass.txt")).unwrap(), "password123");
        // Exact helper argv (wallet kind): global wallet + passphrase-env first, then the
        // contract flags with the local node options and the confirmation.
        let argv: Vec<String> = fs::read_to_string(dir.join("run/migrate-argv.txt")).unwrap().lines().map(|s| s.to_string()).collect();
        let want: Vec<String> = vec![
            "--wallet".into(),
            dir.join("data/wallet/z0-wallet.json").to_string_lossy().to_string(),
            "--passphrase-env".into(),
            "Z0_WALLET_PASSPHRASE".into(),
            "vote-journal-migrate".into(),
            "--kind".into(),
            "wallet".into(),
            "--journal".into(),
            dir.join("data/wallet/z0-wallet.votes").to_string_lossy().to_string(),
            "--chain".into(),
            VJ_CHAIN.into(),
            "--expect-digest".into(),
            VJ_DIGEST.into(),
            "--state-dir".into(),
            dir.join("run/vote-journal-recovery").to_string_lossy().to_string(),
            "--confirm-previous-stopped".into(),
            "--node".into(),
            "http://127.0.0.1:9930".into(),
            "--token-file".into(),
            dir.join("data/rpc-token").to_string_lossy().to_string(),
        ];
        assert_eq!(argv, want);
        assert!(!w.st.lock().unwrap().recovering);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn vote_journal_recover_unix_stub_retries_writer_locked_then_accepts_the_verdict() {
        let (w, dir) = vj_ready_wallet("vj-unix-retry");
        let stub = r#"#!/bin/sh
d="@DIR@"
for a in "$@"; do case "$a" in vote-journal-status|vote-journal-migrate) sub="$a";; esac; done
if [ "$sub" = "vote-journal-status" ]; then
  printf '%s\n' '{"v":1,"kind":"wallet","status":"unavailable_probe_fixture","confirmed":false,"reason":"","size":1,"records":0,"floor":null,"bond_tagged":0,"untagged":0,"chain_matches":null,"host_state":null,"writer_locked":false,"digest":null,"aside":{"present":false,"status":"absent","identical_to_live":null,"host_state":null,"records":null,"floor":null,"digest":null},"checked_at":1}'
  exit 0
fi
n=$(cat "$d/run/migrate-count" 2>/dev/null || echo 0)
n=$((n+1))
echo "$n" > "$d/run/migrate-count"
if [ "$n" -le "@LOCKED@" ]; then
  echo '{"v":1,"ok":false,"kind":"wallet","status":"blocked","error":{"code":"writer_locked","message":"The voting service is still using this history. Stop it and try again."},"details":{"records":null,"floor":null,"phase":null}}'
  exit 1
fi
echo '{"v":1,"ok":true,"kind":"wallet","status":"migrated","records":3,"floor":12,"old_digest":"@DIGEST@","new_digest":"bb","new_installation":"cc","aside":"created","resumed":false,"at":77,"continuity":{"mode":"node","checked_periods":3,"unchecked_periods":0,"links_checked":2}}'
exit 0
"#;
        // Always writer_locked -> 1 attempt + 4 retries (5 invocations, 4 * 250 ms apart).
        let stub_99 = stub.replace("@DIR@", &dir.to_string_lossy()).replace("@LOCKED@", "99").replace("@DIGEST@", VJ_DIGEST);
        let bin_path = write_sh_stub(&dir, &stub_99);
        let t0 = Instant::now();
        let resp = w.vote_journal_recover(&vj_recover_body("wallet", VJ_DIGEST, true), Some(VJ_CHAIN), false);
        let elapsed = t0.elapsed();
        let r = crate::parse_json(&resp).unwrap();
        assert_eq!(r.get("ok").and_then(|v| v.b()), Some(false));
        assert_eq!(vj_code(&r).as_deref(), Some("writer_locked"));
        assert_eq!(r.get("error").and_then(|v| v.s()), Some("The voting service is still using this history. Stop it and try again."));
        assert_eq!(r.get("result").and_then(|x| x.get("status")).and_then(|v| v.s()), Some("blocked"));
        assert_eq!(r.get("result").and_then(|x| x.get("error")).and_then(|e| e.get("code")).and_then(|v| v.s()), Some("writer_locked"));
        assert_eq!(fs::read_to_string(dir.join("run/migrate-count")).unwrap().trim(), "5", "the helper is retried up to 4 times while writer_locked");
        assert!(elapsed >= Duration::from_millis(950), "the retries wait about 250 ms apart: {elapsed:?}");
        assert!(!w.st.lock().unwrap().recovering);
        // Locks clear after two refusals: the third attempt succeeds and the retry loop stops.
        fs::remove_file(dir.join("run/migrate-count")).unwrap();
        fs::write(&bin_path, stub.replace("@DIR@", &dir.to_string_lossy()).replace("@LOCKED@", "2").replace("@DIGEST@", VJ_DIGEST)).unwrap();
        let resp = w.vote_journal_recover(&vj_recover_body("wallet", VJ_DIGEST, true), Some(VJ_CHAIN), false);
        let r = crate::parse_json(&resp).unwrap();
        assert_eq!(r.get("ok").and_then(|v| v.b()), Some(true), "{resp}");
        assert_eq!(r.get("result").and_then(|x| x.get("status")).and_then(|v| v.s()), Some("migrated"));
        assert_eq!(fs::read_to_string(dir.join("run/migrate-count")).unwrap().trim(), "3");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn vote_journal_prepare_unix_stub_runs_prepare_only_for_wallet_and_voter() {
        let (w, dir) = vj_ready_wallet("vj-unix-prepare");
        fs::create_dir_all(dir.join("data/voter")).unwrap();
        fs::write(dir.join("data/voter/voter.json"), format!(r#"{{"chain_id":"{VJ_VOTER_CHAIN}"}}"#)).unwrap();
        let stub = r#"#!/bin/sh
d="@DIR@"
for a in "$@"; do case "$a" in vote-journal-status|vote-journal-migrate) sub="$a";; esac; done
if [ "$sub" = "vote-journal-status" ]; then
  printf '%s\n' '{"v":1,"kind":"wallet","status":"host_mismatch","confirmed":true,"reason":"","size":9,"records":1,"floor":2,"bond_tagged":1,"untagged":0,"chain_matches":true,"host_state":"differs","writer_locked":false,"digest":"@DIGEST@","aside":{"present":false,"status":"absent","identical_to_live":null,"host_state":null,"records":null,"floor":null,"digest":null},"checked_at":99}'
  printf '%s\n' '{"v":1,"kind":"voter","status":"host_mismatch","confirmed":true,"reason":"","size":9,"records":1,"floor":2,"bond_tagged":1,"untagged":0,"chain_matches":true,"host_state":"differs","writer_locked":false,"digest":"@DIGEST@","aside":{"present":false,"status":"absent","identical_to_live":null,"host_state":null,"records":null,"floor":null,"digest":null},"checked_at":99}'
  exit 0
fi
n=$(cat "$d/run/prep-count" 2>/dev/null || echo 0); n=$((n+1)); echo "$n" > "$d/run/prep-count"
kind=""; prev=""; for a in "$@"; do [ "$prev" = "--kind" ] && kind="$a"; prev="$a"; done
printf '%s\n' "$@" > "$d/run/prep-argv-$kind.txt"
printf '%s' "${Z0_WALLET_PASSPHRASE-unset}" > "$d/run/prep-pass-$kind.txt"
echo "{\"v\":1,\"ok\":true,\"kind\":\"$kind\",\"status\":\"prepared\",\"would\":\"migrate\",\"records\":3,\"floor\":12,\"digest\":\"@DIGEST@\",\"writer_locked\":false,\"continuity\":{\"mode\":\"node\"},\"at\":5}"
exit 0
"#
        .replace("@DIR@", &dir.to_string_lossy())
        .replace("@DIGEST@", VJ_DIGEST);
        write_sh_stub(&dir, &stub);
        // Wallet prepare: unlocked + node up; no fresh window required (fresh_until = 0).
        w.st.lock().unwrap().fresh_until = 0;
        let r = crate::parse_json(&w.vote_journal_prepare(&crate::parse_json(r#"{"kind":"wallet"}"#).unwrap(), true, Some(VJ_CHAIN), false)).unwrap();
        assert_eq!(r.get("ok").and_then(|v| v.b()), Some(true), "{r:?}");
        assert_eq!(r.get("kind").and_then(|v| v.s()), Some("wallet"));
        assert_eq!(r.get("error"), Some(&J::Null));
        assert_eq!(r.get("result").and_then(|x| x.get("status")).and_then(|v| v.s()), Some("prepared"));
        let argv: Vec<String> = fs::read_to_string(dir.join("run/prep-argv-wallet.txt")).unwrap().lines().map(|s| s.to_string()).collect();
        assert!(argv.contains(&"--prepare-only".to_string()), "{argv:?}");
        assert!(!argv.contains(&"--confirm-previous-stopped".to_string()), "prepare never needs the confirmation");
        assert!(argv.contains(&"--wallet".to_string()) && argv.contains(&"--passphrase-env".to_string()));
        assert!(argv.contains(&"--node".to_string()) && argv.contains(&"--token-file".to_string()));
        assert_eq!(argv.iter().position(|x| x == "vote-journal-migrate"), Some(4));
        assert_eq!(fs::read_to_string(dir.join("run/prep-pass-wallet.txt")).unwrap(), "password123");
        let last = argv.iter().position(|x| x == "--expect-digest").map(|i| argv[i + 1].clone());
        assert_eq!(last.as_deref(), Some(VJ_DIGEST), "prepare binds the reviewed live digest");
        // Wallet prepare refusals: locked wallet, node down.
        w.st.lock().unwrap().pass = None;
        let r = crate::parse_json(&w.vote_journal_prepare(&crate::parse_json(r#"{"kind":"wallet"}"#).unwrap(), true, Some(VJ_CHAIN), false)).unwrap();
        assert_eq!(vj_code(&r).as_deref(), Some("wallet_locked"));
        w.st.lock().unwrap().pass = Some(SecretBytes::new(b"password123".to_vec()));
        let r = crate::parse_json(&w.vote_journal_prepare(&crate::parse_json(r#"{"kind":"wallet"}"#).unwrap(), false, Some(VJ_CHAIN), false)).unwrap();
        assert_eq!(vj_code(&r).as_deref(), Some("node_unavailable"));
        // Voter prepare: node up, epoch parameters from the stored status values, no passphrase.
        w.note_vote_params(Some(2880), Some(60));
        w.st.lock().unwrap().pass = None; // voter prepare does not need the wallet passphrase
        let r = crate::parse_json(&w.vote_journal_prepare(&crate::parse_json(r#"{"kind":"voter"}"#).unwrap(), true, Some(VJ_CHAIN), false)).unwrap();
        assert_eq!(r.get("ok").and_then(|v| v.b()), Some(true), "{r:?}");
        assert_eq!(r.get("kind").and_then(|v| v.s()), Some("voter"));
        let vargv: Vec<String> = fs::read_to_string(dir.join("run/prep-argv-voter.txt")).unwrap().lines().map(|s| s.to_string()).collect();
        assert!(vargv.contains(&"--prepare-only".to_string()) && !vargv.contains(&"--confirm-previous-stopped".to_string()));
        assert!(vargv.contains(&"--voter-dir".to_string()) && vargv.contains(&"--node".to_string()));
        assert!(!vargv.contains(&"--wallet".to_string()) && !vargv.contains(&"--passphrase-env".to_string()));
        let arg_after = |flag: &str| vargv.iter().position(|x| x == flag).map(|i| vargv[i + 1].clone());
        assert_eq!(arg_after("--epoch-blocks").as_deref(), Some("2880"));
        assert_eq!(arg_after("--key-period-blocks").as_deref(), Some("60"));
        assert_eq!(arg_after("--chain").as_deref(), Some(VJ_VOTER_CHAIN), "voter.json chain_id wins for the voter helper");
        assert_eq!(arg_after("--expect-digest").as_deref(), Some(VJ_DIGEST));
        assert_eq!(fs::read_to_string(dir.join("run/prep-pass-voter.txt")).unwrap(), "unset", "no passphrase reaches a voter helper");
        // Voter prepare needs the node.
        let r = crate::parse_json(&w.vote_journal_prepare(&crate::parse_json(r#"{"kind":"voter"}"#).unwrap(), false, Some(VJ_CHAIN), false)).unwrap();
        assert_eq!(vj_code(&r).as_deref(), Some("node_unavailable"));
        let _ = fs::remove_dir_all(&dir);
    }

    // ---------------------------------------------------------------------------------------
    // v3.2.0 Phase 1: live-balance enrolment (isolated watch-only wallet under data/watch/)
    // ---------------------------------------------------------------------------------------

    const WATCH_TEST_PASS: &str = "abababababababababababababababababababababababababababababababab";

    fn v2_header(salt: &str, network: &str) -> String {
        format!(
            r#"{{"format":"z0-wallet","version":2,"network":"{network}","kdf":"argon2id-v19","m_cost_kib":65536,"t_cost":3,"p_cost":1,"salt":"{salt}","nonce":"000102030405060708090a0b","ciphertext":"00"}}"#
        )
    }

    fn enrol_fixture(tag: &str) -> (Arc<WalletMon>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("z0wallet-enrol-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("run")).unwrap();
        fs::create_dir_all(dir.join("data/wallet")).unwrap();
        fs::create_dir_all(dir.join("data/watch")).unwrap();
        fs::write(dir.join("data/wallet/z0-wallet.json"), v2_header("00112233445566778899aabbccddeeff", "z0-main")).unwrap();
        fs::write(dir.join("run/wallet.mode"), "full\n").unwrap();
        fs::write(dir.join("data/rpc-token"), "nodetoken0123456789abcdef\n").unwrap();
        let w = Arc::new(WalletMon::new(&dir));
        (w, dir)
    }

    /// Previous watch material: the wipe during a real enrolment must remove all of it except
    /// `run/watch.sealed` (owned by the device ViewVault).
    fn plant_watch_material(dir: &Path) {
        fs::create_dir_all(dir.join("data/watch")).unwrap();
        fs::write(dir.join("data/watch/z0-wallet.json"), "OLD-WATCH-WALLET").unwrap();
        fs::write(dir.join("data/watch/z0-wallet.json.tmp-1"), "OLD-TMP").unwrap();
        fs::write(dir.join("run/watch.snapshot.json"), "OLD-SNAPSHOT").unwrap();
        fs::write(dir.join("run/watch.scan.json"), "OLD-SCAN").unwrap();
        fs::write(dir.join("run/watch-rpc-token"), "oldwatchrpctoken0123456789abcdef").unwrap();
        fs::write(dir.join("run/watch.sealed"), "SEALED-OWNED-BY-VIEWVAULT").unwrap();
    }

    fn secret_files(dir: &Path) -> Vec<String> {
        fs::read_dir(dir.join("run/secrets"))
            .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect())
            .unwrap_or_default()
    }

    fn arm_fresh(w: &Arc<WalletMon>) {
        let mut st = w.st.lock().unwrap();
        st.pass = Some(SecretBytes::new(b"password123".to_vec()));
        st.last_activity = now();
        st.fresh_until = now() + FRESH_SECS;
    }

    #[test]
    fn watch_enrol_helpers_birthday_parsing_and_cmdline_classification() {
        // Passphrase shape: exactly 64 lowercase hex characters, nothing else.
        assert!(valid_watch_passphrase(WATCH_TEST_PASS));
        assert!(valid_watch_passphrase(&"0123456789abcdef".repeat(4)));
        for bad in ["", "abc", &"a".repeat(63), &"a".repeat(65), &"AB".repeat(32), &"g".repeat(64), &format!("{} ", "a".repeat(64))] {
            assert!(!valid_watch_passphrase(bad), "must reject {bad:?}");
        }
        // Birthday selection: recorded birthday file > lowest incoming height - 1; an empty
        // history starts at the hot wallet's OWN scan tip (result.height), never blindly at the
        // node height (review fix: notes already on chain below the node tip that the hot wallet
        // has not scanned yet would be missed and a Live/Green balance would understate funds).
        // Clamped to [1, min(wallet_tip, node_height)].
        let hist = |min: Option<u64>, tip: Option<u64>| Some(WatchHistory { min_incoming: min, wallet_tip: tip });
        assert_eq!(watch_pick_birthday(Some(500), None, 1000), Some(500));
        assert_eq!(watch_pick_birthday(Some(500), hist(Some(57), Some(1000)), 1000), Some(500), "the recorded birthday wins over the transfer list");
        assert_eq!(watch_pick_birthday(Some(5000), None, 1000), Some(1000), "clamped to the node height");
        assert_eq!(watch_pick_birthday(Some(0), None, 1000), Some(1), "floor 1");
        assert_eq!(watch_pick_birthday(None, hist(Some(57), Some(1000)), 1000), Some(56), "lowest incoming height minus one");
        assert_eq!(watch_pick_birthday(None, hist(Some(1), Some(1000)), 1000), Some(1), "floor 1");
        assert_eq!(watch_pick_birthday(None, hist(Some(1001), Some(1200)), 1000), Some(1000), "clamped to node height");
        assert_eq!(watch_pick_birthday(None, hist(None, Some(800)), 1000), Some(800), "empty history starts at the hot wallet's own scan tip, not the node height");
        assert_eq!(watch_pick_birthday(None, hist(None, Some(800)), 500), Some(500), "wallet tip above node height is clamped to the node height");
        assert_eq!(watch_pick_birthday(None, hist(None, Some(0)), 1000), Some(1), "wallet tip 0 floors at 1");
        assert_eq!(watch_pick_birthday(None, hist(None, None), 1000), None, "empty history without a wallet tip: never guess node height");
        assert_eq!(watch_pick_birthday(None, None, 1000), None, "no history: never guess");
        assert_eq!(watch_pick_birthday(Some(7), None, 0), Some(1), "degenerate node height still floors at 1");
        // get_transfers reply parsing (hot wallet history: lowest incoming height + scan tip).
        let l = |s: &str| crate::parse_json(s).unwrap();
        assert_eq!(watch_parse_history(&l(r#"{"result":{"transfers":[{"height":1200},{"height":700},{"height":900}],"height":1000}}"#)), Ok(WatchHistory { min_incoming: Some(700), wallet_tip: Some(1000) }));
        assert_eq!(watch_parse_history(&l(r#"{"result":{"transfers":[{"height":null},{"height":42}],"height":1000}}"#)), Ok(WatchHistory { min_incoming: Some(42), wallet_tip: Some(1000) }));
        assert_eq!(watch_parse_history(&l(r#"{"result":{"transfers":[],"height":1000}}"#)), Ok(WatchHistory { min_incoming: None, wallet_tip: Some(1000) }));
        assert_eq!(watch_parse_history(&l(r#"{"result":{"transfers":[]}}"#)), Ok(WatchHistory { min_incoming: None, wallet_tip: None }));
        assert!(watch_parse_history(&l(r#"{"error":"wallet is syncing"}"#)).is_err());
        assert!(watch_parse_history(&l(r#"{"result":{"transfers":[{"height":"x"}]}}"#)).is_err());
        assert!(watch_parse_history(&l(r#"{"result":{"transfers":[{"height":-1}]}}"#)).is_err());
        assert!(watch_parse_history(&l(r#"{"result":{"transfers":[],"height":"x"}}"#)).is_err());
        assert!(watch_parse_history(&l(r#"{"result":{}}"#)).is_err());
        // Fingerprint comes only from the public create-watch line and is sanitized.
        assert_eq!(watch_fingerprint_from_stdout("watch-only wallet /x/data/watch/z0-wallet.json on z0-main; fingerprint abcd1234ef\n"), Some("abcd1234ef".into()));
        assert_eq!(watch_fingerprint_from_stdout("nothing to see here"), None);
        assert_eq!(watch_fingerprint_from_stdout("no fingerprint here"), None);
        assert_eq!(watch_fingerprint_from_stdout("fingerprint abc<def>\"' ; rm"), Some("abc".into()), "only a safe token prefix is kept");
        // Orphan cleanup classification: watch-only processes are never the signing wallet.
        let hot = "/base/data/wallet/z0-wallet.json";
        let hot_rpc: Vec<String> = vec!["z0-wallet-rpc".into(), "--wallet".into(), hot.into(), "--token-file".into(), "/base/run/wallet-rpc-token".into()];
        assert!(cmdline_is_hot_wallet(&hot_rpc, hot));
        let hot_export: Vec<String> = vec!["z0-wallet".into(), "--wallet".into(), hot.into(), "export-view-key".into(), "--out".into(), "/tmp/vk.json".into(), "--full".into()];
        assert!(cmdline_is_hot_wallet(&hot_export, hot));
        let watch_rpc: Vec<String> = vec!["z0-wallet-rpc".into(), "--wallet".into(), "/base/data/watch/z0-wallet.json".into(), "--token-file".into(), "/base/run/watch-rpc-token".into()];
        assert!(!cmdline_is_hot_wallet(&watch_rpc, hot));
        let watch_create: Vec<String> = vec!["z0-wallet".into(), "--wallet".into(), "/base/data/watch/z0-wallet.json".into(), "--passphrase-file".into(), "/base/run/secrets/watchpass-1.txt".into(), "create-watch".into()];
        assert!(!cmdline_is_hot_wallet(&watch_create, hot));
        let other_wallet: Vec<String> = vec!["z0-wallet".into(), "--wallet".into(), "/elsewhere/data/wallet/z0-wallet.json".into(), "balance".into()];
        assert!(!cmdline_is_hot_wallet(&other_wallet, hot));
        assert!(!cmdline_is_hot_wallet(&hot_rpc, ""));
        // Header / view-key file checks.
        let dir = std::env::temp_dir().join(format!("z0wallet-enrol-helper-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let hdr = dir.join("w.json");
        fs::write(&hdr, v2_header("aabbcc", "z0-main")).unwrap();
        assert_eq!(wallet_header_network(&hdr), Ok("z0-main".to_string()));
        fs::write(&hdr, r#"{"format":"z0-wallet","version":1,"network":"z0-main","salt":"aa"}"#).unwrap();
        assert!(wallet_header_network(&hdr).is_err(), "v1 header rejected");
        fs::write(&hdr, r#"{"format":"z0-wallet","version":2,"network":"z0-main"}"#).unwrap();
        assert!(wallet_header_network(&hdr).is_err(), "missing salt rejected");
        fs::write(&hdr, r#"{"format":"z0-wallet","version":2,"network":"Z0 Main!","salt":"aa"}"#).unwrap();
        assert!(wallet_header_network(&hdr).is_err(), "bad network rejected");
        assert!(wallet_header_network(&dir.join("missing.json")).is_err());
        let vk = dir.join("vk.json");
        fs::write(&vk, r#"{"format":"z0-view-key","version":1,"network":"z0-main","level":"full","primary":"SECRET"}"#).unwrap();
        assert!(view_key_file_is_full(&vk));
        fs::write(&vk, r#"{"format":"z0-view-key","version":1,"network":"z0-main","level":"incoming"}"#).unwrap();
        assert!(!view_key_file_is_full(&vk), "incoming-only view key is not accepted");
        fs::write(&vk, "not json").unwrap();
        assert!(!view_key_file_is_full(&vk));
        assert!(!view_key_file_is_full(&dir.join("missing.json")));
        // Error summaries: path-redacted, bounded, never a secret.
        let err = format!("error: cannot open {}/data/wallet/z0-wallet.json: boom\nsecond line", dir.to_string_lossy());
        let s = cli_error_summary(&dir, "", &err, Some(1), false, "view-key export");
        assert!(s.starts_with("view-key export failed (exit 1): "), "{s}");
        assert!(s.contains("<base>/data/wallet/z0-wallet.json") && !s.contains(&dir.to_string_lossy().to_string()), "{s}");
        assert!(cli_error_summary(&dir, "", "", None, true, "view-key export").contains("timed out"));
        let long_out = "x".repeat(1000);
        let long = cli_error_summary(&dir, &long_out, "", Some(2), false, "watch-only wallet creation");
        assert!(long.chars().count() <= 280, "{}", long.chars().count());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn watch_enrol_guards_refuse_before_touching_files_and_clean_up_on_failure() {
        let (w, dir) = enrol_fixture("guards");
        plant_watch_material(&dir);
        // 1. Locked session (no fresh window) -> reauth; nothing is touched.
        let e = w.watch_enrol(WATCH_TEST_PASS, 60).unwrap_err();
        assert!(e.contains("reauth required"), "{e}");
        assert_eq!(fs::read_to_string(dir.join("run/watch.snapshot.json")).unwrap(), "OLD-SNAPSHOT");
        assert!(w.st.lock().unwrap().busy.is_none());
        assert_eq!(jobs_len(&w), 0);
        // 2. Bad passphrase shapes are refused without echoing the value.
        arm_fresh(&w);
        let long65 = format!("{}0", "a".repeat(64));
        for bad in ["", "abc", "ABABABABABABABABABABABABABABABABABABABABABABABABABABABABABABABAB", &"g".repeat(64), &long65, &"a".repeat(63)] {
            let e = w.watch_enrol(bad, 60).unwrap_err();
            assert!(e.contains("64 lowercase hex"), "{e}");
            if !bad.is_empty() {
                assert!(!e.contains(bad), "the passphrase is never echoed: {e}");
            }
        }
        // 3. Update pending, recovery in flight, daemon start window and a busy slot refuse
        //    before any file or reservation is touched.
        fs::write(dir.join("run/update.pending"), "nonce\n").unwrap();
        assert!(w.watch_enrol(WATCH_TEST_PASS, 60).unwrap_err().contains("app update is pending"));
        fs::remove_file(dir.join("run/update.pending")).unwrap();
        w.st.lock().unwrap().recovering = true;
        assert!(w.watch_enrol(WATCH_TEST_PASS, 60).unwrap_err().contains("recovery is in progress"));
        w.st.lock().unwrap().recovering = false;
        w.st.lock().unwrap().daemon_starting = true;
        assert!(w.watch_enrol(WATCH_TEST_PASS, 60).unwrap_err().contains("staking daemon is starting"));
        w.st.lock().unwrap().daemon_starting = false;
        {
            let mut st = w.st.lock().unwrap();
            st.busy = Some(4242);
            st.busy_name = "send".into();
        }
        assert!(w.watch_enrol(WATCH_TEST_PASS, 60).unwrap_err().contains("another wallet operation is already running (send)"));
        assert_eq!(w.st.lock().unwrap().busy, Some(4242), "a refused request never touches another job's reservation");
        {
            let mut st = w.st.lock().unwrap();
            st.busy = None;
            st.busy_name.clear();
        }
        // 4. Mode and stale fresh window.
        w.set_mode("voting-only").unwrap();
        assert!(w.watch_enrol(WATCH_TEST_PASS, 60).unwrap_err().contains("full wallet mode"));
        w.set_mode("full").unwrap();
        w.st.lock().unwrap().fresh_until = 0;
        assert!(w.watch_enrol(WATCH_TEST_PASS, 60).unwrap_err().contains("reauth required"));
        arm_fresh(&w);
        // 5. Restore pending fails closed before anything is touched.
        fs::write(dir.join("run/restore.pending.json"), "{}").unwrap();
        assert!(w.watch_enrol(WATCH_TEST_PASS, 60).unwrap_err().contains("restored from a backup"));
        fs::remove_file(dir.join("run/restore.pending.json")).unwrap();
        // No refusal above touched any file or reserved a job.
        assert_eq!(fs::read_to_string(dir.join("run/watch.snapshot.json")).unwrap(), "OLD-SNAPSHOT");
        assert_eq!(fs::read_to_string(dir.join("data/watch/z0-wallet.json")).unwrap(), "OLD-WATCH-WALLET");
        assert_eq!(fs::read_to_string(dir.join("run/watch.sealed")).unwrap(), "SEALED-OWNED-BY-VIEWVAULT");
        assert!(secret_files(&dir).is_empty(), "no temp secret was created by a refused request");
        assert_eq!(jobs_len(&w), 0, "no job was reserved by a refused request");
        assert!(w.st.lock().unwrap().busy.is_none());
        // 6. A valid request with a recorded birthday but no reachable node fails closed BEFORE
        //    wiping the previous watch material; reservation and job are cleaned up and the hot
        //    RPC restore is attempted (it cannot start in this root, so the session locks).
        fs::write(dir.join("run/wallet.birthday"), "500\n").unwrap();
        let e = w.watch_enrol(WATCH_TEST_PASS, 60).unwrap_err();
        assert!(e.contains("local node is not reachable"), "{e}");
        assert!(!e.contains(WATCH_TEST_PASS) && !e.contains("password123"), "{e}");
        assert_eq!(fs::read_to_string(dir.join("run/watch.snapshot.json")).unwrap(), "OLD-SNAPSHOT", "the wipe happens only after the birthday is chosen");
        {
            let st = w.st.lock().unwrap();
            assert!(st.busy.is_none(), "busy slot released on failure");
            assert!(st.pass.is_none(), "hot RPC cannot restart in this root: the session fails closed (locked)");
            assert!(st.last_error.contains("z0-wallet-rpc"), "hot RPC restore was attempted: {}", st.last_error);
        }
        assert!(secret_files(&dir).is_empty(), "no temp secret left after the failure");
        let jobs = match crate::parse_json(&w.jobs_list()).unwrap().get("jobs").cloned() {
            Some(J::Arr(a)) => a,
            _ => panic!("jobs array"),
        };
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].get("name").and_then(|v| v.s()), Some("watch-enroll"));
        assert_eq!(jobs[0].get("sensitive").and_then(|v| v.b()), Some(true));
        assert_eq!(jobs[0].get("running").and_then(|v| v.b()), Some(false));
        assert_eq!(jobs[0].get("exit").and_then(|v| v.f()), Some(1.0));
        let _ = fs::remove_dir_all(&dir);
    }

    // ---- Unix stub tests: the official `z0-wallet` CLI is replaced by `/bin/sh` scripts ----

    /// Serializes the unix tests that bind the fixed local z0d RPC port 127.0.0.1:9930.
    #[cfg(unix)]
    static NODE_TEST_PORT: Mutex<()> = Mutex::new(());

    /// Minimal loopback HTTP stub: answers `bodies.len()` requests in order with 200 + JSON body
    /// and returns the number of requests served. Bounded by a deadline and a read timeout.
    #[cfg(unix)]
    fn http_stub_serve(addr: &'static str, bodies: Vec<String>) -> std::thread::JoinHandle<usize> {
        let listener = std::net::TcpListener::bind(addr).unwrap_or_else(|e| panic!("bind {addr}: {e}"));
        std::thread::spawn(move || {
            listener.set_nonblocking(true).ok();
            let deadline = Instant::now() + Duration::from_secs(25);
            let mut served = 0usize;
            while served < bodies.len() && Instant::now() < deadline {
                let (mut s, _) = match listener.accept() {
                    Ok(x) => x,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(15));
                        continue;
                    }
                    Err(_) => break,
                };
                let _ = s.set_nonblocking(false);
                let _ = s.set_read_timeout(Some(Duration::from_millis(400)));
                let mut buf: Vec<u8> = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    match s.read(&mut tmp) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&tmp[..n]);
                            let txt = String::from_utf8_lossy(&buf).to_string();
                            if let Some(hp) = txt.find("\r\n\r\n") {
                                let cl = txt[..hp]
                                    .lines()
                                    .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()))
                                    .unwrap_or(0);
                                if buf.len() >= hp + 4 + cl {
                                    break;
                                }
                            }
                        }
                    }
                }
                let body = &bodies[served];
                let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = s.write_all(resp.as_bytes());
                let _ = s.flush();
                served += 1;
            }
            served
        })
    }

    #[cfg(unix)]
    fn node_info_body(height: u64, network: &str) -> String {
        format!(r#"{{"result":{{"height":{height},"network":"{network}","tip":"{}","finalized_height":0}}}}"#, "ab".repeat(64))
    }

    /// Synthetic `bin/z0-wallet` stub recording argv + child environment per subcommand and
    /// running the given `export-view-key` / `create-watch` shell bodies.
    #[cfg(unix)]
    fn enrol_stub(dir: &Path, export_body: &str, create_body: &str) -> String {
        r#"#!/bin/sh
d="@DIR@"
sub=""; out=""; vk=""; wal=""; pf=""; bd=""
prev=""
for a in "$@"; do
  case "$a" in
    export-view-key|create-watch) sub="$a" ;;
    --out) prev="out" ;;
    --view-key) prev="vk" ;;
    --birthday) prev="bd" ;;
    --wallet) prev="wal" ;;
    --passphrase-file) prev="pf" ;;
    --full) prev="full" ;;
    *) case "$prev" in out) out="$a";; vk) vk="$a";; bd) bd="$a";; wal) wal="$a";; pf) pf="$a";; esac; prev="" ;;
  esac
done
printf '%s\n' "$@" > "$d/run/argv-$sub.txt"
printf 'PASS=%s\nZ0WALLETFILE=%s\nRESTORE=%s\n' "${Z0_WALLET_PASSPHRASE-unset}" "${Z0_WALLET_FILE-unset}" "${Z0_RESTORE_PHRASE-unset}" > "$d/run/env-$sub.txt"
if [ "$sub" = "export-view-key" ]; then
:
@EXPORT@
fi
if [ "$sub" = "create-watch" ]; then
:
@CREATE@
fi
exit 2
"#
        .replace("@DIR@", &dir.to_string_lossy())
        .replace("@EXPORT@", export_body)
        .replace("@CREATE@", create_body)
    }

    #[cfg(unix)]
    const STUB_EXPORT_OK: &str = r#"printf '%s' '{"format":"z0-view-key","version":1,"network":"z0-main","level":"full","primary":"SYNTHVIEWKEYSECRET0001"}' > "$out"
exit 0"#;

    #[cfg(unix)]
    const STUB_CREATE_OK: &str = r#"cat "$pf" > "$d/run/watchpass-seen.txt"
mkdir -p "$(dirname "$wal")"
printf '%s' '{"format":"z0-wallet","version":2,"network":"z0-main","kdf":"argon2id-v19","m_cost_kib":65536,"t_cost":3,"p_cost":1,"salt":"aabbccddeeff00112233445566778899","nonce":"000102030405060708090a0b","ciphertext":"00"}' > "$wal"
printf 'watch-only wallet %s on z0-main; fingerprint synthfp0123456789abcdef\n' "$wal"
exit 0"#;

    #[cfg(unix)]
    #[test]
    fn watch_enrol_unix_success_cleans_up_and_isolates_child_env() {
        let _rpc_guard = RPC_TEST_PORT.lock().unwrap_or_else(|e| e.into_inner());
        let _node_guard = NODE_TEST_PORT.lock().unwrap_or_else(|e| e.into_inner());
        let (w, dir) = enrol_fixture("unix-ok");
        plant_watch_material(&dir);
        fs::write(dir.join("run/wallet.birthday"), "500\n").unwrap();
        write_sh_stub(&dir, &enrol_stub(&dir, STUB_EXPORT_OK, STUB_CREATE_OK));
        arm_fresh(&w);
        let node = http_stub_serve("127.0.0.1:9930", vec![node_info_body(1000, "z0-main")]);
        let resp = w.watch_enrol(WATCH_TEST_PASS, 45).expect("enrolment succeeds");
        assert_eq!(node.join().unwrap(), 1, "exactly one node getinfo for the birthday cap");
        // Non-secret response only.
        assert!(!resp.contains(WATCH_TEST_PASS) && !resp.contains("password123") && !resp.contains("SYNTHVIEWKEYSECRET"), "{resp}");
        let j = crate::parse_json(&resp).unwrap();
        assert_eq!(j.get("ok").and_then(|v| v.b()), Some(true));
        assert_eq!(j.get("identity").and_then(|v| v.s()), Some(w.identity_basis().as_str()));
        assert_eq!(j.get("wallet_fingerprint").and_then(|v| v.s()), Some("synthfp0123456789abcdef"));
        assert_eq!(j.get("birthday").and_then(|v| v.f()), Some(500.0));
        assert_eq!(j.get("view_level").and_then(|v| v.s()), Some("full"));
        assert_eq!(j.get("fallback_seconds").and_then(|v| v.f()), Some(45.0));
        // The isolated watch-only wallet was created with the tripwire passphrase from the temp file.
        let dir_s = dir.to_string_lossy().to_string();
        let ww = fs::read_to_string(dir.join("data/watch/z0-wallet.json")).unwrap();
        assert!(ww.contains("\"network\":\"z0-main\"") && ww.contains("aabbccddeeff00112233445566778899"), "{ww}");
        assert_eq!(fs::read_to_string(dir.join("run/watchpass-seen.txt")).unwrap(), WATCH_TEST_PASS);
        // Exact CLI argv of both steps (official flag order from the design).
        let exp: Vec<String> = fs::read_to_string(dir.join("run/argv-export-view-key.txt")).unwrap().lines().map(|s| s.to_string()).collect();
        assert_eq!(exp[0], "--wallet");
        assert_eq!(exp[1], dir.join("data/wallet/z0-wallet.json").to_string_lossy());
        assert_eq!(&exp[2], "export-view-key");
        assert_eq!(&exp[3], "--out");
        let vkfile = exp[4].clone();
        assert!(vkfile.starts_with(&format!("{dir_s}/run/secrets")) && vkfile.contains("viewkey-") && vkfile.ends_with(".json"), "{vkfile}");
        assert_eq!(&exp[5], "--full");
        assert_eq!(exp.len(), 6);
        let cr: Vec<String> = fs::read_to_string(dir.join("run/argv-create-watch.txt")).unwrap().lines().map(|s| s.to_string()).collect();
        assert_eq!(cr[0], "--wallet");
        assert_eq!(cr[1], dir.join("data/watch/z0-wallet.json").to_string_lossy());
        assert_eq!(&cr[2], "--passphrase-file");
        let passfile = cr[3].clone();
        assert!(passfile.starts_with(&format!("{dir_s}/run/secrets")) && passfile.contains("watchpass-"), "{passfile}");
        assert_eq!(&cr[4], "create-watch");
        assert_eq!(&cr[5], "--view-key");
        assert_eq!(cr[6], vkfile, "the same temp view-key file");
        assert_eq!(&cr[7], "--birthday");
        assert_eq!(&cr[8], "500");
        assert_eq!(cr.len(), 9);
        // Child environments: the hot passphrase reaches ONLY export-view-key; create-watch has
        // Z0_WALLET_PASSPHRASE, Z0_WALLET_FILE and Z0_RESTORE_PHRASE removed.
        let env_exp = fs::read_to_string(dir.join("run/env-export-view-key.txt")).unwrap();
        assert!(env_exp.contains("PASS=password123"), "{env_exp}");
        assert!(env_exp.contains("Z0WALLETFILE=unset") && env_exp.contains("RESTORE=unset"), "{env_exp}");
        let env_cr = fs::read_to_string(dir.join("run/env-create-watch.txt")).unwrap();
        assert!(env_cr.contains("PASS=unset"), "create-watch never receives the hot passphrase: {env_cr}");
        assert!(env_cr.contains("Z0WALLETFILE=unset"), "create-watch never inherits Z0_WALLET_FILE: {env_cr}");
        assert!(env_cr.contains("RESTORE=unset"), "{env_cr}");
        // Temp secrets are always deleted; the previous watch material was wiped/replaced while
        // the ViewVault-owned sealed file stayed untouched.
        assert!(secret_files(&dir).is_empty(), "temp secrets removed: {:?}", secret_files(&dir));
        assert!(!dir.join("data/watch/z0-wallet.json.tmp-1").exists());
        assert!(!dir.join("run/watch.snapshot.json").exists());
        assert!(!dir.join("run/watch.scan.json").exists());
        assert!(!dir.join("run/watch-rpc-token").exists());
        assert_eq!(fs::read_to_string(dir.join("run/watch.sealed")).unwrap(), "SEALED-OWNED-BY-VIEWVAULT");
        // Busy slot released; job recorded as a finished sensitive job with no stored output.
        assert!(w.st.lock().unwrap().busy.is_none());
        let jobs = match crate::parse_json(&w.jobs_list()).unwrap().get("jobs").cloned() {
            Some(J::Arr(a)) => a,
            _ => panic!("jobs array"),
        };
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].get("name").and_then(|v| v.s()), Some("watch-enroll"));
        assert_eq!(jobs[0].get("running").and_then(|v| v.b()), Some(false));
        assert_eq!(jobs[0].get("exit").and_then(|v| v.f()), Some(0.0));
        let job_id = jobs[0].get("id").and_then(|v| v.f()).unwrap() as u64;
        let jd = crate::parse_json(&w.job(job_id).unwrap()).unwrap();
        assert_eq!(jd.get("out").and_then(|v| v.s()), Some(""), "no CLI output stored for the sensitive enrolment job");
        assert_eq!(jd.get("err").and_then(|v| v.s()), Some(""));
        // The hot RPC restore was attempted; without the rpc binary the session fails closed.
        {
            let st = w.st.lock().unwrap();
            assert!(st.pass.is_none());
            assert!(st.last_error.contains("z0-wallet-rpc"), "{}", st.last_error);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn watch_enrol_unix_failures_clean_temp_secrets_and_report_short_errors() {
        let _node_guard = NODE_TEST_PORT.lock().unwrap_or_else(|e| e.into_inner());
        let (w, dir) = enrol_fixture("unix-fail");
        let dir_s = dir.to_string_lossy().to_string();
        fs::write(dir.join("run/wallet.birthday"), "500\n").unwrap();
        plant_watch_material(&dir);
        arm_fresh(&w);
        // Five failing enrolments; each consumes one node getinfo.
        let node = http_stub_serve(
            "127.0.0.1:9930",
            vec![node_info_body(1000, "z0-main"), node_info_body(1000, "z0-main"), node_info_body(1000, "z0-main"), node_info_body(1000, "z0-main"), node_info_body(1000, "z0-main")],
        );

        // (a) export-view-key fails: the error is short, path-redacted, secret-free; temp files
        //     and busy are cleaned up; the previous watch material was wiped, sealed untouched.
        let export_fail = r#"printf 'error: cannot open %s/data/wallet/z0-wallet.json: boom\n' "$d" >&2
exit 1"#;
        write_sh_stub(&dir, &enrol_stub(&dir, export_fail, STUB_CREATE_OK));
        let e = w.watch_enrol(WATCH_TEST_PASS, 60).unwrap_err();
        assert!(e.starts_with("view-key export failed (exit 1): "), "{e}");
        assert!(e.contains("<base>/data/wallet/z0-wallet.json") && e.contains("boom"), "{e}");
        assert!(!e.contains(&dir_s), "the dashboard base path is redacted: {e}");
        assert!(!e.contains(WATCH_TEST_PASS) && !e.contains("password123") && !e.contains("SYNTHVIEWKEYSECRET"), "{e}");
        assert!(secret_files(&dir).is_empty(), "view-key temp removed after a failed export: {:?}", secret_files(&dir));
        assert!(!dir.join("run/watch.snapshot.json").exists());
        assert!(!dir.join("run/watch.scan.json").exists());
        assert!(!dir.join("run/watch-rpc-token").exists());
        assert!(!dir.join("data/watch/z0-wallet.json").exists(), "no watch wallet after a failed export");
        assert_eq!(fs::read_to_string(dir.join("run/watch.sealed")).unwrap(), "SEALED-OWNED-BY-VIEWVAULT");
        assert!(w.st.lock().unwrap().busy.is_none());
        assert!(!fs::read_to_string(dir.join("run/argv-export-view-key.txt")).unwrap().contains("--full\n--full"), "sanity");

        // (b) export produces an incoming-only view key -> refused before create-watch runs.
        arm_fresh(&w);
        let incoming = r#"printf '%s' '{"format":"z0-view-key","version":1,"network":"z0-main","level":"incoming","primary":"SYNTHVIEWKEYSECRET0001"}' > "$out"
exit 0"#;
        write_sh_stub(&dir, &enrol_stub(&dir, incoming, STUB_CREATE_OK));
        let e = w.watch_enrol(WATCH_TEST_PASS, 60).unwrap_err();
        assert!(e.contains("did not produce a full view key"), "{e}");
        assert!(!dir.join("run/argv-create-watch.txt").exists(), "create-watch never ran for an incoming-only view key");
        assert!(secret_files(&dir).is_empty());
        assert!(!dir.join("data/watch/z0-wallet.json").exists());

        // (c) create-watch fails (exit 5).
        arm_fresh(&w);
        let create_fail = r#"printf 'error: watch-only wallet already exists\n' >&2
exit 5"#;
        write_sh_stub(&dir, &enrol_stub(&dir, STUB_EXPORT_OK, create_fail));
        let e = w.watch_enrol(WATCH_TEST_PASS, 60).unwrap_err();
        assert!(e.starts_with("watch-only wallet creation failed (exit 5): ") && e.contains("already exists"), "{e}");
        assert!(!e.contains(WATCH_TEST_PASS), "{e}");
        assert!(secret_files(&dir).is_empty(), "view-key and passphrase temps removed after a failed create: {:?}", secret_files(&dir));
        assert!(!dir.join("data/watch/z0-wallet.json").exists());

        // (d) create-watch produces a wallet on another network -> refused by the header check.
        arm_fresh(&w);
        let wrong_net = r#"mkdir -p "$(dirname "$wal")"
printf '%s' '{"format":"z0-wallet","version":2,"network":"z0-dev","salt":"aabbccddeeff00112233445566778899","ciphertext":"00"}' > "$wal"
exit 0"#;
        write_sh_stub(&dir, &enrol_stub(&dir, STUB_EXPORT_OK, wrong_net));
        let e = w.watch_enrol(WATCH_TEST_PASS, 60).unwrap_err();
        assert!(e.contains("network does not match the local node"), "{e}");
        assert!(secret_files(&dir).is_empty());

        // (e) create-watch exits 0 without producing a wallet file -> refused.
        arm_fresh(&w);
        write_sh_stub(&dir, &enrol_stub(&dir, STUB_EXPORT_OK, "exit 0"));
        let e = w.watch_enrol(WATCH_TEST_PASS, 60).unwrap_err();
        assert!(e.contains("did not produce a wallet file"), "{e}");
        assert!(secret_files(&dir).is_empty());
        assert_eq!(fs::read_to_string(dir.join("run/watch.sealed")).unwrap(), "SEALED-OWNED-BY-VIEWVAULT");
        assert!(w.st.lock().unwrap().busy.is_none(), "busy slot released after every failure");
        let jobs = match crate::parse_json(&w.jobs_list()).unwrap().get("jobs").cloned() {
            Some(J::Arr(a)) => a,
            _ => panic!("jobs array"),
        };
        assert_eq!(jobs.len(), 5, "one finished job per attempt, none left running");
        assert!(jobs.iter().all(|j| j.get("running").and_then(|v| v.b()) == Some(false) && j.get("exit").and_then(|v| v.f()) == Some(1.0)));
        assert_eq!(node.join().unwrap(), 5);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn watch_enrol_unix_birthday_from_hot_rpc_transfers_and_node_height() {
        let _rpc_guard = RPC_TEST_PORT.lock().unwrap_or_else(|e| e.into_inner());
        let _node_guard = NODE_TEST_PORT.lock().unwrap_or_else(|e| e.into_inner());
        // (a) no run/wallet.birthday: the lowest incoming transfer height (700) minus one = 699.
        let (w, dir) = enrol_fixture("unix-bd-rpc");
        write_sh_stub(&dir, &enrol_stub(&dir, STUB_EXPORT_OK, STUB_CREATE_OK));
        let rpc = http_stub_serve(
            "127.0.0.1:9940",
            vec![
                r#"{"result":{"transfers":[{"type":"in","amount":5,"height":1200},{"type":"in","amount":7,"height":700},{"type":"in","amount":9,"height":900}],"height":1000,"finalized_height":0}}"#.to_string(),
                "{}".to_string(),
            ],
        );
        let node = http_stub_serve("127.0.0.1:9930", vec![node_info_body(1000, "z0-main")]);
        {
            let mut st = w.st.lock().unwrap();
            st.rpc = Some(dummy_child());
        }
        arm_fresh(&w);
        w.watch_enrol(WATCH_TEST_PASS, 60).expect("enrolment with RPC birthday");
        assert_eq!(rpc.join().unwrap(), 2, "get_transfers before the hot RPC stop, then the stop refresh");
        assert_eq!(node.join().unwrap(), 1);
        let cr: Vec<String> = fs::read_to_string(dir.join("run/argv-create-watch.txt")).unwrap().lines().map(|s| s.to_string()).collect();
        assert_eq!(cr[cr.iter().position(|x| x == "--birthday").unwrap() + 1], "699");
        assert!(w.st.lock().unwrap().rpc.is_none(), "the dummy hot RPC child was terminated for the export");
        let _ = fs::remove_dir_all(&dir);

        // (b) empty transfer list -> the hot wallet's own scan tip (800), NOT the node height
        //     (1000): notes between 800 and 1000 may already be on chain unscanned by the hot
        //     wallet. (c) recorded birthday above the node height -> clamped to the node height;
        //     (d) recorded birthday 0 -> floor 1.
        let (w, dir) = enrol_fixture("unix-bd-node");
        write_sh_stub(&dir, &enrol_stub(&dir, STUB_EXPORT_OK, STUB_CREATE_OK));
        let node = http_stub_serve(
            "127.0.0.1:9930",
            vec![node_info_body(1000, "z0-main"), node_info_body(1000, "z0-main"), node_info_body(1000, "z0-main")],
        );
        // (b)
        let rpc = http_stub_serve("127.0.0.1:9940", vec![r#"{"result":{"transfers":[],"height":800,"finalized_height":0}}"#.to_string(), "{}".to_string()]);
        {
            let mut st = w.st.lock().unwrap();
            st.rpc = Some(dummy_child());
        }
        arm_fresh(&w);
        w.watch_enrol(WATCH_TEST_PASS, 60).expect("enrolment with an empty history");
        assert_eq!(rpc.join().unwrap(), 2);
        let cr: Vec<String> = fs::read_to_string(dir.join("run/argv-create-watch.txt")).unwrap().lines().map(|s| s.to_string()).collect();
        assert_eq!(cr[cr.iter().position(|x| x == "--birthday").unwrap() + 1], "800", "empty history starts at the hot wallet's own scan tip, not the node height");
        // (c)
        fs::write(dir.join("run/wallet.birthday"), "5000\n").unwrap();
        arm_fresh(&w);
        w.watch_enrol(WATCH_TEST_PASS, 60).expect("enrolment with a recorded birthday");
        let cr: Vec<String> = fs::read_to_string(dir.join("run/argv-create-watch.txt")).unwrap().lines().map(|s| s.to_string()).collect();
        assert_eq!(cr[cr.iter().position(|x| x == "--birthday").unwrap() + 1], "1000", "recorded birthday clamped to the node height");
        // (d)
        fs::write(dir.join("run/wallet.birthday"), "0\n").unwrap();
        arm_fresh(&w);
        w.watch_enrol(WATCH_TEST_PASS, 60).expect("enrolment with a zero birthday");
        let cr: Vec<String> = fs::read_to_string(dir.join("run/argv-create-watch.txt")).unwrap().lines().map(|s| s.to_string()).collect();
        assert_eq!(cr[cr.iter().position(|x| x == "--birthday").unwrap() + 1], "1", "birthday floor is 1");
        assert_eq!(node.join().unwrap(), 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn run_cli_timeout_unix_bounds_slow_children_and_captures_output() {
        let dir = std::env::temp_dir().join(format!("z0wallet-cliw-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // Success output is captured.
        write_sh_stub(&dir, "#!/bin/sh\necho ok-line\nexit 0\n");
        let r = run_cli_timeout(&dir, &[], &[], Duration::from_millis(2000));
        assert!(!r.timed_out && r.code == Some(0) && r.out.contains("ok-line"), "{} {}", r.out, r.err);
        // Failure exit code and stderr are captured.
        write_sh_stub(&dir, "#!/bin/sh\necho bad-thing >&2\nexit 7\n");
        let r = run_cli_timeout(&dir, &[], &[], Duration::from_millis(2000));
        assert!(!r.timed_out && r.code == Some(7) && r.err.contains("bad-thing"), "{} {}", r.out, r.err);
        // A child that never exits is terminated at the bound and is never reported as success.
        write_sh_stub(&dir, "#!/bin/sh\nexec sleep 30\n");
        let t0 = Instant::now();
        let r = run_cli_timeout(&dir, &[], &[], Duration::from_millis(250));
        let el = t0.elapsed();
        assert!(r.timed_out && r.code.is_none(), "timed out={} code={:?}", r.timed_out, r.code);
        assert!(el >= Duration::from_millis(230) && el < Duration::from_secs(5), "bounded wait ({el:?})");
        // Only explicit envs reach the child; PASS_ENV/PHRASE_ENV/Z0_WALLET_FILE are removed.
        write_sh_stub(&dir, "#!/bin/sh\nprintf 'PASS=%s\\nFILE=%s\\nRESTORE=%s\\n' \"${Z0_WALLET_PASSPHRASE-unset}\" \"${Z0_WALLET_FILE-unset}\" \"${Z0_RESTORE_PHRASE-unset}\"\nexit 0\n");
        let envs = vec![(PASS_ENV.to_string(), SecretBytes::from_str("only-for-this-child"))];
        let r = run_cli_timeout(&dir, &[], &envs, Duration::from_millis(2000));
        assert_eq!(r.out.trim(), "PASS=only-for-this-child\nFILE=unset\nRESTORE=unset", "{}", r.out);
        let r = run_cli_timeout(&dir, &[], &[], Duration::from_millis(2000));
        assert_eq!(r.out.trim(), "PASS=unset\nFILE=unset\nRESTORE=unset", "{}", r.out);
        let _ = fs::remove_dir_all(&dir);
    }
}
