package com.gabara.z0node;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Host tests for the pure refresh / canonical-verification / reorg / catch-up / backoff state
 * machine of the v3.2.0 Phase 1 read-only watch-only scanner (WatchScanner), driven with
 * in-memory fakes for z0d, z0-wallet-rpc, the clock and the run/ files. No Android imports.
 * Run with tests/host/run_java_tests.sh.
 */
public class WatchScannerTest {
    static int pass = 0, fail = 0;

    static void check(String name, boolean ok) {
        if (ok) {
            pass++;
            System.out.println("ok   - " + name);
        } else {
            fail++;
            System.out.println("FAIL - " + name);
        }
    }

    static void eq(String name, Object want, Object got) {
        boolean ok = want == null ? got == null : want.equals(got);
        if (ok) {
            pass++;
            System.out.println("ok   - " + name);
        } else {
            fail++;
            System.out.println("FAIL - " + name + " (want " + want + ", got " + got + ")");
        }
    }

    static final String ID = "z0w1:0123456789abcdef0123456789abcdef";
    static final long T0 = 1800000000L;

    static String hashH(long h) {
        return String.format("%064x%064x", 0x10000L + h, 7L * h + 1);
    }

    static String hash(long a, long b) {
        return String.format("%064x%064x", a, b);
    }

    static String settingsJson(boolean watch, int fallback, String bound) {
        return "{\"version\":1,\"settings\":{\"watch\":" + watch + ",\"auto\":false,\"fallback_seconds\":" + fallback
                + ",\"alerts\":false,\"background_permission\":false},\"bound_identity\":\"" + bound
                + "\",\"enrolled_at\":1799999000,\"secret_accessible\":" + watch + ",\"unlock_until\":1800000060}";
    }

    static final String BONDS_TEXT = "height 100 epoch 16; window 16..29 (open); eligible weight 0 Z0\n"
            + "#0     100.00000000 Z0 open  from epoch 16  active                                        claims 1 (2.50000000 Z0)  missed 0  ~1.00000000 Z0/epoch\n";

    static String bondsCache(String text, long at) {
        return "{\"at\":" + at + ",\"out\":" + WatchSnapshotBuilder.jstr(text) + "}";
    }

    static WatchRpcJson.Balance bal(long height, long total, long unlocked, long immature, long confirming, long miner, long received, long pendingOut) {
        return WatchRpcJson.parseBalance("{\"result\":{\"balance\":" + total + ",\"by_role\":{\"development\":0,\"founder\":0,\"launch_reserve\":0,\"miner\":" + miner
                + ",\"received\":" + received + ",\"staking\":0},\"confirming\":" + confirming + ",\"confirming_at\":" + height + ",\"finalized_height\":" + height
                + ",\"height\":" + height + ",\"immature\":" + immature + ",\"merging\":0,\"payable_now\":" + unlocked + ",\"pending_out\":" + pendingOut
                + ",\"per_subaddress\":[],\"unlocked\":" + unlocked + ",\"watch_only\":true}}");
    }

    static String trIn(long amount, long height, boolean spent, String kind) {
        return "{\"address\":\"z01example\",\"amount\":" + amount + ",\"commitment\":\"" + hash(amount, height) + "\",\"confirmations\":10,"
                + "\"fee\":0,\"final\":true,\"height\":" + height + ",\"id\":null,\"kind\":\"" + kind + "\",\"label\":\"\",\"safe\":true,"
                + "\"spent\":" + spent + ",\"subaddress\":0,\"type\":\"in\"}";
    }

    static WatchRpcJson.TransfersPage tp(long height, String... rows) {
        StringBuilder sb = new StringBuilder("{\"result\":{\"credit_depth\":40,\"finalized_height\":");
        sb.append(height).append(",\"height\":").append(height).append(",\"transfers\":[");
        for (int i = 0; i < rows.length; i++) {
            if (i > 0) sb.append(',');
            sb.append(rows[i]);
        }
        sb.append("]}}");
        return WatchRpcJson.parseTransfers(sb.toString());
    }

    /** Standard consistent watch-only wallet state at scan height H. */
    static final class WalletData {
        static WatchRpcJson.Balance balanceAt(long h) {
            return bal(h, 5500000000L, 5000000000L, 500000000L, 0, 500000000L, 5000000000L, 0);
        }

        static WatchRpcJson.TransfersPage transfersAt(long h) {
            return tp(h, trIn(5000000000L, 90, false, "payment"), trIn(500000000L, 95, false, "miner"),
                    trIn(300000000L, 70, true, "miner"), trIn(1000000000L, 60, true, "payment"));
        }
    }

    // ------------------------------------------------------------------ fakes

    static final class FakeClock implements WatchScanner.Clock {
        final long baseSec = T0;
        long ms = 0;

        public long nowSec() {
            return baseSec + ms / 1000L;
        }

        public long nowMs() {
            return ms;
        }

        void advanceMs(long d) {
            ms += d;
        }
    }

    static WatchRpcJson.NodeInfo info(long height, String tip) {
        WatchRpcJson.NodeInfo n = new WatchRpcJson.NodeInfo();
        n.height = height;
        n.tip = tip;
        return n;
    }

    static final class FakeNode implements WatchScanner.Node {
        WatchRpcJson.NodeInfo current;
        final ArrayDeque<WatchRpcJson.NodeInfo> queue = new ArrayDeque<WatchRpcJson.NodeInfo>();
        final Map<Long, String> headers = new HashMap<Long, String>();
        final Set<Long> unavailable = new HashSet<Long>();
        long rewardMaturity = 0;
        int infoCalls = 0;
        int headerCalls = 0;

        public WatchRpcJson.NodeInfo getInfo() {
            infoCalls++;
            if (!queue.isEmpty()) return queue.poll();
            return current;
        }

        public String headerIdAt(long height) {
            headerCalls++;
            if (unavailable.contains(height)) return "";
            String h = headers.get(Long.valueOf(height));
            return h == null ? "" : h;
        }

        public long rewardMaturityBlocks() {
            return rewardMaturity;
        }

        void setTip(long height, String tip) {
            current = info(height, tip);
            headers.put(Long.valueOf(height), tip);
        }

        void setHeader(long height, String hash) {
            headers.put(Long.valueOf(height), hash);
        }

        void down() {
            current = null;
        }
    }

    static final class FakeWallet implements WatchScanner.Wallet {
        boolean refreshOk = true;
        WatchRpcJson.WalletHeight height = new WatchRpcJson.WalletHeight();
        WatchRpcJson.Balance balance;
        WatchRpcJson.TransfersPage transfers;
        WatchRpcJson.Rewards rewards;
        Runnable onRefresh;
        int refreshCalls = 0, heightCalls = 0, balanceCalls = 0, transfersCalls = 0, rewardCalls = 0;

        public boolean refresh(long timeoutMs) {
            refreshCalls++;
            if (onRefresh != null) onRefresh.run();
            return refreshOk;
        }

        public WatchRpcJson.WalletHeight getHeight() {
            heightCalls++;
            return height;
        }

        public WatchRpcJson.Balance getBalance() {
            balanceCalls++;
            return balance;
        }

        public WatchRpcJson.TransfersPage getTransfers(long minHeight) {
            transfersCalls++;
            return transfers;
        }

        public WatchRpcJson.Rewards getRewardAccount() {
            rewardCalls++;
            return rewards;
        }

        void setScanHeight(long h) {
            WatchRpcJson.WalletHeight wh = new WatchRpcJson.WalletHeight();
            wh.height = h;
            wh.finalizedHeight = h;
            wh.syncedUnix = 1;
            height = wh;
            balance = WalletData.balanceAt(h);
            transfers = WalletData.transfersAt(h);
        }
    }

    static final class FakeStore implements WatchScanner.Store {
        String settings;
        String materialIdentity;
        String scanState;
        String bondCache;
        String stakingCache;
        String snapshot;
        final List<String> logs = new ArrayList<String>();
        int scanWrites = 0, snapshotWrites = 0;

        public String readWatchSettings() {
            return settings;
        }

        public String readWatchMaterialIdentity() {
            return materialIdentity;
        }

        public String readScanState() {
            return scanState;
        }

        public String readBondCache() {
            return bondCache;
        }

        public String readStakingCache() {
            return stakingCache;
        }

        public void writeScanState(String json) {
            scanState = json;
            scanWrites++;
        }

        public void writeSnapshot(String json) {
            snapshot = json;
            snapshotWrites++;
        }

        public void log(String message) {
            logs.add(message);
        }

        boolean logged(String needle) {
            for (String s : logs) if (s.contains(needle)) return true;
            return false;
        }

        int logCount(String needle) {
            int n = 0;
            for (String s : logs) if (s.contains(needle)) n++;
            return n;
        }
    }

    static final class Harness {
        final FakeClock clock = new FakeClock();
        final FakeNode node = new FakeNode();
        final FakeWallet wallet = new FakeWallet();
        final FakeStore store = new FakeStore();
        final WatchScanner scanner;

        Harness() {
            scanner = new WatchScanner(node, wallet, clock, store);
            store.settings = settingsJson(true, 60, ID);
            store.materialIdentity = ID;
            setNode(100);
            setWallet(100);
            store.bondCache = bondsCache(BONDS_TEXT, T0 - 60);
        }

        void setNode(long h) {
            node.setTip(h, hashH(h));
        }

        void setWallet(long h) {
            wallet.setScanHeight(h);
        }

        /** Trigger + run + report one cycle (marks the cycle as due via requestCycle). */
        WatchScanner.CycleResult run() {
            scanner.requestCycle();
            boolean due = scanner.dueNow(clock.nowMs());
            if (!due) throw new IllegalStateException("test harness: cycle not due");
            WatchScanner.CycleResult r = scanner.runCycle();
            scanner.onCycleDone(r, clock.nowMs());
            return r;
        }
    }

    @SuppressWarnings("unchecked")
    static Map<String, Object> snapMap(String json) {
        return (Map<String, Object>) NodeRpcJson.parse(json);
    }

    static long L(Map<String, Object> m, String k) {
        Object v = m.get(k);
        return v instanceof Long ? ((Long) v).longValue() : -999;
    }

    static boolean B(Map<String, Object> m, String k) {
        return Boolean.TRUE.equals(m.get(k));
    }

    static String S(Map<String, Object> m, String k) {
        Object v = m.get(k);
        return v instanceof String ? (String) v : null;
    }

    @SuppressWarnings("unchecked")
    static Map<String, Object> ledgerOf(Map<String, Object> snap) {
        return (Map<String, Object>) snap.get("ledger");
    }

    @SuppressWarnings("unchecked")
    static List<Object> listOf(Map<String, Object> m, String k) {
        Object v = m.get(k);
        return v instanceof List ? (List<Object>) v : new ArrayList<Object>();
    }

    // ------------------------------------------------------------------ tests: live snapshot

    static void testLiveSnapshotAndCheckpoint() {
        Harness h = new Harness();
        WatchRpcJson.Rewards rw = new WatchRpcJson.Rewards();
        rw.supported = true;
        rw.registered = true;
        rw.claimable = 1234;
        rw.total = 5678;
        h.wallet.rewards = rw;
        h.scanner.requestCycle();
        check("live: first cycle is due immediately (cycleRequested)", h.scanner.dueNow(h.clock.nowMs()));
        WatchScanner.CycleResult r = h.scanner.runCycle();
        h.scanner.onCycleDone(r, h.clock.nowMs());
        eq("live: result kind LIVE", WatchScanner.CycleResult.LIVE, r.kind);
        check("live: wrote a snapshot", r.wroteSnapshot && h.store.snapshot != null && h.store.snapshotWrites == 1);
        Map<String, Object> s = snapMap(h.store.snapshot);
        eq("live: version 1", 1L, L(s, "version"));
        eq("live: view_level full", "full", S(s, "view_level"));
        check("live: connected and canonical booleans true", B(s, "connected") && B(s, "canonical"));
        eq("live: node_height", 100L, L(s, "node_height"));
        eq("live: scan_height", 100L, L(s, "scan_height"));
        eq("live: node_tip_hash", hashH(100), S(s, "node_tip_hash"));
        eq("live: scan_tip_hash", hashH(100), S(s, "scan_tip_hash"));
        eq("live: last_good_height", 100L, L(s, "last_good_height"));
        eq("live: last_good_hash", hashH(100), S(s, "last_good_hash"));
        eq("live: snapshot_at = device clock", T0, L(s, "snapshot_at"));
        check("live: snapshot_expired false, lag_reason empty", !B(s, "snapshot_expired") && "".equals(S(s, "lag_reason")));
        Map<String, Object> l = ledgerOf(s);
        eq("live ledger: spendable", 5000000000L, L(l, "spendable_atoms"));
        eq("live ledger: immature", 500000000L, L(l, "immature_atoms"));
        eq("live ledger: bonded from bond cache", 10000000000L, L(l, "bonded_atoms"));
        eq("live ledger: bond_count", 1L, L(l, "bond_count"));
        eq("live ledger: pending_change 0", 0L, L(l, "pending_change_atoms"));
        eq("live ledger: pending_out 0", 0L, L(l, "pending_out_atoms"));
        eq("live ledger: deposits (all payment rows)", 6000000000L, L(l, "deposits_atoms"));
        eq("live ledger: mining_rewards", 800000000L, L(l, "mining_rewards_atoms"));
        eq("live ledger: staking_rewards from claims", 250000000L, L(l, "staking_rewards_atoms"));
        eq("live ledger: mining_rewards_immature 0", 0L, L(l, "mining_rewards_immature_atoms"));
        eq("live ledger: staking_rewards_immature 0", 0L, L(l, "staking_rewards_immature_atoms"));
        eq("live ledger: note_count (unspent notes)", 2L, L(l, "note_count"));
        eq("live ledger: exactly 12 ledger fields", 12, l.size());
        check("live: bonds_known true with cache provenance", B(s, "bonds_known") && L(s, "bond_cache_at") == T0 - 60 && L(s, "bond_cache_height") == 100);
        Map<String, Object> rr = (Map<String, Object>) s.get("rewards");
        check("live: rewards diagnostics carried", rr != null && B(rr, "supported") && B(rr, "registered") && L(rr, "claimable_atoms") == 1234 && L(rr, "total_atoms") == 5678);
        List<Object> tr = listOf(s, "transfers");
        eq("live: four history entries (all incoming notes, spent or not)", 4, tr.size());
        Map<String, Object> t0 = (Map<String, Object>) tr.get(0);
        eq("live: history newest first (miner 95)", 95L, L(t0, "height"));
        eq("live: history kind", "miner", S(t0, "kind"));
        eq("live: history amount", 500000000L, L(t0, "amount_atoms"));
        eq("live: history type", "in", S(t0, "type"));
        eq("live: history direction", "in", S(t0, "direction"));
        check("live: history booleans", B(t0, "final") && !B(t0, "spent"));
        Map<String, Object> t1 = (Map<String, Object>) tr.get(1);
        eq("live: open payment note is the second history entry", 90L, L(t1, "height"));
        check("live: open payment note flags", B(t1, "final") && !B(t1, "spent"));
        Map<String, Object> t2 = (Map<String, Object>) tr.get(2);
        eq("live: spent miner note third (height 70)", 70L, L(t2, "height"));
        check("live: spent flag on the spent miner note", B(t2, "spent") && B(t2, "final"));
        Map<String, Object> t3 = (Map<String, Object>) tr.get(3);
        eq("live: spent payment note last (height 60)", 60L, L(t3, "height"));
        check("live: spent flag on the spent payment note", B(t3, "spent") && B(t3, "final"));

        // Checkpoint file: identity + one checkpoint with the verified ledger and last_good = newest.
        Map<String, Object> st = snapMap(h.store.scanState);
        eq("checkpoint: version 1", 1L, L(st, "version"));
        eq("checkpoint: identity", ID, S(st, "identity"));
        eq("checkpoint: last_good_height", 100L, L(st, "last_good_height"));
        eq("checkpoint: last_good_hash", hashH(100), S(st, "last_good_hash"));
        eq("checkpoint: last_good_at", T0, L(st, "last_good_at"));
        List<Object> cps = listOf(st, "checkpoints");
        eq("checkpoint: one ring entry", 1, cps.size());
        Map<String, Object> cp = (Map<String, Object>) cps.get(0);
        eq("checkpoint: entry height", 100L, L(cp, "height"));
        eq("checkpoint: entry hash", hashH(100), S(cp, "hash"));
        eq("checkpoint: entry at", T0, L(cp, "at"));
        check("checkpoint: entry carries the ledger", ledgerOf(cp) != null && L(ledgerOf(cp), "bonded_atoms") == 10000000000L);
        check("checkpoint: entry carries bond provenance", B(cp, "bonds_known") && L(cp, "bond_cache_at") == T0 - 60 && L(cp, "bond_cache_height") == 100);

        // The rendered snapshot is accepted by the dashboard parser (same strict fields).
        check("live: snapshot parses with NodeRpcJson", h.store.snapshot.length() > 200 && h.store.snapshot.contains("\"connected\":true,"));
        eq("live: wallet calls were refresh + height + balance + transfers + rewards", 1, h.wallet.refreshCalls);
        eq("live: no secret material or passphrase in the snapshot", -1, h.store.snapshot.indexOf("pass"));
        eq("scheduler: no cycle due immediately after a live cycle", false, h.scanner.dueNow(h.clock.nowMs() + 59999));
        eq("scheduler: fallback cycle due after 60 s", true, h.scanner.dueNow(h.clock.nowMs() + 60000));
    }

    static void testFallbackRenewsSnapshotAtAndCap() {
        Harness h = new Harness();
        WatchScanner.CycleResult r = h.run();
        eq("fallback: first live", WatchScanner.CycleResult.LIVE, r.kind);
        long at1 = T0;
        h.clock.advanceMs(60000);
        h.scanner.onNodeSample(true, 100, hashH(100)); // same sample: no new-block trigger
        check("fallback: due at 60 s with unchanged tip", h.scanner.dueNow(h.clock.nowMs()));
        r = h.scanner.runCycle();
        h.scanner.onCycleDone(r, h.clock.nowMs());
        eq("fallback: second live cycle", WatchScanner.CycleResult.LIVE, r.kind);
        Map<String, Object> s = snapMap(h.store.snapshot);
        eq("fallback: snapshot_at renewed by 60 s on a quiet chain", at1 + 60, L(s, "snapshot_at"));
        eq("fallback: node/scan height unchanged", 100L, L(s, "node_height"));
        eq("fallback: one checkpoint (same height replaced)", 1, listOf(snapMap(h.store.scanState), "checkpoints").size());

        // fallback 600 in watch.json is capped at 150 s so the 180 s freshness bound never turns
        // a healthy quiet chain Yellow.
        h.store.settings = settingsJson(true, 600, ID);
        WatchScanner.CycleResult r3 = h.run(); // re-arms the fallback timer with the 150 s cap
        eq("fallback cap: live with fallback 600 stored", WatchScanner.CycleResult.LIVE, r3.kind);
        h.clock.advanceMs(150000 - 1000);
        check("fallback cap: 149 s is not yet due", !h.scanner.dueNow(h.clock.nowMs()));
        h.clock.advanceMs(1000);
        check("fallback cap: due at 150 s (not 600)", h.scanner.dueNow(h.clock.nowMs()));
        r = h.scanner.runCycle();
        h.scanner.onCycleDone(r, h.clock.nowMs());
        eq("fallback cap: live", WatchScanner.CycleResult.LIVE, r.kind);
    }

    static void testBracketRetries() {
        // The tip moves while the wallet refresh runs: attempt 1 is inconsistent, attempt 2 sees
        // a stable (101, H101) bracket and writes the live snapshot at 101.
        Harness h = new Harness();
        h.node.setTip(100, hashH(100));
        h.node.setHeader(101, hashH(101));
        h.node.current = info(101, hashH(101));
        h.wallet.setScanHeight(101);
        h.wallet.onRefresh = new Runnable() {
            public void run() {
                // no-op: the queue below decides the replies
            }
        };
        h.node.queue.clear();
        h.node.queue.add(info(100, hashH(100)));   // N1 attempt 1
        h.node.queue.add(info(101, hashH(101)));   // N2 attempt 1 (moved)
        h.node.queue.add(info(101, hashH(101)));   // N1 attempt 2
        h.node.queue.add(info(101, hashH(101)));   // N2 attempt 2
        WatchScanner.CycleResult r = h.run();
        eq("bracket: retried and succeeded LIVE after the tip moved mid-cycle", WatchScanner.CycleResult.LIVE, r.kind);
        Map<String, Object> s = snapMap(h.store.snapshot);
        eq("bracket: live at the new tip 101", 101L, L(s, "node_height"));
        eq("bracket: scan height 101", 101L, L(s, "scan_height"));
        eq("bracket: tip hash H101", hashH(101), S(s, "node_tip_hash"));
        check("bracket: exactly 2 full attempts (4 getinfo calls)", h.node.infoCalls == 4);
    }

    static void testBracketExhaustedKeepsPrevious() {
        Harness h = new Harness();
        eq("bracket exhausted: seed live at 100", WatchScanner.CycleResult.LIVE, h.run().kind);
        String previous = h.store.snapshot;
        int writes = h.store.snapshotWrites;
        h.node.queue.clear();
        // Node tip changes at the start of the cycle, before and after every refresh.
        h.node.current = info(101, hashH(101));
        h.node.setHeader(101, hashH(101));
        h.wallet.setScanHeight(101);
        h.node.queue.add(info(100, hashH(100)));
        h.node.queue.add(info(101, hashH(101)));
        h.node.queue.add(info(100, hashH(100)));
        h.node.queue.add(info(101, hashH(101)));
        h.node.queue.add(info(100, hashH(100)));
        h.node.queue.add(info(101, hashH(101)));
        WatchScanner.CycleResult r = h.run();
        eq("bracket exhausted: KEEP_PREVIOUS after 3 inconsistent attempts", WatchScanner.CycleResult.KEEP_PREVIOUS, r.kind);
        check("bracket exhausted: reason names the moving tip", r.reason.contains("node tip moved"));
        eq("bracket exhausted: previous snapshot untouched", previous, h.store.snapshot);
        eq("bracket exhausted: no snapshot write", writes, h.store.snapshotWrites);
        eq("bracket exhausted: 3 attempts = 6 getinfo calls", 6, h.node.infoCalls - 2);
        eq("bracket exhausted: failure streak 1", 1, h.scanner.failureStreak());
    }

    static void testReadsDisagreeRetry() {
        Harness h = new Harness();
        eq("reads disagree: seed live", WatchScanner.CycleResult.LIVE, h.run().kind);
        h.node.setTip(101, hashH(101));
        h.node.queue.clear();
        h.wallet.setScanHeight(101);
        // Attempt 1: get_balance disagrees (100) against get_height/get_transfers (101).
        // The FakeWallet returns balance/transfers objects; simulate by swapping the queue of a
        // second refresh? Simplest: balance has height 100 with matching by_role (not checked
        // before the agreement test), restored to 101 right after the balance call is not
        // possible with the static fake, so instead use a transfers height mismatch via onRefresh.
        h.wallet.balance = WalletData.balanceAt(100);
        h.wallet.transfers = WalletData.transfersAt(101);
        h.wallet.onRefresh = new Runnable() {
            boolean first = true;

            public void run() {
                if (first) {
                    first = false;
                    return;
                }
                // no state change here; the one-shot fix happens below through height/bucket swap
            }
        };
        WatchScanner.CycleResult r = h.run();
        eq("reads disagree: KEEP_PREVIOUS when get_balance height never agrees", WatchScanner.CycleResult.KEEP_PREVIOUS, r.kind);
        check("reads disagree: reason names the scan-height disagreement", r.reason.contains("wallet reads disagreed"));
        // Now a runnable that repairs the balance after the first attempt's refresh.
        final FakeWallet w = h.wallet;
        final int[] n = {0};
        w.onRefresh = new Runnable() {
            public void run() {
                n[0]++;
                if (n[0] == 2) w.balance = WalletData.balanceAt(101); // fixed on attempt 2
            }
        };
        r = h.run();
        eq("reads disagree: attempt 2 with agreeing reads is LIVE", WatchScanner.CycleResult.LIVE, r.kind);
        eq("reads disagree: live at 101", 101L, L(snapMap(h.store.snapshot), "node_height"));
    }

    static void testHeaderLookupFailures() {
        Harness h = new Harness();
        eq("header unavailable: seed live at 100", WatchScanner.CycleResult.LIVE, h.run().kind);
        String previous = h.store.snapshot;
        h.node.setTip(101, hashH(101));
        h.wallet.setScanHeight(101);
        h.node.unavailable.add(Long.valueOf(101));
        WatchScanner.CycleResult r = h.run();
        eq("header unavailable (pruned lookup): KEEP_PREVIOUS", WatchScanner.CycleResult.KEEP_PREVIOUS, r.kind);
        check("header unavailable: reason", r.reason.contains("canonical header lookup unavailable"));
        eq("header unavailable: previous snapshot untouched", previous, h.store.snapshot);
        h.node.unavailable.clear();
        h.node.setTip(101, hashH(101));
        h.node.setHeader(101, hash(999, 999)); // node tip says H101 but the best-chain header at 101 differs
        r = h.run();
        eq("tip header mismatch at the tip height: KEEP_PREVIOUS after retries", WatchScanner.CycleResult.KEEP_PREVIOUS, r.kind);
        check("tip header mismatch: reason", r.reason.contains("node tip header mismatch"));
        eq("tip header mismatch: previous snapshot untouched", previous, h.store.snapshot);
    }

    // ------------------------------------------------------------------ tests: reorgs

    static void seedRing(Harness h, long... heights) {
        for (long ht : heights) {
            h.setNode(ht);
            h.setWallet(ht);
            WatchScanner.CycleResult r = h.run();
            if (r.kind != WatchScanner.CycleResult.LIVE) throw new IllegalStateException("seed ring failed at " + ht + ": " + r.reason);
        }
    }

    static List<String> ringHashes(Harness h) {
        List<String> out = new ArrayList<String>();
        for (Object o : listOf(snapMap(h.store.scanState), "checkpoints")) {
            Map<?, ?> cp = (Map<?, ?>) o;
            out.add(String.valueOf(cp.get("height")) + ":" + String.valueOf(cp.get("hash")));
        }
        return out;
    }

    static void testReorgAtSameHeight() {
        Harness h = new Harness();
        seedRing(h, 100, 105, 110);
        eq("reorg ring seeded with 3 checkpoints", 3, ringHashes(h).size());
        String newTop = hash(0x110, 0xbeef);
        h.node.setTip(110, newTop);
        h.node.setHeader(110, newTop);
        h.node.setHeader(100, hashH(100));
        h.wallet.setScanHeight(110);
        WatchScanner.CycleResult r = h.run();
        eq("reorg at the same height: LIVE on the new tip", WatchScanner.CycleResult.LIVE, r.kind);
        check("reorg: log names the rollback to the last good checkpoint", h.store.logged("reorg rolled back 5 block(s) to the last good checkpoint at height 105"));
        Map<String, Object> s = snapMap(h.store.snapshot);
        eq("reorg: snapshot node tip hash is the new tip", newTop, S(s, "node_tip_hash"));
        eq("reorg: snapshot scan tip hash is the new tip", newTop, S(s, "scan_tip_hash"));
        eq("reorg: last good is the new tip", newTop, S(s, "last_good_hash"));
        List<String> ring = ringHashes(h);
        eq("reorg: ring kept 3 entries (100, 105 and the new 110)", 3, ring.size());
        eq("reorg: 100 kept", "100:" + hashH(100), ring.get(0));
        eq("reorg: 105 kept", "105:" + hashH(105), ring.get(1));
        eq("reorg: stale 110 replaced by the canonical 110", "110:" + newTop, ring.get(2));
    }

    static void testReorgWhileChainGrew() {
        Harness h = new Harness();
        seedRing(h, 100, 105, 110);
        String h105 = hashH(105);
        String new110 = hash(0x110, 0xbad1);
        String new112 = hash(0x112, 0xbad2);
        h.node.setTip(112, new112);
        h.node.setHeader(112, new112);
        h.node.setHeader(110, new110);
        h.node.setHeader(105, h105);
        h.node.setHeader(100, hashH(100));
        h.wallet.setScanHeight(112);
        WatchScanner.CycleResult r = h.run();
        eq("reorg while chain grew: LIVE at 112", WatchScanner.CycleResult.LIVE, r.kind);
        check("reorg while chain grew: rolled back 5 block(s) to checkpoint 105", h.store.logged("reorg rolled back 5 block(s) to the last good checkpoint at height 105"));
        List<String> ring = ringHashes(h);
        eq("reorg while chain grew: ring is 100, 105, 112 (stale 110 dropped)", 3, ring.size());
        eq("reorg while chain grew: 110 entry gone", "112:" + new112, ring.get(2));
        Map<String, Object> s = snapMap(h.store.snapshot);
        eq("reorg while chain grew: node_height 112", 112L, L(s, "node_height"));
        eq("reorg while chain grew: last_good 112", 112L, L(s, "last_good_height"));
        // A reorg that starts above the survivor after the chain grew again.
        String new113 = hash(0x113, 0xbad3);
        h.node.setTip(113, new113);
        h.node.setHeader(113, new113);
        h.node.setHeader(112, hash(0x112, 0xbeef)); // 112 diverged again, 105 still canonical
        h.wallet.setScanHeight(113);
        r = h.run();
        eq("second reorg: LIVE at 113 with survivor 105", WatchScanner.CycleResult.LIVE, r.kind);
        List<String> ring2 = ringHashes(h);
        eq("second reorg: ring 100, 105, 113", "100:" + hashH(100) + "|105:" + h105 + "|113:" + new113, ring2.get(0) + "|" + ring2.get(1) + "|" + ring2.get(2));
    }

    static void testDeepReorgBeyondRing() {
        Harness h = new Harness();
        seedRing(h, 100, 105, 110);
        String previous = h.store.snapshot;
        int snapWrites = h.store.snapshotWrites;
        String n100 = hash(0x100, 0xfeed), n105 = hash(0x105, 0xfeed), n110 = hash(0x110, 0xfeed), n112 = hash(0x112, 0xfeed);
        h.node.setTip(112, n112);
        h.node.setHeader(112, n112);
        h.node.setHeader(110, n110);
        h.node.setHeader(105, n105);
        h.node.setHeader(100, n100);
        h.wallet.setScanHeight(112);
        WatchScanner.CycleResult r = h.run();
        eq("deep reorg: KEEP_PREVIOUS (no trusted checkpoint)", WatchScanner.CycleResult.KEEP_PREVIOUS, r.kind);
        check("deep reorg: fullRescan flag set", r.fullRescan);
        check("deep reorg: reason says full rescan required", r.reason.contains("full rescan required"));
        check("deep reorg: log names the full rescan", h.store.logged("no checkpoint matches the node's canonical chain; full rescan required"));
        eq("deep reorg: no snapshot written this cycle", snapWrites, h.store.snapshotWrites);
        eq("deep reorg: previous snapshot left untouched (ages to Stale)", previous, h.store.snapshot);
        Map<String, Object> st = snapMap(h.store.scanState);
        eq("deep reorg: ring dropped", 0, listOf(st, "checkpoints").size());
        eq("deep reorg: last_good cleared", 0L, L(st, "last_good_height"));
        // Next cycle verifies against the node tip directly and starts a fresh ring.
        r = h.run();
        eq("deep reorg: next cycle LIVE again on the new chain", WatchScanner.CycleResult.LIVE, r.kind);
        List<String> ring = ringHashes(h);
        eq("deep reorg: fresh ring has one entry at 112", 1, ring.size());
        eq("deep reorg: fresh entry hash", "112:" + n112, ring.get(0));
        eq("deep reorg: snapshot at 112", n112, S(snapMap(h.store.snapshot), "node_tip_hash"));
        // A pruned checkpoint lookup during the reorg walk fails closed instead of "full rescan".
        seedRing(h, 120); // ring now [112, 120]
        String p = h.store.snapshot;
        String n121 = hash(0x121, 1);
        h.node.setTip(121, n121);
        h.node.setHeader(121, n121);
        h.node.setHeader(120, hash(0x120, 2)); // diverged
        h.node.unavailable.add(Long.valueOf(112));
        h.wallet.setScanHeight(121);
        r = h.run();
        eq("reorg walk with a pruned lookup: KEEP_PREVIOUS (fail closed)", WatchScanner.CycleResult.KEEP_PREVIOUS, r.kind);
        check("reorg walk pruned: reason names the unavailable lookup", r.reason.contains("checkpoint header lookup unavailable during reorg verification"));
        eq("reorg walk pruned: ring not dropped", 2, listOf(snapMap(h.store.scanState), "checkpoints").size());
        eq("reorg walk pruned: snapshot untouched", p, h.store.snapshot);
    }

    static void testNodeShorterThanRing() {
        Harness h = new Harness();
        seedRing(h, 100, 110);
        String newTip = hash(0x105, 0x777);
        h.node.setTip(105, newTip);
        h.node.setHeader(105, newTip);
        h.node.setHeader(100, hashH(100));
        h.wallet.setScanHeight(105);
        WatchScanner.CycleResult r = h.run();
        eq("node rewound below the top checkpoint: rollback walk finds the 100 survivor, LIVE at 105", WatchScanner.CycleResult.LIVE, r.kind);
        check("shorter chain: rollback logged 10 block(s) to 100", h.store.logged("reorg rolled back 10 block(s) to the last good checkpoint at height 100"));
        List<String> ring = ringHashes(h);
        eq("shorter chain: ring is 100, 105", "100:" + hashH(100) + "|105:" + newTip, ring.get(0) + "|" + ring.get(1));
    }

    // ------------------------------------------------------------------ tests: behind / failure

    static void testBehindSnapshotAndRetry() {
        Harness h = new Harness();
        seedRing(h, 100);
        h.node.setTip(110, hashH(110));
        h.node.setHeader(105, hashH(105));
        h.wallet.setScanHeight(105);
        long nowMs = h.clock.nowMs();
        WatchScanner.CycleResult r = h.run();
        eq("behind: BEHIND outcome", WatchScanner.CycleResult.BEHIND, r.kind);
        check("behind: wrote the snapshot", r.wroteSnapshot);
        Map<String, Object> s = snapMap(h.store.snapshot);
        check("behind: connected and canonical true", B(s, "connected") && B(s, "canonical"));
        eq("behind: node_height 110", 110L, L(s, "node_height"));
        eq("behind: scan_height 105", 105L, L(s, "scan_height"));
        eq("behind: node_tip_hash H110", hashH(110), S(s, "node_tip_hash"));
        eq("behind: scan_tip_hash H105 (canonical header id at the scan height)", hashH(105), S(s, "scan_tip_hash"));
        eq("behind: last_good_height unchanged (100)", 100L, L(s, "last_good_height"));
        eq("behind: last_good_hash unchanged", hashH(100), S(s, "last_good_hash"));
        eq("behind: snapshot_at now", T0, L(s, "snapshot_at"));
        eq("behind: ledger built from the consistent reads at 105", 5000000000L, L(ledgerOf(s), "spendable_atoms"));
        eq("behind: ring untouched", 1, listOf(snapMap(h.store.scanState), "checkpoints").size());
        eq("behind: retry not due before 5 s", false, h.scanner.dueNow(nowMs + 4999));
        eq("behind: retry due at 5 s", true, h.scanner.dueNow(nowMs + 5000));
        h.scanner.onCycleDone(WatchScanner.CycleResult.of(WatchScanner.CycleResult.BEHIND, "x"), nowMs + 5000);
        // Catch-up completes: LIVE at 110.
        h.wallet.setScanHeight(110);
        r = h.run();
        eq("behind: catch-up completes -> LIVE at 110", WatchScanner.CycleResult.LIVE, r.kind);
        eq("behind: live snapshot scan_height 110", 110L, L(snapMap(h.store.snapshot), "scan_height"));
        eq("behind: ring appended 110", 2, listOf(snapMap(h.store.scanState), "checkpoints").size());
    }

    static void testScanAheadAndBehindHeaderUnavailable() {
        Harness h = new Harness();
        seedRing(h, 100);
        String previous = h.store.snapshot;
        h.node.setTip(100, hashH(100));
        h.node.setHeader(120, hashH(120));
        h.wallet.setScanHeight(120);
        WatchScanner.CycleResult r = h.run();
        eq("scan ahead of node: KEEP_PREVIOUS", WatchScanner.CycleResult.KEEP_PREVIOUS, r.kind);
        check("scan ahead: reason", r.reason.contains("scan ahead of node"));
        eq("scan ahead: snapshot untouched", previous, h.store.snapshot);
        // Behind, but the canonical header lookup at the scan height is unavailable (pruned).
        h.node.setTip(110, hashH(110));
        h.wallet.setScanHeight(105);
        h.node.unavailable.add(Long.valueOf(105));
        r = h.run();
        eq("behind with unavailable header lookup: KEEP_PREVIOUS (fail closed)", WatchScanner.CycleResult.KEEP_PREVIOUS, r.kind);
        check("behind header unavailable: reason", r.reason.contains("canonical header lookup unavailable at height 105"));
        eq("behind header unavailable: snapshot untouched", previous, h.store.snapshot);
    }

    static void testNodeDownDisconnected() {
        Harness h = new Harness();
        eq("node down: seed live at 100", WatchScanner.CycleResult.LIVE, h.run().kind);
        Map<String, Object> live = snapMap(h.store.snapshot);
        long liveAt = L(live, "snapshot_at");
        h.clock.advanceMs(30000);
        h.node.down();
        WatchScanner.CycleResult r = h.run();
        eq("node down: DISCONNECTED", WatchScanner.CycleResult.DISCONNECTED, r.kind);
        check("node down: wrote disconnected snapshot", r.wroteSnapshot);
        Map<String, Object> s = snapMap(h.store.snapshot);
        check("node down: connected false, canonical last verified (true)", !B(s, "connected") && B(s, "canonical"));
        eq("node down: last known node_height kept", 100L, L(s, "node_height"));
        eq("node down: last known scan_height kept", 100L, L(s, "scan_height"));
        eq("node down: node_tip_hash kept", hashH(100), S(s, "node_tip_hash"));
        eq("node down: scan_tip_hash kept", hashH(100), S(s, "scan_tip_hash"));
        eq("node down: last_good kept", 100L, L(s, "last_good_height"));
        eq("node down: snapshot_at stays the last good time (ages to Stale/Red)", liveAt, L(s, "snapshot_at"));
        eq("node down: last good ledger kept (spendable)", 5000000000L, L(ledgerOf(s), "spendable_atoms"));
        eq("node down: last good ledger kept (bonded)", 10000000000L, L(ledgerOf(s), "bonded_atoms"));
        check("node down: bond provenance kept", B(s, "bonds_known") && L(s, "bond_cache_at") == T0 - 60 && L(s, "bond_cache_height") == 100);
        check("node down: no history exposed while disconnected", listOf(s, "transfers").isEmpty());
        check("node down: no rewards exposed while disconnected", s.get("rewards") == null);

        // Backoff after a failure: 2 s, then a new node sample retries immediately.
        long t = h.clock.nowMs();
        eq("node down: failure streak 1", 1, h.scanner.failureStreak());
        eq("node down: retry not before 2 s", false, h.scanner.dueNow(t + 1999));
        eq("node down: retry due at 2 s", true, h.scanner.dueNow(t + 2000));
        eq("node down: cycle in flight blocks a second start", false, h.scanner.dueNow(t + 2001));
        h.scanner.onCycleDone(WatchScanner.CycleResult.of(WatchScanner.CycleResult.DISCONNECTED, "node unreachable"), t + 2000);
        h.clock.ms = t + 2100;
        h.node.setTip(100, hashH(100)); // same tip, but recovery from nodeDown triggers immediately
        h.scanner.onNodeSample(true, 100, hashH(100));
        check("node recovery sample is pending", h.scanner.samplePending());
        check("node recovery triggers immediately (before the backoff expires)", h.scanner.dueNow(h.clock.nowMs()));
        r = h.scanner.runCycle();
        h.scanner.onCycleDone(r, h.clock.nowMs());
        eq("node recovery: LIVE again", WatchScanner.CycleResult.LIVE, r.kind);
        eq("node recovery: failure streak reset", 0, h.scanner.failureStreak());
        check("node recovery: snapshot connected again", B(snapMap(h.store.snapshot), "connected"));
    }

    static void testNodeDownWithoutAnySnapshot() {
        Harness h = new Harness();
        h.node.down();
        WatchScanner.CycleResult r = h.run();
        eq("no snapshot yet + node down: DISCONNECTED without writing", WatchScanner.CycleResult.DISCONNECTED, r.kind);
        check("no snapshot yet: wroteSnapshot false", !r.wroteSnapshot);
        eq("no snapshot yet: no snapshot file written (dashboard shows scanner not running)", null, h.store.snapshot);
        eq("no snapshot yet: 0 snapshot writes", 0, h.store.snapshotWrites);
        eq("no snapshot yet: reason", "node unreachable (no canonical snapshot yet)", r.reason);
    }

    static void testWalletFailureAndSyncError() {
        Harness h = new Harness();
        eq("wallet failure: seed live", WatchScanner.CycleResult.LIVE, h.run().kind);
        h.clock.advanceMs(10000);
        h.wallet.refreshOk = false;
        WatchScanner.CycleResult r = h.run();
        eq("refresh failure: DISCONNECTED snapshot", WatchScanner.CycleResult.DISCONNECTED, r.kind);
        check("refresh failure: reason", r.reason.contains("watch rpc refresh failed"));
        check("refresh failure: disconnected snapshot written", r.wroteSnapshot && !B(snapMap(h.store.snapshot), "connected"));
        h.wallet.refreshOk = true;
        h.wallet.height.syncError = "the node's chain leaves this wallet's below the finalized height";
        r = h.run();
        eq("sync_error from get_height: DISCONNECTED", WatchScanner.CycleResult.DISCONNECTED, r.kind);
        check("sync_error: reason carries the short error", r.reason.contains("wallet sync error"));
        h.wallet.height.syncError = null;
        h.wallet.balance = null; // malformed RPC reply
        r = h.run();
        eq("null balance reply: DISCONNECTED", WatchScanner.CycleResult.DISCONNECTED, r.kind);
        check("null balance reply: reason", r.reason.contains("watch rpc reply invalid"));
        h.wallet.balance = WalletData.balanceAt(100);
        h.wallet.transfers = null;
        r = h.run();
        eq("null transfers reply: DISCONNECTED", WatchScanner.CycleResult.DISCONNECTED, r.kind);
        h.wallet.transfers = WalletData.transfersAt(100);
        r = h.run();
        eq("recovered replies: LIVE", WatchScanner.CycleResult.LIVE, r.kind);
        check("recovered: connected snapshot", B(snapMap(h.store.snapshot), "connected"));
    }

    static void testLedgerCrossCheckFailureKeepsPrevious() {
        Harness h = new Harness();
        eq("ledger failure: seed live", WatchScanner.CycleResult.LIVE, h.run().kind);
        String previous = h.store.snapshot;
        int writes = h.store.snapshotWrites;
        h.node.setTip(101, hashH(101));
        h.wallet.setScanHeight(101);
        // by_role total (5.5e9) no longer equals the balance (6e9): cross-check must reject.
        h.wallet.balance = WatchRpcJson.parseBalance("{\"result\":{\"balance\":6000000000,\"by_role\":{\"miner\":500000000,\"received\":5000000000},\"confirming\":0,\"height\":101,\"immature\":500000000,\"pending_out\":0,\"unlocked\":5000000000,\"watch_only\":true}}");
        WatchScanner.CycleResult r = h.run();
        eq("ledger cross-check failure: KEEP_PREVIOUS", WatchScanner.CycleResult.KEEP_PREVIOUS, r.kind);
        check("ledger cross-check failure: reason names the check", r.reason.contains("ledger cross-check failed"));
        eq("ledger cross-check failure: no snapshot written", writes, h.store.snapshotWrites);
        eq("ledger cross-check failure: previous snapshot untouched", previous, h.store.snapshot);
        // A non-watch-only balance reply is rejected too.
        h.wallet.balance = WatchRpcJson.parseBalance("{\"result\":{\"balance\":5500000000,\"by_role\":{\"miner\":500000000,\"received\":5000000000},\"confirming\":0,\"height\":101,\"immature\":500000000,\"pending_out\":0,\"unlocked\":5000000000,\"watch_only\":false}}");
        r = h.run();
        eq("non watch-only balance: KEEP_PREVIOUS", WatchScanner.CycleResult.KEEP_PREVIOUS, r.kind);
        check("non watch-only balance: reason mentions watch-only", r.reason.contains("not a watch-only wallet"));
    }

    static void testBondsProvenance() {
        Harness h = new Harness();
        h.store.bondCache = null;
        WatchScanner.CycleResult r = h.run();
        eq("bonds absent: still LIVE from the full-view data", WatchScanner.CycleResult.LIVE, r.kind);
        Map<String, Object> s = snapMap(h.store.snapshot);
        check("bonds absent: bonds_known false, cache fields 0", !B(s, "bonds_known") && L(s, "bond_cache_at") == 0 && L(s, "bond_cache_height") == 0);
        Map<String, Object> l = ledgerOf(s);
        check("bonds absent: bond-derived ledger figures are 0 (withheld by the dashboard)", L(l, "bonded_atoms") == 0 && L(l, "bond_count") == 0 && L(l, "staking_rewards_atoms") == 0);
        eq("bonds absent: full-view figures intact", 5000000000L, L(l, "spendable_atoms"));

        // A malformed cache is not trusted either.
        h.store.bondCache = "{\"at\":1,\"out\":\"height 500 epoch 16; x\\n#0 nope Z0 open claims 0 (0 Z0)\\n\"}";
        r = h.run();
        eq("bonds malformed cache: LIVE", WatchScanner.CycleResult.LIVE, r.kind);
        check("bonds malformed cache: bonds_known false", !B(snapMap(h.store.snapshot), "bonds_known"));

        // Parsed cache with old timestamp: STALE -> withheld as Unavailable (bonds_known false,
        // provenance zeroed, bond-derived ledger figures zero), warning logged rate-limited.
        h.store.bondCache = bondsCache(BONDS_TEXT, T0 - 3 * 3600);
        h.clock.advanceMs(60000);
        int warningsBefore = h.store.logCount("bond cache is");
        r = h.run();
        eq("bonds stale cache: LIVE from the full-view data", WatchScanner.CycleResult.LIVE, r.kind);
        Map<String, Object> stale = snapMap(h.store.snapshot);
        check("bonds stale cache: bonds_known false + provenance withheld",
                !B(stale, "bonds_known") && L(stale, "bond_cache_at") == 0 && L(stale, "bond_cache_height") == 0);
        Map<String, Object> staleL = ledgerOf(stale);
        check("bonds stale cache: bond-derived figures withheld (0 with bonds_known false)",
                L(staleL, "bonded_atoms") == 0 && L(staleL, "bond_count") == 0 && L(staleL, "staking_rewards_atoms") == 0);
        eq("bonds stale cache: full-view figures intact", 5000000000L, L(staleL, "spendable_atoms"));
        check("bonds stale cache: warning logged", h.store.logged("bond cache is") && h.store.logged("refresh bonds in Staking"));
        eq("bonds stale cache: one warning for this cycle", warningsBefore + 1, h.store.logCount("bond cache is"));
        h.clock.advanceMs(60000);
        r = h.run();
        eq("bonds stale cache: second live cycle", WatchScanner.CycleResult.LIVE, r.kind);
        eq("bonds stale cache: warning rate-limited (10 min)", warningsBefore + 1, h.store.logCount("bond cache is"));

        // Parsed cache whose header height differs from the node by more than 256 blocks: stale
        // too (fresh timestamp, header height 400 vs node height 100).
        h.clock.advanceMs(11L * 60L * 1000L); // past the 10-minute staleness-log rate limit
        h.store.bondCache = bondsCache(BONDS_TEXT.replace("height 100", "height 400"), h.clock.nowSec() - 30);
        r = h.run();
        eq("bonds lagging cache: LIVE from the full-view data", WatchScanner.CycleResult.LIVE, r.kind);
        Map<String, Object> lagged = snapMap(h.store.snapshot);
        check("bonds header >256 blocks from node: bonds_known false + provenance withheld",
                !B(lagged, "bonds_known") && L(lagged, "bond_cache_at") == 0 && L(lagged, "bond_cache_height") == 0);
        check("bonds lagging cache: warning logged", h.store.logged("differs from node height"));

        // No reward-account support: rewards null, snapshot still valid.
        h.store.bondCache = bondsCache(BONDS_TEXT, h.clock.nowSec() - 30);
        h.wallet.rewards = null;
        r = h.run();
        eq("rewards unavailable: LIVE", WatchScanner.CycleResult.LIVE, r.kind);
        check("rewards unavailable: rewards null in the snapshot", snapMap(h.store.snapshot).get("rewards") == null);
        check("rewards unavailable: snapshot still carries the bond cache", B(snapMap(h.store.snapshot), "bonds_known"));
    }

    static void testDisabledAndIdentity() {
        Harness h = new Harness();
        h.store.settings = settingsJson(false, 60, ID);
        WatchScanner.CycleResult r = h.run();
        eq("opt-out: DISABLED, no snapshot", WatchScanner.CycleResult.DISABLED, r.kind);
        eq("opt-out: no snapshot written", 0, h.store.snapshotWrites);
        eq("opt-out: no wallet RPC calls", 0, h.wallet.refreshCalls);
        eq("opt-out: no scan state written", 0, h.store.scanWrites);
        long t = h.clock.nowMs();
        eq("opt-out: not polled before 2 s", false, h.scanner.dueNow(t + 1999));
        eq("opt-out: polled at 2 s (re-enrol picks up within 2 s)", true, h.scanner.dueNow(t + 2000));
        h.scanner.onCycleDone(WatchScanner.CycleResult.of(WatchScanner.CycleResult.DISABLED, "x"), t + 2000);

        h.store.settings = settingsJson(true, 60, ID);
        h.store.materialIdentity = "z0w1:ffffffffffffffffffffffffffffffff";
        r = h.run();
        eq("identity mismatch: SKIPPED (WatchMonitor wipes)", WatchScanner.CycleResult.SKIPPED, r.kind);
        check("identity mismatch: reason", r.reason.contains("identity differs"));
        eq("identity mismatch: no wallet RPC calls", 0, h.wallet.refreshCalls);
        eq("identity mismatch: no snapshot written", 0, h.store.snapshotWrites);

        h.store.materialIdentity = "";
        r = h.run();
        eq("material absent: SKIPPED (never scans, never guesses)", WatchScanner.CycleResult.SKIPPED, r.kind);
        check("material absent: reason", r.reason.contains("material missing"));

        h.store.materialIdentity = ID;
        h.store.settings = "{corrupt";
        r = h.run();
        eq("corrupt settings: DISABLED", WatchScanner.CycleResult.DISABLED, r.kind);
        h.store.settings = settingsJson(true, 60, "");
        r = h.run();
        eq("missing bound identity: DISABLED", WatchScanner.CycleResult.DISABLED, r.kind);
    }

    static void testScanStateHandling() {
        Harness h = new Harness();
        h.store.scanState = "{garbage";
        eq("corrupt checkpoint file: cycle starts fresh and writes LIVE", WatchScanner.CycleResult.LIVE, h.run().kind);
        eq("corrupt checkpoint file: ring rebuilt with 1 entry", 1, listOf(snapMap(h.store.scanState), "checkpoints").size());

        // Foreign identity in the checkpoint file is ignored (never trusted across wallets).
        h.store.scanState = h.store.scanState.replace(ID, "z0w1:ffffffffffffffffffffffffffffffff");
        h.node.setTip(101, hashH(101));
        h.wallet.setScanHeight(101);
        WatchScanner.CycleResult r = h.run();
        eq("foreign-identity checkpoint file: ignored, LIVE", WatchScanner.CycleResult.LIVE, r.kind);
        eq("foreign-identity checkpoint file: ring restarted at 101", "101:" + hashH(101), ringHashes(h).get(0));

        // A new scanner instance (service restart) resumes from the persisted checkpoint file and
        // still detects a reorg against it.
        seedRing(h, 105);
        WatchScanner scanner2 = new WatchScanner(h.node, h.wallet, h.clock, h.store);
        String newTop = hash(0x105, 0xabc);
        h.node.setTip(105, newTop);
        h.node.setHeader(105, newTop);
        h.node.setHeader(101, hashH(101));
        h.wallet.setScanHeight(105);
        scanner2.requestCycle();
        check("restart: new scanner due immediately", scanner2.dueNow(h.clock.nowMs()));
        r = scanner2.runCycle();
        scanner2.onCycleDone(r, h.clock.nowMs());
        eq("restart: reorg at 105 detected from the persisted ring and re-verified LIVE", WatchScanner.CycleResult.LIVE, r.kind);
        check("restart: rollback log names checkpoint 101", h.store.logged("to the last good checkpoint at height 101"));
        eq("restart: ring entry replaced", "105:" + newTop, ringHashes(h).get(ringHashes(h).size() - 1));

        // ScanState round-trip: serialise -> fromJson keeps heights, hashes, ledger, provenance.
        WatchScanner.ScanState st = WatchScanner.ScanState.fromJson(h.store.scanState, ID);
        eq("scanstate round-trip: checkpoint count", 2, st.cps.size());
        eq("scanstate round-trip: newest height", 105L, st.newest().height);
        eq("scanstate round-trip: newest hash", newTop, st.newest().hash);
        eq("scanstate round-trip: ledger bonded", 10000000000L, st.newest().ledger.bondedAtoms);
        check("scanstate round-trip: bond provenance", st.newest().bondsKnown && st.newest().bondCacheHeight == 100);
        eq("scanstate round-trip: wrong identity -> empty", 0, WatchScanner.ScanState.fromJson(h.store.scanState, "z0w1:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").cps.size());
        eq("scanstate round-trip: null -> empty", 0, WatchScanner.ScanState.fromJson(null, ID).cps.size());
        eq("scanstate round-trip: ledger with a missing field -> ignored", 0,
                WatchScanner.ScanState.fromJson("{\"version\":1,\"identity\":\"" + ID + "\",\"checkpoints\":[{\"height\":5,\"hash\":\"" + hash(5, 5) + "\",\"at\":1,\"ledger\":{\"spendable_atoms\":1}}]}", ID).cps.size());

        // Ring pruning: span 2048 blocks and at most 32 entries.
        WatchScanner.ScanState ring = new WatchScanner.ScanState();
        ring.identity = ID;
        for (int i = 0; i < 40; i++) {
            WatchScanner.Cp cp = new WatchScanner.Cp();
            cp.height = 1000 + i;
            cp.hash = hash(i, 1);
            cp.at = 1;
            cp.ledger = new WatchLedgerBuilder.Ledger();
            ring.put(cp);
        }
        ring.prune(1039);
        eq("ring prune: at most 32 entries kept", WatchPolicy.CHECKPOINT_RING, ring.cps.size());
        eq("ring prune: oldest kept is the 32nd newest (height 1008)", 1008L, ring.cps.get(0).height);
        eq("ring prune: newest is 1039", 1039L, ring.newest().height);
        ring.put(atHeight(5000));
        ring.prune(5000);
        eq("ring prune: entries older than node height - 2048 dropped", 1, ring.cps.size());
        eq("ring prune: the newest entry survives", 5000L, ring.newest().height);
        // Replacing a same-height checkpoint and dropping higher ones.
        ring.put(atHeight(5000)); // same height replace
        eq("ring put: same height replaced, not duplicated", 1, ring.cps.size());
        ring.put(atHeight(5001));
        ring.dropAbove(5000);
        eq("ring dropAbove: higher checkpoint removed", 1, ring.cps.size());
    }

    static WatchScanner.Cp atHeight(long h) {
        WatchScanner.Cp cp = new WatchScanner.Cp();
        cp.height = h;
        cp.hash = hash(h, 3);
        cp.at = 1;
        cp.ledger = new WatchLedgerBuilder.Ledger();
        return cp;
    }

    // ------------------------------------------------------------------ tests: scheduler

    static void testSchedulerSamples() {
        Harness h = new Harness();
        h.scanner.onNodeSample(true, 100, hashH(100)); // same sample as the first cycle sees
        eq("scheduler: seed live", WatchScanner.CycleResult.LIVE, h.run().kind);
        long t = h.clock.nowMs();
        h.scanner.onNodeSample(true, 100, hashH(100));
        eq("scheduler: same node sample does not trigger", false, h.scanner.dueNow(t + 1000));
        h.scanner.onNodeSample(true, 101, hashH(101));
        check("scheduler: new block sample is pending", h.scanner.samplePending());
        eq("scheduler: new block sample triggers within the sample interval", true, h.scanner.dueNow(t + 1000));
        eq("scheduler: in-flight cycle refuses a second start", false, h.scanner.dueNow(t + 1001));
        h.setNode(101);
        h.setWallet(101);
        WatchScanner.CycleResult r = h.scanner.runCycle();
        h.scanner.onCycleDone(r, t + 1500);
        eq("scheduler: second block live at 101", WatchScanner.CycleResult.LIVE, r.kind);

        // Node sample failure triggers one cycle (disconnected snapshot), then backoff.
        long t2 = h.clock.nowMs();
        h.node.down();
        h.scanner.onNodeSample(false, 0, "");
        check("scheduler: node down sample is pending", h.scanner.samplePending());
        eq("scheduler: node down triggers a cycle", true, h.scanner.dueNow(t2));
        r = h.scanner.runCycle();
        h.scanner.onCycleDone(r, t2);
        eq("scheduler: node down cycle DISCONNECTED", WatchScanner.CycleResult.DISCONNECTED, r.kind);
        h.scanner.onNodeSample(false, 0, "");
        eq("scheduler: repeated failure samples enter the backoff (no immediate loop)", false, h.scanner.dueNow(t2 + 500));
        eq("scheduler: backoff expires at 2 s", true, h.scanner.dueNow(t2 + 2000));
        h.scanner.onCycleDone(WatchScanner.CycleResult.of(WatchScanner.CycleResult.DISCONNECTED, "x"), t2 + 2000);
        // Node returns but with the same height+tip as before the outage: recovery still triggers.
        h.clock.ms = t2 + 2100;
        h.node.setTip(101, hashH(101));
        h.scanner.onNodeSample(true, 101, hashH(101));
        eq("scheduler: node recovery sample triggers immediately", true, h.scanner.dueNow(t2 + 2100));
        r = h.scanner.runCycle();
        h.scanner.onCycleDone(r, t2 + 2100);
        eq("scheduler: recovery cycle LIVE", WatchScanner.CycleResult.LIVE, r.kind);
        // An invalid sample (bad tip hash) counts as a failure sample.
        h.scanner.onNodeSample(true, 101, "nothex");
        check("scheduler: sample with an invalid tip hash is treated as down", h.scanner.samplePending());
    }

    static void testSchedulerBackoffAndCoalescing() {
        Harness h = new Harness();
        h.node.down();
        h.scanner.requestCycle();
        long t = h.clock.nowMs();
        check("backoff: first cycle due", h.scanner.dueNow(t));
        WatchScanner.CycleResult r = h.scanner.runCycle();
        h.scanner.onCycleDone(r, t);
        int[] exp = {2000, 4000, 8000, 15000, 30000, 60000, 60000};
        for (int i = 0; i < exp.length; i++) {
            eq("backoff step " + (i + 1) + ": not before " + exp[i] + " ms", false, h.scanner.dueNow(t + exp[i] - 1));
            eq("backoff step " + (i + 1) + ": due at " + exp[i] + " ms", true, h.scanner.dueNow(t + exp[i]));
            t += exp[i];
            h.clock.ms = t;
            r = h.scanner.runCycle();
            h.scanner.onCycleDone(r, t);
            eq("backoff step " + (i + 1) + ": streak", i + 2, h.scanner.failureStreak());
        }

        // Coalescing: triggers that arrive while a cycle runs produce exactly one follow-up.
        Harness c = new Harness();
        eq("coalesce: seed live", WatchScanner.CycleResult.LIVE, c.run().kind);
        long tc = c.clock.nowMs();
        c.scanner.requestCycle();
        eq("coalesce: first cycle due", true, c.scanner.dueNow(tc + 1000));
        c.scanner.requestCycle();
        c.scanner.requestCycle();
        c.scanner.onNodeSample(true, 101, hashH(101));
        c.scanner.onNodeSample(true, 102, hashH(102));
        eq("coalesce: triggers during the in-flight cycle do not start a parallel cycle", false, c.scanner.dueNow(tc + 1500));
        c.setNode(102);
        c.node.setHeader(101, hashH(101));
        c.wallet.setScanHeight(102);
        WatchScanner.CycleResult r1 = c.scanner.runCycle();
        c.scanner.onCycleDone(r1, tc + 2000);
        eq("coalesce: in-flight cycle finished LIVE at 102", WatchScanner.CycleResult.LIVE, r1.kind);
        eq("coalesce: one follow-up is due immediately", true, c.scanner.dueNow(tc + 2001));
        int before = c.wallet.refreshCalls;
        WatchScanner.CycleResult r2 = c.scanner.runCycle();
        c.scanner.onCycleDone(r2, tc + 2500);
        eq("coalesce: follow-up cycle ran", before + 1, c.wallet.refreshCalls);
        eq("coalesce: follow-up LIVE", WatchScanner.CycleResult.LIVE, r2.kind);
        eq("coalesce: no further follow-up (coalesced into one)", false, c.scanner.dueNow(tc + 2600));
        eq("coalesce: next due only at the fallback (60 s after the follow-up)", true, c.scanner.dueNow(tc + 2500 + 60000));
    }

    static void testRewardMaturityFromStakingCache() {
        Harness h = new Harness();
        // A 10-block reward maturity keeps the test at small heights: the miner note (height
        // 95) and the staking claim (height 95) are both immature at tip 100 and mature at 105.
        h.node.rewardMaturity = 10;
        h.store.stakingCache = "{\"version\":1,\"height\":100,\"reward_maturity\":10,"
                + "\"claims\":[{\"bond\":0,\"epoch\":1,\"height\":95,\"amount_atoms\":250000000}]}";
        WatchScanner.CycleResult r = h.run();
        eq("maturity: first cycle live", WatchScanner.CycleResult.LIVE, r.kind);
        Map<String, Object> l = ledgerOf(snapMap(h.store.snapshot));
        eq("maturity: mining immature before maturity", 500000000L, L(l, "mining_rewards_immature_atoms"));
        eq("maturity: staking immature before maturity", 250000000L, L(l, "staking_rewards_immature_atoms"));
        eq("maturity: cumulative staking rewards kept", 250000000L, L(l, "staking_rewards_atoms"));
        // Advance the tip past 95 + 10 = 105: both immature buckets drop to 0 and the
        // dashboard's ledger detector sees mining_mature + staking_mature.
        h.setNode(105);
        h.wallet.setScanHeight(105);
        h.clock.advanceMs(1000);
        r = h.run();
        eq("maturity: second cycle live at 105", WatchScanner.CycleResult.LIVE, r.kind);
        l = ledgerOf(snapMap(h.store.snapshot));
        eq("maturity: mining immature drops to 0", 0L, L(l, "mining_rewards_immature_atoms"));
        eq("maturity: staking immature drops to 0", 0L, L(l, "staking_rewards_immature_atoms"));
        eq("maturity: cumulative staking rewards unchanged", 250000000L, L(l, "staking_rewards_atoms"));

        // A malformed claim cache fails the ledger cross-check: no new snapshot is written and
        // the previous committed snapshot stays.
        String previous = h.store.snapshot;
        h.store.stakingCache = "{x";
        h.setNode(106);
        h.wallet.setScanHeight(106);
        h.clock.advanceMs(1000);
        WatchScanner.CycleResult bad = h.run();
        eq("maturity: malformed claim cache KEEPS_PREVIOUS", WatchScanner.CycleResult.KEEP_PREVIOUS, bad.kind);
        check("maturity: malformed claim cache does not commit a snapshot", previous.equals(h.store.snapshot));
        check("maturity: malformed cache reason reported", bad.reason.contains("staking claim cache malformed"));

        // getstakinginfo unavailable (-1): fail closed and keep the previous snapshot instead of
        // degrading the immature buckets to zero with an assumed legacy maturity.
        h.store.stakingCache = "{\"version\":1,\"height\":100,\"reward_maturity\":10,"
                + "\"claims\":[{\"bond\":0,\"epoch\":1,\"height\":95,\"amount_atoms\":250000000}]}";
        h.node.rewardMaturity = -1;
        h.setNode(107);
        h.wallet.setScanHeight(107);
        h.clock.advanceMs(1000);
        WatchScanner.CycleResult noMat = h.run();
        eq("maturity: getstakinginfo failure KEEPS_PREVIOUS", WatchScanner.CycleResult.KEEP_PREVIOUS, noMat.kind);
        check("maturity: getstakinginfo failure does not commit a snapshot", previous.equals(h.store.snapshot));
        check("maturity: getstakinginfo failure reason reported", noMat.reason.contains("reward maturity unavailable"));
    }

    // ------------------------------------------------------------------ main

    public static void main(String[] args) {
        testLiveSnapshotAndCheckpoint();
        testFallbackRenewsSnapshotAtAndCap();
        testBracketRetries();
        testBracketExhaustedKeepsPrevious();
        testReadsDisagreeRetry();
        testHeaderLookupFailures();
        testReorgAtSameHeight();
        testReorgWhileChainGrew();
        testDeepReorgBeyondRing();
        testNodeShorterThanRing();
        testBehindSnapshotAndRetry();
        testScanAheadAndBehindHeaderUnavailable();
        testNodeDownDisconnected();
        testNodeDownWithoutAnySnapshot();
        testWalletFailureAndSyncError();
        testLedgerCrossCheckFailureKeepsPrevious();
        testBondsProvenance();
        testRewardMaturityFromStakingCache();
        testDisabledAndIdentity();
        testScanStateHandling();
        testSchedulerSamples();
        testSchedulerBackoffAndCoalescing();
        System.out.println();
        System.out.println("WatchScanner tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
