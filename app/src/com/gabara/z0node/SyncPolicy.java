package com.gabara.z0node;

/**
 * Pure-Java synchronisation policy (WP2 D1): the one rule that decides the app's sync state,
 * the native screen labels, the state liveness window and the progress-stall clock. No Android
 * imports, so the same rule runs in the app (NodeService, MainActivity) and in the host tests.
 *
 * The rule is mirrored identically by sync_state() in dashboard/src/main.rs and syncEvaluate()
 * in dashboard/src/ui.js. The 31-row truth table is shared by the Rust and Java tests
 * (sync_tests / SyncPolicyTest) and is now also exercised on the JS mirror by the UI selftest.
 * Rule order (first match wins): low_storage_stop -&gt; "paused" BEFORE !running -&gt; "offline"
 * (the low-storage hold stops z0d, so "offline" is only returned when low_storage_stop is
 * false), then replaying, starting, no_peers, stalled, unknown, synced, catching_up. "synced"
 * requires a running node answering RPC, height &gt; 0, no replay, not paused for low storage, at
 * least one outbound peer, fresh stall data (tip NOT stalled and tip age &lt;= 600 s) and no
 * progress stall (height unchanged &lt; 900 s). Missing stall data is "unknown", never "synced";
 * a stalled tip older than 600 s while catching up is "catching_up".
 */
final class SyncPolicy {
    private SyncPolicy() {
    }

    static final String OFFLINE = "offline";
    static final String REPLAYING = "replaying";
    static final String STARTING = "starting";
    static final String PAUSED = "paused";
    static final String NO_PEERS = "no_peers";
    static final String STALLED = "stalled";
    static final String UNKNOWN = "unknown";
    static final String SYNCED = "synced";
    static final String CATCHING_UP = "catching_up";

    /** D1: the tip is current when the stall report's top-level tip_age is at most this. */
    static final long TIP_MAX_AGE_SECS = 600L;
    /** D1: height unchanged for this long while running and answering is a progress stall. */
    static final long PROGRESS_STALL_SECS = 900L;
    /** MainActivity: manager.state older than this is ignored (shown as stopped/offline). */
    static final long STATE_MAX_AGE_SECS = 45L;
    /** MainActivity: an RPC sample older than this is not trusted. */
    static final long RPC_SAMPLE_STALE_SECS = 60L;

    /**
     * The D1 rule, evaluated in order; the first match wins. Mirrored by main.rs sync_state().
     * The low-storage hold stops z0d, so "paused" is checked BEFORE "offline" (offline only
     * when lowStorageStop is false). peersOut/tipAge/tipStalled are null when unknown (the RPC
     * sample failed or was never taken); height is 0/unknown when rpcOk is false.
     */
    static String evaluate(boolean running, boolean rpcOk, long height, boolean replayActive, boolean lowStorageStop,
                           Integer peersOut, Integer tipAge, Boolean tipStalled, boolean progressStalled) {
        if (lowStorageStop) return PAUSED;
        if (!running) return OFFLINE;
        if (replayActive) return REPLAYING;
        if (!rpcOk || height <= 0) return STARTING;
        if (peersOut != null && peersOut.intValue() < 1) return NO_PEERS;
        boolean tipOld = tipStalled != null && tipStalled.booleanValue() && tipAge != null
                && tipAge.longValue() >= 0 && tipAge.longValue() <= TIP_MAX_AGE_SECS;
        if (progressStalled || tipOld) return STALLED;
        if (peersOut == null || tipAge == null || tipStalled == null || tipAge.longValue() < 0) return UNKNOWN;
        if (!tipStalled.booleanValue() && tipAge.longValue() <= TIP_MAX_AGE_SECS && peersOut.intValue() >= 1) return SYNCED;
        return CATCHING_UP;
    }

    /** D1: caught_up == (state == "synced"). */
    static boolean caughtUp(String state) {
        return SYNCED.equals(state);
    }

    /** True for one of the nine D1 state names (a reported state is only trusted when known). */
    static boolean known(String state) {
        return OFFLINE.equals(state) || REPLAYING.equals(state) || STARTING.equals(state) || PAUSED.equals(state)
                || NO_PEERS.equals(state) || STALLED.equals(state) || UNKNOWN.equals(state) || SYNCED.equals(state)
                || CATCHING_UP.equals(state);
    }

    /** The progress-stall clock: height unchanged >= 900 s while running, answering, height > 0. */
    static boolean progressStalled(long unchangedSecs, boolean running, boolean rpcOk, long height) {
        return running && rpcOk && height > 0 && unchangedSecs >= PROGRESS_STALL_SECS;
    }

    /** manager.state is live when it is fresh (<= 45 s), not in the future and not stopped. */
    static boolean stateLive(long updated, long nowS, boolean stoppedMarker) {
        return !stoppedMarker && updated > 0 && nowS >= updated && nowS - updated <= STATE_MAX_AGE_SECS;
    }

    /** An RPC sample timestamp is fresh when it is 0..=60 s old (never in the future). */
    static boolean sampleFresh(long sampleAt, long nowS) {
        return sampleAt > 0 && nowS >= sampleAt && nowS - sampleAt <= RPC_SAMPLE_STALE_SECS;
    }

    /** D1 native labels (MainActivity). */
    static String label(String state, int replayPercent) {
        if (SYNCED.equals(state)) return "Synchronised";
        if (OFFLINE.equals(state)) return "Node offline";
        if (STARTING.equals(state)) return "Starting…";
        if (PAUSED.equals(state)) return "Paused — low storage";
        if (NO_PEERS.equals(state)) return "Waiting for peers";
        if (STALLED.equals(state)) return "Stalled — no progress";
        if (CATCHING_UP.equals(state)) return "Synchronising…";
        if (REPLAYING.equals(state)) return "Replaying saved blocks" + (replayPercent >= 0 && replayPercent < 100 ? " " + replayPercent + "%" : "…");
        return "Sync state unknown";
    }

    /** Native screen tone: ok (green), bad (red), info (blue) or warn (amber). */
    static String tone(String state) {
        if (SYNCED.equals(state)) return "ok";
        if (OFFLINE.equals(state)) return "bad";
        if (REPLAYING.equals(state)) return "info";
        return "warn";
    }
}
