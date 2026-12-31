package com.gabara.z0node;

import java.util.ArrayDeque;
import java.util.Iterator;
import java.util.LinkedHashSet;

/**
 * WP2 C2 (F034/F090): pure-Java miner guard state machine shared by NodeService and the host
 * tests. Replaces the inline thermal/battery/charging guard and the minerRestarts rate list.
 *
 * Rules:
 *  - run/miner.want removed -> stop a running miner once per pid, pause state reset, idle.
 *  - want without a run/miner.json reward address -> paused "not_configured", stop a running
 *    miner once per pid.
 *  - no battery/thermal sample yet -> wait only: never stop an adopted pid, never start.
 *  - guards (thermal status &gt;= 3, battery temperature &gt;= limit, charging-only while not
 *    powered): paused with the first failing reason; the miner is stopped once per pid. When
 *    the guard clears (first clear after a pause), the 10 s guard-resume cooldown starts; the
 *    miner is started again once the condition has been clear for 10 s (once per pause).
 *  - crash budget: an unexpectedly vanished miner process (or a failed spawn) may be restarted
 *    automatically at most 5 times in 10 minutes; one crash stamp per failed attempt / crash
 *    exit (a crash followed by a failed spawn is one attempt, counted once); a manual
 *    Start/Restart clears the budget and the cooldown; a healthy run of 10 minutes clears the
 *    crash stamps. Guard resumes are not crashes and never consume the budget.
 *  - expected stops (WP2 C2 review G3): a pid that was intentionally signalled (guard stop,
 *    want removed, manual stop/restart, restore/migration quiesce, duplicate cleanup) is
 *    "stopping" while it is still alive - it is never treated as a healthy running miner and
 *    its exit is never counted as a crash. WP2 C2 fix round 2: every expected-stop pid is kept
 *    in a small bounded set (a multi-pid stop loop keeps every pid's record), and the record
 *    survives a manual Start/Restart while the pid may still be exiting; an entry is dropped
 *    when the pid is seen gone or a different pid runs healthy.
 *  - the miner never starts without run/miner.want and a configured address.
 * No Android imports.
 */
final class MinerGuard {
    static final long RESUME_COOLDOWN_MS = 10_000L;
    static final long CRASH_WINDOW_MS = 10L * 60 * 1000;
    static final long HEALTHY_RESET_MS = 10L * 60 * 1000;
    static final int CRASH_MAX = 5;
    /** WP2 C2 fix round 2: bound on the expected-stop pid set (a device never runs this many). */
    static final int MAX_EXPECTED_STOP_PIDS = 16;

    static final class In {
        boolean want, configured, binaryExists, haveSample, chargingOnly, powered;
        int pid, thermal, tempLimit;
        float batTemp;
        long nowMs;
    }

    static final class Out {
        static final int NONE = 0, STOP = 1, START = 2;
        int action = NONE;
        String reason = "", detail = "", logLine = "";
        boolean paused = false;
    }

    // --- published state (manager.state "miner_state") ---
    private boolean paused = false;
    private String reason = "";
    private String detail = "";
    private long pausedSinceMs = 0;
    private boolean rateLimited = false;
    private int crashRestarts = 0;

    // --- guard state ---
    private String pauseKey = "";
    private String lastGuardDetail = "";
    private long resumeDelayUntilMs = 0; // armed on the first clear after a guard pause
    private boolean wasGuardPaused = false;

    // --- process tracking / crash budget ---
    private boolean manual = false;
    private boolean expectedStop = false;    // an expected-stop record is active
    private boolean expectedStopAll = false; // onManualStop wildcard: whatever pid is tracked/seen
    // WP2 C2 fix round 2: every pid that was told to stop / noted as expected (bounded, in the
    // order recorded: the oldest entry is dropped when the bound is exceeded).
    private final LinkedHashSet<Integer> expectedStopPids = new LinkedHashSet<>();
    private int trackedPid = 0;    // the miner process currently tracked
    private long runSinceMs = 0;   // when trackedPid was first seen running
    private boolean crashPending = false;
    private boolean crashStamped = false; // the pending crash already consumed a crash stamp
    private boolean startStamped = false; // the last START decision already consumed a crash stamp for this attempt
    private final ArrayDeque<Long> crashStamps = new ArrayDeque<>();
    private String lastLoggedKey = "";

    private void prune(long nowMs) {
        while (!crashStamps.isEmpty() && nowMs - crashStamps.peekFirst() > CRASH_WINDOW_MS) crashStamps.pollFirst();
    }

    private static Out out(int action, boolean paused, String reason, String detail) {
        Out o = new Out();
        o.action = action;
        o.paused = paused;
        o.reason = reason == null ? "" : reason;
        o.detail = detail == null ? "" : detail;
        return o;
    }

    private void logOnce(Out o, String key, String line) {
        if (!key.equals(lastLoggedKey)) {
            lastLoggedKey = key;
            o.logLine = line;
        }
    }

    private void clearLog() {
        lastLoggedKey = "";
    }

    /**
     * True when the expected-stop record applies to pid: the onManualStop wildcard (no specific
     * pid recorded yet) or a pid that was told to stop / noted as expected (WP2 C2 fix round 2:
     * a set, so a multi-pid stop loop keeps every pid's record).
     */
    private boolean isExpectedStopFor(int pid) {
        return expectedStop && (expectedStopAll || expectedStopPids.contains(pid));
    }

    /** True when a STOP was already issued for this pid in the current expected-stop record. */
    private boolean stopSignalledFor(int pid) {
        return expectedStop && !expectedStopAll && expectedStopPids.contains(pid);
    }

    /** Record that pid was told to stop (its exit is expected); bounded pid set. */
    private void markStopSignalled(int pid) {
        if (pid == 0) return;
        expectedStop = true;
        expectedStopAll = false;
        expectedStopPids.add(pid);
        while (expectedStopPids.size() > MAX_EXPECTED_STOP_PIDS) {
            Iterator<Integer> it = expectedStopPids.iterator();
            it.next();
            it.remove();
        }
    }

    /** Drop the expected-stop record entirely. */
    private void clearExpectedStops() {
        expectedStop = false;
        expectedStopAll = false;
        expectedStopPids.clear();
    }

    Out decide(In in) {
        long now = in.nowMs;
        prune(now);

        // ---- 1) run/miner.want removed: stop a running miner once per pid, reset the pause state
        if (!in.want) {
            paused = false;
            reason = "";
            detail = "";
            pauseKey = "";
            lastGuardDetail = "";
            wasGuardPaused = false;
            resumeDelayUntilMs = 0;
            pausedSinceMs = 0;
            rateLimited = false;
            crashPending = false;
            crashStamped = false;
            startStamped = false;
            manual = false;
            trackedPid = 0;
            runSinceMs = 0;
            Out o = out(Out.NONE, false, "", "");
            if (in.pid != 0) {
                if (!stopSignalledFor(in.pid)) {
                    markStopSignalled(in.pid);
                    o.action = Out.STOP;
                    o.logLine = "miner stopped (miner.want removed)";
                }
            } else {
                clearExpectedStops();
                clearLog();
            }
            return o;
        }

        // ---- 2) requested but no reward address configured ----
        if (!in.configured) {
            if (in.pid != 0) {
                if (trackedPid != in.pid) {
                    trackedPid = in.pid;
                    runSinceMs = now;
                }
            } else if (trackedPid != 0) {
                trackedPid = 0;
                runSinceMs = 0;
                clearExpectedStops();
            }
            paused = true;
            reason = "not_configured";
            detail = "run/miner.json has no reward address";
            rateLimited = false;
            wasGuardPaused = false;
            pauseKey = "";
            lastGuardDetail = "";
            resumeDelayUntilMs = 0;
            startStamped = false;
            if (pausedSinceMs == 0) pausedSinceMs = now;
            Out o = out(Out.NONE, true, reason, detail);
            if (in.pid != 0 && !stopSignalledFor(in.pid)) {
                markStopSignalled(in.pid);
                o.action = Out.STOP;
            }
            logOnce(o, "not_configured", "miner paused: run/miner.json has no reward address"
                    + (in.pid == 0 ? " (not running; it starts when a reward address is configured)" : ""));
            return o;
        }

        // ---- 3) crash tracking: a tracked running pid disappeared unexpectedly ----
        if (in.pid != 0) {
            if (trackedPid != in.pid) {
                trackedPid = in.pid;
                runSinceMs = now;
                startStamped = false;
            } else if (runSinceMs <= 0) {
                runSinceMs = now;
            }
            if (!crashPending && runSinceMs > 0 && now - runSinceMs >= HEALTHY_RESET_MS) {
                // a healthy run clears the crash budget (the restart counter stays monotonic)
                crashStamps.clear();
            }
        } else if (trackedPid != 0) {
            // WP2 C2 review (G3): only an exit of the pid that was told to stop is expected; a
            // stale expected-stop record for some other pid never hides a crash.
            if (!isExpectedStopFor(trackedPid)) {
                crashPending = true;
                crashStamped = false;
            }
            startStamped = false;
            // WP2 C2 fix round 2: drop only the vanished pid from the expected-stop set, so the
            // records of other pids still exiting stay valid (multi-pid stop loops); the
            // onManualStop wildcard and an exhausted set clear the record as before.
            expectedStopPids.remove(trackedPid);
            if (expectedStopAll || expectedStopPids.isEmpty()) clearExpectedStops();
            trackedPid = 0;
            runSinceMs = 0;
        }

        // ---- 4) no battery/thermal sample yet: wait only (never stop an adopted pid, never start)
        if (!in.haveSample) {
            paused = false;
            reason = "no_telemetry";
            detail = "waiting for the first battery/thermal sample";
            rateLimited = false;
            Out o = out(Out.NONE, false, reason, detail);
            if (in.pid != 0) {
                logOnce(o, "no_telemetry:pid", "miner guard: waiting for the first battery/thermal sample - adopted miner pid " + in.pid + " left running");
            } else {
                logOnce(o, "no_telemetry:0", "miner requested: waiting for the first battery/thermal sample before starting");
            }
            return o;
        }

        // ---- 5) guards ----
        String gkey = "";
        String gdetail = "";
        if (in.thermal >= 3) {
            gkey = "thermal";
            gdetail = "thermal status " + in.thermal;
        } else if (in.batTemp >= in.tempLimit) {
            gkey = "battery_temp";
            gdetail = "battery " + in.batTemp + " C >= limit " + in.tempLimit + " C";
        } else if (in.chargingOnly && !in.powered) {
            gkey = "not_charging";
            gdetail = "not charging (charging-only mining)";
        }
        if (!gkey.isEmpty()) {
            boolean entering = !gkey.equals(pauseKey);
            paused = true;
            reason = gkey;
            detail = gdetail;
            rateLimited = false;
            if (entering) {
                pauseKey = gkey;
                lastGuardDetail = gdetail;
                pausedSinceMs = now;
                // WP2 C2 review (G11): the 10 s guard-resume cooldown is armed when the guard
                // CLEARS (first clear after a pause), not when the pause begins.
                resumeDelayUntilMs = 0;
                wasGuardPaused = true;
            }
            Out o = out(Out.NONE, true, gkey, gdetail);
            if (entering) {
                logOnce(o, "guard:" + gkey + (in.pid != 0 ? ":pid" : ":0"),
                        "miner paused: " + gdetail + (in.pid != 0 ? "" : " (not running; it starts when the condition clears)"));
            }
            if (in.pid != 0 && !stopSignalledFor(in.pid)) {
                markStopSignalled(in.pid);
                o.action = Out.STOP;
            }
            return o;
        }

        // ---- guards clear: the first clear after a guard pause arms the 10 s resume cooldown
        // (once per pause: clearing pauseKey makes a re-entered guard a new pause). ----
        if (wasGuardPaused && resumeDelayUntilMs == 0) {
            resumeDelayUntilMs = now + RESUME_COOLDOWN_MS;
            pauseKey = "";
        }

        // ---- 6) guards clear and the miner is running ----
        if (in.pid != 0) {
            // WP2 C2 review (G3): the live pid is the one that was told to stop (manual
            // stop/restart, guard stop, ...). Wait for it to exit: never treat it as a healthy
            // running miner and never drop its expected-stop record, so its exit is not
            // counted as a crash. The record is cleared once a different pid runs or it is gone.
            if (isExpectedStopFor(in.pid)) {
                paused = false;
                reason = "stopping";
                detail = "waiting for the stopped miner pid " + in.pid + " to exit";
                rateLimited = false;
                return out(Out.NONE, false, reason, detail);
            }
            Out o = out(Out.NONE, false, "", "");
            if (wasGuardPaused || !pauseKey.isEmpty()) {
                o.logLine = "miner resumed: guards clear (pid " + in.pid + ")";
            }
            paused = false;
            reason = "";
            detail = "";
            pauseKey = "";
            lastGuardDetail = "";
            wasGuardPaused = false;
            resumeDelayUntilMs = 0;
            pausedSinceMs = 0;
            clearExpectedStops();
            crashPending = false;
            crashStamped = false;
            startStamped = false;
            rateLimited = false;
            clearLog();
            return o;
        }

        // ---- 7) guards clear but no miner process ----
        paused = false;
        if (!in.binaryExists) {
            reason = "binary_missing";
            detail = "bin/z0-miner is missing";
            Out o = out(Out.NONE, false, reason, detail);
            logOnce(o, "binary_missing", "miner requested but bin/z0-miner is missing");
            return o;
        }
        if (wasGuardPaused && now < resumeDelayUntilMs) {
            long waitS = Math.max(1L, (resumeDelayUntilMs - now + 999L) / 1000L);
            reason = "resume_cooldown";
            detail = "waiting " + waitS + " s before resuming after: " + lastGuardDetail;
            Out o = out(Out.NONE, false, reason, detail);
            logOnce(o, "resume_cooldown", "miner guard: " + detail);
            return o;
        }
        if (crashPending && !manual && crashStamps.size() >= CRASH_MAX) {
            long next = crashStamps.isEmpty() ? now : crashStamps.peekFirst() + CRASH_WINDOW_MS;
            long waitS = Math.max(1L, (next - now + 999L) / 1000L);
            reason = "rate_limited";
            detail = "miner exited " + crashStamps.size() + " times in 10 min - next automatic start in " + waitS + " s; press Start to retry now";
            rateLimited = true;
            paused = true;
            startStamped = false;
            Out o = out(Out.NONE, true, reason, detail);
            logOnce(o, "rate_limited", "miner restart rate limit reached — " + detail);
            return o;
        }
        // START: first start, guard resume after the cooldown, or crash restart within the budget.
        // WP2 C2 review (G3): one crash stamp per attempt - a crash exit is stamped here, a
        // failed spawn right after it (onStartFailed) does not stamp a second time.
        boolean added = false;
        if (crashPending) {
            crashRestarts++;
            if (!crashStamped) {
                crashStamps.addLast(now);
                added = true;
            }
        }
        crashPending = false;
        crashStamped = false;
        startStamped = added;
        manual = false;
        wasGuardPaused = false;
        resumeDelayUntilMs = 0;
        pausedSinceMs = 0;
        pauseKey = "";
        lastGuardDetail = "";
        reason = "";
        detail = "";
        rateLimited = false;
        // WP2 C2 fix round 2: no z0-miner process is running on the START path (in.pid == 0), so
        // any remaining expected-stop pids are stale: clear the record before spawning anew.
        clearExpectedStops();
        clearLog();
        return out(Out.START, false, "", "");
    }

    /** Manual Start/Restart (ctl miner-start / miner-restart): clears the crash budget and cooldown. */
    void onManualStart(long now) {
        manual = true;
        crashPending = false;
        crashStamped = false;
        startStamped = false;
        crashStamps.clear();
        resumeDelayUntilMs = 0;
        wasGuardPaused = false;
        rateLimited = false;
        paused = false;
        reason = "";
        detail = "";
        pauseKey = "";
        lastGuardDetail = "";
        pausedSinceMs = 0;
        // WP2 C2 review G3 / fix round 2: the expected-stop records for SPECIFIC pids survive a
        // manual start. A pid that was told to stop may still be exiting when the owner taps
        // Start/Restart: it stays "stopping" while alive and its exit is never counted as a
        // crash (the record is cleared when the pid is seen gone or another pid runs healthy).
        // The onManualStop wildcard (no specific pid recorded) is dropped: a manual start begins
        // a new miner and must not treat that new pid as stopping.
        expectedStopAll = false;
        if (expectedStopPids.isEmpty()) expectedStop = false;
        clearLog();
    }

    /** Manual stop (ctl miner-stop / restart): the killed process is not a crash. */
    void onManualStop() {
        clearExpectedStops();
        expectedStop = true;
        expectedStopAll = true;
    }

    /**
     * WP2 C2 review (G3): the next SIGTERM to this pid is intentional (restore quiesce,
     * migration stop, duplicate cleanup, miner-stop/restart): its exit is not a crash. Applies
     * to that pid only (a different pid that starts later is tracked normally); several pids
     * can be expected at once (WP2 C2 fix round 2: bounded set, replaces the onManualStop
     * wildcard).
     */
    void noteExpectedStop(int pid) {
        if (pid == 0) return;
        markStopSignalled(pid);
    }

    /** The spawn threw: count the failed start attempt against the crash budget (once). */
    void onStartFailed(long now) {
        prune(now);
        if (!crashPending && !startStamped) {
            crashStamped = true;
            crashStamps.addLast(now);
        }
        crashPending = true;
    }

    boolean paused() {
        return paused;
    }

    String reason() {
        return reason;
    }

    String detail() {
        return detail;
    }

    /** Monotonic timestamp (nowMs clock) since which the miner has been paused, 0 when not paused. */
    long pausedSinceMs() {
        return paused ? pausedSinceMs : 0;
    }

    boolean rateLimited() {
        return rateLimited;
    }

    int restarts() {
        return crashRestarts;
    }
}
