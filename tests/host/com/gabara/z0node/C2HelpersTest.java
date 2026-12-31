package com.gabara.z0node;

/**
 * Host tests for the pure-Java WP2 C2 helpers: KeeperHeartbeat (D3 heartbeat format),
 * WatchdogPolicy (F031 single SIGTERM, F058/F080/F081/F104/F105 restart budget and monotonic
 * counter) and MinerGuard (F034/F090 miner state machine). No Android imports, no emulator.
 * Run with tests/host/run_java_tests.sh.
 */
public class C2HelpersTest {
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

    // ------------------------------------------------------------------ KeeperHeartbeat

    static void testKeeperHeartbeat() {
        eq("keeper: MAX_AGE_SECS is 10 (equals the dashboard KEEPER_HEARTBEAT_MAX_AGE_SECS)", 10L, KeeperHeartbeat.MAX_AGE_SECS);
        long epoch = 1798460738L;
        KeeperHeartbeat.State s = KeeperHeartbeat.parse(epoch + " 1234\n", epoch);
        eq("keeper: parse '<epoch> <pid>' -> alive true", Boolean.TRUE, s.alive);
        eq("keeper: age 0", Long.valueOf(0), s.ageSecs);
        s = KeeperHeartbeat.parse(epoch + " 1234\n", epoch + 9);
        eq("keeper: age 9 -> alive true", Boolean.TRUE, s.alive);
        eq("keeper: age 9 reported", Long.valueOf(9), s.ageSecs);
        s = KeeperHeartbeat.parse(epoch + " 1234\n", epoch + 10);
        eq("keeper: age 10 -> alive true (boundary)", Boolean.TRUE, s.alive);
        eq("keeper: age 10 reported", Long.valueOf(10), s.ageSecs);
        s = KeeperHeartbeat.parse(epoch + " 1234\n", epoch + 11);
        eq("keeper: age 11 -> alive false (stale)", Boolean.FALSE, s.alive);
        eq("keeper: age 11 reported", Long.valueOf(11), s.ageSecs);
        s = KeeperHeartbeat.parse(null, epoch);
        eq("keeper: absent heartbeat -> alive null", null, s.alive);
        eq("keeper: absent heartbeat -> age null", null, s.ageSecs);
        s = KeeperHeartbeat.parse("garbage", epoch);
        eq("keeper: garbage -> alive false", Boolean.FALSE, s.alive);
        eq("keeper: garbage -> age null", null, s.ageSecs);
        s = KeeperHeartbeat.parse("", epoch);
        eq("keeper: empty heartbeat file -> alive false", Boolean.FALSE, s.alive);
        s = KeeperHeartbeat.parse((epoch + 100) + " 77\n", epoch);
        eq("keeper: future epoch clamps to age 0", Long.valueOf(0), s.ageSecs);
        eq("keeper: future epoch -> alive true", Boolean.TRUE, s.alive);
        check("keeper: shouldStartOnOpen(user-stopped marker, fresh heartbeat) starts", KeeperHeartbeat.shouldStartOnOpen(true, true));
        check("keeper: shouldStartOnOpen(no marker, stale heartbeat) starts", KeeperHeartbeat.shouldStartOnOpen(false, false));
        check("keeper: shouldStartOnOpen(no marker, fresh heartbeat) does not start", !KeeperHeartbeat.shouldStartOnOpen(false, true));
        check("keeper: shouldStartOnOpen(user-stopped marker, stale heartbeat) starts", KeeperHeartbeat.shouldStartOnOpen(true, false));
    }

    // ------------------------------------------------------------------ WatchdogPolicy

    static void testWatchdogPolicy() {
        eq("policy: Z0D_MAX_AUTO is 5", 5, WatchdogPolicy.Z0D_MAX_AUTO);
        eq("policy: Z0D_WINDOW_MS is 10 min", 10L * 60 * 1000, WatchdogPolicy.Z0D_WINDOW_MS);
        WatchdogPolicy p = new WatchdogPolicy();
        eq("policy: fresh policy -> INITIAL", WatchdogPolicy.StartKind.INITIAL, p.nextStartKind());
        eq("policy: fresh policy restarts 0", 0, p.restartsZ0d());
        long t = 1000;
        p.onStarted(WatchdogPolicy.StartKind.INITIAL, t);
        eq("policy: initial start is not counted", 0, p.restartsZ0d());
        check("policy: after the initial start the budget is free", p.autoAllowed(t + 1000));
        for (int i = 0; i < 5; i++) {
            eq("policy: next kind after the initial start is AUTO (#" + (i + 1) + ")", WatchdogPolicy.StartKind.AUTO, p.nextStartKind());
            check("policy: automatic start #" + (i + 1) + " in the window is allowed", p.autoAllowed(t + 1000 + i * 1000L));
            p.onStarted(WatchdogPolicy.StartKind.AUTO, t + 1000 + i * 1000L);
        }
        eq("policy: 5 automatic restarts counted", 5, p.restartsZ0d());
        check("policy: the 6th automatic restart in the window is blocked", !p.autoAllowed(t + 7000));
        long oldest = t + 1000;
        eq("policy: autoRetryAtMs is the oldest stamp + window", oldest + WatchdogPolicy.Z0D_WINDOW_MS, p.autoRetryAtMs(t + 7000));
        check("policy: still blocked exactly Z0D_WINDOW_MS after the oldest stamp", !p.autoAllowed(oldest + WatchdogPolicy.Z0D_WINDOW_MS));
        check("policy: allowed again after Z0D_WINDOW_MS from the oldest stamp", p.autoAllowed(oldest + WatchdogPolicy.Z0D_WINDOW_MS + 1));
        // no clear shortcut: the 6th automatic start is recorded and the counter never decreases
        long t6 = oldest + WatchdogPolicy.Z0D_WINDOW_MS + 1;
        p.onStarted(WatchdogPolicy.StartKind.AUTO, t6);
        eq("policy: onStarted(AUTO) x6 -> restartsZ0d()==6", 6, p.restartsZ0d());
        check("policy: budget is exhausted again right after the 6th automatic start", !p.autoAllowed(t6 + 1));
        check("policy: pruning the old stamps never lowers restartsZ0d", p.autoAllowed(t6 + 3 * WatchdogPolicy.Z0D_WINDOW_MS) && p.restartsZ0d() == 6);
        eq("policy: autoRetryAtMs is 'now' when the window is empty", t6 + 3 * WatchdogPolicy.Z0D_WINDOW_MS,
                p.autoRetryAtMs(t6 + 3 * WatchdogPolicy.Z0D_WINDOW_MS));

        // MANUAL: no stamp, no count, pending cleared after the start.
        WatchdogPolicy m = new WatchdogPolicy();
        m.onAdopted();
        eq("policy: adopted z0d -> next kind AUTO", WatchdogPolicy.StartKind.AUTO, m.nextStartKind());
        m.onManualRestart();
        eq("policy: onManualRestart -> next kind MANUAL", WatchdogPolicy.StartKind.MANUAL, m.nextStartKind());
        m.onStarted(WatchdogPolicy.StartKind.MANUAL, 1000);
        eq("policy: MANUAL start is not counted", 0, m.restartsZ0d());
        eq("policy: MANUAL pending is cleared after the start", WatchdogPolicy.StartKind.AUTO, m.nextStartKind());
        for (int i = 0; i < 5; i++) check("policy: MANUAL consumes no budget (#" + (i + 1) + ")", m.autoAllowed(2000 + i));
        m.onCtlStop();
        m.onManualRestart();
        m.onCtlStop();
        eq("policy: onCtlStop clears a pending manual restart", WatchdogPolicy.StartKind.AUTO, m.nextStartKind());

        // Low-storage hold -> RESUME: no budget, no count.
        WatchdogPolicy l = new WatchdogPolicy();
        l.onAdopted();
        l.onLowStorageCleared();
        eq("policy: low-storage cleared without a hold is not a RESUME", WatchdogPolicy.StartKind.AUTO, l.nextStartKind());
        l.onLowStorageHold();
        l.onLowStorageCleared();
        eq("policy: after the low-storage hold clears the next start is RESUME", WatchdogPolicy.StartKind.RESUME, l.nextStartKind());
        l.onStarted(WatchdogPolicy.StartKind.RESUME, 1000);
        eq("policy: RESUME start is not counted", 0, l.restartsZ0d());
        eq("policy: RESUME pending is cleared after the start", WatchdogPolicy.StartKind.AUTO, l.nextStartKind());
        check("policy: RESUME consumes no budget", l.autoAllowed(1100));

        // rate-limited log-once bookkeeping.
        WatchdogPolicy r = new WatchdogPolicy();
        check("policy: markRateLimited true the first time", r.markRateLimited(1000));
        check("policy: markRateLimited false while still limited", !r.markRateLimited(2000));
        check("policy: clearRateLimited true once", r.clearRateLimited());
        check("policy: clearRateLimited false when not limited", !r.clearRateLimited());
        check("policy: markRateLimited true again after the clear", r.markRateLimited(3000));
        r.onStarted(WatchdogPolicy.StartKind.AUTO, 4000);
        check("policy: an automatic started clears the rate-limited flag", !r.clearRateLimited());

        // single SIGTERM per (pid, starttime).
        WatchdogPolicy s = new WatchdogPolicy();
        check("policy: requestStop true the first time", s.requestStop(500, 12345, 1000, "stall"));
        check("policy: requestStop false for the same process", !s.requestStop(500, 12345, 2000, "stall"));
        check("policy: requestStop still false 10 min later", !s.requestStop(500, 12345, 1000 + 10 * 60 * 1000L, "stall"));
        check("policy: isStopping true for the same (pid, ticks)", s.isStopping(500, 12345));
        check("policy: isStopping false for a different starttime (pid reuse)", !s.isStopping(500, 99999));
        check("policy: isStopping false for pid 0", !s.isStopping(0, 12345));
        check("policy: stopSentAtMs records the signal time", s.stopSentAtMs() == 1000);
        eq("policy: stopReason records the reason", "stall", s.stopReason());
        check("policy: takeWaitLog false before STOP_WAIT_LOG_MS", !s.takeWaitLog(500, 12345, 1000 + 1000));
        check("policy: takeWaitLog true after STOP_WAIT_LOG_MS", s.takeWaitLog(500, 12345, 1000 + WatchdogPolicy.STOP_WAIT_LOG_MS));
        check("policy: takeWaitLog false again right after", !s.takeWaitLog(500, 12345, 1000 + WatchdogPolicy.STOP_WAIT_LOG_MS + 1000));
        check("policy: takeWaitLog true after another STOP_WAIT_LOG_MS", s.takeWaitLog(500, 12345, 1000 + 2 * WatchdogPolicy.STOP_WAIT_LOG_MS));
        check("policy: takeWaitLog false for another pid", !s.takeWaitLog(501, 12345, 1000 + 10 * WatchdogPolicy.STOP_WAIT_LOG_MS));
        s.observeZ0d(500, 12345);
        check("policy: observeZ0d with the same (pid, ticks) keeps the stop record", s.isStopping(500, 12345));
        s.observeZ0d(0, -1);
        check("policy: observeZ0d(0,-1) resets the stop record", !s.isStopping(500, 12345));
        s.requestStop(600, 111, 5000, "x");
        s.observeZ0d(600, 111);
        check("policy: observeZ0d keeps a matching stop record", s.isStopping(600, 111));
        s.observeZ0d(700, -1);
        check("policy: observeZ0d(other) resets the stop record", !s.isStopping(600, 111) && !s.isStopping(700, -1));
        s.requestStop(800, 222, 6000, "y");
        s.observeZ0d(800, 333);
        check("policy: observeZ0d with different ticks (pid reuse) resets the stop record", !s.isStopping(800, 222) && !s.isStopping(800, 333));
        WatchdogPolicy z = new WatchdogPolicy();
        check("policy: requestStop(0, ...) is refused", !z.requestStop(0, 0, 1000, "x"));
        check("policy: requestStop with unknown starttime (-1) is accepted once", z.requestStop(900, -1, 1000, "x") && !z.requestStop(900, -1, 2000, "x"));
        check("policy: a stopped process with unknown starttime matches isStopping", z.isStopping(900, 123));
    }

    // ------------------------------------------------------------------ MinerGuard

    static MinerGuard.In in(boolean want, boolean configured, boolean binary, boolean sample, boolean chargingOnly, boolean powered, int pid, long now) {
        MinerGuard.In i = new MinerGuard.In();
        i.want = want;
        i.configured = configured;
        i.binaryExists = binary;
        i.haveSample = sample;
        i.chargingOnly = chargingOnly;
        i.powered = powered;
        i.pid = pid;
        i.thermal = 0;
        i.batTemp = 30f;
        i.tempLimit = 40;
        i.nowMs = now;
        return i;
    }

    static void testMinerGuard() {
        eq("miner: CRASH_MAX is 5", 5, MinerGuard.CRASH_MAX);
        eq("miner: RESUME_COOLDOWN_MS is 10 s", 10_000L, MinerGuard.RESUME_COOLDOWN_MS);
        eq("miner: CRASH_WINDOW_MS is 10 min", 10L * 60 * 1000, MinerGuard.CRASH_WINDOW_MS);
        eq("miner: HEALTHY_RESET_MS is 10 min", 10L * 60 * 1000, MinerGuard.HEALTHY_RESET_MS);

        // no telemetry yet: wait only, never STOP an adopted pid, never START.
        MinerGuard g = new MinerGuard();
        MinerGuard.In a = in(true, true, true, false, true, false, 0, 1000);
        MinerGuard.Out o = g.decide(a);
        eq("miner: want + chargingOnly, no sample, pid 0 -> NONE", MinerGuard.Out.NONE, o.action);
        eq("miner: no sample -> reason no_telemetry", "no_telemetry", o.reason);
        check("miner: no sample -> not paused", !o.paused && !g.paused());
        eq("miner: no-sample requested log", "miner requested: waiting for the first battery/thermal sample before starting", o.logLine);
        o = g.decide(a);
        check("miner: no-sample log appears once", o.logLine.isEmpty());

        MinerGuard g2 = new MinerGuard();
        MinerGuard.In a2 = in(true, true, true, false, true, false, 4321, 1000);
        o = g2.decide(a2);
        eq("miner: no sample with an adopted pid -> NONE (never STOP)", MinerGuard.Out.NONE, o.action);
        check("miner: adopted pid left running log mentions the pid", o.logLine.contains("left running") && o.logLine.contains("4321"));
        o = g2.decide(a2);
        check("miner: adopted pid no-sample log appears once", o.logLine.isEmpty());

        // sample present, charging-only and not powered: paused, no start, one log.
        MinerGuard g3 = new MinerGuard();
        MinerGuard.In b = in(true, true, true, true, true, false, 0, 1000);
        o = g3.decide(b);
        eq("miner: not charging, pid 0 -> NONE", MinerGuard.Out.NONE, o.action);
        check("miner: not charging -> paused true", o.paused && g3.paused());
        eq("miner: not charging -> reason", "not_charging", o.reason);
        eq("miner: not charging detail", "not charging (charging-only mining)", o.detail);
        eq("miner: not charging (not running) log", "miner paused: not charging (charging-only mining) (not running; it starts when the condition clears)", o.logLine);
        o = g3.decide(b);
        check("miner: guard pause log appears once", o.logLine.isEmpty());
        eq("miner: paused_since recorded", 1000L, g3.pausedSinceMs());
        // WP2 C2 review (G11): the 10 s guard-resume cooldown is armed when the guard CLEARS
        // (first clear after a pause), not at pause entry. A long pause gets no free resume.
        MinerGuard.In bLong = in(true, true, true, true, true, false, 0, 30000);
        o = g3.decide(bLong);
        eq("miner: still not charging after 30 s -> still NONE paused (no cooldown running at pause entry)", MinerGuard.Out.NONE, o.action);
        check("miner: still paused after 30 s", o.paused && g3.paused());
        // the condition clears at t=60000: the cooldown is armed for 10 s from that clear.
        MinerGuard.In b2 = in(true, true, true, true, true, true, 0, 60000);
        o = g3.decide(b2);
        eq("miner: guard clears at t -> still NONE (resume cooldown armed at the clear)", MinerGuard.Out.NONE, o.action);
        eq("miner: resume cooldown reason", "resume_cooldown", o.reason);
        eq("miner: resume cooldown detail waits the full 10 s from the clear", "waiting 10 s before resuming after: not charging (charging-only mining)", o.detail);
        check("miner: resume cooldown is not paused", !o.paused);
        check("miner: resume cooldown logs once", !o.logLine.isEmpty());
        o = g3.decide(b2);
        check("miner: resume cooldown log appears once", o.logLine.isEmpty());
        // 5 s after the clear -> still waiting 5 s.
        MinerGuard.In b3 = in(true, true, true, true, true, true, 0, 65000);
        o = g3.decide(b3);
        eq("miner: 5 s after the clear -> still NONE resume_cooldown", MinerGuard.Out.NONE, o.action);
        eq("miner: resume cooldown detail after 5 s", "waiting 5 s before resuming after: not charging (charging-only mining)", o.detail);
        // 10 s after the clear -> START, not counted.
        MinerGuard.In b4 = in(true, true, true, true, true, true, 0, 70000);
        o = g3.decide(b4);
        eq("miner: 10 s after the clear -> START", MinerGuard.Out.START, o.action);
        eq("miner: guard resume is not a crash restart", 0, g3.restarts());
        check("miner: guard resume is not paused", !o.paused && !g3.paused());

        // adopted pid + guard: STOP once, log once.
        MinerGuard g4 = new MinerGuard();
        MinerGuard.In c = in(true, true, true, true, true, false, 4321, 1000);
        o = g4.decide(c);
        eq("miner: adopted pid + not charging -> STOP", MinerGuard.Out.STOP, o.action);
        check("miner: adopted pid + guard -> paused", o.paused);
        eq("miner: adopted pid + guard reason", "not_charging", o.reason);
        eq("miner: adopted pid pause log", "miner paused: not charging (charging-only mining)", o.logLine);
        o = g4.decide(c);
        eq("miner: adopted pid STOP only once (second decide NONE)", MinerGuard.Out.NONE, o.action);
        check("miner: adopted pid pause log appears once", o.logLine.isEmpty());
        // thermal guard reason/detail and battery guard reason/detail.
        MinerGuard g4b = new MinerGuard();
        MinerGuard.In th = in(true, true, true, true, true, true, 0, 1000);
        th.thermal = 3;
        o = g4b.decide(th);
        eq("miner: thermal >= 3 -> paused thermal", "thermal", o.reason);
        eq("miner: thermal detail", "thermal status 3", o.detail);
        MinerGuard g4c = new MinerGuard();
        MinerGuard.In bt = in(true, true, true, true, true, true, 0, 1000);
        bt.batTemp = 41.5f;
        bt.tempLimit = 40;
        o = g4c.decide(bt);
        eq("miner: battery temp >= limit -> paused battery_temp", "battery_temp", o.reason);
        eq("miner: battery temp detail", "battery 41.5 C >= limit 40 C", o.detail);

        // not configured: paused, stop a running miner once, log once (also when pid == 0).
        MinerGuard g2b = new MinerGuard();
        MinerGuard.In nc = in(true, false, true, true, true, true, 0, 1000);
        o = g2b.decide(nc);
        eq("miner: want without address -> paused not_configured", "not_configured", o.reason);
        check("miner: not_configured paused true", o.paused && g2b.paused());
        check("miner: not_configured logs when pid 0", !o.logLine.isEmpty());
        o = g2b.decide(nc);
        check("miner: not_configured log appears once", o.logLine.isEmpty());
        MinerGuard.In nc2 = in(true, false, true, true, true, true, 777, 2000);
        o = g2b.decide(nc2);
        eq("miner: not_configured stops a running miner", MinerGuard.Out.STOP, o.action);
        o = g2b.decide(nc2);
        eq("miner: not_configured STOP only once per pid", MinerGuard.Out.NONE, o.action);

        // 6 guard pause/resume cycles: every guard clear waits the 10 s cooldown, then START, never
        // rate-limited (WP2 C2 review G11: the cooldown runs after the condition clears).
        MinerGuard g5 = new MinerGuard();
        long t = 1000;
        boolean cyclesOk = true;
        boolean everLimited = false;
        for (int i = 0; i < 6; i++) {
            MinerGuard.Out po = g5.decide(in(true, true, true, true, true, false, 0, t));
            if (po.action != MinerGuard.Out.NONE || !po.paused || !"not_charging".equals(po.reason)) cyclesOk = false;
            t += MinerGuard.RESUME_COOLDOWN_MS; // the condition clears at t: cooldown armed until t+10 s
            MinerGuard.Out ro = g5.decide(in(true, true, true, true, true, true, 0, t));
            if (ro.action != MinerGuard.Out.NONE || !"resume_cooldown".equals(ro.reason)) cyclesOk = false;
            t += MinerGuard.RESUME_COOLDOWN_MS; // 10 s after the clear -> START
            ro = g5.decide(in(true, true, true, true, true, true, 0, t));
            if (ro.action != MinerGuard.Out.START) cyclesOk = false;
            if (g5.rateLimited() || "rate_limited".equals(ro.reason)) everLimited = true;
            t += 5000;
        }
        check("miner: 6 guard pause/resume cycles -> every clear waits the 10 s cooldown then START, never rate_limited", cyclesOk && !everLimited && g5.restarts() == 0);

        // crash budget: 5 automatic crash restarts allowed, the 6th is rate-limited (one log).
        MinerGuard g6 = new MinerGuard();
        long ct = 1000;
        o = g6.decide(in(true, true, true, true, true, true, 0, ct));
        eq("miner: first start (no crash history) -> START", MinerGuard.Out.START, o.action);
        eq("miner: first start is not counted as a crash restart", 0, g6.restarts());
        int allowed = 0;
        String limitLog = "";
        boolean sixthLimited = false;
        for (int i = 0; i < 6; i++) {
            ct += 2000;
            o = g6.decide(in(true, true, true, true, true, true, 500 + i, ct));
            if (o.action != MinerGuard.Out.NONE || o.paused) cyclesOk = false;
            ct += 2000;
            o = g6.decide(in(true, true, true, true, true, true, 0, ct));
            if (o.action == MinerGuard.Out.START) {
                allowed++;
            } else if (i == 5 && o.action == MinerGuard.Out.NONE && "rate_limited".equals(o.reason)) {
                sixthLimited = true;
                limitLog = o.logLine;
            } else {
                sixthLimited = false;
            }
        }
        eq("miner: 5 crash restarts are allowed", 5, allowed);
        eq("miner: crash restarts counted", 5, g6.restarts());
        check("miner: the 6th crash -> NONE rate_limited with a log line", sixthLimited && !limitLog.isEmpty() && g6.rateLimited() && g6.paused());
        check("miner: rate_limited detail names the retry and the manual Start", g6.detail().contains("next automatic start in") && g6.detail().contains("press Start to retry now"));
        o = g6.decide(in(true, true, true, true, true, true, 0, ct + 2000));
        check("miner: rate limit persists and logs once", o.action == MinerGuard.Out.NONE && "rate_limited".equals(o.reason) && o.logLine.isEmpty());
        // manual Start clears the crash budget and starts immediately.
        g6.onManualStart(ct + 2000);
        o = g6.decide(in(true, true, true, true, true, true, 0, ct + 2000));
        eq("miner: onManualStart -> START immediately despite the rate limit", MinerGuard.Out.START, o.action);
        check("miner: manual start clears the rate-limited flag", !g6.rateLimited() && g6.restarts() == 5);

        // a healthy run >= 10 min clears the crash stamps.
        MinerGuard g7 = new MinerGuard();
        long ht = 1000;
        g7.decide(in(true, true, true, true, true, true, 0, ht));
        for (int i = 0; i < 5; i++) {
            ht += 2000;
            g7.decide(in(true, true, true, true, true, true, 900 + i, ht));
            ht += 2000;
            o = g7.decide(in(true, true, true, true, true, true, 0, ht));
            if (o.action != MinerGuard.Out.START) cyclesOk = false;
        }
        eq("miner: 5 crash restarts recorded before the healthy run", 5, g7.restarts());
        ht += 2000;
        o = g7.decide(in(true, true, true, true, true, true, 950, ht));
        eq("miner: the restarted miner is running", MinerGuard.Out.NONE, o.action);
        o = g7.decide(in(true, true, true, true, true, true, 950, ht + MinerGuard.HEALTHY_RESET_MS));
        eq("miner: healthy run still running", MinerGuard.Out.NONE, o.action);
        ht += MinerGuard.HEALTHY_RESET_MS + 2000;
        o = g7.decide(in(true, true, true, true, true, true, 0, ht));
        eq("miner: after a healthy 10 min run the crash stamps are cleared -> START", MinerGuard.Out.START, o.action);
        eq("miner: the healthy-reset restart is counted as a crash restart", 6, g7.restarts());
        check("miner: the previous loop steps stayed clean", cyclesOk);

        // missing binary: binary_missing, one log.
        MinerGuard g8 = new MinerGuard();
        MinerGuard.In nb = in(true, true, false, true, true, true, 0, 1000);
        o = g8.decide(nb);
        eq("miner: no binary -> NONE", MinerGuard.Out.NONE, o.action);
        eq("miner: no binary -> reason binary_missing", "binary_missing", o.reason);
        check("miner: missing binary log", o.logLine.contains("bin/z0-miner is missing"));
        o = g8.decide(nb);
        check("miner: missing binary logs once", o.logLine.isEmpty());

        // want removed: STOP once, paused false without telemetry.
        MinerGuard g9 = new MinerGuard();
        g9.decide(in(true, true, true, true, true, false, 0, 1000));
        check("miner: guard paused before want is removed", g9.paused());
        MinerGuard.In nw = in(false, true, true, false, true, false, 500, 2000);
        o = g9.decide(nw);
        eq("miner: want removed -> STOP once", MinerGuard.Out.STOP, o.action);
        check("miner: want removed resets paused without telemetry", !o.paused && !g9.paused());
        eq("miner: want removed log", "miner stopped (miner.want removed)", o.logLine);
        o = g9.decide(nw);
        eq("miner: want removed STOP once per pid", MinerGuard.Out.NONE, o.action);
        check("miner: want removed logs once", o.logLine.isEmpty());
        o = g9.decide(in(false, true, true, false, true, false, 0, 3000));
        eq("miner: want removed and no process -> NONE", MinerGuard.Out.NONE, o.action);
        // a running miner whose stop was expected (manual stop) is not counted as a crash.
        MinerGuard g10 = new MinerGuard();
        g10.decide(in(true, true, true, true, true, true, 0, 1000));
        g10.decide(in(true, true, true, true, true, true, 600, 2000));
        g10.onManualStop();
        o = g10.decide(in(true, true, true, true, true, true, 0, 3000));
        eq("miner: an expected stop (manual stop) does not consume the crash budget", MinerGuard.Out.START, o.action);
        eq("miner: expected stop is not a crash restart", 0, g10.restarts());
        // failed spawn attempts are counted against the crash budget.
        MinerGuard g11 = new MinerGuard();
        long ft = 1000;
        g11.decide(in(true, true, true, true, true, true, 0, ft));
        boolean limitedAfterFailures = false;
        for (int i = 0; i < 8; i++) {
            g11.onStartFailed(ft);
            ft += 2000;
            o = g11.decide(in(true, true, true, true, true, true, 0, ft));
            if ("rate_limited".equals(o.reason)) {
                limitedAfterFailures = true;
                break;
            }
        }
        check("miner: repeated failed spawns reach the rate limit", limitedAfterFailures && g11.rateLimited());

        // ---- WP2 C2 review (G3): expected-stop accounting ----

        // A stopped pid that is still alive is "stopping": never a healthy running miner, never
        // cleared, and its exit is not counted as a crash restart or a crash stamp.
        MinerGuard g12 = new MinerGuard();
        long et = 1000;
        o = g12.decide(in(true, true, true, true, true, true, 0, et));
        eq("miner: first start -> START", MinerGuard.Out.START, o.action);
        et += 2000;
        o = g12.decide(in(true, true, true, true, true, true, 500, et));
        eq("miner: running -> NONE", MinerGuard.Out.NONE, o.action);
        et += 2000;
        o = g12.decide(in(true, true, true, true, true, false, 500, et)); // guard active, pid 500
        eq("miner: guard active with a running pid -> STOP once", MinerGuard.Out.STOP, o.action);
        et += 2000;
        o = g12.decide(in(true, true, true, true, true, false, 500, et));
        eq("miner: guard still active -> STOP only once per pid", MinerGuard.Out.NONE, o.action);
        et += 2000;
        // guards clear while pid 500 (told to stop) is still alive
        o = g12.decide(in(true, true, true, true, true, true, 500, et));
        eq("miner: guards clear but the stopped pid is still alive -> NONE (stopping)", MinerGuard.Out.NONE, o.action);
        eq("miner: the still-alive stopped pid is reported as stopping", "stopping", o.reason);
        check("miner: stopping is not a healthy resume and not a crash", !o.paused && o.logLine.isEmpty() && !g12.rateLimited());
        // the cooldown was armed at the first clear (et); pid 500 exits 5 s later -> still cooling down
        et += 5000;
        o = g12.decide(in(true, true, true, true, true, true, 0, et));
        eq("miner: stopped pid gone inside the cooldown -> NONE resume_cooldown", MinerGuard.Out.NONE, o.action);
        eq("miner: cooldown runs 10 s from the clear", "resume_cooldown", o.reason);
        et += 5000;
        o = g12.decide(in(true, true, true, true, true, true, 0, et));
        eq("miner: cooldown over -> START", MinerGuard.Out.START, o.action);
        eq("miner: the expected stop of pid 500 is not a crash restart", 0, g12.restarts());

        // ctl miner-restart: old pid still alive right after onManualStop/onManualStart + the
        // expected-stop note -> no second miner starts and the exit is not a crash.
        MinerGuard g13 = new MinerGuard();
        long mt = 1000;
        g13.decide(in(true, true, true, true, true, true, 0, mt));
        mt += 2000;
        g13.decide(in(true, true, true, true, true, true, 600, mt));
        mt += 2000;
        g13.onManualStop();
        g13.onManualStart(mt);
        g13.noteExpectedStop(600);
        o = g13.decide(in(true, true, true, true, true, true, 600, mt + 500));
        eq("miner: manual restart with the old pid still alive -> NONE stopping (no second miner)", MinerGuard.Out.NONE, o.action);
        eq("miner: manual restart old pid reports stopping", "stopping", o.reason);
        mt += 4000;
        o = g13.decide(in(true, true, true, true, true, true, 0, mt));
        eq("miner: old pid gone after the manual restart -> START immediately", MinerGuard.Out.START, o.action);
        eq("miner: manual restart is not counted as a crash restart", 0, g13.restarts());

        // an expected stop recorded for a DIFFERENT pid (e.g. a killed duplicate) never hides a crash.
        MinerGuard g14 = new MinerGuard();
        long xt = 1000;
        g14.decide(in(true, true, true, true, true, true, 0, xt));
        xt += 2000;
        g14.decide(in(true, true, true, true, true, true, 710, xt));
        g14.noteExpectedStop(711);
        xt += 2000;
        o = g14.decide(in(true, true, true, true, true, true, 0, xt));
        eq("miner: an expected stop for another pid does not hide a crash -> START", MinerGuard.Out.START, o.action);
        eq("miner: the crash of pid 710 is counted", 1, g14.restarts());

        // A crash exit followed by failed spawns consumes ONE stamp per attempt: 5 automatic
        // restart attempts are allowed after the crash, the 6th is rate-limited.
        MinerGuard g15 = new MinerGuard();
        long ft2 = 1000;
        o = g15.decide(in(true, true, true, true, true, true, 0, ft2));
        eq("miner: initial start -> START", MinerGuard.Out.START, o.action);
        ft2 += 2000;
        g15.decide(in(true, true, true, true, true, true, 810, ft2));
        ft2 += 2000;
        o = g15.decide(in(true, true, true, true, true, true, 0, ft2)); // the miner crashed
        eq("miner: after a crash -> START (automatic restart attempt 1)", MinerGuard.Out.START, o.action);
        eq("miner: crash restart counted once", 1, g15.restarts());
        g15.onStartFailed(ft2); // the spawn fails: it must not stamp a second time for the same attempt
        int attempts = 1;
        boolean limited = false;
        for (int i = 0; i < 10; i++) {
            ft2 += 2000;
            o = g15.decide(in(true, true, true, true, true, true, 0, ft2));
            if (o.action == MinerGuard.Out.START) {
                attempts++;
                g15.onStartFailed(ft2);
            } else if ("rate_limited".equals(o.reason)) {
                limited = true;
                break;
            }
        }
        check("miner: crash then failed spawns -> 5 automatic attempts allowed, the 6th rate-limited (one stamp per attempt)", limited && attempts == 5 && g15.restarts() == 5 && g15.rateLimited());

        // ---- WP2 C2 fix round 2: the expected-stop record survives a manual Start (item 5) ----
        // Guard STOP on the running pid -> onManualStart -> the old pid exits: no crash restart
        // and no crash stamp; 6 such cycles never reach rate_limited.
        MinerGuard g16 = new MinerGuard();
        long ht2 = 1000;
        o = g16.decide(in(true, true, true, true, true, true, 0, ht2));
        eq("miner: fix2 first start -> START", MinerGuard.Out.START, o.action);
        boolean cycles16 = true;
        for (int i = 0; i < 6; i++) {
            ht2 += 2000;
            g16.decide(in(true, true, true, true, true, true, 500 + i, ht2)); // running
            ht2 += 2000;
            o = g16.decide(in(true, true, true, true, true, false, 500 + i, ht2)); // guard active -> STOP
            if (o.action != MinerGuard.Out.STOP) cycles16 = false;
            g16.onManualStart(ht2 + 500); // owner taps Start while the stopped pid exits
            ht2 += 1000;
            o = g16.decide(in(true, true, true, true, true, true, 0, ht2)); // pid gone, guards clear
            if (o.action != MinerGuard.Out.START || "rate_limited".equals(o.reason)) cycles16 = false;
        }
        check("miner: guard STOP -> manual Start -> pid exits -> START, no crash restart (6 cycles, never rate_limited)", cycles16 && g16.restarts() == 0 && !g16.rateLimited() && !g16.paused());

        // Guard STOP on pid 500 -> onManualStart -> pid 500 still alive: "stopping" (no second
        // miner); then it exits: START with no crash restart.
        MinerGuard g17 = new MinerGuard();
        long et2 = 1000;
        g17.decide(in(true, true, true, true, true, true, 0, et2));
        et2 += 2000;
        g17.decide(in(true, true, true, true, true, true, 500, et2));
        et2 += 2000;
        o = g17.decide(in(true, true, true, true, true, false, 500, et2));
        eq("miner: fix2 guard active with a running pid -> STOP", MinerGuard.Out.STOP, o.action);
        g17.onManualStart(et2 + 500);
        et2 += 1000;
        o = g17.decide(in(true, true, true, true, true, true, 500, et2));
        eq("miner: manual Start while the stopped pid is still alive -> NONE", MinerGuard.Out.NONE, o.action);
        eq("miner: manual Start keeps the stopped pid reported as stopping", "stopping", o.reason);
        et2 += 2000;
        o = g17.decide(in(true, true, true, true, true, true, 0, et2));
        eq("miner: the stopped pid exits after the manual Start -> START", MinerGuard.Out.START, o.action);
        eq("miner: the stopped pid's exit after a manual Start is not a crash restart", 0, g17.restarts());

        // noteExpectedStop(500) -> onManualStart -> decide(pid 0): START, no crash stamp.
        MinerGuard g18 = new MinerGuard();
        g18.decide(in(true, true, true, true, true, true, 0, 1000));
        g18.noteExpectedStop(500);
        g18.onManualStart(2000);
        o = g18.decide(in(true, true, true, true, true, true, 0, 3000));
        eq("miner: noteExpectedStop -> onManualStart -> pid gone -> START", MinerGuard.Out.START, o.action);
        eq("miner: noteExpectedStop -> onManualStart -> pid gone is not a crash restart", 0, g18.restarts());

        // ---- WP2 C2 fix round 2: multi-pid expected-stop set (item 6) ----
        eq("miner: MAX_EXPECTED_STOP_PIDS bounds the expected-stop pid set", 16, MinerGuard.MAX_EXPECTED_STOP_PIDS);
        // Two pids told to stop (restore quiesce / ctl miner-restart / killAll): the tracked
        // (lowest) pid exits first; its exit is not a crash.
        MinerGuard g19 = new MinerGuard();
        long mt2 = 1000;
        g19.decide(in(true, true, true, true, true, true, 0, mt2));
        mt2 += 2000;
        g19.decide(in(true, true, true, true, true, true, 100, mt2));
        g19.noteExpectedStop(100);
        g19.noteExpectedStop(500);
        mt2 += 2000;
        o = g19.decide(in(true, true, true, true, true, true, 0, mt2));
        eq("miner: two expected-stop pids, tracked pid gone -> START with no crash", MinerGuard.Out.START, o.action);
        eq("miner: two expected-stop pids, tracked pid exit is not a crash restart", 0, g19.restarts());

        // The tracked pid of a two-pid expected stop is still alive: reported as stopping (not
        // a healthy running miner); a different pid running healthy clears the stale records.
        MinerGuard g20 = new MinerGuard();
        long mt3 = 1000;
        g20.decide(in(true, true, true, true, true, true, 0, mt3));
        mt3 += 2000;
        g20.decide(in(true, true, true, true, true, true, 100, mt3));
        g20.noteExpectedStop(100);
        g20.noteExpectedStop(500);
        mt3 += 2000;
        o = g20.decide(in(true, true, true, true, true, true, 100, mt3));
        eq("miner: two expected-stop pids, tracked pid still alive -> NONE", MinerGuard.Out.NONE, o.action);
        eq("miner: tracked pid of a two-pid expected stop reports stopping", "stopping", o.reason);
        mt3 += 2000;
        o = g20.decide(in(true, true, true, true, true, true, 900, mt3));
        eq("miner: a different pid running healthy after the expected stops -> NONE", MinerGuard.Out.NONE, o.action);
        eq("miner: a different pid running healthy is not stopping and clears the record", "", o.reason);
        mt3 += 2000;
        o = g20.decide(in(true, true, true, true, true, true, 0, mt3));
        eq("miner: after a healthy different pid the old records are cleared -> START", MinerGuard.Out.START, o.action);
        eq("miner: the different pid's unexpected exit is counted as a crash restart", 1, g20.restarts());
    }

    public static void main(String[] args) {
        testKeeperHeartbeat();
        testWatchdogPolicy();
        testMinerGuard();
        System.out.println();
        System.out.println("C2Helpers tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
