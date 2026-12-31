package com.gabara.z0node;

/**
 * Host tests for the pure-Java WP2 D1 synchronisation policy (SyncPolicy). The 31-row truth
 * table is shared by the Rust and Java tests (dashboard sync_tests / SyncPolicyTest) and is
 * now also exercised on the JS syncEvaluate mirror by the UI selftest (tests/ui/selftest.js).
 * Rule order: low_storage_stop => "paused" BEFORE !running => "offline". No Android imports,
 * no emulator. Run with tests/host/run_java_tests.sh.
 */
public class SyncPolicyTest {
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

    // (running, rpc_ok, height, replay_active, low_storage_stop, peers_out, tip_age, tip_stalled, progress_stalled) -> state
    static final Object[][] TRUTH = {
        {false, false, 0L, false, false, null, null, null, false, "offline"},
        {false, true, 100L, false, false, 2, 5, false, false, "offline"},
        {true, false, 0L, true, false, null, null, null, false, "replaying"},
        {true, false, 0L, false, false, null, null, null, false, "starting"},
        {true, true, 0L, false, false, 2, 5, false, false, "starting"},
        {true, false, 0L, false, true, null, null, null, false, "paused"},
        {true, true, 100L, false, true, 2, 5, false, false, "paused"},
        {true, true, 100L, false, false, 0, 5, false, false, "no_peers"},
        {true, true, 100L, false, false, 0, null, null, false, "no_peers"},
        {true, true, 100L, false, false, 2, 5, false, true, "stalled"},
        {true, true, 100L, false, false, 2, 300, true, false, "stalled"},
        {true, true, 100L, false, false, 2, 600, true, false, "stalled"},
        {true, true, 100L, false, false, 2, 601, true, false, "catching_up"},
        {true, true, 100L, false, false, 2, 3600, true, false, "catching_up"},
        {true, true, 100L, false, false, 2, 900, true, false, "catching_up"},
        {true, true, 100L, false, false, 2, null, null, false, "unknown"},
        {true, true, 100L, false, false, null, 5, false, false, "unknown"},
        {true, true, 100L, false, false, 2, 5, null, false, "unknown"},
        {true, true, 100L, false, false, 2, -1, false, false, "unknown"},
        {true, true, 100L, false, false, 2, -1, true, false, "unknown"},
        {true, true, 100L, false, false, 2, 5, false, false, "synced"},
        {true, true, 100L, false, false, 1, 600, false, false, "synced"},
        {true, true, 100L, false, false, 1, 601, false, false, "catching_up"},
        {true, true, 100L, false, false, 2, 120, false, false, "synced"},
        {true, true, 100L, false, false, 2, 180, false, false, "synced"},
        {true, true, 100L, false, false, 1, 0, false, false, "synced"},
        {true, true, 100L, false, false, 2, 5, true, false, "stalled"},
        {true, true, 100L, false, true, 2, 5, false, true, "paused"},
        {true, true, 100L, false, false, 0, 5, false, true, "no_peers"},
        {true, true, 100L, true, false, 2, 5, false, true, "replaying"},
        {false, false, 0L, false, true, null, null, null, false, "paused"},
    };

    static String evaluateRow(Object[] r) {
        return SyncPolicy.evaluate(((Boolean) r[0]).booleanValue(), ((Boolean) r[1]).booleanValue(), ((Number) r[2]).longValue(),
                ((Boolean) r[3]).booleanValue(), ((Boolean) r[4]).booleanValue(), (Integer) r[5], (Integer) r[6], (Boolean) r[7],
                ((Boolean) r[8]).booleanValue());
    }

    static void testTruthTable() {
        eq("the D1 truth table has 31 rows (shared with the Rust sync_tests and the JS selftest)", 31, TRUTH.length);
        for (int i = 0; i < TRUTH.length; i++) {
            eq("truth table row " + i + " -> " + TRUTH[i][9], TRUTH[i][9], evaluateRow(TRUTH[i]));
        }
        // Low-storage hold wins over offline; offline only when lowStorageStop is false.
        eq("low storage + stopped z0d is paused, never offline", SyncPolicy.PAUSED,
                SyncPolicy.evaluate(false, false, 0L, false, true, null, null, null, false));
        eq("stopped z0d without low storage is offline", SyncPolicy.OFFLINE,
                SyncPolicy.evaluate(false, false, 0L, false, false, null, null, null, false));
        check("paused is not caught up", !SyncPolicy.caughtUp(SyncPolicy.PAUSED));
        eq("D1 threshold: tip max age 600 s", 600L, SyncPolicy.TIP_MAX_AGE_SECS);
        eq("D1 threshold: progress stall 900 s", 900L, SyncPolicy.PROGRESS_STALL_SECS);
        eq("D1 threshold: manager.state max age 45 s", 45L, SyncPolicy.STATE_MAX_AGE_SECS);
        eq("D1 threshold: RPC sample stale 60 s", 60L, SyncPolicy.RPC_SAMPLE_STALE_SECS);
    }

    static void testCaughtUpAndTones() {
        String[] all = {
            SyncPolicy.OFFLINE, SyncPolicy.REPLAYING, SyncPolicy.STARTING, SyncPolicy.PAUSED, SyncPolicy.NO_PEERS,
            SyncPolicy.STALLED, SyncPolicy.UNKNOWN, SyncPolicy.CATCHING_UP, SyncPolicy.SYNCED,
        };
        for (String s : all) {
            eq("caughtUp(" + s + ") is " + ("synced".equals(s)), Boolean.valueOf("synced".equals(s)), Boolean.valueOf(SyncPolicy.caughtUp(s)));
            check("known(" + s + ")", SyncPolicy.known(s));
        }
        check("caughtUp(null) is false", !SyncPolicy.caughtUp(null));
        check("caughtUp(\"\") is false", !SyncPolicy.caughtUp(""));
        check("known(\"\") is false", !SyncPolicy.known(""));
        check("known(\"bogus\") is false", !SyncPolicy.known("bogus"));
        eq("tone synced", "ok", SyncPolicy.tone(SyncPolicy.SYNCED));
        eq("tone offline", "bad", SyncPolicy.tone(SyncPolicy.OFFLINE));
        eq("tone replaying", "info", SyncPolicy.tone(SyncPolicy.REPLAYING));
        eq("tone starting", "warn", SyncPolicy.tone(SyncPolicy.STARTING));
        eq("tone paused", "warn", SyncPolicy.tone(SyncPolicy.PAUSED));
        eq("tone no_peers", "warn", SyncPolicy.tone(SyncPolicy.NO_PEERS));
        eq("tone stalled", "warn", SyncPolicy.tone(SyncPolicy.STALLED));
        eq("tone unknown", "warn", SyncPolicy.tone(SyncPolicy.UNKNOWN));
        eq("tone catching_up", "warn", SyncPolicy.tone(SyncPolicy.CATCHING_UP));
        eq("tone unknown state", "warn", SyncPolicy.tone("bogus"));
    }

    static void testNativeLabels() {
        eq("label synced", "Synchronised", SyncPolicy.label(SyncPolicy.SYNCED, -1));
        eq("label offline", "Node offline", SyncPolicy.label(SyncPolicy.OFFLINE, -1));
        eq("label starting", "Starting…", SyncPolicy.label(SyncPolicy.STARTING, -1));
        eq("label paused", "Paused — low storage", SyncPolicy.label(SyncPolicy.PAUSED, -1));
        eq("label no_peers", "Waiting for peers", SyncPolicy.label(SyncPolicy.NO_PEERS, -1));
        eq("label stalled", "Stalled — no progress", SyncPolicy.label(SyncPolicy.STALLED, -1));
        eq("label catching_up", "Synchronising…", SyncPolicy.label(SyncPolicy.CATCHING_UP, -1));
        eq("label replaying 37%", "Replaying saved blocks 37%", SyncPolicy.label(SyncPolicy.REPLAYING, 37));
        eq("label replaying without percent", "Replaying saved blocks…", SyncPolicy.label(SyncPolicy.REPLAYING, -1));
        eq("label replaying 100%", "Replaying saved blocks…", SyncPolicy.label(SyncPolicy.REPLAYING, 100));
        eq("label replaying 0%", "Replaying saved blocks 0%", SyncPolicy.label(SyncPolicy.REPLAYING, 0));
        eq("label unknown", "Sync state unknown", SyncPolicy.label(SyncPolicy.UNKNOWN, -1));
        eq("label empty", "Sync state unknown", SyncPolicy.label("", -1));
        eq("label null", "Sync state unknown", SyncPolicy.label(null, -1));
        eq("label bogus", "Sync state unknown", SyncPolicy.label("bogus", 50));
    }

    static void testLiveness() {
        long now = 1_800_000_000L;
        check("stateLive: 45 s old state is live", SyncPolicy.stateLive(now - 45, now, false));
        check("stateLive: 46 s old state is not live", !SyncPolicy.stateLive(now - 46, now, false));
        check("stateLive: updated 0 is not live", !SyncPolicy.stateLive(0, now, false));
        check("stateLive: future updated is not live", !SyncPolicy.stateLive(now + 1, now, false));
        check("stateLive: a stop marker makes it not live", !SyncPolicy.stateLive(now, now, true));
        check("stateLive: stopped state makes it not live", !SyncPolicy.stateLive(now - 5, now, true));
        check("sampleFresh: 60 s old sample is fresh", SyncPolicy.sampleFresh(now - 60, now));
        check("sampleFresh: 61 s old sample is stale", !SyncPolicy.sampleFresh(now - 61, now));
        check("sampleFresh: 0 (no sample) is not fresh", !SyncPolicy.sampleFresh(0, now));
        check("sampleFresh: future sample is not fresh", !SyncPolicy.sampleFresh(now + 1, now));
    }

    static void testProgressStalled() {
        check("progressStalled: 899 s is not stalled", !SyncPolicy.progressStalled(899, true, true, 100));
        check("progressStalled: 900 s is stalled when running+rpc+height>0", SyncPolicy.progressStalled(900, true, true, 100));
        check("progressStalled: no rpc answer never stalls", !SyncPolicy.progressStalled(1000, true, false, 100));
        check("progressStalled: not running never stalls", !SyncPolicy.progressStalled(1000, false, true, 100));
        check("progressStalled: height 0 never stalls", !SyncPolicy.progressStalled(1000, true, true, 0));
        check("progressStalled: 0 s is not stalled", !SyncPolicy.progressStalled(0, true, true, 100));
    }

    public static void main(String[] args) {
        testTruthTable();
        testCaughtUpAndTones();
        testNativeLabels();
        testLiveness();
        testProgressStalled();
        System.out.println();
        System.out.println("SyncPolicy tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
