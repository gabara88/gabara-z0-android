package com.gabara.z0node;

/**
 * Pure-Java reading of the z0d startup log for the first-replay progress (no Android imports,
 * host-testable).
 *
 * z0 3.0.0 replays the stored block store when the node opens: after a core update (the first
 * replay after the update, recorded by run/replay-pending.json) or after an unclean stop (a
 * restart replay). The replay reopens the saved blocks from the last usable checkpoint, or the
 * whole store when no checkpoint is usable; proofs already verified are not checked again. z0d
 * prints "z0d: loading blocks N%" as it goes, then "z0d: height H (replayed R blocks)" once the
 * store is open, and "z0d: RPC on http://..." when the node serves RPC. The log is appended
 * across restarts, so later startup lines replace earlier ones.
 */
final class ReplayLog {
    private ReplayLog() {
    }

    static final String LOADING = "z0d: loading blocks ";
    static final String HEIGHT = "z0d: height ";
    static final String RPC_ON = "z0d: RPC on http";

    /** A replay with no logged percent change for this long is no longer counted as healthy. */
    static final long PROGRESS_TIMEOUT_MS = 60L * 60 * 1000;

    /**
     * Whether a replay in progress is healthy: the z0d log was written recently or the logged
     * percent advanced within the timeout. While healthy, the watchdog suppresses the
     * RPC-unreachable and chain-stall restarts (a prolonged first replay is never restarted
     * while it makes progress).
     */
    static boolean isHealthy(boolean freshLog, long sinceProgressMs, long timeoutMs) {
        return freshLog || (sinceProgressMs >= 0 && sinceProgressMs < timeoutMs);
    }

    static final class State {
        /** A "loading blocks N%" line is the latest startup state: the store is being replayed. */
        public boolean replaying;
        /** Last reported share done, 0..99, or -1 when none was logged. */
        public int percent = -1;
        /** The store finished opening ("height H (replayed R blocks)" seen for this run). */
        public boolean opened;
        /** Tip height of the opened store, or -1. */
        public int height = -1;
        /** Stored blocks replayed by the last open, or -1. */
        public int replayedBlocks = -1;
        /** "RPC on http://..." seen: the node is serving. */
        public boolean ready;

        public String summary() {
            if (replaying) return "replaying saved blocks" + (percent >= 0 ? " " + percent + "%" : "…");
            if (ready) return "ready";
            if (opened) return "store open at height " + height + " (replayed " + replayedBlocks + " blocks), starting";
            return "starting";
        }
    }

    /** Scan the log text in order; the last startup's lines win. */
    static State parse(String logText) {
        State s = new State();
        if (logText == null) return s;
        for (String raw : logText.split("\r?\n")) {
            String line = raw.trim();
            if (line.startsWith(LOADING)) {
                int pct = parseLeadingInt(line.substring(LOADING.length()).trim());
                if (pct >= 0 && pct < 100) {
                    s.replaying = true;
                    s.percent = pct;
                    s.opened = false;
                    s.ready = false;
                    s.height = -1;
                    s.replayedBlocks = -1;
                }
            } else if (line.startsWith(HEIGHT)) {
                String rest = line.substring(HEIGHT.length());
                int h = parseLeadingInt(rest);
                int r = parseAfter(rest, "(replayed ");
                if (h >= 0) {
                    s.opened = true;
                    s.replaying = false;
                    s.ready = false;
                    s.percent = -1;
                    s.height = h;
                    s.replayedBlocks = r >= 0 ? r : -1;
                }
            } else if (line.startsWith(RPC_ON)) {
                s.ready = true;
                s.replaying = false;
            }
        }
        return s;
    }

    /** Digits at the start of `s` (after optional spaces and a '+' sign), or -1. */
    static int parseLeadingInt(String s) {
        if (s == null) return -1;
        int i = 0;
        while (i < s.length() && s.charAt(i) == ' ') i++;
        int start = i;
        while (i < s.length() && Character.isDigit(s.charAt(i))) i++;
        if (i == start || i - start > 12) return -1;
        try {
            return Integer.parseInt(s.substring(start, i));
        } catch (NumberFormatException e) {
            return -1;
        }
    }

    /** The digits right after `key` in `s`, or -1 when the key is absent or has no number. */
    static int parseAfter(String s, String key) {
        if (s == null || key == null) return -1;
        int k = s.indexOf(key);
        if (k < 0) return -1;
        int i = k + key.length();
        while (i < s.length() && s.charAt(i) == ' ') i++;
        int start = i;
        while (i < s.length() && Character.isDigit(s.charAt(i))) i++;
        if (i == start || i - start > 12) return -1;
        try {
            return Integer.parseInt(s.substring(start, i));
        } catch (NumberFormatException e) {
            return -1;
        }
    }
}
