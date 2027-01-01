package com.gabara.z0node;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * Storage accounting policy for the node's data directory (pure Java: no Android imports, so the
 * host tests run it on a plain JDK).
 *
 * The forecast is built from version-2 samples of the data directory written by the service:
 * monotonic time ({@code elapsedRealtime}, which survives wall-clock changes), wall time, the
 * mount identity, logical bytes (file lengths), allocated bytes (file-system blocks: what the
 * volume actually holds), app-available bytes and whether the sample was taken while a
 * temporary write was present (an unstable sample, e.g. checkpoint.z0.tmp). Only allocated
 * growth of stable samples of one schema version and one mount is ever forecast; logical sizes
 * are never mixed with allocated ones. Every case that cannot support a number is named:
 * insufficient, unavailable, stale, temporary write, variable, flat or shrinking.
 *
 * The storage protection itself (warning tiers at 30/20/10/5 GiB, one graceful stop below 5 GiB,
 * restart at 8 GiB or more, the owner's manual stop) stays in NodeService; the reserve used for
 * the days-to-stop estimate is the same 5 GiB.
 */
public final class StoragePolicy {
    /** History schema version. Samples of another version are never mixed with these. */
    public static final int VERSION = 2;
    public static final long GIB = 1L << 30;
    public static final long MINUTE = 60_000L;
    public static final long HOUR = 60L * MINUTE;
    public static final long DAY = 24L * HOUR;
    /** A sample older than this (by monotonic time) is stale: no forecast from it. */
    public static final long STALE_MS = 20L * MINUTE;
    /** Samples are spaced at most this far apart inside one forecast window. */
    public static final long MAX_STEP_MS = 30L * MINUTE;
    /** The window looks back at most this far and holds at most this many stable samples. */
    public static final long MAX_WINDOW_MS = 6L * HOUR;
    public static final int MAX_SAMPLES = 40;
    /** Least span of stable samples that supports a forecast. */
    public static final long MIN_SPAN_MS = 20L * MINUTE;
    /** Free space the service keeps in reserve before its graceful stop (5 GiB). */
    public static final long STOP_RESERVE_BYTES = 5L * GIB;
    /** Wall and monotonic clocks may differ by this much between two samples (clock jump = stop). */
    public static final long MAX_CLOCK_SKEW_MS = MINUTE;
    /** Header line of the version-2 history file. */
    public static final String HEADER = "# z0 storage v2 elapsed_ms wall_ms mount logical allocated available stable";

    public static final String STATE_ESTIMATE = "estimate";
    public static final String STATE_INSUFFICIENT = "insufficient";
    public static final String STATE_UNAVAILABLE = "unavailable";
    public static final String STATE_STALE = "stale";
    public static final String STATE_TEMPORARY = "temporary write";
    public static final String STATE_VARIABLE = "variable";
    public static final String STATE_FLAT = "flat or shrinking";

    private StoragePolicy() {
    }

    /** One sample of the data directory. */
    public static final class Sample {
        public final int version;
        /** Mount identity: the directory's device and inode ("dev:ino"); a remount or reinstall changes it. */
        public final String mount;
        /** Monotonic milliseconds (SystemClock.elapsedRealtime). */
        public final long elapsed;
        /** Wall-clock milliseconds (System.currentTimeMillis). */
        public final long wall;
        public final long logical;
        public final long allocated;
        public final long available;
        /** False when taken during a temporary write (a checkpoint temp file was present). */
        public final boolean stable;

        public Sample(int version, String mount, long elapsed, long wall, long logical, long allocated, long available, boolean stable) {
            this.version = version;
            this.mount = mount;
            this.elapsed = elapsed;
            this.wall = wall;
            this.logical = logical;
            this.allocated = allocated;
            this.available = available;
            this.stable = stable;
        }
    }

    /** The forecast: always a named state; numbers only when the samples support them. */
    public static final class Forecast {
        public final String state;
        /** Allocated growth in bytes per day (null when there is no usable trend). */
        public final Double physicalBytesPerDay;
        /**
         * Days until available space reaches the 5 GiB reserve (only when state = estimate).
         * Legacy linear figure measured over this window: the dashboard's v3.2.0 forecast model
         * never shows it as a headline (it would assume the measured rate continues unchanged).
         */
        public final Double daysToStop;
        /** Lower / upper quartile of the pairwise slopes (only when state = estimate). */
        public final Double rateLowBytesPerDay;
        public final Double rateHighBytesPerDay;
        /** Span of the stable window used, minutes (0 when none). */
        public final int windowMin;
        /** Stable samples in the window (0 when none). */
        public final int samples;
        public final long allocated;
        public final long available;

        Forecast(String state, Double physicalBytesPerDay, Double daysToStop, int windowMin, int samples, long allocated, long available) {
            this(state, physicalBytesPerDay, daysToStop, null, null, windowMin, samples, allocated, available);
        }

        Forecast(String state, Double physicalBytesPerDay, Double daysToStop, Double rateLowBytesPerDay, Double rateHighBytesPerDay, int windowMin, int samples, long allocated, long available) {
            this.state = state;
            this.physicalBytesPerDay = physicalBytesPerDay;
            this.daysToStop = daysToStop;
            this.rateLowBytesPerDay = rateLowBytesPerDay;
            this.rateHighBytesPerDay = rateHighBytesPerDay;
            this.windowMin = windowMin;
            this.samples = samples;
            this.allocated = allocated;
            this.available = available;
        }
    }

    private static Forecast unknown(String state, long allocated, long available) {
        return new Forecast(state, null, null, 0, 0, allocated, available);
    }

    /**
     * Forecast the net physical growth of the data directory from its samples (oldest first).
     * {@code nowElapsed} is the current monotonic time. The rate is the median of all pairwise
     * slopes of allocated bytes over the recent stable samples of the newest mount and schema
     * version (a spike such as a temporary checkpoint copy moves the median, not the trend);
     * the window stops at a gap longer than 30 minutes, a wall-clock jump, a remount, another
     * schema version or a sample older than 6 hours.
     */
    public static Forecast estimate(Sample[] rows, long nowElapsed) {
        return estimateFrom(rows, nowElapsed, 0L, false);
    }

    /**
     * Forecast over the samples taken at or after the post-fill marker ({@code sinceWallMs}, wall
     * clock milliseconds, e.g. from run/storage.fill-since). The same rules as {@link #estimate}
     * apply, and the window never reaches back before the marker: a sample taken before it ends
     * the window. Returns an "insufficient" forecast when there is no sample after the marker.
     */
    public static Forecast estimateSince(Sample[] rows, long nowElapsed, long sinceWallMs) {
        return estimateFrom(rows, nowElapsed, sinceWallMs, true);
    }

    private static Forecast estimateFrom(Sample[] rows, long nowElapsed, long sinceWallMs, boolean requireSince) {
        if (rows == null || rows.length == 0) return unknown(STATE_INSUFFICIENT, -1, -1);
        Sample last = rows[rows.length - 1];
        if (last.version != VERSION || last.mount == null || last.mount.isEmpty() || last.allocated < 0 || last.available < 0) {
            return unknown(STATE_UNAVAILABLE, last.allocated, last.available);
        }
        if (last.elapsed > nowElapsed || nowElapsed - last.elapsed > STALE_MS) {
            return unknown(STATE_STALE, last.allocated, last.available);
        }
        if (requireSince && (sinceWallMs <= 0L || last.wall < sinceWallMs)) {
            return new Forecast(STATE_INSUFFICIENT, null, null, 0, 0, last.allocated, last.available);
        }
        if (!last.stable) return unknown(STATE_TEMPORARY, last.allocated, last.available);
        List<Sample> window = new ArrayList<Sample>();
        Sample prev = null;
        for (int i = rows.length - 1; i >= 0 && window.size() < MAX_SAMPLES; i--) {
            Sample s = rows[i];
            if (s.version != VERSION || !last.mount.equals(s.mount) || s.allocated < 0 || last.elapsed - s.elapsed > MAX_WINDOW_MS) break;
            if (s.elapsed > last.elapsed) break;
            if (requireSince && s.wall < sinceWallMs) break;
            if (prev != null) {
                long dt = prev.elapsed - s.elapsed;
                if (dt <= 0 || dt > MAX_STEP_MS || Math.abs((prev.wall - s.wall) - dt) > MAX_CLOCK_SKEW_MS) break;
            }
            prev = s;
            if (s.stable) window.add(s);
        }
        int n = window.size();
        if (n < 3 || last.elapsed - window.get(n - 1).elapsed < MIN_SPAN_MS) {
            return new Forecast(STATE_INSUFFICIENT, null, null, 0, n, last.allocated, last.available);
        }
        int k = n * (n - 1) / 2;
        double[] slopes = new double[k];
        int idx = 0;
        for (int i = 0; i < n; i++) {
            for (int j = i + 1; j < n; j++) {
                Sample a = window.get(i);
                Sample b = window.get(j);
                slopes[idx++] = ((double) (a.allocated - b.allocated)) * (double) DAY / (double) (a.elapsed - b.elapsed);
            }
        }
        Arrays.sort(slopes);
        double rate = (slopes[(k - 1) / 2] + slopes[k / 2]) / 2.0;
        int windowMin = (int) ((last.elapsed - window.get(n - 1).elapsed) / MINUTE);
        if (rate <= 0.0) return new Forecast(STATE_FLAT, rate, null, windowMin, n, last.allocated, last.available);
        // A quarter of the slopes flat or shrinking, or a top quarter above four times the median:
        // the trend is not steady enough for a countdown.
        if (slopes[k / 4] <= 0.0 || slopes[(3 * k) / 4] > 4.0 * rate) {
            return new Forecast(STATE_VARIABLE, rate, null, windowMin, n, last.allocated, last.available);
        }
        double days = Math.max(0.0, (double) (last.available - STOP_RESERVE_BYTES)) / rate;
        // The quartiles are the uncertainty range of the measured rate (v3.2.0 forecast model).
        return new Forecast(STATE_ESTIMATE, rate, days, slopes[k / 4], slopes[(3 * k) / 4], windowMin, n, last.allocated, last.available);
    }

    /** One history line ("v2 ..." without the leading marker; see {@link #HEADER}). Null if malformed. */
    public static String format(Sample s) {
        return s.version + " " + s.elapsed + " " + s.wall + " " + s.mount.replace(' ', '_') + " " + s.logical + " " + s.allocated + " " + s.available + " " + (s.stable ? 1 : 0);
    }

    /** Parse one history line; null for comments, blank lines, other versions and malformed lines. */
    public static Sample parse(String line) {
        if (line == null) return null;
        String t = line.trim();
        if (t.isEmpty() || t.startsWith("#")) return null;
        String[] p = t.split(" +");
        if (p.length != 8 || !p[0].equals(String.valueOf(VERSION))) return null;
        try {
            long elapsed = Long.parseLong(p[1]);
            long wall = Long.parseLong(p[2]);
            String mount = p[3];
            long logical = Long.parseLong(p[4]);
            long allocated = Long.parseLong(p[5]);
            long available = Long.parseLong(p[6]);
            int stable = Integer.parseInt(p[7]);
            if (mount.isEmpty() || elapsed < 0 || wall <= 0 || logical < 0 || allocated < 0 || available < 0 || (stable != 0 && stable != 1)) return null;
            return new Sample(VERSION, mount, elapsed, wall, logical, allocated, available, stable == 1);
        } catch (NumberFormatException e) {
            return null;
        }
    }

    /** All valid version-2 samples of a history text, in file order. */
    public static Sample[] parseHistory(String text) {
        if (text == null || text.isEmpty()) return new Sample[0];
        List<Sample> out = new ArrayList<Sample>();
        for (String line : text.split("\n")) {
            Sample s = parse(line);
            if (s != null) out.add(s);
        }
        return out.toArray(new Sample[0]);
    }

    /**
     * The lines to keep when a new sample of mount {@code mount} at monotonic time {@code nowElapsed}
     * is appended: the newest mount only, same version, at most 24 hours back, chronological, at
     * most {@code maxLines} (so a reboot, a remount or a reinstall starts a fresh window and the
     * file stays small).
     */
    public static String[] historyToKeep(Sample[] rows, String mount, long nowElapsed, int maxLines) {
        List<String> out = new ArrayList<String>();
        if (rows != null) {
            for (Sample s : rows) {
                if (s.version != VERSION || mount == null || !mount.equals(s.mount)) continue;
                if (s.elapsed > nowElapsed || nowElapsed - s.elapsed > DAY) continue;
                out.add(format(s));
            }
        }
        while (out.size() > maxLines) out.remove(0);
        return out.toArray(new String[0]);
    }
}
