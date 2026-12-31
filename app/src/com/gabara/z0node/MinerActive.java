package com.gabara.z0node;

/**
 * WP3 F005 / F088: pure-Java helpers for the arguments the running z0-miner was actually
 * spawned with (run/miner.active.json) and for the Performance-profile worker cap. Used by
 * NodeService (spawn path) and the host tests; no Android imports.
 *
 * The saved configuration (run/miner.json) is what the owner edits; z0-miner keeps the argv it
 * was started with until it is restarted. NodeService writes run/miner.active.json at every
 * spawn (address, pool_site, rig, configured cpu_workers, effective_workers after the profile
 * cap, perf_cap, perf_profile, pid, at). The "pending — press Restart to apply" rule itself
 * lives on the dashboard side only (dashboard/src/main.rs miner_restart_pending, Rust-tested);
 * nothing in the app calls a Java copy of it (WP3 review: the unused duplicate was removed).
 */
final class MinerActive {
    static final String FILE_NAME = "miner.active.json";
    static final String DEFAULT_SITE = "https://pool.z0.network";
    static final String DEFAULT_RIG = "rig1";
    static final int MAX_WORKERS = 64;

    private MinerActive() {
    }

    /** The configured CPU workers clamped to the spawn range 1..64. */
    static int configuredWorkers(int raw) {
        return Math.max(1, Math.min(MAX_WORKERS, raw));
    }

    /** The effective workers after the Performance-profile cap (0 = no cap). */
    static int effectiveWorkers(int configured, int perfCap) {
        int w = configuredWorkers(configured);
        if (perfCap > 0 && w > perfCap) return Math.max(1, Math.min(MAX_WORKERS, perfCap));
        return w;
    }

    /** The pool site the service spawns with: trimmed, empty means the https default. */
    static String normSite(String s) {
        String v = s == null ? "" : s.trim();
        return v.isEmpty() ? DEFAULT_SITE : v;
    }

    /** The rig name the service spawns with: trimmed, empty means "rig1". */
    static String normRig(String s) {
        String v = s == null ? "" : s.trim();
        return v.isEmpty() ? DEFAULT_RIG : v;
    }

    /**
     * WP3 review fix (F088): the profile cap the spawn actually applied — {@code perfCap} only
     * when it reduced the configured workers, else 0 (no cap). run/miner.active.json records
     * perf_cap / perf_profile only when this is non-zero, so a profile whose cap is already met
     * by the configured workers (e.g. low + 1, balanced + 2) is never reported as "capped".
     */
    static int appliedCap(int configured, int perfCap) {
        int c = configuredWorkers(configured);
        return perfCap > 0 && effectiveWorkers(c, perfCap) < c ? perfCap : 0;
    }

    /** JSON string literal (quotes, backslashes and control characters escaped). */
    static String jsonString(String s) {
        StringBuilder b = new StringBuilder("\"");
        if (s != null) {
            for (int i = 0; i < s.length(); i++) {
                char c = s.charAt(i);
                switch (c) {
                    case '"': b.append("\\\""); break;
                    case '\\': b.append("\\\\"); break;
                    case '\n': b.append("\\n"); break;
                    case '\r': b.append("\\r"); break;
                    case '\t': b.append("\\t"); break;
                    default:
                        if (c < 0x20) b.append(String.format("\\u%04x", (int) c));
                        else b.append(c);
                }
            }
        }
        return b.append('"').toString();
    }

    /** The run/miner.active.json content written at spawn (one line, no trailing newline). */
    static String json(String address, String site, String rig, int configuredWorkers, int effectiveWorkers,
                       int perfCap, String profile, long pid, long at) {
        StringBuilder b = new StringBuilder();
        b.append("{\"address\":").append(jsonString(address == null ? "" : address.trim()));
        b.append(",\"pool_site\":").append(jsonString(normSite(site)));
        b.append(",\"rig\":").append(jsonString(normRig(rig)));
        b.append(",\"cpu_workers\":").append(configuredWorkers(configuredWorkers));
        b.append(",\"effective_workers\":").append(effectiveWorkers(configuredWorkers, perfCap));
        b.append(",\"perf_cap\":").append(perfCap > 0 ? String.valueOf(perfCap) : "null");
        b.append(",\"perf_profile\":").append(profile == null || profile.isEmpty() ? "null" : jsonString(profile));
        b.append(",\"pid\":").append(pid > 0 ? String.valueOf(pid) : "null");
        b.append(",\"at\":").append(at);
        b.append('}');
        return b.toString();
    }
}
