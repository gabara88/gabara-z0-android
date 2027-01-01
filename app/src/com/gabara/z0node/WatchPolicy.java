package com.gabara.z0node;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.List;
import java.util.Map;

/**
 * v3.2.0 Phase 1 (live balances while locked): pure rules of the read-only full-view scanner.
 * No Android imports and no org.json, so every rule is host-testable.
 *
 * Covers: the wallet identity derivation (same SHA-256 basis as the dashboard's
 * {@code wallet.rs::derive_wallet_identity}), the persisted {@code run/watch.json} settings
 * parsing (fail closed), the wipe/scan decision for opt-out and identity mismatch, the
 * watch-only process classification (so a watch-only {@code z0-wallet-rpc} is never mistaken for
 * the signing wallet's RPC), retry/backoff timing, and ports of the canonical verification and
 * reorg rollback rules of {@code dashboard/src/viewwatch.rs}.
 */
final class WatchPolicy {
    private WatchPolicy() {
    }

    /** Default freshness bound of a Live snapshot (seconds), same as viewwatch.rs. */
    static final int MAX_SNAPSHOT_AGE_SECS = 180;
    static final int MIN_FALLBACK_SECS = 30;
    static final int MAX_FALLBACK_SECS = 600;
    static final int DEFAULT_FALLBACK_SECS = 60;
    /**
     * The scanner renews the snapshot at min(fallback, 150) seconds on a quiet chain so the
     * dashboard's 180 s freshness bound never turns a healthy quiet chain Yellow.
     */
    static final int EFFECTIVE_FALLBACK_CAP_SECS = 150;
    /** Persisted checkpoint ring bound and its height span (pruned-lookup safety). */
    static final int CHECKPOINT_RING = 32;
    static final int CHECKPOINT_SPAN = 2048;
    /** Exact atoms must fit below 2^53 (the dashboard parser refuses values >= 2^53). */
    static final long MAX_ATOMS = 9_007_199_254_740_992L;
    static final long MAX_U32 = 4_294_967_295L;
    static final String IDENTITY_PREFIX = "z0w1:";
    static final String IDENTITY_DOMAIN = "z0-wallet-identity-v1|";
    static final String HASH_EMPTY = "";
    private static final int[] BACKOFF_SECS = {2, 4, 8, 15, 30, 60};

    /**
     * Same identity from the leading bytes of a wallet file (the encrypted payload after the
     * public header can exceed any fixed parse bound): reads only the top-level format, version,
     * network and salt fields of the public header and applies the exact v2 header rules of
     * {@link #identityFromWalletHeader}. Returns "" for anything unreadable/non-v2.
     */
    static String identityFromWalletHeaderPrefix(String prefix) {
        if (prefix == null || prefix.isEmpty()) return "";
        String fmt = jsonStringField(prefix, "format");
        String ver = jsonScalarField(prefix, "version");
        String salt = jsonStringField(prefix, "salt");
        String network = jsonStringField(prefix, "network");
        if (fmt == null || ver == null || salt == null) return "";
        StringBuilder h = new StringBuilder("{\"format\":\"").append(safeToken(fmt, 32)).append("\",\"version\":");
        if (!ver.matches("[0-9]{1,3}(\\.[0-9]{1,3})?")) return "";
        h.append(ver).append(",\"network\":\"").append(network == null ? "" : safeToken(network, 64)).append("\",\"salt\":\"")
                .append(safeToken(salt, 128)).append("\"}");
        return identityFromWalletHeader(h.toString());
    }

    private static String safeToken(String raw, int max) {
        String t = raw == null ? "" : raw.trim();
        if (t.length() > max) return "";
        for (int i = 0; i < t.length(); i++) {
            char c = t.charAt(i);
            boolean ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '-' || c == '_' || c == '.' || c == ':';
            if (!ok) return "";
        }
        return t;
    }

    /** Top-level JSON string field value ("key":"value") from a header prefix; null when absent/escaped. */
    private static String jsonStringField(String text, String key) {
        int v = valueStart(text, key);
        if (v < 0 || v >= text.length() || text.charAt(v) != '"') return null;
        int end = text.indexOf('"', v + 1);
        if (end < 0) return null;
        String val = text.substring(v + 1, end);
        if (val.indexOf('\\') >= 0) return null;
        return val;
    }

    /** Top-level JSON scalar field literal (number/bool) from a header prefix; null when absent. */
    private static String jsonScalarField(String text, String key) {
        int v = valueStart(text, key);
        if (v < 0) return null;
        int e = v;
        while (e < text.length()) {
            char c = text.charAt(e);
            boolean ok = (c >= '0' && c <= '9') || c == '.' || c == '-' || c == 'e' || c == 'E' || c == '+' || (c >= 'a' && c <= 'z');
            if (!ok) break;
            e++;
        }
        return e > v ? text.substring(v, e) : null;
    }

    private static int valueStart(String text, String key) {
        String needle = "\"" + key + "\"";
        int i = text.indexOf(needle);
        if (i < 0) return -1;
        int p = i + needle.length();
        while (p < text.length() && (text.charAt(p) == ' ' || text.charAt(p) == '\t' || text.charAt(p) == '\n' || text.charAt(p) == '\r')) p++;
        if (p >= text.length() || text.charAt(p) != ':') return -1;
        p++;
        while (p < text.length() && (text.charAt(p) == ' ' || text.charAt(p) == '\t' || text.charAt(p) == '\n' || text.charAt(p) == '\r')) p++;
        return p;
    }

    /** True for a 128 lowercase hex block id (z0 BlockId = [u8; 64]). */
    static boolean isValidHash(String s) {
        if (s == null || s.length() != 128) return false;
        for (int i = 0; i < 128; i++) {
            char c = s.charAt(i);
            boolean hex = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
            if (!hex) return false;
        }
        return true;
    }

    /** True for the stable public wallet identity "z0w1:" + 32 lowercase hex characters. */
    static boolean validIdentity(String id) {
        if (id == null || id.length() != IDENTITY_PREFIX.length() + 32 || !id.startsWith(IDENTITY_PREFIX)) return false;
        for (int i = IDENTITY_PREFIX.length(); i < id.length(); i++) {
            char c = id.charAt(i);
            boolean hex = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
            if (!hex) return false;
        }
        return true;
    }

    /** Fallback interval normalization: 0/absent -> default 60; otherwise clamped to 30..600. */
    static int normalizeFallback(long v) {
        if (v <= 0) return DEFAULT_FALLBACK_SECS;
        if (v < MIN_FALLBACK_SECS) return MIN_FALLBACK_SECS;
        if (v > MAX_FALLBACK_SECS) return MAX_FALLBACK_SECS;
        return (int) v;
    }

    /** Refresh cadence on an unchanged tip: min(fallback, 150) seconds, at least 30 s. */
    static int effectiveFallbackSecs(int fallbackSeconds) {
        int f = normalizeFallback(fallbackSeconds);
        return Math.min(f, EFFECTIVE_FALLBACK_CAP_SECS);
    }

    /** Retry/backoff schedule after a failed cycle or rpc exit: 2, 4, 8, 15, 30, 60 s (capped). */
    static int backoffSecs(int failureStreak) {
        int i = failureStreak <= 1 ? 0 : Math.min(failureStreak - 1, BACKOFF_SECS.length - 1);
        return BACKOFF_SECS[i];
    }

    /** Freshness rule mirroring the dashboard: snapshot_at in (0, now] and now - snapshot_at <= 180. */
    static boolean snapshotFresh(long snapshotAt, long nowSec) {
        return snapshotAt > 0 && snapshotAt <= nowSec && nowSec - snapshotAt <= MAX_SNAPSHOT_AGE_SECS;
    }

    // ---------------------------------------------------------------- identity

    static String sha256Hex(String text) {
        try {
            MessageDigest md = MessageDigest.getInstance("SHA-256");
            byte[] d = md.digest(text.getBytes(StandardCharsets.UTF_8));
            return hexLower(d);
        } catch (Exception e) {
            return "";
        }
    }

    static String hexLower(byte[] b) {
        char[] digits = "0123456789abcdef".toCharArray();
        char[] out = new char[b.length * 2];
        for (int i = 0; i < b.length; i++) {
            int v = b[i] & 0xff;
            out[i * 2] = digits[v >>> 4];
            out[i * 2 + 1] = digits[v & 0x0f];
        }
        return new String(out);
    }

    /**
     * Stable public wallet identity from the wallet file's public v2 header, identical to the
     * dashboard's derivation: format == "z0-wallet", version == 2, non-empty salt (<= 128 chars,
     * trimmed), network (trimmed, "" when absent); SHA-256 over
     * "z0-wallet-identity-v1|" + network + "|" + salt, prefix "z0w1:", first 32 hex chars.
     * Returns "" for anything else (missing/corrupt/non-v2 header): the caller fails closed.
     */
    static String identityFromWalletHeader(String headerJson) {
        if (headerJson == null || headerJson.isEmpty()) return "";
        Object parsed;
        try {
            parsed = NodeRpcJson.parse(headerJson);
        } catch (Throwable t) {
            return "";
        }
        if (!(parsed instanceof Map)) return "";
        Map<?, ?> j = (Map<?, ?>) parsed;
        Object fmt = j.get("format");
        if (!(fmt instanceof String) || !"z0-wallet".equals(fmt)) return "";
        Long ver = asLong(j.get("version"));
        if (ver == null || ver.longValue() != 2L) return "";
        Object saltO = j.get("salt");
        if (!(saltO instanceof String)) return "";
        String salt = ((String) saltO).trim();
        if (salt.isEmpty() || salt.length() > 128) return "";
        Object netO = j.get("network");
        String network = netO instanceof String ? ((String) netO).trim() : "";
        String basis = IDENTITY_DOMAIN + network + "|" + salt;
        String hex = sha256Hex(basis);
        if (hex.length() < 32) return "";
        return IDENTITY_PREFIX + hex.substring(0, 32);
    }

    /**
     * Validate the sealed ViewVault plaintext envelope written by the watchEnrol bridge method:
     * {"v":1,"kind":"watch-wallet-passphrase","pass":"&lt;64 lowercase hex&gt;","identity":"z0w1:…",
     * "fingerprint":"…"}. Returns the 64-hex watch-wallet passphrase only when the envelope is
     * well-formed and its identity equals {@code expectedIdentity} (the wallet bound in
     * run/watch.json); null otherwise (tampered, foreign wallet or malformed). Pure; never logs.
     */
    static String sealedWatchPass(byte[] plaintext, String expectedIdentity) {
        if (plaintext == null || plaintext.length == 0 || plaintext.length > 4096) return null;
        Object parsed;
        try {
            parsed = NodeRpcJson.parse(new String(plaintext, StandardCharsets.UTF_8));
        } catch (Throwable t) {
            return null;
        }
        if (!(parsed instanceof Map)) return null;
        Map<?, ?> m = (Map<?, ?>) parsed;
        Long v = asLong(m.get("v"));
        if (v == null || v.longValue() != 1L) return null;
        Object kind = m.get("kind");
        if (!(kind instanceof String) || !"watch-wallet-passphrase".equals(kind)) return null;
        Object pass = m.get("pass");
        Object id = m.get("identity");
        if (!(pass instanceof String) || !(id instanceof String)) return null;
        String p = (String) pass;
        String identity = (String) id;
        if (!isWatchPassphrase(p)) return null;
        if (!validIdentity(identity)) return null;
        if (expectedIdentity == null || !expectedIdentity.equals(identity)) return null;
        return p;
    }

    /** 64 lowercase hex characters (the generated watch-only wallet passphrase shape). */
    static boolean isWatchPassphrase(String s) {
        if (s == null || s.length() != 64) return false;
        for (int i = 0; i < 64; i++) {
            char c = s.charAt(i);
            boolean ok = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
            if (!ok) return false;
        }
        return true;
    }

    // ---------------------------------------------------------------- settings

    /** Parsed run/watch.json. Defaults are the fail-closed disabled state. */
    static final class Settings {
        public boolean valid;
        public boolean watch;
        public boolean auto;
        public boolean alerts;
        public int fallbackSeconds = DEFAULT_FALLBACK_SECS;
        public String boundIdentity = "";
    }

    /**
     * Parse the dashboard-written run/watch.json (WatchSettingsFile::to_json). Unknown keys are
     * ignored; malformed JSON, wrong types, an unsupported version or a missing bound identity
     * fail closed to disabled. The scanner never writes this file.
     */
    static Settings parseWatchSettings(String json) {
        Settings s = new Settings();
        if (json == null || json.isEmpty()) return s;
        Object parsed;
        try {
            parsed = NodeRpcJson.parse(json);
        } catch (Throwable t) {
            return s;
        }
        if (!(parsed instanceof Map)) return s;
        Map<?, ?> o = (Map<?, ?>) parsed;
        Object ver = o.get("version");
        if (ver != null) {
            Long v = asLong(ver);
            if (v == null || v.longValue() != 1L) return s;
        }
        Object so = o.get("settings");
        if (so != null && !(so instanceof Map)) return s;
        if (so instanceof Map) {
            Map<?, ?> sm = (Map<?, ?>) so;
            Object w = sm.get("watch");
            if (w != null && !(w instanceof Boolean)) return s;
            if (w instanceof Boolean) s.watch = ((Boolean) w).booleanValue();
            Object a = sm.get("auto");
            if (a != null && !(a instanceof Boolean)) return s;
            if (a instanceof Boolean) s.auto = ((Boolean) a).booleanValue();
            Object al = sm.get("alerts");
            if (al != null && !(al instanceof Boolean)) return s;
            if (al instanceof Boolean) s.alerts = ((Boolean) al).booleanValue();
            Object fb = sm.get("fallback_seconds");
            if (fb != null) {
                Long f = asU64(fb);
                if (f == null) return s;
                s.fallbackSeconds = normalizeFallback(f.longValue());
            }
        }
        Object bi = o.get("bound_identity");
        if (bi != null && !(bi instanceof String)) return s;
        if (bi instanceof String) s.boundIdentity = ((String) bi).trim();
        s.valid = true;
        if (!s.watch) s.alerts = false;
        if (s.boundIdentity.isEmpty()) {
            s.watch = false;
            s.alerts = false;
        }
        return s;
    }

    // ---------------------------------------------------------------- watch-only process classification

    /**
     * True when a process command line belongs to the isolated read-only watch-only monitor
     * ({@code z0-wallet-rpc --wallet <base>/data/watch/z0-wallet.json --token-file
     * <base>/run/watch-rpc-token ...}), never the signing wallet's RPC/CLI. Used so the hot
     * wallet checks (restore quiesce) never treat the monitor as a signing wallet operation.
     */
    static boolean isWatchRpcCmdline(String[] argv) {
        if (argv == null) return false;
        for (int i = 0; i < argv.length; i++) {
            String a = argv[i] == null ? "" : argv[i];
            if (a.contains("watch-rpc-token")) return true;
            if (a.contains("data/watch/z0-wallet.json") || a.contains("data\\watch\\z0-wallet.json")) return true;
            if (a.endsWith("/data/watch") || a.endsWith("\\data\\watch")) return true;
        }
        return false;
    }

    static boolean isWatchRpcCmdline(List<String> argv) {
        if (argv == null) return false;
        return isWatchRpcCmdline(argv.toArray(new String[0]));
    }

    // ---------------------------------------------------------------- opt-out / identity decision

    /** Outcome of comparing run/watch.json with the watch-wallet material on disk. */
    static final class Decision {
        /** A refresh cycle may run (watching enabled, bound identity valid, watch wallet matches). */
        public boolean watchOn;
        /** The watch wallet file exists and its identity equals the bound identity. */
        public boolean materialReady;
        /** Wipe sealed + watch material (opt-out, disabled settings, corrupt binding, mismatch). */
        public boolean wipe;
        /** Identity mismatch: also POST /api/watch/disable so the stale binding is reset. */
        public boolean identityMismatch;
        public int fallbackSeconds = DEFAULT_FALLBACK_SECS;
        public String identity = "";
        public String reason = "";
    }

    /**
     * Decide what the monitor must do from the persisted settings, the identity derived from
     * the PRIMARY wallet header (data/wallet/z0-wallet.json, the dashboard's basis; "" when the
     * primary wallet or the watch-only wallet header is absent/unreadable) and whether any watch
     * material/sealed secret exists. The watch-only wallet's own header salt is different from
     * the primary wallet's. Missing watch-wallet material while watching is enabled and
     * bound to the same wallet is NOT a wipe (the dashboard is mid-enrolment); a missing sealed
     * file is handled by the caller.
     */
    static Decision decide(String settingsJson, String materialIdentity, boolean hasSealedOrMaterial) {
        Decision d = new Decision();
        Settings s = parseWatchSettings(settingsJson);
        d.fallbackSeconds = normalizeFallback(s.fallbackSeconds);
        d.identity = s.boundIdentity;
        if (!s.valid || !s.watch) {
            d.reason = s.valid ? "monitoring disabled" : "no valid watch settings";
            d.wipe = hasSealedOrMaterial;
            return d;
        }
        if (!validIdentity(s.boundIdentity)) {
            d.reason = "invalid bound identity";
            d.wipe = hasSealedOrMaterial;
            return d;
        }
        String mat = materialIdentity == null ? "" : materialIdentity.trim();
        if (mat.isEmpty()) {
            d.watchOn = true;
            d.materialReady = false;
            d.reason = "watch wallet material missing";
            return d;
        }
        if (!mat.equals(s.boundIdentity)) {
            d.reason = "identity mismatch";
            d.identityMismatch = true;
            d.wipe = true;
            return d;
        }
        d.watchOn = true;
        d.materialReady = true;
        return d;
    }

    // ---------------------------------------------------------------- canonicality / reorg (viewwatch.rs ports)

    /** The minimal scan view verified by {@link #verifyCanonical}. */
    static final class View {
        public String viewLevel = "full";
        public boolean connected;
        public boolean canonical;
        public long nodeHeight;
        public long scanHeight;
        public long lastGoodHeight;
        public String nodeTipHash = "";
        public String scanTipHash = "";
        public String lastGoodHash = "";
    }

    /** A persisted checkpoint: a verified canonical height and block id. */
    static final class Checkpoint {
        public long height;
        public String hash;

        Checkpoint(long height, String hash) {
            this.height = height;
            this.hash = hash == null ? "" : hash;
        }
    }

    /**
     * Port of viewwatch::verify_canonical: returns null when the view is a canonical full-view
     * scan relative to the last checkpoint, otherwise the fail-closed reason.
     */
    static String verifyCanonical(View ins, Checkpoint last) {
        if (ins == null || !"full".equals(ins.viewLevel)) return "full view key is required for a canonical exact scan";
        if (!ins.connected) return "node is disconnected";
        if (!ins.canonical) return "fork/orphaned scan: scanned block is not on the canonical chain";
        if (ins.scanHeight > ins.nodeHeight) {
            return "scan is ahead of the node (scan at " + ins.scanHeight + ", node at " + ins.nodeHeight + ")";
        }
        if (ins.scanTipHash == null || !ins.scanTipHash.equals(ins.nodeTipHash)) {
            return "scan tip hash does not match the node tip at height " + ins.nodeHeight;
        }
        if (last != null) {
            if (ins.scanHeight < last.height) {
                return "scan at " + ins.scanHeight + " is below the last good checkpoint at " + last.height;
            }
            if (ins.scanHeight == last.height && !ins.scanTipHash.equals(last.hash)) {
                return "scan tip hash does not match the last good checkpoint at height " + last.height;
            }
        }
        if (ins.lastGoodHeight > 0) {
            if (ins.scanHeight < ins.lastGoodHeight) {
                return "scan at " + ins.scanHeight + " is below last good height " + ins.lastGoodHeight;
            }
            if (ins.scanHeight == ins.lastGoodHeight && ins.lastGoodHash != null && !ins.lastGoodHash.isEmpty()
                    && !ins.scanTipHash.equals(ins.lastGoodHash)) {
                return "scan tip hash does not match last good hash at height " + ins.lastGoodHeight;
            }
        }
        return null;
    }

    /** Lookup of the node's best-chain block id at a height ("" / null when unavailable). */
    interface HashLookup {
        String idAt(long height);
    }

    /** Result of {@link #selectRollback}. */
    static final class Rollback {
        /** Highest checkpoint that is still on the node's canonical chain, or null. */
        public Checkpoint survivor;
        public long rolledBackBlocks;
        public boolean fullRescan;
        public String reason = "";
    }

    /**
     * Port of viewwatch::rollback_on_reorg: walk the checkpoints from the highest down and
     * return the highest one whose hash still matches the node's canonical chain. Only a
     * verified match is returned; when none matches, fullRescan is true and all checkpoints must
     * be dropped (the scanner then logs "full rescan required" and writes no live snapshot this
     * cycle).
     */
    static Rollback selectRollback(List<Checkpoint> checkpoints, long nodeHeight, HashLookup lookup) {
        Rollback r = new Rollback();
        if (checkpoints == null || checkpoints.isEmpty()) {
            r.reason = "no checkpoints to verify";
            return r;
        }
        long top = 0;
        for (Checkpoint c : checkpoints) {
            if (c.height > top) top = c.height;
        }
        List<Checkpoint> order = new ArrayList<Checkpoint>(checkpoints);
        Collections.sort(order, new Comparator<Checkpoint>() {
            @Override
            public int compare(Checkpoint a, Checkpoint b) {
                if (a.height == b.height) return 0; // stable: slice order kept for equal heights
                return b.height < a.height ? -1 : 1;
            }
        });
        for (Checkpoint cp : order) {
            if (cp.hash == null || cp.hash.isEmpty() || cp.height > nodeHeight) continue;
            String canonical = lookup == null ? null : lookup.idAt(cp.height);
            if (canonical != null && !canonical.isEmpty() && canonical.equals(cp.hash)) {
                long rolled = Math.max(0L, top - cp.height);
                r.survivor = cp;
                r.rolledBackBlocks = rolled;
                r.reason = rolled == 0
                        ? "no rollback needed: checkpoint at height " + cp.height + " is still canonical"
                        : "reorg rolled back " + rolled + " block(s) to the last good checkpoint at height " + cp.height;
                return r;
            }
        }
        r.fullRescan = true;
        r.rolledBackBlocks = top;
        r.reason = "no checkpoint matches the node's canonical chain; full rescan required";
        return r;
    }

    // ---------------------------------------------------------------- JSON number helpers

    /** Integral JSON number as Long (Long, Integer or an integral finite Double), else null. */
    static Long asLong(Object o) {
        if (o instanceof Long) return (Long) o;
        if (o instanceof Integer) return Long.valueOf(((Integer) o).longValue());
        if (o instanceof Double) {
            double d = ((Double) o).doubleValue();
            if (!Double.isNaN(d) && !Double.isInfinite(d) && d == Math.floor(d) && Math.abs(d) <= 9.007199254740992E15) {
                return Long.valueOf((long) d);
            }
        }
        return null;
    }

    /** Exact non-negative integer below 2^53, else null. */
    static Long asU64(Object o) {
        Long v = asLong(o);
        if (v == null) return null;
        long x = v.longValue();
        if (x < 0 || x >= MAX_ATOMS) return null;
        return v;
    }

    /** Exact non-negative atom amount below 2^53, else -1. */
    static long atomsOrFail(Object o) {
        Long v = asU64(o);
        return v == null ? -1L : v.longValue();
    }
}
