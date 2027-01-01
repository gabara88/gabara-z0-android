package com.gabara.z0node;

import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.List;

/**
 * v3.2.0 Phase 1: renders {@code run/watch.snapshot.json} — the strict snapshot contract parsed
 * by the dashboard's {@code acc_parse_watch_snapshot} (dashboard/src/main.rs). Pure Java, exact
 * integer atoms, fixed key order and manual JSON escaping.
 *
 * Required fields: view_level, connected, canonical, node_height, scan_height, node_tip_hash,
 * scan_tip_hash, last_good_height, last_good_hash, snapshot_at, snapshot_expired, lag_reason and
 * the complete ledger object (every ledger field present as an explicit non-negative integer).
 * Additive v3.2.0 Phase 1 fields (all optional for the dashboard parser): bonds_known,
 * bond_cache_at, bond_cache_height, rewards{supported,registered,claimable_atoms,total_atoms},
 * transfers[{type,direction,kind,amount_atoms,fee_atoms,height,confirmations,final,spent}].
 *
 * {@link #render} validates every input before emitting anything: it returns null instead of a
 * partial or invalid snapshot (the scanner then keeps the previous snapshot and retries).
 */
final class WatchSnapshotBuilder {
    private WatchSnapshotBuilder() {
    }

    static final int SNAPSHOT_VERSION = 1;
    /** At most this many recent history entries are exposed (newest first). */
    static final int MAX_TRANSFERS = 100;
    static final int MAX_KIND_CHARS = 32;
    static final int MAX_LAG_REASON_CHARS = 200;

    /** One sanitized recent-history entry (no address, tx id, memo or commitment). */
    static final class HistoryEntry {
        public String type = "in";
        public String direction = "in";
        public String kind = "unknown";
        public long amountAtoms;
        public long feeAtoms;
        public long height;
        public long confirmations;
        public boolean isFinal;
        public boolean spent;
    }

    /** All snapshot inputs. {@link #render} rejects anything missing or inconsistent. */
    static final class Snapshot {
        public String viewLevel = "full";
        public boolean connected;
        public boolean canonical;
        public long nodeHeight;
        public long scanHeight;
        public String nodeTipHash = "";
        public String scanTipHash = "";
        public long lastGoodHeight;
        public String lastGoodHash = "";
        public long snapshotAt;
        public boolean snapshotExpired;
        public String lagReason = "";
        public WatchLedgerBuilder.Ledger ledger;
        public boolean bondsKnown;
        public long bondCacheAt;
        public long bondCacheHeight;
        public WatchRpcJson.Rewards rewards;
        public List<HistoryEntry> transfers;
    }

    /**
     * Lower-case token from [a-z0-9_-] only, capped to maxChars, empty -> fallback. Guarantees a
     * kind/direction can never carry control characters, spaces, quotes, paths or script.
     */
    static String sanitizeToken(String raw, int maxChars, String fallback) {
        StringBuilder sb = new StringBuilder();
        if (raw != null) {
            for (int i = 0; i < raw.length() && sb.length() < maxChars; i++) {
                char c = Character.toLowerCase(raw.charAt(i));
                boolean ok = (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' || c == '_';
                if (ok) sb.append(c);
            }
        }
        return sb.length() == 0 ? fallback : sb.toString();
    }

    /** Build the capped, newest-first, sanitized history from the incoming transfer list. */
    static List<HistoryEntry> historyFrom(List<WatchRpcJson.Transfer> in) {
        List<WatchRpcJson.Transfer> copy = new ArrayList<WatchRpcJson.Transfer>();
        if (in != null) {
            for (WatchRpcJson.Transfer t : in) {
                if (t == null) continue;
                if (t.amount < 0 || t.amount >= WatchPolicy.MAX_ATOMS) continue;
                if (t.fee < 0 || t.fee >= WatchPolicy.MAX_ATOMS) continue;
                if (t.height < 0 || t.height >= WatchPolicy.MAX_ATOMS) continue;
                if (t.confirmations < 0 || t.confirmations >= WatchPolicy.MAX_ATOMS) continue;
                if (!"in".equals(t.type) && !"out".equals(t.type)) continue;
                copy.add(t);
            }
        }
        Collections.sort(copy, new Comparator<WatchRpcJson.Transfer>() {
            @Override
            public int compare(WatchRpcJson.Transfer a, WatchRpcJson.Transfer b) {
                if (a.height == b.height) return 0; // stable
                return a.height > b.height ? -1 : 1; // newest first
            }
        });
        List<HistoryEntry> out = new ArrayList<HistoryEntry>();
        for (int i = 0; i < copy.size() && out.size() < MAX_TRANSFERS; i++) {
            WatchRpcJson.Transfer t = copy.get(i);
            HistoryEntry h = new HistoryEntry();
            h.type = t.type;
            h.direction = t.type;
            h.kind = sanitizeToken(t.kind, MAX_KIND_CHARS, "unknown");
            h.amountAtoms = t.amount;
            h.feeAtoms = t.fee;
            h.height = t.height < 0 ? 0 : t.height;
            h.confirmations = t.confirmations;
            h.isFinal = t.isFinal;
            h.spent = t.spent;
            out.add(h);
        }
        return out;
    }

    /** Live snapshot: node == scan == last good == H2/T2, connected and canonical. */
    static Snapshot live(long height, String tipHash, long snapshotAt, WatchLedgerBuilder.Ledger ledger,
                         boolean bondsKnown, long bondCacheAt, long bondCacheHeight,
                         WatchRpcJson.Rewards rewards, List<WatchRpcJson.Transfer> transfers) {
        Snapshot s = new Snapshot();
        s.viewLevel = "full";
        s.connected = true;
        s.canonical = true;
        s.nodeHeight = height;
        s.scanHeight = height;
        s.nodeTipHash = tipHash == null ? "" : tipHash;
        s.scanTipHash = s.nodeTipHash;
        s.lastGoodHeight = height;
        s.lastGoodHash = s.nodeTipHash;
        s.snapshotAt = snapshotAt;
        s.snapshotExpired = false;
        s.lagReason = "";
        s.ledger = ledger;
        s.bondsKnown = bondsKnown;
        s.bondCacheAt = bondCacheAt;
        s.bondCacheHeight = bondCacheHeight;
        s.rewards = rewards;
        s.transfers = historyFrom(transfers);
        return s;
    }

    /**
     * Catch-up snapshot: the scan is a contiguous canonical prefix of the node best chain.
     * connected=true, canonical=true, node at H2/T2, scan at hscan/idScan, last_good unchanged.
     */
    static Snapshot behind(long nodeHeight, String nodeTipHash, long scanHeight, String scanTipHash,
                           long lastGoodHeight, String lastGoodHash, long snapshotAt, WatchLedgerBuilder.Ledger ledger,
                           boolean bondsKnown, long bondCacheAt, long bondCacheHeight,
                           WatchRpcJson.Rewards rewards, List<WatchRpcJson.Transfer> transfers) {
        Snapshot s = new Snapshot();
        s.viewLevel = "full";
        s.connected = true;
        s.canonical = true;
        s.nodeHeight = nodeHeight;
        s.scanHeight = scanHeight;
        s.nodeTipHash = nodeTipHash == null ? "" : nodeTipHash;
        s.scanTipHash = scanTipHash == null ? "" : scanTipHash;
        s.lastGoodHeight = lastGoodHeight;
        s.lastGoodHash = lastGoodHash == null ? "" : lastGoodHash;
        s.snapshotAt = snapshotAt;
        s.snapshotExpired = false;
        s.lagReason = "";
        s.ledger = ledger;
        s.bondsKnown = bondsKnown;
        s.bondCacheAt = bondCacheAt;
        s.bondCacheHeight = bondCacheHeight;
        s.rewards = rewards;
        s.transfers = historyFrom(transfers);
        return s;
    }

    /**
     * Disconnected snapshot: keeps the last known canonical fields and the last good ledger,
     * snapshot_at = the time of the last successful canonical snapshot (so the status ages),
     * connected=false, canonical = last verified value (true).
     */
    static Snapshot disconnected(long nodeHeight, String nodeTipHash, long scanHeight, String scanTipHash,
                                 long lastGoodHeight, String lastGoodHash, long snapshotAt, WatchLedgerBuilder.Ledger ledger,
                                 boolean bondsKnown, long bondCacheAt, long bondCacheHeight, WatchRpcJson.Rewards rewards) {
        Snapshot s = new Snapshot();
        s.viewLevel = "full";
        s.connected = false;
        s.canonical = true;
        s.nodeHeight = nodeHeight;
        s.scanHeight = scanHeight;
        s.nodeTipHash = nodeTipHash == null ? "" : nodeTipHash;
        s.scanTipHash = scanTipHash == null ? "" : scanTipHash;
        s.lastGoodHeight = lastGoodHeight;
        s.lastGoodHash = lastGoodHash == null ? "" : lastGoodHash;
        s.snapshotAt = snapshotAt;
        s.snapshotExpired = false;
        s.lagReason = "";
        s.ledger = ledger;
        s.bondsKnown = bondsKnown;
        s.bondCacheAt = bondCacheAt;
        s.bondCacheHeight = bondCacheHeight;
        s.rewards = rewards;
        s.transfers = null;
        return s;
    }

    /** Validate a snapshot; returns null when valid, otherwise the first reason. */
    static String validate(Snapshot s, long nowSec) {
        if (s == null) return "no snapshot";
        if (!"full".equals(s.viewLevel) && !"incoming".equals(s.viewLevel) && !"unreadable".equals(s.viewLevel)) {
            return "invalid view_level";
        }
        if (s.nodeHeight <= 0 || s.nodeHeight >= WatchPolicy.MAX_ATOMS) return "invalid node_height";
        if (s.scanHeight <= 0 || s.scanHeight >= WatchPolicy.MAX_ATOMS) return "invalid scan_height";
        if (s.snapshotAt <= 0 || s.snapshotAt >= WatchPolicy.MAX_ATOMS) return "invalid snapshot_at";
        if (nowSec > 0 && s.snapshotAt > nowSec) return "snapshot_at is in the future";
        String nt = s.nodeTipHash == null ? "" : s.nodeTipHash.trim();
        String st = s.scanTipHash == null ? "" : s.scanTipHash.trim();
        if (nt.isEmpty() || st.isEmpty()) return "empty tip hash";
        if ("full".equals(s.viewLevel) && (!WatchPolicy.isValidHash(nt) || !WatchPolicy.isValidHash(st))) {
            return "tip hash is not 128 lowercase hex";
        }
        if (s.lastGoodHeight < 0 || s.lastGoodHeight >= WatchPolicy.MAX_ATOMS) return "invalid last_good_height";
        String lg = s.lastGoodHash == null ? "" : s.lastGoodHash.trim();
        if (s.lastGoodHeight > 0 && !WatchPolicy.isValidHash(lg)) return "invalid last_good_hash";
        if (s.ledger == null || s.ledger.error != null || !WatchLedgerBuilder.ledgerWithinBounds(s.ledger)) return "invalid ledger";
        if (s.connected && s.canonical && s.scanHeight > s.nodeHeight) return "scan ahead of node";
        if (s.connected && s.scanHeight == s.nodeHeight && !st.equals(nt)) return "scan tip hash differs from node tip";
        if (s.bondCacheAt < 0 || s.bondCacheAt >= WatchPolicy.MAX_ATOMS) return "invalid bond_cache_at";
        if (s.bondCacheHeight < 0 || s.bondCacheHeight >= WatchPolicy.MAX_ATOMS) return "invalid bond_cache_height";
        if (s.rewards != null) {
            if (s.rewards.total < 0 || s.rewards.claimable < 0 || s.rewards.claimable > s.rewards.total) return "invalid rewards";
            if (s.rewards.total >= WatchPolicy.MAX_ATOMS) return "invalid rewards";
        }
        if (s.transfers != null) {
            if (s.transfers.size() > MAX_TRANSFERS) return "too many transfers";
            for (HistoryEntry h : s.transfers) {
                if (h == null) return "invalid transfer";
                if (!"in".equals(h.type) && !"out".equals(h.type)) return "invalid transfer type";
                if (h.amountAtoms < 0 || h.amountAtoms >= WatchPolicy.MAX_ATOMS) return "invalid transfer amount";
                if (h.feeAtoms < 0 || h.feeAtoms >= WatchPolicy.MAX_ATOMS) return "invalid transfer fee";
                if (h.height < 0 || h.height >= WatchPolicy.MAX_ATOMS) return "invalid transfer height";
                if (h.confirmations < 0 || h.confirmations >= WatchPolicy.MAX_ATOMS) return "invalid transfer confirmations";
            }
        }
        return null;
    }

    /**
     * Render the snapshot JSON, or null when the inputs are invalid or the snapshot would be
     * future-dated. {@code nowSec <= 0} skips the future-date check (callers pass the device
     * wall clock the dashboard uses).
     */
    static String render(Snapshot s, long nowSec) {
        if (validate(s, nowSec) != null) return null;
        StringBuilder o = new StringBuilder(1024);
        o.append("{\"version\":").append(SNAPSHOT_VERSION);
        o.append(",\"view_level\":").append(jstr(s.viewLevel));
        o.append(",\"connected\":").append(s.connected);
        o.append(",\"canonical\":").append(s.canonical);
        o.append(",\"node_height\":").append(s.nodeHeight);
        o.append(",\"scan_height\":").append(s.scanHeight);
        o.append(",\"node_tip_hash\":").append(jstr(s.nodeTipHash.trim()));
        o.append(",\"scan_tip_hash\":").append(jstr(s.scanTipHash.trim()));
        o.append(",\"last_good_height\":").append(s.lastGoodHeight);
        o.append(",\"last_good_hash\":").append(jstr(s.lastGoodHash == null ? "" : s.lastGoodHash.trim()));
        o.append(",\"snapshot_at\":").append(s.snapshotAt);
        o.append(",\"snapshot_expired\":").append(s.snapshotExpired);
        o.append(",\"lag_reason\":").append(jstr(cleanLag(s.lagReason)));
        WatchLedgerBuilder.Ledger l = s.ledger;
        o.append(",\"ledger\":{\"spendable_atoms\":").append(l.spendableAtoms);
        o.append(",\"immature_atoms\":").append(l.immatureAtoms);
        o.append(",\"bonded_atoms\":").append(l.bondedAtoms);
        o.append(",\"bond_count\":").append(l.bondCount);
        o.append(",\"pending_change_atoms\":").append(l.pendingChangeAtoms);
        o.append(",\"pending_out_atoms\":").append(l.pendingOutAtoms);
        o.append(",\"deposits_atoms\":").append(l.depositsAtoms);
        o.append(",\"mining_rewards_atoms\":").append(l.miningRewardsAtoms);
        o.append(",\"staking_rewards_atoms\":").append(l.stakingRewardsAtoms);
        o.append(",\"mining_rewards_immature_atoms\":").append(l.miningRewardsImmatureAtoms);
        o.append(",\"staking_rewards_immature_atoms\":").append(l.stakingRewardsImmatureAtoms);
        o.append(",\"note_count\":").append(l.noteCount).append('}');
        o.append(",\"bonds_known\":").append(s.bondsKnown);
        o.append(",\"bond_cache_at\":").append(s.bondsKnown ? s.bondCacheAt : 0);
        o.append(",\"bond_cache_height\":").append(s.bondsKnown ? s.bondCacheHeight : 0);
        if (s.rewards == null) {
            o.append(",\"rewards\":null");
        } else {
            o.append(",\"rewards\":{\"supported\":").append(s.rewards.supported);
            o.append(",\"registered\":").append(s.rewards.registered);
            o.append(",\"claimable_atoms\":").append(s.rewards.claimable);
            o.append(",\"total_atoms\":").append(s.rewards.total).append('}');
        }
        o.append(",\"transfers\":[");
        if (s.transfers != null) {
            for (int i = 0; i < s.transfers.size(); i++) {
                HistoryEntry h = s.transfers.get(i);
                if (i > 0) o.append(',');
                o.append("{\"type\":").append(jstr(h.type));
                o.append(",\"direction\":").append(jstr(sanitizeToken(h.direction, 16, h.type)));
                o.append(",\"kind\":").append(jstr(sanitizeToken(h.kind, MAX_KIND_CHARS, "unknown")));
                o.append(",\"amount_atoms\":").append(h.amountAtoms);
                o.append(",\"fee_atoms\":").append(h.feeAtoms);
                o.append(",\"height\":").append(h.height);
                o.append(",\"confirmations\":").append(h.confirmations);
                o.append(",\"final\":").append(h.isFinal);
                o.append(",\"spent\":").append(h.spent).append('}');
            }
        }
        o.append("]}");
        return o.toString();
    }

    private static String cleanLag(String raw) {
        if (raw == null) return "";
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < raw.length() && sb.length() < MAX_LAG_REASON_CHARS; i++) {
            char c = raw.charAt(i);
            if (c >= 0x20 && c != 0x7f) sb.append(c);
        }
        return sb.toString();
    }

    /** JSON string literal (quotes, backslash and control characters escaped). */
    static String jstr(String s) {
        if (s == null) return "\"\"";
        StringBuilder sb = new StringBuilder(s.length() + 2);
        sb.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '"': sb.append("\\\""); break;
                case '\\': sb.append("\\\\"); break;
                case '\n': sb.append("\\n"); break;
                case '\r': sb.append("\\r"); break;
                case '\t': sb.append("\\t"); break;
                default:
                    if (c < 0x20 || c == 0x7f) sb.append(String.format("\\u%04x", (int) c));
                    else sb.append(c);
            }
        }
        sb.append('"');
        return sb.toString();
    }
}
