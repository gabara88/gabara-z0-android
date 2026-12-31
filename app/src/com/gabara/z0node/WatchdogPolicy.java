package com.gabara.z0node;

import java.util.ArrayDeque;

/**
 * WP2 C2 (F031/F058/F080/F081/F104/F105): pure-Java watchdog policy shared by NodeService and
 * the host tests. Owns the z0d automatic-restart rate window (at most 5 automatic restarts in
 * 10 minutes; the initial start, a manual Start/Restart and the low-storage resume consume no
 * budget and no count), the monotonic restart counter ("restarts_z0d since service start"; no
 * reset path exists) and the single-SIGTERM-per-process rule (a z0d process is identified by
 * pid AND its /proc starttime so a recycled pid is never mistaken for the process being
 * stopped). No Android imports.
 */
final class WatchdogPolicy {
    static final int Z0D_MAX_AUTO = 5;
    static final long Z0D_WINDOW_MS = 10L * 60 * 1000;
    static final long STOP_WAIT_LOG_MS = 5L * 60 * 1000;

    enum StartKind { INITIAL, MANUAL, AUTO, RESUME }

    private final ArrayDeque<Long> autoStamps = new ArrayDeque<>();
    private int restartsZ0d = 0;
    private boolean initialDone = false;
    private boolean manualPending = false;
    private boolean lowPaused = false;
    private boolean lowResume = false;
    private boolean rateLimited = false;

    // single SIGTERM per z0d process: stopPid/stopTicks identify the process being stopped
    private long stopPid = 0, stopTicks = -1, stopSentAt = 0, lastWaitLog = 0;
    private String stopReason = "";

    private void prune(long now) {
        while (!autoStamps.isEmpty() && now - autoStamps.peekFirst() > Z0D_WINDOW_MS) autoStamps.pollFirst();
    }

    /** True while an automatic restart fits the 5-per-10-min budget. */
    boolean autoAllowed(long now) {
        prune(now);
        return autoStamps.size() < Z0D_MAX_AUTO;
    }

    /** When the oldest automatic restart leaves the window (now when the budget is free). */
    long autoRetryAtMs(long now) {
        prune(now);
        return autoStamps.isEmpty() ? now : autoStamps.peekFirst() + Z0D_WINDOW_MS;
    }

    StartKind nextStartKind() {
        if (!initialDone) return StartKind.INITIAL;
        if (manualPending) return StartKind.MANUAL;
        if (lowResume) return StartKind.RESUME;
        return StartKind.AUTO;
    }

    /** z0d was already running when the service started (adopted, not started by us). */
    void onAdopted() {
        initialDone = true;
    }

    /** Record a start ATTEMPT (also when the spawn itself fails). */
    void onStarted(StartKind k, long now) {
        initialDone = true;
        if (k == StartKind.AUTO) {
            prune(now);
            autoStamps.addLast(now);
            restartsZ0d++;
            rateLimited = false;
        } else if (k == StartKind.MANUAL) {
            manualPending = false;
        } else if (k == StartKind.RESUME) {
            lowResume = false;
        }
    }

    /** True once when entering the rate-limited state (the log line is written once). */
    boolean markRateLimited(long now) {
        prune(now);
        if (rateLimited) return false;
        rateLimited = true;
        return true;
    }

    /** True once when the restart budget is usable again (the "cleared" log line). */
    boolean clearRateLimited() {
        if (!rateLimited) return false;
        rateLimited = false;
        return true;
    }

    int restartsZ0d() {
        return restartsZ0d;
    }

    /** ctl start (z0d absent) / restart: no budget, no count. */
    void onManualRestart() {
        manualPending = true;
    }

    void onCtlStop() {
        manualPending = false;
    }

    void onLowStorageHold() {
        lowPaused = true;
    }

    /** Low-storage hold cleared: the next start is a RESUME (no budget, no count). */
    void onLowStorageCleared() {
        if (lowPaused) {
            lowPaused = false;
            lowResume = true;
        }
    }

    /** Called every tick with the adopted z0d (pid 0 when none): forgets a stale stop record. */
    void observeZ0d(long pid, long startTicks) {
        if (stopPid != 0 && (pid == 0 || pid != stopPid || (startTicks >= 0 && stopTicks >= 0 && startTicks != stopTicks))) {
            stopPid = 0;
            stopTicks = -1;
            stopSentAt = 0;
            lastWaitLog = 0;
            stopReason = "";
        }
    }

    boolean isStopping(long pid, long startTicks) {
        return pid != 0 && pid == stopPid && (startTicks < 0 || stopTicks < 0 || startTicks == stopTicks);
    }

    /** True when this call is the one allowed SIGTERM for (pid, startTicks); false afterwards. */
    boolean requestStop(long pid, long startTicks, long now, String reason) {
        if (pid == 0 || isStopping(pid, startTicks)) return false;
        stopPid = pid;
        stopTicks = startTicks;
        stopSentAt = now;
        stopReason = reason == null ? "" : reason;
        lastWaitLog = now;
        return true;
    }

    /** True at most once per STOP_WAIT_LOG_MS while the same process is still stopping. */
    boolean takeWaitLog(long pid, long startTicks, long now) {
        if (!isStopping(pid, startTicks) || now - lastWaitLog < STOP_WAIT_LOG_MS) return false;
        lastWaitLog = now;
        return true;
    }

    long stopSentAtMs() {
        return stopSentAt;
    }

    String stopReason() {
        return stopReason;
    }
}
