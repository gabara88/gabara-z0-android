package com.gabara.z0node;

/**
 * WP2 D3: one implementation of the keeper heartbeat format shared by NodeService (writer),
 * MainActivity / DashboardActivity (readers) and the host tests.
 *
 * NodeService writes run/keeper.heartbeat every tick (2 s) as "&lt;epoch_secs&gt; &lt;pid&gt;\n".
 * The dashboard's KEEPER_HEARTBEAT_MAX_AGE_SECS and KeeperHeartbeat.MAX_AGE_SECS must stay
 * equal (10 s). Pure Java: no Android imports and no file IO (callers pass the text).
 */
final class KeeperHeartbeat {
    private KeeperHeartbeat() {
    }

    /** WP2 D3: a heartbeat at most this many seconds old means the keeper is alive. */
    static final long MAX_AGE_SECS = 10L;

    /** Parsed heartbeat: alive true = fresh, false = stale/unparseable, null = no heartbeat file. */
    static final class State {
        final Boolean alive;
        final Long ageSecs;

        State(Boolean alive, Long ageSecs) {
            this.alive = alive;
            this.ageSecs = ageSecs;
        }
    }

    private static State state(Boolean alive, Long ageSecs) {
        return new State(alive, ageSecs);
    }

    /**
     * Parse the content of run/keeper.heartbeat. text == null means the file is absent ->
     * (null, null). A future epoch is clamped to age 0 (alive). Garbage (or an empty file) ->
     * (false, null).
     */
    static State parse(String text, long nowEpochSecs) {
        if (text == null) return state(null, null);
        String t = text.trim();
        if (t.isEmpty()) return state(Boolean.FALSE, null);
        String[] p = t.split("\\s+");
        long epoch;
        try {
            epoch = Long.parseLong(p[0]);
        } catch (Throwable x) {
            return state(Boolean.FALSE, null);
        }
        long age = Math.max(0L, nowEpochSecs - epoch);
        return state(Boolean.valueOf(age <= MAX_AGE_SECS), Long.valueOf(age));
    }

    /**
     * Documented open-app semantics: opening the app restarts a user-stopped service or a
     * service whose keeper heartbeat is not fresh.
     */
    static boolean shouldStartOnOpen(boolean userStoppedMarker, boolean heartbeatFresh) {
        return userStoppedMarker || !heartbeatFresh;
    }
}
