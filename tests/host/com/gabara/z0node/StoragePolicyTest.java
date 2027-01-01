package com.gabara.z0node;

import java.util.ArrayList;
import java.util.List;

/**
 * Host tests for StoragePolicy (pure Java, no Android needed): versioned history parsing,
 * the allocated-growth forecast and every state that must withhold a number. Run with
 * tests/host/run_java_tests.sh.
 */
public class StoragePolicyTest {
    static int pass = 0, fail = 0;
    static final long MIB = 1L << 20;
    static final long MIN = 60_000L;
    static final String MOUNT = "7:123:456";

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

    static void near(String name, double want, double got, double tol) {
        boolean ok = Math.abs(want - got) <= tol;
        if (ok) {
            pass++;
            System.out.println("ok   - " + name);
        } else {
            fail++;
            System.out.println("FAIL - " + name + " (want " + want + " +-" + tol + ", got " + got + ")");
        }
    }

    static StoragePolicy.Sample s(long min, long allocated, long available) {
        return new StoragePolicy.Sample(StoragePolicy.VERSION, MOUNT, 1000 * MIN + min * MIN, 1_800_000_000_000L + min * MIN, allocated / 2, allocated, available, true);
    }

    /** Steady growth of `step` bytes per 10 minutes over `n` samples ending at `endMin`. */
    static StoragePolicy.Sample[] steady(int n, long step, long endMin, long available) {
        StoragePolicy.Sample[] rows = new StoragePolicy.Sample[n];
        for (int i = 0; i < n; i++) rows[i] = s(endMin - 10L * (n - 1 - i), 10L * 1024 * MIB + step * i, available);
        return rows;
    }

    static void testHistoryFormat() {
        StoragePolicy.Sample a = new StoragePolicy.Sample(2, MOUNT, 123456, 1_800_000_000_000L, 500 * MIB, 480 * MIB, 4096 * MIB, true);
        String line = StoragePolicy.format(a);
        StoragePolicy.Sample b = StoragePolicy.parse(line);
        check("history: a line round-trips", b != null);
        eq("history: version kept", 2, b.version);
        eq("history: mount kept", MOUNT, b.mount);
        eq("history: elapsed kept", 123456L, b.elapsed);
        eq("history: wall kept", 1_800_000_000_000L, b.wall);
        eq("history: logical kept", 500 * MIB, b.logical);
        eq("history: allocated kept", 480 * MIB, b.allocated);
        eq("history: available kept", 4096 * MIB, b.available);
        check("history: stable kept", b.stable);
        StoragePolicy.Sample u = StoragePolicy.parse(StoragePolicy.format(new StoragePolicy.Sample(2, MOUNT, 10, 2000, 1, 2, 3, false)));
        check("history: unstable flag kept", u != null && !u.stable);
        eq("history: old logical-only line 't size' is not a v2 sample", null, StoragePolicy.parse("1798460746000 42791000000"));
        eq("history: another schema version is not parsed", null, StoragePolicy.parse("3 1 2 m 3 4 5 1"));
        eq("history: negative bytes refused", null, StoragePolicy.parse("2 1 2 m -3 4 5 1"));
        eq("history: stable must be 0 or 1", null, StoragePolicy.parse("2 1 2 m 3 4 5 2"));
        eq("history: zero wall time refused", null, StoragePolicy.parse("2 1 0 m 3 4 5 1"));
        eq("history: short line refused", null, StoragePolicy.parse("2 1 2 m 3 4 5"));
        eq("history: comment refused", null, StoragePolicy.parse("# z0 storage v2"));
        String text = StoragePolicy.HEADER + "\n" + line + "\n1798460746000 42791000000\ngarbage\n" + StoragePolicy.format(u) + "\n";
        StoragePolicy.Sample[] rows = StoragePolicy.parseHistory(text);
        eq("history: only valid v2 lines are read", 2, rows.length);
        check("history: order kept", rows[0].elapsed == 123456 && rows[1].elapsed == 10);
    }

    static void testEstimate() {
        long gib = StoragePolicy.GIB;
        long avail = 47 * gib;
        StoragePolicy.Sample[] none = new StoragePolicy.Sample[0];
        eq("estimate: no samples -> insufficient", "insufficient", StoragePolicy.estimate(none, 0).state);

        // 6 samples 10 min apart, +100 MiB per 10 min: 14,400 MiB/day (15,099,494,400 B/day).
        StoragePolicy.Sample[] rows = steady(6, 100 * MIB, 1060, avail);
        long now = 1000 * MIN + 1060 * MIN;
        StoragePolicy.Forecast f = StoragePolicy.estimate(rows, now);
        eq("estimate: steady growth state", "estimate", f.state);
        near("estimate: median slope = 14,400 MiB/day", 100.0 * MIB * 144, f.physicalBytesPerDay, 1.0);
        double wantDays = (double) (avail - 5 * gib) / (100.0 * MIB * 144);
        near("estimate: days to the 5 GiB reserve", wantDays, f.daysToStop, 1e-9);
        eq("estimate: stable samples counted", 6, f.samples);
        eq("estimate: window minutes", 50, f.windowMin);
        eq("estimate: allocated and available reported", avail, f.available);

        // Reserve already reached: zero days left, never negative.
        StoragePolicy.Sample[] low = steady(6, 100 * MIB, 1060, 4 * gib);
        StoragePolicy.Forecast fl = StoragePolicy.estimate(low, now);
        eq("estimate: below the reserve -> 0 days", "estimate", fl.state);
        near("estimate: days clamped at 0", 0.0, fl.daysToStop, 0.0);

        // WP2 C3 (F076): a fractional rate below 0.5 MiB/day is still an "estimate" and is carried
        // as a fraction (never rounded to 0 by the policy); at/below the reserve daysToStop is 0.0.
        StoragePolicy.Sample[] tiny = steady(6, 2912, 1060, avail);
        StoragePolicy.Forecast ft = StoragePolicy.estimate(tiny, now);
        eq("estimate: tiny fractional growth stays an estimate", "estimate", ft.state);
        near("estimate: rate below 0.5 MiB/day kept as a fraction", 2912.0 * 144.0, ft.physicalBytesPerDay, 1e-6);
        check("estimate: tiny rate is positive and below 0.5 MiB/day", ft.physicalBytesPerDay > 0.0 && ft.physicalBytesPerDay < 0.5 * MIB);
        StoragePolicy.Sample[] tinyLow = steady(6, 2912, 1060, 4 * gib);
        StoragePolicy.Forecast ftl = StoragePolicy.estimate(tinyLow, now);
        eq("estimate: tiny growth at/below the reserve -> estimate", "estimate", ftl.state);
        near("estimate: tiny growth at/below the reserve -> daysToStop 0.0", 0.0, ftl.daysToStop, 0.0);
        near("estimate: tiny rate below the reserve still fractional", 2912.0 * 144.0, ftl.physicalBytesPerDay, 1e-6);

        // Stale: the newest sample is older than 20 min.
        eq("estimate: newest sample older than 20 min -> stale", "stale", StoragePolicy.estimate(rows, now + 21 * MIN).state);
        // Monotonic clock went backwards (reboot): not usable.
        eq("estimate: elapsed newer than now -> stale", "stale", StoragePolicy.estimate(rows, now - 5 * MIN).state);
        // Fresh sample inside 20 min still works.
        eq("estimate: 15 min old sample still estimated", "estimate", StoragePolicy.estimate(rows, now + 15 * MIN).state);

        // Unstable last sample (checkpoint temp write) withholds the forecast.
        StoragePolicy.Sample[] unstable = rows.clone();
        unstable[5] = new StoragePolicy.Sample(2, MOUNT, unstable[5].elapsed, unstable[5].wall, unstable[5].logical, unstable[5].allocated + 400 * MIB, avail, false);
        StoragePolicy.Forecast fu = StoragePolicy.estimate(unstable, now);
        eq("estimate: temporary write -> no forecast", "temporary write", fu.state);
        eq("estimate: temporary write has no rate", null, fu.physicalBytesPerDay);
        // An unstable sample in the middle is skipped; the stable window remains.
        StoragePolicy.Sample[] midUnstable = steady(7, 100 * MIB, 1060, avail);
        midUnstable[3] = new StoragePolicy.Sample(2, MOUNT + "", midUnstable[3].elapsed, midUnstable[3].wall, 0, 50 * 1024 * MIB, avail, false);
        StoragePolicy.Forecast fm = StoragePolicy.estimate(midUnstable, 1000 * MIN + 1060 * MIN);
        eq("estimate: an unstable middle sample is skipped, trend from stable ones", "estimate", fm.state);
        near("estimate: skipped sample does not move the trend", 100.0 * MIB * 144, fm.physicalBytesPerDay, 1.0);
        eq("estimate: only stable samples counted", 6, fm.samples);

        // Too few samples / too short a span.
        eq("estimate: two samples -> insufficient", "insufficient", StoragePolicy.estimate(new StoragePolicy.Sample[]{rows[4], rows[5]}, now).state);
        StoragePolicy.Sample[] shortSpan = {s(1040, 1 * MIB, avail), s(1045, 2 * MIB, avail), s(1050, 3 * MIB, avail)};
        eq("estimate: 10 min span -> insufficient", "insufficient", StoragePolicy.estimate(shortSpan, 1000 * MIN + 1050 * MIN).state);
        // A gap over 30 min breaks the window.
        StoragePolicy.Sample[] gap = {s(900, 10 * MIB, avail), s(910, 20 * MIB, avail), s(920, 30 * MIB, avail), s(1000, 40 * MIB, avail), s(1010, 50 * MIB, avail)};
        eq("estimate: gap over 30 min breaks the window -> insufficient", "insufficient", StoragePolicy.estimate(gap, 1000 * MIN + 1010 * MIN).state);
        // A wall-clock jump breaks it too.
        StoragePolicy.Sample[] jump = rows.clone();
        jump[3] = new StoragePolicy.Sample(2, MOUNT, jump[3].elapsed, jump[3].wall - 10 * MIN, jump[3].logical, jump[3].allocated, avail, true);
        eq("estimate: wall-clock jump breaks the window -> insufficient", "insufficient", StoragePolicy.estimate(jump, now).state);
        // Another mount (remount, reboot) breaks it.
        StoragePolicy.Sample[] remount = rows.clone();
        remount[3] = new StoragePolicy.Sample(2, "8:999:1", remount[3].elapsed, remount[3].wall, 0, 0, avail, true);
        eq("estimate: remount breaks the window -> insufficient", "insufficient", StoragePolicy.estimate(remount, now).state);
        // Another schema version breaks it.
        StoragePolicy.Sample[] mixed = rows.clone();
        mixed[3] = new StoragePolicy.Sample(1, MOUNT, mixed[3].elapsed, mixed[3].wall, 0, 0, avail, true);
        eq("estimate: mixed schema version breaks the window -> insufficient", "insufficient", StoragePolicy.estimate(mixed, now).state);
        // Unavailable readings.
        StoragePolicy.Sample[] bad = rows.clone();
        bad[5] = new StoragePolicy.Sample(2, MOUNT, bad[5].elapsed, bad[5].wall, 0, -1, avail, true);
        eq("estimate: missing allocation -> unavailable", "unavailable", StoragePolicy.estimate(bad, now).state);
        StoragePolicy.Sample[] badAvail = rows.clone();
        badAvail[5] = new StoragePolicy.Sample(2, MOUNT, badAvail[5].elapsed, badAvail[5].wall, 0, 1, -1, true);
        eq("estimate: missing available space -> unavailable", "unavailable", StoragePolicy.estimate(badAvail, now).state);
        StoragePolicy.Sample[] noMount = rows.clone();
        noMount[5] = new StoragePolicy.Sample(2, "", noMount[5].elapsed, noMount[5].wall, 0, 1, avail, true);
        eq("estimate: missing mount identity -> unavailable", "unavailable", StoragePolicy.estimate(noMount, now).state);

        // Flat and shrinking.
        StoragePolicy.Sample[] flat = new StoragePolicy.Sample[5];
        for (int i = 0; i < 5; i++) flat[i] = s(1000 + 10L * i, 500 * MIB, avail);
        StoragePolicy.Forecast ff = StoragePolicy.estimate(flat, 1000 * MIN + 1040 * MIN);
        eq("estimate: no growth -> flat or shrinking", "flat or shrinking", ff.state);
        eq("estimate: flat has no countdown", null, ff.daysToStop);
        StoragePolicy.Sample[] shrink = new StoragePolicy.Sample[5];
        for (int i = 0; i < 5; i++) shrink[i] = s(1000 + 10L * i, (500 - 10 * i) * MIB, avail);
        eq("estimate: shrinking -> flat or shrinking", "flat or shrinking", StoragePolicy.estimate(shrink, 1000 * MIN + 1040 * MIN).state);

        // One temporary spike in the middle does not move the median.
        long[] vals = {0, 100, 200, 300, 3372, 500, 600};
        StoragePolicy.Sample[] spike = new StoragePolicy.Sample[7];
        for (int i = 0; i < 7; i++) spike[i] = s(1000 + 10L * i, 10L * 1024 * MIB + vals[i] * MIB, avail);
        StoragePolicy.Forecast fs = StoragePolicy.estimate(spike, 1000 * MIN + 1060 * MIN);
        eq("estimate: single spike keeps the state", "estimate", fs.state);
        near("estimate: single spike does not move the median rate", 100.0 * MIB * 144, fs.physicalBytesPerDay, 1.0);

        // A sawtooth is variable: no countdown.
        long[] zig = {0, 1000, 100, 1100, 200, 1200, 300};
        StoragePolicy.Sample[] saw = new StoragePolicy.Sample[7];
        for (int i = 0; i < 7; i++) saw[i] = s(1000 + 10L * i, 10L * 1024 * MIB + zig[i] * MIB, avail);
        StoragePolicy.Forecast fv = StoragePolicy.estimate(saw, 1000 * MIN + 1060 * MIN);
        eq("estimate: sawtooth -> variable", "variable", fv.state);
        eq("estimate: variable has no countdown", null, fv.daysToStop);
    }

    /**
     * v3.2.0 Storage Saver forecast inputs: the measured-rate quartiles (uncertainty range) and
     * the post-fill window over samples taken at/after run/storage.fill-since.
     */
    static void testQuartilesAndPostFillWindow() {
        long avail = 70L * 1024 * MIB;
        // Perfectly linear samples: both quartiles equal the median rate.
        StoragePolicy.Sample[] lin = steady(6, 10 * MIB, 1050, avail);
        StoragePolicy.Forecast fl = StoragePolicy.estimate(lin, 1000 * MIN + 1050 * MIN);
        eq("quartiles: linear -> estimate", "estimate", fl.state);
        check("quartiles: estimate carries a low and a high rate", fl.rateLowBytesPerDay != null && fl.rateHighBytesPerDay != null);
        near("quartiles: linear low equals the rate", fl.physicalBytesPerDay, fl.rateLowBytesPerDay, 1e-6);
        near("quartiles: linear high equals the rate", fl.physicalBytesPerDay, fl.rateHighBytesPerDay, 1e-6);
        near("quartiles: rate is 1440 MiB/day", 1440.0 * MIB, fl.physicalBytesPerDay, 1.0);

        // Uneven but steady steps: the quartiles bracket the median rate.
        long[] steps = {8, 12, 10, 14, 9};
        StoragePolicy.Sample[] uneven = new StoragePolicy.Sample[6];
        long alloc = 10L * 1024 * MIB;
        uneven[0] = s(1000, alloc, avail);
        for (int i = 1; i < 6; i++) {
            alloc += steps[i - 1] * MIB;
            uneven[i] = s(1000 + 10L * i, alloc, avail);
        }
        StoragePolicy.Forecast fu = StoragePolicy.estimate(uneven, 1000 * MIN + 1050 * MIN);
        eq("quartiles: uneven steady steps stay estimate", "estimate", fu.state);
        check("quartiles: low <= median <= high", fu.rateLowBytesPerDay <= fu.physicalBytesPerDay && fu.physicalBytesPerDay <= fu.rateHighBytesPerDay);
        check("quartiles: range is real for uneven samples", fu.rateHighBytesPerDay > fu.rateLowBytesPerDay);

        // Non-estimate states carry no quartiles.
        StoragePolicy.Forecast fv = StoragePolicy.estimate(steady(2, 10 * MIB, 1000, avail), 1000 * MIN + 1000 * MIN);
        eq("quartiles: insufficient has none", null, fv.rateLowBytesPerDay == null && fv.rateHighBytesPerDay == null ? null : Boolean.TRUE);
        long[] zig = {0, 1000, 100, 1100, 200, 1200, 300};
        StoragePolicy.Sample[] saw = new StoragePolicy.Sample[7];
        for (int i = 0; i < 7; i++) saw[i] = s(1000 + 10L * i, 10L * 1024 * MIB + zig[i] * MIB, avail);
        StoragePolicy.Forecast fvar = StoragePolicy.estimate(saw, 1000 * MIN + 1060 * MIN);
        eq("quartiles: variable has none", "variable", fvar.state);
        eq("quartiles: variable low is null", null, fvar.rateLowBytesPerDay);

        // Post-fill window: samples before the marker (fast fill growth) are excluded.
        // Fill phase: 100 MiB per 10 min; after minute 1040: 2 MiB per 10 min.
        StoragePolicy.Sample[] rows = new StoragePolicy.Sample[9];
        long a = 10L * 1024 * MIB;
        for (int i = 0; i < 9; i++) {
            long min = 1000 + 10L * i;
            rows[i] = s(min, a, avail);
            a += (min < 1040 ? 100 : 2) * MIB;
        }
        long markerWall = 1_800_000_000_000L + 1050 * MIN;
        StoragePolicy.Forecast pf = StoragePolicy.estimateSince(rows, 1000 * MIN + 1080 * MIN, markerWall);
        eq("post-fill: estimate state", "estimate", pf.state);
        eq("post-fill: four samples after the marker", 4, pf.samples);
        eq("post-fill: 30 minute window", 30, pf.windowMin);
        near("post-fill: rate is 2 MiB/10 min = 288 MiB/day, not the fill rate", 288.0 * MIB, pf.physicalBytesPerDay, 1.0);
        check("post-fill: day count is not the fill-rate countdown", pf.daysToStop != null && pf.daysToStop > (avail - StoragePolicy.STOP_RESERVE_BYTES) / (288.0 * MIB) - 1e-6);

        // Without the marker the same rows give the full window median (sanity: the marker matters).
        StoragePolicy.Forecast full = StoragePolicy.estimate(rows, 1000 * MIN + 1080 * MIN);
        eq("post-fill: full window is estimate too", "estimate", full.state);
        eq("post-fill: full window holds 9 samples", 9, full.samples);

        // Marker after the newest sample: insufficient with 0 samples.
        StoragePolicy.Forecast none = StoragePolicy.estimateSince(rows, 1000 * MIN + 1080 * MIN, 1_800_000_000_000L + 1100 * MIN);
        eq("post-fill: marker after last sample -> insufficient", "insufficient", none.state);
        eq("post-fill: no samples after marker", 0, none.samples);
        // Marker between samples: only two samples after it -> insufficient (3 stable / 20 min needed).
        StoragePolicy.Forecast two = StoragePolicy.estimateSince(rows, 1000 * MIN + 1080 * MIN, 1_800_000_000_000L + 1065 * MIN);
        eq("post-fill: two samples after marker -> insufficient", "insufficient", two.state);
        eq("post-fill: two samples counted", 2, two.samples);
        // Zero marker is never accepted.
        StoragePolicy.Forecast zero = StoragePolicy.estimateSince(rows, 1000 * MIN + 1080 * MIN, 0L);
        eq("post-fill: zero marker -> insufficient", "insufficient", zero.state);
        // A stale newest sample stays stale regardless of the marker.
        StoragePolicy.Forecast stale = StoragePolicy.estimateSince(rows, 1000 * MIN + 1080 * MIN + 30 * MIN, markerWall);
        eq("post-fill: stale newest sample -> stale", "stale", stale.state);
        // A flat post-fill window (post-marker allocated not growing) is flat, not a countdown.
        StoragePolicy.Sample[] flatRows = new StoragePolicy.Sample[5];
        for (int i = 0; i < 5; i++) flatRows[i] = s(1000 + 10L * i, 10L * 1024 * MIB + (i < 3 ? 100 * i * MIB : 200 * MIB), avail);
        StoragePolicy.Forecast flat = StoragePolicy.estimateSince(flatRows, 1000 * MIN + 1040 * MIN, 1_800_000_000_000L + 1020 * MIN);
        eq("post-fill: flat after the marker -> flat or shrinking", "flat or shrinking", flat.state);
    }

    static void testKeep() {
        long now = 2000 * MIN;
        StoragePolicy.Sample[] rows = {
                new StoragePolicy.Sample(2, MOUNT, now - 26 * 60 * MIN, now - 26 * 60 * MIN, 1, 1, 1, true),   // older than 24 h: dropped
                new StoragePolicy.Sample(2, "1:1:1", now - 60 * MIN, now - 60 * MIN, 2, 2, 2, true),          // other mount: dropped
                new StoragePolicy.Sample(2, MOUNT, now - 30 * MIN, now - 30 * MIN, 3, 3, 3, true),
                new StoragePolicy.Sample(2, MOUNT, now - 20 * MIN, now - 20 * MIN, 4, 4, 4, false),
                new StoragePolicy.Sample(2, MOUNT, now + 5 * MIN, now + 5 * MIN, 5, 5, 5, true),              // later than now: dropped
        };
        String[] keep = StoragePolicy.historyToKeep(rows, MOUNT, now, 200);
        eq("keep: only this mount, last 24 h, up to now", 2, keep.length);
        check("keep: chronological order", keep[0].contains(" 3 3 3 1") && keep[1].contains(" 4 4 4 0"));
        String[] cap = StoragePolicy.historyToKeep(rows, MOUNT, now, 1);
        eq("keep: max lines cap keeps the newest", 1, cap.length);
        check("keep: kept line is the newest", cap[0].contains(" 4 4 4 0"));
        String[] fresh = StoragePolicy.historyToKeep(rows, "9:9:9", now, 200);
        eq("keep: a new mount starts a fresh history", 0, fresh.length);
    }

    public static void main(String[] args) {
        testHistoryFormat();
        testEstimate();
        testQuartilesAndPostFillWindow();
        testKeep();
        System.out.println("StoragePolicy tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
