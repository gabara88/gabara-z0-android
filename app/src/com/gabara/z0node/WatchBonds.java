package com.gabara.z0node;

import java.util.Map;

/**
 * v3.2.0 Phase 1: parser for the separately verified bond cache {@code run/wallet.bonds.json}
 * ({"at": unix, "out": "<text of z0-wallet bonds>"}) written only by the dashboard when the
 * official {@code z0-wallet bonds} CLI job exits 0. The full view key cannot see staking claim
 * notes or bond ownership (the public getbonds registry has no owner field), so the scanner
 * takes bonded_atoms / bond_count / staking_rewards_atoms from this cache and reports honest
 * provenance (bonds_known, bond_cache_at, bond_cache_height); when the cache is absent,
 * unreadable or malformed those figures are withheld by the dashboard, never shown as zero.
 *
 * Pure Java, exact integer atoms (8 decimals), no Android imports.
 */
final class WatchBonds {
    private WatchBonds() {
    }

    static final long UNIT_ATOMS = 100_000_000L;
    /** Exact 100 Z0 bond denomination (autobond::BOND_ATOMS). */
    static final long BOND_100_ATOMS = 100L * UNIT_ATOMS;
    /** Log-warning thresholds only: the cache is flagged as old/behind the node in the scanner log. */
    static final long MAX_CACHE_AGE_SECS = 30L * 60L;
    static final long MAX_CACHE_LAG_BLOCKS = 256L;

    /** Parsed bond cache. Defaults are the "cache absent/unusable" state. */
    static final class Bonds {
        public boolean cacheValid;
        public long at;
        public boolean hasHeader;
        public long headerHeight;
        public long headerEpoch;
        public boolean noBondsSeen;
        /** Bond rows parsed (#i ...). */
        public int count;
        public long sumAtoms;
        public long count100;
        /** Sum of the cumulative "claims N (X Z0)" amounts found by the signing wallet. */
        public long claimedAtoms;
        public long claimedCount;
        /** Lines starting with '#' that did not parse as a bond row. */
        public int badRows;
        public boolean parsedAll;

        /**
         * True when the cache is a complete, parseable signed-wallet view (a header, an explicit
         * "no bonds" line or at least one bond row, and no unparsed bond rows). Absent,
         * corrupt, truncated or partly unparsed caches are NOT known: the dashboard then
         * withholds the bond-derived figures instead of showing them as zero.
         */
        public boolean known() {
            return cacheValid && parsedAll && (hasHeader || noBondsSeen || count > 0);
        }

        public boolean usable() {
            return cacheValid && parsedAll && (hasHeader || noBondsSeen || count > 0);
        }
    }

    /**
     * Exact atoms from a decimal Z0 amount ("<digits>[.<1..8 digits>]"), commas ignored (the CLI
     * groups thousands). Returns -1 for signs, exponents, >8 decimals, empty parts, non-digits
     * or values >= 2^53. Never rounds.
     */
    static long parseAtoms(String s) {
        if (s == null) return -1L;
        String t = s.trim().replace(",", "");
        if (t.isEmpty() || t.length() > 24) return -1L;
        int dot = t.indexOf('.');
        String ip = dot >= 0 ? t.substring(0, dot) : t;
        String fp = dot >= 0 ? t.substring(dot + 1) : "";
        if (ip.isEmpty() || ip.length() > 14) return -1L;
        for (int i = 0; i < ip.length(); i++) {
            if (ip.charAt(i) < '0' || ip.charAt(i) > '9') return -1L;
        }
        if (dot >= 0) {
            if (fp.isEmpty() || fp.length() > 8) return -1L;
            for (int i = 0; i < fp.length(); i++) {
                if (fp.charAt(i) < '0' || fp.charAt(i) > '9') return -1L;
            }
        }
        long whole;
        try {
            whole = Long.parseLong(ip);
        } catch (NumberFormatException e) {
            return -1L;
        }
        if (whole > (WatchPolicy.MAX_ATOMS - 1) / UNIT_ATOMS) return -1L;
        long atoms = whole * UNIT_ATOMS;
        if (!fp.isEmpty()) {
            long frac = Long.parseLong(fp);
            for (int i = fp.length(); i < 8; i++) frac *= 10L;
            atoms += frac;
        }
        if (atoms < 0 || atoms >= WatchPolicy.MAX_ATOMS) return -1L;
        return atoms;
    }

    /** Parse run/wallet.bonds.json. Never returns null: an absent/garbage cache is a cacheValid=false result. */
    static Bonds parse(String cacheJson) {
        Bonds b = new Bonds();
        if (cacheJson == null || cacheJson.isEmpty()) return b;
        Object parsed;
        try {
            parsed = NodeRpcJson.parse(cacheJson);
        } catch (Throwable t) {
            return b;
        }
        if (!(parsed instanceof Map)) return b;
        Map<?, ?> m = (Map<?, ?>) parsed;
        Object outO = m.get("out");
        if (!(outO instanceof String)) return b;
        String out = (String) outO;
        if (out.trim().isEmpty()) return b;
        long at = WatchRpcJson.u64(m.get("at"));
        b.at = at < 0 ? 0 : at;
        parseText(out, b);
        b.cacheValid = true;
        b.parsedAll = b.badRows == 0;
        return b;
    }

    /** Parse the official {@code z0-wallet bonds} text into {@code b} (rows, header, claims). */
    static void parseText(String out, Bonds b) {
        if (out == null) return;
        String[] lines = out.split("\n", -1);
        for (int li = 0; li < lines.length; li++) {
            String t = lines[li].trim();
            if (t.isEmpty()) continue;
            if (t.startsWith("#")) {
                if (!parseRow(t, b)) b.badRows++;
                continue;
            }
            if (!b.hasHeader && t.startsWith("height ") && t.contains("epoch ")) {
                long h = digitsAfter(t, "height ");
                long e = digitsAfter(t, "epoch ");
                if (h > 0) {
                    b.hasHeader = true;
                    b.headerHeight = h;
                    b.headerEpoch = e > 0 ? e : 0;
                }
                continue;
            }
            if (t.equals("no bonds") || t.equals("no bonds.")) {
                b.noBondsSeen = true;
                continue;
            }
            // "note: …" and other free text lines are ignored (the CLI prints proof notices).
        }
    }

    private static long digitsAfter(String line, String marker) {
        int i = line.indexOf(marker);
        if (i < 0) return -1L;
        i += marker.length();
        while (i < line.length() && line.charAt(i) == ' ') i++;
        int s = i;
        while (i < line.length() && line.charAt(i) >= '0' && line.charAt(i) <= '9') i++;
        if (i == s || i - s > 18) return -1L;
        try {
            return Long.parseLong(line.substring(s, i));
        } catch (NumberFormatException e) {
            return -1L;
        }
    }

    /**
     * One bond row: {@code #<i> <amount> Z0 open|term ... claims N (X Z0) missed M ...}. The
     * index digits, the exact denomination and the cumulative claims must all parse; anything
     * else is a malformed row (badRows++ so the cache is not trusted).
     */
    private static boolean parseRow(String line, Bonds b) {
        int i = 0;
        while (i < line.length() && line.charAt(i) == '#') i++;
        int start = i;
        while (i < line.length() && line.charAt(i) >= '0' && line.charAt(i) <= '9') i++;
        if (i == start) return false;
        // amount token
        while (i < line.length() && line.charAt(i) == ' ') i++;
        int a0 = i;
        while (i < line.length() && line.charAt(i) != ' ' && line.charAt(i) != '\t') i++;
        if (i == a0) return false;
        long atoms = parseAtoms(line.substring(a0, i));
        if (atoms < 0) return false;
        String[] rest = line.substring(i).trim().split("\\s+");
        if (rest.length < 2) return false;
        if (!"Z0".equals(rest[0])) return false;
        String kind = rest[1];
        if (!"open".equals(kind) && !"term".equals(kind)) return false;
        // claims N (X Z0)
        int ci = line.indexOf("claims ");
        if (ci < 0) return false;
        int p = ci + "claims ".length();
        int n0 = p;
        while (p < line.length() && line.charAt(p) >= '0' && line.charAt(p) <= '9') p++;
        if (p == n0 || p - n0 > 12) return false;
        long claims;
        try {
            claims = Long.parseLong(line.substring(n0, p));
        } catch (NumberFormatException e) {
            return false;
        }
        while (p < line.length() && line.charAt(p) == ' ') p++;
        if (p >= line.length() || line.charAt(p) != '(') return false;
        p++;
        int x0 = p;
        while (p < line.length() && line.charAt(p) != ')') p++;
        if (p >= line.length()) return false;
        String inner = line.substring(x0, p).trim();
        if (inner.endsWith(" Z0")) inner = inner.substring(0, inner.length() - 3).trim();
        else if (inner.endsWith("Z0")) inner = inner.substring(0, inner.length() - 2).trim();
        long claimed = parseAtoms(inner);
        if (claimed < 0) return false;
        if (b.sumAtoms > WatchPolicy.MAX_ATOMS - 1 - atoms) return false;
        if (b.claimedAtoms > WatchPolicy.MAX_ATOMS - 1 - claimed) return false;
        b.count++;
        b.sumAtoms += atoms;
        if (atoms == BOND_100_ATOMS) b.count100++;
        b.claimedCount += claims;
        b.claimedAtoms += claimed;
        return true;
    }

    /**
     * Why the cache is stale at this node height: older than 30 minutes or its header more than
     * 256 blocks from the node tip. WatchScanner logs the reason and treats the cache as NOT
     * known (bond figures withheld as Unavailable, like an absent/unparseable cache).
     * Returns "" when fresh enough.
     */
    static String staleReason(Bonds b, long nowSec, long nodeHeight) {
        if (b == null || !b.cacheValid) return "";
        if (b.at <= 0) return "bond cache has no timestamp";
        if (nowSec > b.at && nowSec - b.at > MAX_CACHE_AGE_SECS) {
            return "bond cache is " + ((nowSec - b.at) / 60L) + " min old";
        }
        if (b.hasHeader && b.headerHeight > 0 && nodeHeight > 0) {
            long lag = nodeHeight - b.headerHeight;
            if (lag > MAX_CACHE_LAG_BLOCKS || -lag > MAX_CACHE_LAG_BLOCKS) {
                return "bond cache height " + b.headerHeight + " differs from node height " + nodeHeight;
            }
        }
        return "";
    }
}
