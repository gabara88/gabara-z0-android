package com.gabara.z0node;

import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.List;
import java.util.Map;

/**
 * v3.2.0 Phase 1: the pure refresh / canonical-verification / reorg / catch-up / backoff state
 * machine of the isolated read-only live-balance scanner. No Android imports: the Android
 * {@code WatchMonitor} wires the real loopback RPC clients, the watch-only {@code z0-wallet-rpc}
 * process and {@code ViewVault}; host tests drive this class with in-memory fakes.
 *
 * One cycle (mirrors scanner.md section 5.4, fail closed at every step):
 * <ol>
 *   <li>settings: run/watch.json must be valid, watch == true, bound identity valid and equal to
 *       the identity of data/watch/z0-wallet.json (the material the watch-only rpc opens);</li>
 *   <li>N1 = z0d getinfo (height, 128-hex tip);</li>
 *   <li>wallet refresh (long timeout, never killed for slowness), then get_height, get_balance,
 *       get_transfers {in:true,out:false};</li>
 *   <li>N2 = z0d getinfo; the bracket must be stable (H2 == H1, T2 == T1) and all reads must
 *       report the same scan height, otherwise the attempt is retried (at most 3);</li>
 *   <li>idScan = z0d getheaders {from:hscan,count:1}.headers[0].id (the canonical block id at the
 *       scan height; a pruned/unavailable lookup fails closed and keeps the previous snapshot);</li>
 *   <li>cross-checked ledger build (WatchLedgerBuilder);</li>
 *   <li>scan behind the node: write a "behind" snapshot (connected=true, canonical=true, node at
 *       H2/T2, scan at hscan/idScan; evaluate withholds the numbers) and retry soon;</li>
 *   <li>scan at the node tip: verify the scan against the checkpoint ring (run/watch.scan.json).
 *       On a reorg walk the ring newest-to-oldest for the highest checkpoint still on the node's
 *       canonical chain, drop the stale ones and re-verify; when none matches, drop the ring,
 *       log "full rescan required" and write no snapshot this cycle;</li>
 *   <li>append the verified checkpoint (ring <= 32, heights >= node height - 2048), write the
 *       checkpoint file, then the live snapshot (node == scan == last good == H2/T2);</li>
 *   <li>node or wallet-rpc failure: write a disconnected snapshot keeping the last canonical
 *       fields and the last good ledger with snapshot_at = the last good snapshot time (so the
 *       status ages); write nothing when no canonical snapshot was ever persisted.</li>
 * </ol>
 *
 * Scheduling ({@link #onNodeSample}, {@link #dueNow}, {@link #onCycleDone}): a new node tip or
 * node down/recovery triggers a cycle within one sample; a quiet chain renews the snapshot at
 * min(fallback, 150) s; failures back off 2, 4, 8, 15, 30, 60 s (a new node sample retries
 * immediately); triggers that arrive while a cycle runs coalesce into exactly one follow-up.
 */
final class WatchScanner {
    // ---------------------------------------------------------------- injected interfaces

    /** z0d local RPC read surface (127.0.0.1:9930, data/rpc-token). */
    interface Node {
        /** getinfo; null when unreachable/invalid. */
        WatchRpcJson.NodeInfo getInfo();

        /** getheaders {from:height,count:1} canonical block id at height; "" when unavailable/pruned. */
        String headerIdAt(long height);

        /**
         * getstakinginfo.reward_maturity in blocks; 0 when a well-formed reply does not report
         * it (legacy node), -1 when the RPC failed or the reply was invalid (the cycle fails
         * closed and keeps the previous snapshot).
         */
        long rewardMaturityBlocks();
    }

    /** watch-only z0-wallet-rpc read surface (127.0.0.1:9941, run/watch-rpc-token). */
    interface Wallet {
        /** refresh {} (syncs; long timeout). False when the rpc is down or the sync failed. */
        boolean refresh(long timeoutMs);

        WatchRpcJson.WalletHeight getHeight();

        WatchRpcJson.Balance getBalance();

        /** get_transfers {in:true,out:false,min_height:minHeight}; null on failure. */
        WatchRpcJson.TransfersPage getTransfers(long minHeight);

        /** get_reward_account (unclaimed diagnostics only); null when unavailable/unsupported. */
        WatchRpcJson.Rewards getRewardAccount();
    }

    interface Clock {
        long nowSec();

        long nowMs();
    }

    /** File surface owned by the caller (run/watch.json, run/watch.scan.json, snapshot, bonds). */
    interface Store {
        String readWatchSettings();

        /** Identity derived from data/watch/z0-wallet.json ("" when missing/unreadable). */
        String readWatchMaterialIdentity();

        String readScanState();

        String readBondCache();

        /** run/wallet.staking.json (public claim metadata cache; "" when absent). */
        String readStakingCache();

        void writeScanState(String json);

        void writeSnapshot(String json);

        void log(String message);
    }

    // ---------------------------------------------------------------- constants

    static final int MAX_ATTEMPTS = 3;
    static final int STATE_VERSION = 1;
    static final int BEHIND_RETRY_MS = 5000;
    static final int DISABLED_POLL_MS = 2000;

    // ---------------------------------------------------------------- cycle result

    /** Outcome of one runCycle(). */
    static final class CycleResult {
        public static final int LIVE = 1;
        public static final int BEHIND = 2;
        public static final int DISCONNECTED = 3;
        public static final int KEEP_PREVIOUS = 4;
        public static final int DISABLED = 5;
        public static final int SKIPPED = 6;
        public int kind;
        public String reason = "";
        public boolean wroteSnapshot;
        public boolean fullRescan;
        public long nodeHeight = -1;
        public long scanHeight = -1;

        static CycleResult of(int kind, String reason) {
            CycleResult r = new CycleResult();
            r.kind = kind;
            r.reason = reason == null ? "" : reason;
            return r;
        }

        public boolean ok() {
            return kind == LIVE || kind == BEHIND;
        }
    }

    // ---------------------------------------------------------------- checkpoint state

    /** A persisted checkpoint (verified canonical height, block id and the verified ledger). */
    static final class Cp {
        long height;
        String hash = "";
        long at;
        WatchLedgerBuilder.Ledger ledger;
        boolean bondsKnown;
        long bondCacheAt;
        long bondCacheHeight;
        WatchRpcJson.Rewards rewards;
    }

    /** run/watch.scan.json contents, ascending by height. */
    static final class ScanState {
        String identity = "";
        final List<Cp> cps = new ArrayList<Cp>();

        Cp newest() {
            return cps.isEmpty() ? null : cps.get(cps.size() - 1);
        }

        List<Cp> descending() {
            List<Cp> copy = new ArrayList<Cp>(cps);
            Collections.sort(copy, new Comparator<Cp>() {
                @Override
                public int compare(Cp a, Cp b) {
                    if (a.height == b.height) return 0;
                    return a.height > b.height ? -1 : 1;
                }
            });
            return copy;
        }

        void dropAbove(long height) {
            for (int i = cps.size() - 1; i >= 0; i--) {
                if (cps.get(i).height > height) cps.remove(i);
            }
        }

        void put(Cp cp) {
            dropAbove(cp.height);
            for (int i = 0; i < cps.size(); i++) {
                if (cps.get(i).height == cp.height) {
                    cps.set(i, cp);
                    return;
                }
            }
            cps.add(cp);
            Collections.sort(cps, new Comparator<Cp>() {
                @Override
                public int compare(Cp a, Cp b) {
                    if (a.height == b.height) return 0;
                    return a.height < b.height ? -1 : 1;
                }
            });
        }

        /** Ring bound: drop checkpoints older than nodeHeight - 2048 and keep at most 32 newest. */
        void prune(long nodeHeight) {
            long floor = nodeHeight - WatchPolicy.CHECKPOINT_SPAN;
            for (int i = cps.size() - 1; i >= 0; i--) {
                if (cps.get(i).height < floor) cps.remove(i);
            }
            while (cps.size() > WatchPolicy.CHECKPOINT_RING) cps.remove(0);
        }

        void clear() {
            cps.clear();
        }

        String toJson(String identity) {
            Cp lg = newest();
            StringBuilder o = new StringBuilder(1024);
            o.append("{\"version\":").append(STATE_VERSION);
            o.append(",\"identity\":").append(WatchSnapshotBuilder.jstr(identity == null ? "" : identity));
            o.append(",\"last_good_height\":").append(lg == null ? 0 : lg.height);
            o.append(",\"last_good_hash\":").append(WatchSnapshotBuilder.jstr(lg == null ? "" : lg.hash));
            o.append(",\"last_good_at\":").append(lg == null ? 0 : lg.at);
            o.append(",\"checkpoints\":[");
            for (int i = 0; i < cps.size(); i++) {
                Cp c = cps.get(i);
                if (i > 0) o.append(',');
                o.append("{\"height\":").append(c.height);
                o.append(",\"hash\":").append(WatchSnapshotBuilder.jstr(c.hash));
                o.append(",\"at\":").append(c.at);
                o.append(",\"ledger\":").append(ledgerJson(c.ledger));
                o.append(",\"bonds_known\":").append(c.bondsKnown);
                o.append(",\"bond_cache_at\":").append(c.bondCacheAt);
                o.append(",\"bond_cache_height\":").append(c.bondCacheHeight);
                o.append(",\"rewards\":");
                if (c.rewards == null) {
                    o.append("null");
                } else {
                    o.append("{\"supported\":").append(c.rewards.supported);
                    o.append(",\"registered\":").append(c.rewards.registered);
                    o.append(",\"claimable_atoms\":").append(c.rewards.claimable);
                    o.append(",\"total_atoms\":").append(c.rewards.total).append('}');
                }
                o.append('}');
            }
            o.append("]}");
            return o.toString();
        }

        /**
         * Parse run/watch.scan.json. Any malformed content, wrong version or identity mismatch
         * yields an empty state (the next verified cycle rebuilds the ring). Never throws.
         */
        static ScanState fromJson(String raw, String identity) {
            ScanState st = new ScanState();
            st.identity = identity == null ? "" : identity;
            if (raw == null || raw.isEmpty()) return st;
            try {
                Object parsed = NodeRpcJson.parse(raw);
                if (!(parsed instanceof Map)) return st;
                Map<?, ?> m = (Map<?, ?>) parsed;
                if (WatchRpcJson.u64(m.get("version")) != STATE_VERSION) return st;
                Object idO = m.get("identity");
                if (!(idO instanceof String) || !identity.equals(idO)) return st;
                Object listO = m.get("checkpoints");
                if (!(listO instanceof List)) return st;
                ScanState tmp = new ScanState();
                tmp.identity = identity;
                for (Object co : (List<?>) listO) {
                    if (!(co instanceof Map)) return st;
                    Cp c = cpFromJson((Map<?, ?>) co);
                    if (c == null) return st;
                    tmp.cps.add(c);
                }
                Collections.sort(tmp.cps, new Comparator<Cp>() {
                    @Override
                    public int compare(Cp a, Cp b) {
                        if (a.height == b.height) return 0;
                        return a.height < b.height ? -1 : 1;
                    }
                });
                // Drop duplicate heights (keep the last/newest entry for a height).
                for (int i = tmp.cps.size() - 1; i > 0; i--) {
                    if (tmp.cps.get(i).height == tmp.cps.get(i - 1).height) tmp.cps.remove(i - 1);
                }
                if (tmp.cps.size() > WatchPolicy.CHECKPOINT_RING) {
                    while (tmp.cps.size() > WatchPolicy.CHECKPOINT_RING) tmp.cps.remove(0);
                }
                return tmp;
            } catch (Throwable t) {
                return st;
            }
        }

        private static Cp cpFromJson(Map<?, ?> m) {
            long h = WatchRpcJson.u64(m.get("height"));
            Object hashO = m.get("hash");
            if (h <= 0 || !(hashO instanceof String) || !WatchPolicy.isValidHash((String) hashO)) return null;
            long at = WatchRpcJson.u64(m.get("at"));
            if (at < 0) return null;
            WatchLedgerBuilder.Ledger led = ledgerFromJson(m.get("ledger"));
            if (led == null) return null;
            Cp c = new Cp();
            c.height = h;
            c.hash = (String) hashO;
            c.at = at;
            c.ledger = led;
            Object bk = m.get("bonds_known");
            c.bondsKnown = bk instanceof Boolean && ((Boolean) bk).booleanValue();
            long bca = WatchRpcJson.u64(m.get("bond_cache_at"));
            c.bondCacheAt = bca < 0 ? 0 : bca;
            long bch = WatchRpcJson.u64(m.get("bond_cache_height"));
            c.bondCacheHeight = bch < 0 ? 0 : bch;
            Object ro = m.get("rewards");
            if (ro instanceof Map) {
                WatchRpcJson.Rewards rw = new WatchRpcJson.Rewards();
                Map<?, ?> rm = (Map<?, ?>) ro;
                Object sup = rm.get("supported");
                Object reg = rm.get("registered");
                long cl = WatchRpcJson.u64(rm.get("claimable_atoms"));
                long tot = WatchRpcJson.u64(rm.get("total_atoms"));
                if (sup instanceof Boolean && reg instanceof Boolean && cl >= 0 && tot >= 0 && cl <= tot && tot < WatchPolicy.MAX_ATOMS) {
                    rw.supported = ((Boolean) sup).booleanValue();
                    rw.registered = ((Boolean) reg).booleanValue();
                    rw.claimable = cl;
                    rw.total = tot;
                    c.rewards = rw;
                }
            }
            return c;
        }
    }

    static String ledgerJson(WatchLedgerBuilder.Ledger l) {
        StringBuilder o = new StringBuilder(256);
        o.append("{\"spendable_atoms\":").append(l.spendableAtoms);
        o.append(",\"immature_atoms\":").append(l.immatureAtoms);
        o.append(",\"bonded_atoms\":").append(l.bondedAtoms);
        o.append(",\"bond_count\":").append(l.bondCount);
        o.append(",\"pending_change_atoms\":").append(l.pendingChangeAtoms);
        o.append(",\"pending_out_atoms\":").append(l.pendingOutAtoms);
        o.append(",\"deposits_atoms\":").append(l.depositsAtoms);
        o.append(",\"mining_rewards_atoms\":").append(l.miningRewardsAtoms);
        o.append(",\"staking_rewards_atoms\":").append(l.stakingRewardsAtoms);
        o.append(",\"mining_rewards_immature_atoms\":").append(l.miningRewardsImmatureAtoms);
        o.append(",\"staking_rewards_immature_atoms\":").append(l.stakingRewardsImmatureAtoms);
        o.append(",\"note_count\":").append(l.noteCount).append('}');
        return o.toString();
    }

    static WatchLedgerBuilder.Ledger ledgerFromJson(Object o) {
        if (!(o instanceof Map)) return null;
        Map<?, ?> m = (Map<?, ?>) o;
        WatchLedgerBuilder.Ledger l = new WatchLedgerBuilder.Ledger();
        l.spendableAtoms = WatchRpcJson.u64(m.get("spendable_atoms"));
        l.immatureAtoms = WatchRpcJson.u64(m.get("immature_atoms"));
        l.bondedAtoms = WatchRpcJson.u64(m.get("bonded_atoms"));
        l.bondCount = WatchRpcJson.u64(m.get("bond_count"));
        l.pendingChangeAtoms = WatchRpcJson.u64(m.get("pending_change_atoms"));
        l.pendingOutAtoms = WatchRpcJson.u64(m.get("pending_out_atoms"));
        l.depositsAtoms = WatchRpcJson.u64(m.get("deposits_atoms"));
        l.miningRewardsAtoms = WatchRpcJson.u64(m.get("mining_rewards_atoms"));
        l.stakingRewardsAtoms = WatchRpcJson.u64(m.get("staking_rewards_atoms"));
        l.miningRewardsImmatureAtoms = WatchRpcJson.u64(m.get("mining_rewards_immature_atoms"));
        l.stakingRewardsImmatureAtoms = WatchRpcJson.u64(m.get("staking_rewards_immature_atoms"));
        l.noteCount = WatchRpcJson.u64(m.get("note_count"));
        if (!WatchLedgerBuilder.ledgerWithinBounds(l)) return null;
        return l;
    }

    // ---------------------------------------------------------------- instance state

    private final Node node;
    private final Wallet wallet;
    private final Clock clock;
    private final Store store;

    private long lastSampleHeight = -1;
    private String lastSampleTip = "";
    private boolean haveSample = false;
    private boolean nodeDown = false;
    private boolean sampleDirty = false;
    private boolean cycleRequested = true;
    private boolean disabled = false;
    private boolean inFlight = false;
    private int failureStreak = 0;
    private long retryAtMs = 0;
    private long nextFallbackAtMs = 0;
    private long lastCycleStartMs = 0;
    private long lastLiveMs = 0;
    private long lastStaleBondsLogAtMs = 0;

    WatchScanner(Node node, Wallet wallet, Clock clock, Store store) {
        if (node == null || wallet == null || clock == null || store == null) throw new IllegalArgumentException("missing scanner dependency");
        this.node = node;
        this.wallet = wallet;
        this.clock = clock;
        this.store = store;
    }

    // ---------------------------------------------------------------- scheduler

    /** Feed a z0d getinfo sample (every ~10 s from NodeService.tick; ok=false on failure). */
    synchronized void onNodeSample(boolean ok, long height, String tip) {
        if (ok && height > 0 && tip != null && WatchPolicy.isValidHash(tip)) {
            boolean changed = !haveSample || nodeDown || height != lastSampleHeight || !tip.equals(lastSampleTip);
            haveSample = true;
            nodeDown = false;
            lastSampleHeight = height;
            lastSampleTip = tip;
            if (changed) sampleDirty = true;
        } else {
            boolean wasDown = nodeDown;
            nodeDown = true;
            if (!wasDown) sampleDirty = true;
        }
    }

    /** Wake trigger (enrolment, resume after restore, rpc restart): run a cycle as soon as possible. */
    synchronized void requestCycle() {
        cycleRequested = true;
    }

    /**
     * Release an in-flight cycle whose result was discarded (revoke/enrol generation moved):
     * without this dueNow() would stay false forever (inFlight never cleared; review fix).
     */
    synchronized void abandonCycle() {
        inFlight = false;
        cycleRequested = true;
    }

    /** Reset the in-memory schedule (used after a wipe/opt-out); the next tick polls again. */
    synchronized void resetState() {
        inFlight = false;
        sampleDirty = false;
        cycleRequested = true;
        disabled = false;
        failureStreak = 0;
        retryAtMs = 0;
        nextFallbackAtMs = 0;
        lastSampleHeight = -1;
        lastSampleTip = "";
        haveSample = false;
        nodeDown = false;
    }

    synchronized boolean isInFlight() {
        return inFlight;
    }

    synchronized boolean isDisabled() {
        return disabled;
    }

    synchronized int failureStreak() {
        return failureStreak;
    }

    synchronized long lastLiveAtMs() {
        return lastLiveMs;
    }

    /** Earliest time the next cycle may start (diagnostics / worker wake-up hint). */
    synchronized long nextDueAtMs() {
        if (cycleRequested) return lastCycleStartMs;
        if (disabled || failureStreak > 0) return retryAtMs;
        return Math.min(nextFallbackAtMs, retryAtMs);
    }

    /** A new node sample is pending (the worker should wake as soon as the backoff allows). */
    synchronized boolean samplePending() {
        return sampleDirty;
    }

    private int currentFallbackSecs() {
        try {
            WatchPolicy.Settings s = WatchPolicy.parseWatchSettings(store.readWatchSettings());
            if (s.valid) return s.fallbackSeconds;
        } catch (Throwable ignored) {
        }
        return WatchPolicy.DEFAULT_FALLBACK_SECS;
    }

    /**
     * True when a refresh cycle should start now; marks the cycle in flight and re-arms the
     * fallback timer. Triggers that arrive while a cycle is in flight are refused here and
     * coalesce into the follow-up decided by {@link #onCycleDone}.
     */
    synchronized boolean dueNow(long nowMs) {
        if (inFlight) return false;
        long effMs = WatchPolicy.effectiveFallbackSecs(currentFallbackSecs()) * 1000L;
        boolean due = false;
        if (cycleRequested) {
            due = true;
        } else if (disabled) {
            due = nowMs >= retryAtMs;
        } else if (sampleDirty) {
            // A new node tip (or node down / recovery) retries immediately, even after a failure.
            due = true;
        } else if (nowMs >= nextFallbackAtMs && nowMs >= retryAtMs) {
            due = true;
        } else if (failureStreak > 0 && nowMs >= retryAtMs) {
            due = true;
        }
        if (due) {
            inFlight = true;
            cycleRequested = false;
            sampleDirty = false;
            lastCycleStartMs = nowMs;
            nextFallbackAtMs = nowMs + effMs;
        }
        return due;
    }

    /** Report the cycle outcome and arm the retry/fallback schedule. */
    synchronized void onCycleDone(CycleResult r, long nowMs) {
        inFlight = false;
        if (r == null) r = CycleResult.of(CycleResult.KEEP_PREVIOUS, "no result");
        long effMs = WatchPolicy.effectiveFallbackSecs(currentFallbackSecs()) * 1000L;
        switch (r.kind) {
            case CycleResult.LIVE:
                failureStreak = 0;
                retryAtMs = 0;
                disabled = false;
                lastLiveMs = nowMs;
                nextFallbackAtMs = nowMs + effMs;
                break;
            case CycleResult.BEHIND:
                failureStreak = 0;
                retryAtMs = 0;
                disabled = false;
                nextFallbackAtMs = nowMs + BEHIND_RETRY_MS;
                break;
            case CycleResult.DISABLED:
            case CycleResult.SKIPPED:
                failureStreak = 0;
                disabled = true;
                retryAtMs = nowMs + DISABLED_POLL_MS;
                break;
            case CycleResult.DISCONNECTED:
            case CycleResult.KEEP_PREVIOUS:
            default:
                failureStreak++;
                disabled = false;
                retryAtMs = nowMs + WatchPolicy.backoffSecs(failureStreak) * 1000L;
                break;
        }
        // Triggers that arrived while the cycle ran are kept (cycleRequested / sampleDirty) and
        // coalesce into exactly one follow-up cycle on the next dueNow().
    }

    // ---------------------------------------------------------------- cycle

    private static WatchPolicy.Settings settings(Store store) {
        try {
            return WatchPolicy.parseWatchSettings(store.readWatchSettings());
        } catch (Throwable t) {
            return new WatchPolicy.Settings();
        }
    }

    /** One refresh cycle (see the class comment). Never throws; failures are KEEP/DISCONNECTED. */
    CycleResult runCycle() {
        WatchPolicy.Settings s = settings(store);
        if (!s.valid || !s.watch || !WatchPolicy.validIdentity(s.boundIdentity)) {
            return CycleResult.of(CycleResult.DISABLED, s.valid ? "monitoring disabled" : "no valid watch settings");
        }
        String mat = safe(store.readWatchMaterialIdentity()).trim();
        if (!WatchPolicy.validIdentity(mat) || !mat.equals(s.boundIdentity)) {
            return CycleResult.of(CycleResult.SKIPPED, mat.isEmpty() ? "watch wallet material missing" : "watch wallet identity differs");
        }
        ScanState st = ScanState.fromJson(safe(store.readScanState()), s.boundIdentity);
        String lastReason = "no attempt";
        for (int attempt = 1; attempt <= MAX_ATTEMPTS; attempt++) {
            WatchRpcJson.NodeInfo n1 = node.getInfo();
            if (n1 == null || !n1.ok()) return disconnected(st, "node unreachable");
            boolean refreshed;
            try {
                refreshed = wallet.refresh(WatchRpcClient.REFRESH_TIMEOUT_MS);
            } catch (Throwable t) {
                refreshed = false;
            }
            if (!refreshed) return disconnected(st, "watch rpc refresh failed");
            WatchRpcJson.WalletHeight h;
            WatchRpcJson.Balance b;
            WatchRpcJson.TransfersPage t;
            try {
                h = wallet.getHeight();
                b = wallet.getBalance();
                t = wallet.getTransfers(0);
            } catch (Throwable e) {
                h = null;
                b = null;
                t = null;
            }
            if (h == null || !h.ok() || b == null || t == null) return disconnected(st, "watch rpc reply invalid");
            if (h.syncError != null && !h.syncError.isEmpty()) return disconnected(st, "wallet sync error: " + shortText(h.syncError));
            WatchRpcJson.NodeInfo n2 = node.getInfo();
            if (n2 == null || !n2.ok()) return disconnected(st, "node unreachable");
            boolean stable = n2.height == n1.height && n2.tip.equals(n1.tip);
            boolean agree = b.height == h.height && t.height == h.height;
            if (!stable || !agree) {
                lastReason = !stable ? "node tip moved during the scan" : "wallet reads disagreed on the scan height";
                continue;
            }
            long hscan = h.height;
            if (hscan <= 0 || hscan > n2.height) {
                lastReason = hscan > n2.height ? "scan ahead of node" : "invalid scan height";
                continue;
            }
            String idScan = safe(node.headerIdAt(hscan)).trim();
            if (!WatchPolicy.isValidHash(idScan)) {
                return keep(st, "canonical header lookup unavailable at height " + hscan);
            }
            if (hscan == n2.height && !idScan.equals(n2.tip)) {
                lastReason = "node tip header mismatch";
                continue;
            }
            WatchRpcJson.Rewards rw = null;
            try {
                rw = wallet.getRewardAccount();
            } catch (Throwable ignored) {
            }
            long now = clock.nowSec();
            WatchBonds.Bonds bonds = WatchBonds.parse(safe(store.readBondCache()));
            WatchBonds.Staking staking = WatchBonds.parseStaking(safe(store.readStakingCache()));
            // Truthfulness (review fix): a cache older than 30 minutes or more than 256 blocks
            // from the node tip is stale and withheld as Unavailable, like an absent/unparseable
            // cache; the doc promise is "absent or stale -> Unavailable (never zero)".
            boolean bondStale = !WatchBonds.staleReason(bonds, now, n2.height).isEmpty();
            boolean bondsKnown = bonds.known() && !bondStale;
            logBondStaleness(bonds, now, n2.height);
            long nodeMaturity = node.rewardMaturityBlocks();
            if (nodeMaturity < 0) return keep(st, "reward maturity unavailable (getstakinginfo failed)");
            WatchLedgerBuilder.Ledger ledger = WatchLedgerBuilder.build(b, t, bonds, bondsKnown, staking, nodeMaturity);
            if (!ledger.ok()) {
                lastReason = "ledger cross-check failed: " + ledger.error;
                continue;
            }
            long bondAt = bondsKnown ? bonds.at : 0;
            long bondHeight = bondsKnown && bonds.hasHeader ? bonds.headerHeight : 0;

            if (hscan < n2.height) {
                Cp lg = st.newest();
                WatchSnapshotBuilder.Snapshot snap = WatchSnapshotBuilder.behind(n2.height, n2.tip, hscan, idScan,
                        lg == null ? 0 : lg.height, lg == null ? "" : lg.hash, now, ledger,
                        bondsKnown, bondAt, bondHeight, rw, t.transfers);
                String json = WatchSnapshotBuilder.render(snap, now);
                if (json == null) return keep(st, "behind snapshot rejected: " + WatchSnapshotBuilder.validate(snap, now));
                store.writeSnapshot(json);
                CycleResult r = CycleResult.of(CycleResult.BEHIND, "scan is " + (n2.height - hscan) + " block(s) behind");
                r.wroteSnapshot = true;
                r.nodeHeight = n2.height;
                r.scanHeight = hscan;
                return r;
            }

            // hscan == node height and idScan == node tip: verify canonicality against the ring.
            Cp top = st.newest();
            Cp survivor = top;
            if (top != null) {
                boolean needWalk = top.height > n2.height;
                if (!needWalk) {
                    String cid = safe(node.headerIdAt(top.height)).trim();
                    if (!WatchPolicy.isValidHash(cid)) return keep(st, "checkpoint header lookup unavailable at height " + top.height);
                    needWalk = !cid.equals(top.hash);
                }
                if (needWalk) {
                    survivor = null;
                    boolean unavailable = false;
                    for (Cp cp : st.descending()) {
                        if (cp.height > n2.height) continue;
                        String ch = safe(node.headerIdAt(cp.height)).trim();
                        if (!WatchPolicy.isValidHash(ch)) {
                            unavailable = true;
                            break;
                        }
                        if (ch.equals(cp.hash)) {
                            survivor = cp;
                            break;
                        }
                    }
                    if (unavailable) return keep(st, "checkpoint header lookup unavailable during reorg verification");
                    if (survivor == null) {
                        st.clear();
                        store.writeScanState(st.toJson(s.boundIdentity));
                        store.log("watch scanner: no checkpoint matches the node's canonical chain; full rescan required (block " + n2.height + ") — re-enrol live balances if this persists");
                        CycleResult r = keep(st, "no checkpoint matches the node's canonical chain; full rescan required");
                        r.fullRescan = true;
                        return r;
                    }
                    long rolled = top.height - survivor.height;
                    st.dropAbove(survivor.height);
                    store.log("watch scanner: reorg rolled back " + rolled + " block(s) to the last good checkpoint at height " + survivor.height + " (node height " + n2.height + ")");
                }
            }
            WatchPolicy.View view = new WatchPolicy.View();
            view.viewLevel = "full";
            view.connected = true;
            view.canonical = true;
            view.nodeHeight = n2.height;
            view.scanHeight = hscan;
            view.nodeTipHash = n2.tip;
            view.scanTipHash = idScan;
            view.lastGoodHeight = survivor == null ? 0 : survivor.height;
            view.lastGoodHash = survivor == null ? "" : survivor.hash;
            WatchPolicy.Checkpoint lastCp = survivor == null ? null : new WatchPolicy.Checkpoint(survivor.height, survivor.hash);
            String verr = WatchPolicy.verifyCanonical(view, lastCp);
            if (verr != null) return keep(st, "canonical verification failed: " + verr);

            Cp cp = new Cp();
            cp.height = n2.height;
            cp.hash = n2.tip;
            cp.at = now;
            cp.ledger = ledger;
            cp.bondsKnown = bondsKnown;
            cp.bondCacheAt = bondAt;
            cp.bondCacheHeight = bondHeight;
            cp.rewards = rw;
            st.dropAbove(cp.height);
            st.put(cp);
            st.prune(n2.height);
            store.writeScanState(st.toJson(s.boundIdentity));
            WatchSnapshotBuilder.Snapshot snap = WatchSnapshotBuilder.live(n2.height, n2.tip, now, ledger,
                    bondsKnown, bondAt, bondHeight, rw, t.transfers);
            String json = WatchSnapshotBuilder.render(snap, now);
            if (json == null) return keep(st, "live snapshot rejected: " + WatchSnapshotBuilder.validate(snap, now));
            store.writeSnapshot(json);
            CycleResult r = CycleResult.of(CycleResult.LIVE, "live");
            r.wroteSnapshot = true;
            r.nodeHeight = n2.height;
            r.scanHeight = hscan;
            return r;
        }
        return keep(st, lastReason);
    }

    private CycleResult disconnected(ScanState st, String why) {
        Cp cp = st.newest();
        if (cp == null) {
            return CycleResult.of(CycleResult.DISCONNECTED, why + " (no canonical snapshot yet)");
        }
        long now = clock.nowSec();
        WatchSnapshotBuilder.Snapshot snap = WatchSnapshotBuilder.disconnected(cp.height, cp.hash, cp.height, cp.hash,
                cp.height, cp.hash, cp.at, cp.ledger, cp.bondsKnown, cp.bondCacheAt, cp.bondCacheHeight, cp.rewards);
        String json = WatchSnapshotBuilder.render(snap, now);
        if (json == null) return CycleResult.of(CycleResult.KEEP_PREVIOUS, why + " (invalid last checkpoint)");
        store.writeSnapshot(json);
        CycleResult r = CycleResult.of(CycleResult.DISCONNECTED, why);
        r.wroteSnapshot = true;
        return r;
    }

    private CycleResult keep(ScanState st, String why) {
        return CycleResult.of(CycleResult.KEEP_PREVIOUS, why);
    }

    private void logBondStaleness(WatchBonds.Bonds bonds, long nowSec, long nodeHeight) {
        String stale = WatchBonds.staleReason(bonds, nowSec, nodeHeight);
        if (stale.isEmpty()) return;
        long nowMs = clock.nowMs();
        // One warning per 10 minutes at most (the age inside the text changes every minute).
        if (lastStaleBondsLogAtMs > 0 && nowMs >= lastStaleBondsLogAtMs && nowMs - lastStaleBondsLogAtMs < 10L * 60L * 1000L) return;
        lastStaleBondsLogAtMs = nowMs;
        store.log("watch scanner: " + stale + " (bond figures withheld as Unavailable; refresh bonds in Staking when unlocked)");
    }

    private static String safe(String s) {
        return s == null ? "" : s;
    }

    private static String shortText(String s) {
        String t = s == null ? "" : s.trim().replaceAll("[\\p{Cntrl}]+", " ");
        return t.length() > 120 ? t.substring(0, 120) : t;
    }
}
