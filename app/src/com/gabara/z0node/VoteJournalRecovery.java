package com.gabara.z0node;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Pure-Java policy for the guided recovery of a vote journal whose voting history belongs to
 * another device (v3.2.0). No Android imports, so the same rules run in the app
 * (DashboardActivity), in the host tests (VoteJournalRecoveryTest), and are mirrored by the
 * dashboard endpoint.
 *
 * Detection is TYPED ONLY: the journal state comes from the dashboard's read-only probe objects
 * wallet.vote_journal / voter.vote_journal (status, confirmed, the aside fields). Diagnostic text
 * fields, logs and daemon output are never read, stored or emitted here: a journal is recoverable
 * only when the probe classified it as a confirmed device-binding host mismatch
 * (status "host_mismatch" && confirmed == true) or as the interrupted-move resume case (the live
 * journal is "missing" and a valid aside journal written on another host exists:
 * aside.present && aside.status == "ok" && aside.host_state == "differs" &&
 * aside.identical_to_live == null). Every other status (ok, unbound, host_unverifiable, missing
 * without that aside, damaged, wrong_format, wrong_chain, too_large, unreadable, unavailable) is
 * never recoverable.
 *
 * The digest the owner reviews ({@link #reviewDigest}) is the probe's live "digest" (SHA3-256 of
 * the journal bytes) or aside.digest in the resume variant; the bridge passes it to the
 * dashboard's /api/wallet/vote-journal/recover endpoint as expect_digest.
 *
 * Copy constants: the owner-facing strings of RECOVERY_DESIGN.md section 6.1 are exported through
 * {@link #copyJson()} and duplicated identically in dashboard/src/ui.js (pinned by host tests).
 */
final class VoteJournalRecovery {
    private VoteJournalRecovery() {
    }

    static final String KIND_WALLET = "wallet";
    static final String KIND_VOTER = "voter";
    static final String KIND_BOTH = "both";

    // ---- owner-facing copy (RECOVERY_DESIGN.md section 6.1; dashboard/src/ui.js duplicates them) ----
    public static final String TITLE = "Automatic attestations stopped";
    public static final String BODY = "This wallet's voting history belongs to another device. Confirm the previous signer has stopped before reviewing recovery.";
    public static final String BUTTON_REVIEW = "Review recovery";
    public static final String BUTTON_DETAILS = "View redacted details";
    public static final String BUTTON_CANCEL = "Cancel";
    public static final String CHECKBOX = "The previous signer has stopped and automatic restart mechanisms are retired (I closed its wallet/daemon and disabled any automatic restart â autostart, service, scheduled task or auto-launch â on that device; closing its window only is not enough).";
    public static final String BLOCKER_LINE = "The staking daemon stopped because data/wallet/z0-wallet.votes was written on a different device or installation. Nothing has been changed.";
    public static final String VOTER_TITLE = "Finality voter stopped";
    public static final String VOTER_BODY = "This device's voting history belongs to another device. Confirm the previous signer has stopped before reviewing recovery.";
    public static final String ALSO_VOTER = "Also: the finality voter's history belongs to another device.";
    public static final String REVIEW_SUB = "Confirm the previous signer has stopped, then review what will change.";
    public static final String RECOVER_BUTTON = "Recover voting history";
    public static final String COMPLETE_HEADING = "Voting history recovered";
    public static final String FAIL_HEADING = "Recovery not completed";
    public static final String START_BUTTON = "Start automatic attestations";
    public static final String CLOSE_BUTTON = "Close";
    public static final String DONE_MESSAGE = "Recovered. Start automatic attestations from Staking & Voting when ready.";
    public static final String NO_REWARD_LINE = "Epochs without an attestation or vote earn nothing.";

    // ---- short user-facing refusal reasons (package-visible for the host tests) ----
    static final String STATUS_UNAVAILABLE = "Could not read the current status from the local dashboard — wait a moment and try again.";
    static final String INVALID_KIND = "Unknown recovery kind.";
    static final String DEVICE_MSG = "Set a device PIN, pattern, password or biometric in Android Settings first — recovering the voting history needs the device lock.";
    static final String MODE_MSG = "Recovering the wallet voting history needs the full wallet mode on this device.";
    static final String NOT_RECOVERABLE_WALLET = "The wallet voting history on this device does not need recovery.";
    static final String NOT_RECOVERABLE_VOTER = "The finality voter's voting history on this device does not need recovery.";
    static final String LOCKED_MSG = "Unlock the wallet first, then confirm your wallet passphrase to recover the voting history.";
    // Carries the dashboard's "reauth required" marker (REAUTH_MSG, wallet.rs) so the page's
    // fresh-passphrase retry path (dashboard/src/ui.js, /reauth required/i) also triggers when
    // the 2-minute fresh window expired while the device-credential prompt was open.
    static final String FRESH_MSG = "reauth required — confirm your wallet passphrase again (within 2 minutes) to recover the voting history.";
    static final String BUSY_MSG = "A wallet operation is running — wait for it to finish and try again.";
    static final String DAEMON_MSG = "Automatic attestations are running — stop the staking daemon before recovering the voting history.";
    static final String RESTORE_MSG = "A restored backup is waiting for activation — confirm the previous device is retired first, then try again.";
    static final String UPDATE_MSG = "An app update is pending — finish or cancel the update, then try again.";
    static final String NODE_OFFLINE_MSG = "The node is not running — wait for it to start and sync, then try again.";
    static final String NODE_RPC_MSG = "The node is not answering — wait for it to sync, then try again.";
    static final String NODE_SYNC_MSG = "The node is not synced yet — wait until it is synced, then try again.";
    static final String RPC_MSG = "The wallet service is not running — wait a moment and try again.";
    static final String SYNC_STATE_MSG = "The wallet sync state is not available — wait a moment and try again.";
    static final String SYNC_ERROR_MSG = "The wallet scan reported a sync error — wait for the next successful scan and try again.";
    static final String SYNC_STALE_MSG = "The wallet scan is out of date — wait for the wallet to finish syncing with the node, then try again.";
    static final String CONFIRM_MSG = "Confirm that the previous signer has stopped and automatic restart is disabled before recovering the voting history.";

    /** Exact status tokens the probe (and the dashboard's unavailable marker) may report. */
    private static final Set<String> STATUSES = new HashSet<String>(Arrays.asList(
            "ok", "host_mismatch", "unbound", "host_unverifiable", "missing", "damaged",
            "wrong_format", "wrong_chain", "too_large", "unreadable", "unavailable"));
    private static final Set<String> HOST_STATES = new HashSet<String>(Arrays.asList(
            "matches", "differs", "unbound", "here_unavailable", "invalid"));
    private static final Set<String> ASIDE_STATUSES = new HashSet<String>(Arrays.asList(
            "absent", "ok", "damaged", "wrong_format", "wrong_chain", "too_large", "unreadable"));
    private static final Set<String> PHASES = new HashSet<String>(Arrays.asList(
            "reviewable", "in_progress", "done", "blocked"));
    private static final String VOTER_JSON_ID = "voter";

    // ---------------------------------------------------------------- typed snapshot

    /** One side of the elsewhere-written journal state that the owner may have to resume. */
    static final class Aside {
        boolean present;
        /** One of ASIDE_STATUSES, or null when absent / not a known token. */
        String status;
        Boolean identicalToLive;
        /** One of HOST_STATES, or null. */
        String hostState;
        Long records;
        Long floor;
        /** 64 lowercase hex (SHA3-256) or null. */
        String digest;
    }

    /** The typed vote-journal probe object for one kind (wallet or voter). Never holds free text. */
    static final class Journal {
        /** True when the status carried a JSON object for this journal. */
        boolean present;
        /** One of STATUSES (whitelisted), or null when absent / not a known token. */
        String status;
        /** Strictly boolean true from the probe. */
        boolean confirmed;
        Long records;
        Long floor;
        Long bondTagged;
        Long untagged;
        Boolean chainMatches;
        /** One of HOST_STATES, or null. */
        String hostState;
        Boolean writerLocked;
        /** 64 lowercase hex (SHA3-256 of the live bytes) or null. */
        String digest;
        Aside aside;
        /** One of PHASES, or null. */
        String recoveryPhase;
        /** Typed recovery verdict (never derived from any text field). */
        boolean recoverable;
        /** The live journal is missing and a foreign aside journal is waiting to be resumed. */
        boolean resumeVariant;
    }

    /**
     * The typed subset of /api/status the recovery policy depends on. It deliberately carries no
     * diagnostic strings: the snapshot parser never copies any error/log/message text.
     */
    static final class Snapshot {
        // wallet block
        String walletMode;
        boolean walletExists;
        boolean unlocked;
        long freshSecsLeft;
        boolean busyJob;
        boolean daemonRunning;
        boolean daemonStarting;
        boolean daemonPaused;
        boolean restorePending;
        boolean updatePending;
        boolean rpcRunning;
        // wallet.sync
        boolean walletSyncPresent;
        boolean walletSyncStale;
        boolean walletSyncErrorActive;
        boolean walletSyncErrorText;
        Long syncedUnix;
        Long lastOkUnix;
        // node
        boolean nodeRunning;
        boolean nodeRpcOk;
        /** A known sync state (SyncPolicy.known), or null. */
        String nodeSyncState;
        // finality / staking (inputs the voter-path helper needs: key period + epoch length)
        Long keyPeriodBlocks;
        Long epochBlocks;
        // probes
        Journal walletJournal;
        Journal voterJournal;
        // backup record (run/backup.last.json via the dashboard status)
        boolean backupPresent;
        Long backupAt;
        Long backupFiles;
        Long backupBytes;
        Boolean walletBackupMatch;
        Boolean voterBackupMatch;
    }

    private static Map<String, Object> map(Object o) {
        return o instanceof Map ? castMap(o) : null;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> castMap(Object o) {
        return (Map<String, Object>) o;
    }

    private static Boolean bool(Map<String, Object> m, String key) {
        if (m == null) return null;
        Object v = m.get(key);
        return v instanceof Boolean ? (Boolean) v : null;
    }

    private static boolean isTrue(Map<String, Object> m, String key) {
        return Boolean.TRUE.equals(bool(m, key));
    }

    private static String str(Map<String, Object> m, String key) {
        if (m == null) return null;
        Object v = m.get(key);
        return v instanceof String ? (String) v : null;
    }

    private static String enumStr(Map<String, Object> m, String key, Set<String> allowed) {
        String s = str(m, key);
        return s != null && allowed.contains(s) ? s : null;
    }

    private static Long integral(Object o) {
        if (o instanceof Long) return (Long) o;
        if (o instanceof Integer) return Long.valueOf(((Integer) o).longValue());
        if (o instanceof Double) {
            double d = ((Double) o).doubleValue();
            if (!Double.isNaN(d) && !Double.isInfinite(d) && d == Math.floor(d) && Math.abs(d) <= 9.007199254740992E15) {
                return Long.valueOf((long) d);
            }
        }
        return null;
    }

    private static Long num(Map<String, Object> m, String key) {
        if (m == null) return null;
        return integral(m.get(key));
    }

    /** True for exactly 64 lowercase hex characters. */
    static boolean isDigest(String s) {
        if (s == null || s.length() != 64) return false;
        for (int i = 0; i < 64; i++) {
            char c = s.charAt(i);
            boolean ok = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
            if (!ok) return false;
        }
        return true;
    }

    private static String hex64(String s) {
        return isDigest(s) ? s : null;
    }

    static boolean isSingleKind(String kind) {
        return KIND_WALLET.equals(kind) || KIND_VOTER.equals(kind);
    }

    /**
     * Parse the dashboard's /api/status JSON into the typed snapshot. Null when the text is null,
     * malformed, not an object, or carries no wallet object (fail closed: callers treat null as
     * "could not verify").
     */
    static Snapshot snapshot(String statusJson) {
        if (statusJson == null || statusJson.isEmpty()) return null;
        Object topObj;
        try {
            topObj = NodeRpcJson.parse(statusJson);
        } catch (Throwable t) {
            return null; // malformed JSON -> null snapshot -> fail closed
        }
        Map<String, Object> top = map(topObj);
        if (top == null) return null;
        Map<String, Object> w = map(top.get("wallet"));
        if (w == null) return null;
        Snapshot s = new Snapshot();
        s.walletMode = str(w, "mode");
        s.walletExists = isTrue(w, "wallet_exists");
        s.unlocked = isTrue(w, "unlocked");
        Long fresh = num(w, "fresh_secs_left");
        s.freshSecsLeft = fresh == null || fresh.longValue() < 0L ? 0L : fresh.longValue();
        s.busyJob = w.get("busy_job") != null;
        s.daemonRunning = isTrue(w, "daemon_running");
        s.daemonStarting = isTrue(w, "daemon_starting");
        s.daemonPaused = isTrue(w, "daemon_paused");
        s.restorePending = isTrue(w, "restore_pending");
        s.updatePending = isTrue(w, "update_pending");
        s.rpcRunning = isTrue(w, "rpc_running");
        Map<String, Object> sy = map(w.get("sync"));
        if (sy != null) {
            s.walletSyncPresent = true;
            // Contract name "stale"; the existing summary_json key is "balance_stale".
            Boolean stale = bool(sy, "stale");
            if (stale == null) stale = bool(sy, "balance_stale");
            // Fail closed: a sync object that reports neither is treated as stale.
            s.walletSyncStale = stale == null ? true : stale.booleanValue();
            s.walletSyncErrorActive = isTrue(sy, "error_active");
            String se = str(sy, "sync_error");
            s.walletSyncErrorText = se != null && !se.isEmpty();
            s.syncedUnix = num(sy, "synced_unix");
            s.lastOkUnix = num(sy, "last_ok_unix");
        }
        Map<String, Object> node = map(top.get("node"));
        s.nodeRunning = isTrue(node, "running");
        s.nodeRpcOk = isTrue(node, "rpc_ok");
        String ss = str(node, "sync_state");
        s.nodeSyncState = ss != null && SyncPolicy.known(ss) ? ss : null;
        Map<String, Object> fin = map(top.get("finality"));
        Map<String, Object> params = fin == null ? null : map(fin.get("params"));
        s.keyPeriodBlocks = num(params, "key_period_blocks");
        s.epochBlocks = num(map(top.get("staking")), "epoch_blocks");
        s.walletJournal = parseJournal(w, "vote_journal");
        s.voterJournal = parseJournal(map(top.get(VOTER_JSON_ID)), "vote_journal");
        Map<String, Object> backup = map(top.get("backup"));
        Map<String, Object> last = backup == null ? null : map(backup.get("last"));
        if (last != null) {
            s.backupPresent = true;
            s.backupAt = num(last, "at");
            s.backupFiles = num(last, "files");
            s.backupBytes = num(last, "bytes");
            Map<String, Object> m = map(last.get("manifest_journal_match"));
            s.walletBackupMatch = bool(m, "wallet");
            s.voterBackupMatch = bool(m, "voter");
        }
        return s;
    }

    private static Journal parseJournal(Map<String, Object> parent, String key) {
        Journal j = new Journal();
        Aside a = new Aside();
        j.aside = a;
        Map<String, Object> o = parent == null ? null : map(parent.get(key));
        if (o == null) {
            j.present = false;
            return j; // missing or malformed object: unavailable, never recoverable
        }
        j.present = true;
        j.status = enumStr(o, "status", STATUSES);
        j.confirmed = isTrue(o, "confirmed");
        j.records = num(o, "records");
        j.floor = num(o, "floor");
        j.bondTagged = num(o, "bond_tagged");
        j.untagged = num(o, "untagged");
        j.chainMatches = bool(o, "chain_matches");
        j.hostState = enumStr(o, "host_state", HOST_STATES);
        j.writerLocked = bool(o, "writer_locked");
        j.digest = hex64(str(o, "digest"));
        Map<String, Object> ao = map(o.get("aside"));
        if (ao != null) {
            a.present = isTrue(ao, "present");
            a.status = enumStr(ao, "status", ASIDE_STATUSES);
            a.identicalToLive = bool(ao, "identical_to_live");
            a.hostState = enumStr(ao, "host_state", HOST_STATES);
            a.records = num(ao, "records");
            a.floor = num(ao, "floor");
            a.digest = hex64(str(ao, "digest"));
        }
        j.recoveryPhase = enumStr(o, "recovery_phase", PHASES);
        j.resumeVariant = isResumeVariant(j);
        j.recoverable = ("host_mismatch".equals(j.status) && j.confirmed) || j.resumeVariant;
        return j;
    }

    /**
     * The interrupted-move resume case: the live journal is missing and the preserved aside
     * journal is a structurally valid journal written on a different host that was never compared
     * identical to a live file (there is none).
     */
    private static boolean isResumeVariant(Journal j) {
        return j != null && "missing".equals(j.status) && j.aside != null && j.aside.present
                && "ok".equals(j.aside.status) && "differs".equals(j.aside.hostState)
                && j.aside.identicalToLive == null;
    }

    private static boolean recoverableJournal(Journal j) {
        return j != null && j.present && j.recoverable;
    }

    private static Journal journalFor(Snapshot s, String kind) {
        if (s == null) return null;
        if (KIND_WALLET.equals(kind)) return s.walletJournal;
        if (KIND_VOTER.equals(kind)) return s.voterJournal;
        return null;
    }

    // ---------------------------------------------------------------- typed verdicts

    /**
     * "wallet", "voter", "both" or null, from the typed probe objects ONLY. Never derived from
     * any error text, log or message field.
     */
    static String recoveryKind(Snapshot s) {
        if (s == null) return null;
        boolean w = recoverableJournal(s.walletJournal);
        boolean v = recoverableJournal(s.voterJournal);
        if (w && v) return KIND_BOTH;
        if (w) return KIND_WALLET;
        if (v) return KIND_VOTER;
        return null;
    }

    /**
     * The digest the owner reviews for one kind ("wallet" or "voter"): the live journal's
     * "digest", or aside.digest in the resume variant (the live journal is missing there). Null
     * when that journal is not recoverable or the digest is not exactly 64 lowercase hex.
     */
    static String reviewDigest(Snapshot s, String kind) {
        Journal j = journalFor(s, kind);
        if (!recoverableJournal(j)) return null;
        if (j.resumeVariant) return j.aside == null ? null : j.aside.digest;
        return j.digest;
    }

    /**
     * Pre-prompt policy check (before the device-credential prompt). Returns a short user-facing
     * reason, or null when the recovery for {@code kind} may proceed to the prompt.
     *
     * Wallet kind: device lock set; full wallet mode; the wallet journal is recoverable; the
     * wallet is unlocked with a fresh passphrase window; no wallet job is running; the staking
     * daemon is not running or starting; no restore or update is pending; the node is synced;
     * the wallet service is running and its scan is neither stale nor errored.
     * Voter kind (no wallet passphrase exists in voting-only mode): device lock set; the voter
     * journal is recoverable; no wallet job; no restore or update pending; the node is synced.
     */
    static String prePromptError(Snapshot s, String kind, boolean deviceSecure) {
        if (s == null) return STATUS_UNAVAILABLE;
        if (!isSingleKind(kind)) return INVALID_KIND;
        if (!deviceSecure) return DEVICE_MSG;
        if (KIND_WALLET.equals(kind)) {
            if (!"full".equals(s.walletMode)) return MODE_MSG;
            if (!recoverableJournal(s.walletJournal)) return NOT_RECOVERABLE_WALLET;
            if (!s.unlocked) return LOCKED_MSG;
            if (s.freshSecsLeft <= 0L) return FRESH_MSG;
            if (s.busyJob) return BUSY_MSG;
            if (s.daemonRunning || s.daemonStarting) return DAEMON_MSG;
            if (s.restorePending) return RESTORE_MSG;
            if (s.updatePending) return UPDATE_MSG;
            String n = nodeError(s);
            if (n != null) return n;
            if (!s.rpcRunning) return RPC_MSG;
            return walletSyncError(s);
        }
        if (!recoverableJournal(s.voterJournal)) return NOT_RECOVERABLE_VOTER;
        if (s.busyJob) return BUSY_MSG;
        if (s.restorePending) return RESTORE_MSG;
        if (s.updatePending) return UPDATE_MSG;
        return nodeError(s);
    }

    /**
     * Re-check after the device-credential prompt returned OK: identical to the pre-prompt rules
     * minus the device lock itself (the fresh passphrase window may have expired while the
     * system prompt was open).
     */
    static String postPromptError(Snapshot s, String kind) {
        return prePromptError(s, kind, true);
    }

    private static String nodeError(Snapshot s) {
        if (!s.nodeRunning) return NODE_OFFLINE_MSG;
        if (!s.nodeRpcOk) return NODE_RPC_MSG;
        if (!SyncPolicy.SYNCED.equals(s.nodeSyncState)) return NODE_SYNC_MSG;
        return null;
    }

    private static String walletSyncError(Snapshot s) {
        if (!s.walletSyncPresent) return SYNC_STATE_MSG;
        if (s.walletSyncErrorActive || s.walletSyncErrorText) return SYNC_ERROR_MSG;
        if (s.walletSyncStale) return SYNC_STALE_MSG;
        return null;
    }

    /** Null when the owner ticked the previous-signer-stopped confirmation, else the reason. */
    static String validateConfirm(boolean checked) {
        return checked ? null : CONFIRM_MSG;
    }

    /**
     * Whether the last successful full-app export carried the exact current bytes of the journal
     * for {@code kind} (the dashboard's backup.last.manifest_journal_match): TRUE current, FALSE
     * the journal changed since that export, null when there is no backup record or no entry for
     * that journal. Informational for the review checklist; the dashboard endpoint re-verifies.
     */
    static Boolean backupCurrent(Snapshot s, String kind) {
        if (s == null || !s.backupPresent) return null;
        if (KIND_WALLET.equals(kind)) return s.walletBackupMatch;
        if (KIND_VOTER.equals(kind)) return s.voterBackupMatch;
        return null;
    }

    // ---------------------------------------------------------------- redacted details

    /**
     * The whitelisted "View redacted details" lines for one kind. Built only from known enum
     * tokens, booleans and numbers of the typed probe object (plus relative journal names and the
     * backup status): never paths, digests, file sizes, diagnostic/error text, logs, keys.
     * Empty list for a null snapshot or an unknown kind.
     */
    static List<String> redactedDetails(Snapshot s, String kind) {
        List<String> out = new ArrayList<String>();
        if (s == null) return out;
        Journal j = journalFor(s, kind);
        if (j == null) return out;
        String label;
        if (KIND_WALLET.equals(kind)) label = "wallet vote journal (data/wallet/z0-wallet.votes)";
        else if (KIND_VOTER.equals(kind)) label = "finality voter vote journal (data/voter/votes)";
        else return out;
        out.add("Journal: " + label);
        if (!j.present) {
            out.add("Status: unavailable");
            out.add("Backup: " + backupText(backupCurrent(s, kind)));
            return out;
        }
        out.add("Status: " + (j.status == null ? "unknown" : j.status) + bindingPhrase(j.status));
        out.add("Confirmed: " + (j.confirmed ? "true" : "false"));
        out.add("Records: " + numText(j.records)
                + (j.bondTagged == null && j.untagged == null ? "" : " (bond-tagged: " + numText(j.bondTagged) + ", untagged: " + numText(j.untagged) + ")"));
        out.add("Finality floor: " + (j.floor == null ? "not recorded" : j.floor.toString()));
        out.add("Chain matches: " + tri(j.chainMatches));
        out.add("Host state: " + (j.hostState == null ? "unknown" : j.hostState));
        out.add("Writer: " + (j.writerLocked == null ? "unknown" : (j.writerLocked.booleanValue() ? "another writer is using the journal" : "stopped")));
        Aside a = j.aside;
        String archive;
        if (a == null || !a.present) {
            archive = "no preserved archive yet";
        } else {
            String st = a.status == null ? "unknown" : a.status;
            StringBuilder sb = new StringBuilder("a preserved archive exists (");
            sb.append(st);
            if ("ok".equals(st) && a.identicalToLive != null) sb.append(a.identicalToLive.booleanValue() ? ", identical" : ", different");
            if (a.hostState != null) sb.append(", host: ").append(a.hostState);
            if (a.records != null || a.floor != null) {
                sb.append(", records: ").append(numText(a.records));
                sb.append(", floor: ").append(a.floor == null ? "not recorded" : a.floor.toString());
            }
            sb.append(")");
            archive = sb.toString();
        }
        out.add("Archive: " + archive);
        out.add("Recovery: " + phaseText(j.recoveryPhase));
        out.add("Backup: " + backupText(backupCurrent(s, kind)));
        return out;
    }

    private static String bindingPhrase(String status) {
        if ("host_mismatch".equals(status)) return " — written on a different device/installation";
        if ("ok".equals(status)) return " — matches this device";
        if ("unbound".equals(status)) return " — not bound yet";
        if ("host_unverifiable".equals(status)) return " — cannot check";
        if ("damaged".equals(status)) return " — damaged or conflicting records";
        if ("wrong_chain".equals(status)) return " — wrong chain";
        if ("wrong_format".equals(status)) return " — wrong format";
        if ("missing".equals(status)) return " — missing";
        if ("too_large".equals(status)) return " — too large";
        if ("unreadable".equals(status)) return " — unreadable";
        if ("unavailable".equals(status)) return " — unavailable";
        return "";
    }

    private static String numText(Long v) {
        return v == null ? "unknown" : v.toString();
    }

    private static String tri(Boolean b) {
        return b == null ? "unknown" : (b.booleanValue() ? "true" : "false");
    }

    private static String phaseText(String phase) {
        if (phase == null) return "not started";
        if ("reviewable".equals(phase)) return "needs review";
        if ("in_progress".equals(phase)) return "in progress";
        if ("done".equals(phase)) return "completed";
        if ("blocked".equals(phase)) return "blocked";
        return "unknown";
    }

    private static String backupText(Boolean current) {
        if (current == null) return "none";
        return current.booleanValue() ? "current" : "not current";
    }

    // ---------------------------------------------------------------- bridge payloads / copy export

    /**
     * All copy constants as one JSON object, for a page or a host test that wants the exact
     * strings (dashboard/src/ui.js duplicates them identically).
     */
    public static String copyJson() {
        StringBuilder sb = new StringBuilder();
        sb.append("{\"title\":").append(quote(TITLE));
        sb.append(",\"body\":").append(quote(BODY));
        sb.append(",\"button_review\":").append(quote(BUTTON_REVIEW));
        sb.append(",\"button_details\":").append(quote(BUTTON_DETAILS));
        sb.append(",\"button_cancel\":").append(quote(BUTTON_CANCEL));
        sb.append(",\"checkbox\":").append(quote(CHECKBOX));
        sb.append(",\"blocker_line\":").append(quote(BLOCKER_LINE));
        sb.append(",\"voter_title\":").append(quote(VOTER_TITLE));
        sb.append(",\"voter_body\":").append(quote(VOTER_BODY));
        sb.append(",\"also_voter\":").append(quote(ALSO_VOTER));
        sb.append(",\"review_sub\":").append(quote(REVIEW_SUB));
        sb.append(",\"recover_button\":").append(quote(RECOVER_BUTTON));
        sb.append(",\"complete_heading\":").append(quote(COMPLETE_HEADING));
        sb.append(",\"fail_heading\":").append(quote(FAIL_HEADING));
        sb.append(",\"start_button\":").append(quote(START_BUTTON));
        sb.append(",\"close_button\":").append(quote(CLOSE_BUTTON));
        sb.append(",\"done_message\":").append(quote(DONE_MESSAGE));
        sb.append(",\"no_reward_line\":").append(quote(NO_REWARD_LINE));
        sb.append("}");
        return sb.toString();
    }

    /** {"ok":false,"error":<short user-facing reason>,"code":<machine code>} for the bridge. */
    static String errorJson(String code, String message) {
        return "{\"ok\":false,\"error\":" + quote(message == null ? "" : message) + ",\"code\":" + quote(code == null ? "" : code) + "}";
    }

    /** Body of POST /api/wallet/vote-journal/recover (the owner ticked the confirmation). */
    static String recoverRequestBody(String kind, String expectDigest) {
        return "{\"kind\":" + quote(kind == null ? "" : kind) + ",\"expect_digest\":" + quote(expectDigest == null ? "" : expectDigest) + ",\"confirm\":true}";
    }

    /** Body of POST /api/wallet/vote-journal/prepare. */
    static String prepareRequestBody(String kind) {
        return "{\"kind\":" + quote(kind == null ? "" : kind) + "}";
    }

    /** Body of POST /api/wallet/vote-journal/status. */
    static String statusRequestBody() {
        return "{\"refresh\":true}";
    }

    private static final int MAX_CSRF_CHARS = 128;

    /**
     * The per-process CSRF token from the dashboard page's {@code <meta name="csrf" content="…">}
     * tag (dashboard/src/ui.html), or "" when absent or not a short hex token. Hex only, so the
     * value can never inject header or cookie syntax.
     */
    static String csrfTokenFromHtml(String html) {
        if (html == null) return "";
        int scan = 0;
        while (scan < html.length()) {
            int q = html.indexOf("name=\"csrf\"", scan);
            String qs = "name=\"csrf\"";
            if (q < 0) {
                q = html.indexOf("name='csrf'", scan);
                qs = "name='csrf'";
            }
            if (q < 0) return "";
            int tagStart = html.lastIndexOf("<meta", q);
            int tagEnd = html.indexOf('>', q + qs.length());
            if (tagStart < 0 || tagEnd < 0 || tagEnd - tagStart > 600) {
                scan = q + qs.length();
                continue;
            }
            String tag = html.substring(tagStart, tagEnd + 1);
            String v = attrValue(tag, "content");
            if (validCsrf(v)) return v;
            scan = tagEnd + 1;
        }
        return "";
    }

    private static String attrValue(String tag, String name) {
        String[] quotes = {"\"", "'"};
        for (int k = 0; k < quotes.length; k++) {
            String key = name + "=" + quotes[k];
            int i = tag.indexOf(key);
            if (i < 0) continue;
            int start = i + key.length();
            int end = tag.indexOf(quotes[k], start);
            if (end < 0) continue;
            return tag.substring(start, end);
        }
        return "";
    }

    private static boolean validCsrf(String s) {
        if (s == null || s.isEmpty() || s.length() > MAX_CSRF_CHARS) return false;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            boolean hex = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
            if (!hex) return false;
        }
        return true;
    }

    /** JSON string literal for {@code s} (quotes, backslashes and control characters escaped). */
    static String quote(String s) {
        if (s == null) return "\"\"";
        StringBuilder sb = new StringBuilder(s.length() + 2);
        sb.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '"': sb.append("\\\""); break;
                case '\\': sb.append("\\\\"); break;
                case '\n': sb.append("\\n"); break;
                case '\r': sb.append("\\r"); break;
                case '\t': sb.append("\\t"); break;
                case '\b': sb.append("\\b"); break;
                case '\f': sb.append("\\f"); break;
                default:
                    if (c < 0x20) sb.append(String.format("\\u%04x", (int) c));
                    else sb.append(c);
            }
        }
        return sb.append('"').toString();
    }
}
