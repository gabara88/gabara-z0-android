package com.gabara.z0node;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * v3.2.0 Phase 1: strict typed parsers for the two loopback RPC surfaces the isolated watch-only
 * scanner reads:
 *
 * <ul>
 *   <li>z0d local RPC (127.0.0.1:9930): {@code getinfo} (height + 128-hex tip), {@code getheaders}
 *       ({@code {from,count:1}} → canonical block id at a height);</li>
 *   <li>{@code z0-wallet-rpc} watch-only (127.0.0.1:9941): {@code refresh}, {@code get_height},
 *       {@code get_balance}, {@code get_transfers}, {@code get_reward_account}.</li>
 * </ul>
 *
 * No Android imports. The parser is the same strict reader as NodeRpcJson but with larger bounds
 * for the incoming transfer history (16 MiB, depth 48, 3,000,000 values). Every integer is read
 * as an exact non-negative whole number below 2^53; fractional, negative or out-of-range numbers
 * reject the whole reply (null), so the scanner never sums a guessed or truncated value.
 */
final class WatchRpcJson {
    private WatchRpcJson() {
    }

    static final int MAX_CHARS = 16 * 1024 * 1024;
    static final int MAX_DEPTH = 48;
    static final int MAX_VALUES = 3_000_000;

    static Object parse(String text) {
        return NodeRpcJson.parseWith(text, MAX_CHARS, MAX_DEPTH, MAX_VALUES);
    }

    /** Top-level "result" object of an RPC reply, or null (malformed, RPC error, not an object). */
    @SuppressWarnings("unchecked")
    static Map<String, Object> result(String body) {
        try {
            Object top = parse(body);
            if (!(top instanceof Map)) return null;
            Map<String, Object> m = (Map<String, Object>) top;
            if (m.containsKey("error") && m.get("error") != null) return null;
            Object r = m.get("result");
            if (!(r instanceof Map)) return null;
            return (Map<String, Object>) r;
        } catch (Throwable t) {
            return null;
        }
    }

    /** Short server error text of {@code {"error":"…"}} (never a token or secret; capped). */
    static String errorOf(String body) {
        try {
            Object top = parse(body);
            if (!(top instanceof Map)) return "";
            Object e = ((Map<?, ?>) top).get("error");
            if (!(e instanceof String)) return "";
            String s = ((String) e).trim().replaceAll("[\\p{Cntrl}]+", " ");
            return s.length() > 200 ? s.substring(0, 200) : s;
        } catch (Throwable t) {
            return "";
        }
    }

    /** Exact non-negative whole JSON number below 2^53, else -1. */
    static long u64(Object o) {
        Long v = WatchPolicy.asU64(o);
        return v == null ? -1L : v.longValue();
    }

    static String str(Map<?, ?> m, String k) {
        Object v = m.get(k);
        return v instanceof String ? (String) v : "";
    }

    // ---------------------------------------------------------------- z0d: getinfo / getheaders

    /** z0d getinfo fields used by the scanner (top-level result only). */
    static final class NodeInfo {
        public long height = -1;
        /** 128 lowercase hex tip block id, or "" when missing/invalid. */
        public String tip = "";
        public long finalizedHeight = -1;
        public String chainId = "";
        public String network = "";

        public boolean ok() {
            return height > 0 && WatchPolicy.isValidHash(tip);
        }
    }

    static NodeInfo parseNodeInfo(String body) {
        Map<String, Object> r = result(body);
        if (r == null) return null;
        NodeInfo n = new NodeInfo();
        n.height = u64(r.get("height"));
        Object tip = r.get("tip");
        if (tip instanceof String) {
            String t = ((String) tip).trim();
            if (WatchPolicy.isValidHash(t)) n.tip = t;
        }
        n.finalizedHeight = u64(r.get("finalized_height"));
        n.chainId = str(r, "chain_id");
        n.network = str(r, "network");
        return n;
    }

    /**
     * {@code getstakinginfo.reward_maturity}: the chain's emission reward maturity in blocks,
     * the same maturity the wallet applies to reward notes. 0 ONLY when the reply is a
     * well-formed result that does not report the field (legacy node -> legacy single-kind
     * heuristic); -1 when the reply is missing/unparseable, is an error, or reports an invalid
     * value (negative, fractional, zero or out of range), so callers fail closed instead of
     * guessing a zero maturity. Deliberately NOT getinfo.reward_accounts.maturity_blocks: that
     * is the reward-account credit maturity, which a dev network may set differently.
     */
    static long parseStakingRewardMaturity(String body) {
        Map<String, Object> r = result(body);
        if (r == null) return -1;
        if (!r.containsKey("reward_maturity")) return 0;
        long m = u64(r.get("reward_maturity"));
        return (m > 0 && m <= WatchPolicy.MAX_U32) ? m : -1;
    }

    /** z0d getheaders {from:h,count:1}: canonical best-chain block id at height h. */
    static final class HeadersAt {
        /** True when the reply carried a header whose height is the requested height. */
        public boolean found;
        public long height = -1;
        /** 128 lowercase hex block id at the requested height, or "" when absent/pruned. */
        public String id = "";
        public long tipHeight = -1;
        public String tip = "";

        public boolean ok() {
            return found && WatchPolicy.isValidHash(id);
        }
    }

    static HeadersAt parseHeadersAt(String body, long wantHeight) {
        Map<String, Object> r = result(body);
        if (r == null) return null;
        HeadersAt h = new HeadersAt();
        h.tipHeight = u64(r.get("tip_height"));
        Object tip = r.get("tip");
        if (tip instanceof String && WatchPolicy.isValidHash(((String) tip).trim())) h.tip = ((String) tip).trim();
        Object hdrs = r.get("headers");
        if (!(hdrs instanceof List)) return null;
        List<?> list = (List<?>) hdrs;
        if (list.isEmpty()) return h; // pruned / not available: found stays false
        Object first = list.get(0);
        if (!(first instanceof Map)) return h;
        Map<?, ?> hm = (Map<?, ?>) first;
        long hh = u64(hm.get("height"));
        Object id = hm.get("id");
        if (hh == wantHeight && id instanceof String && WatchPolicy.isValidHash(((String) id).trim())) {
            h.found = true;
            h.height = hh;
            h.id = ((String) id).trim();
        }
        return h;
    }

    // ---------------------------------------------------------------- wallet-rpc: refresh / get_height

    /** {@code refresh} → {"height": scan_tip}. */
    static final class RefreshResult {
        public long height = -1;
    }

    static RefreshResult parseRefresh(String body) {
        Map<String, Object> r = result(body);
        if (r == null) return null;
        RefreshResult x = new RefreshResult();
        x.height = u64(r.get("height"));
        if (x.height < 0) return null;
        return x;
    }

    /** {@code get_height} → height, finalized_height, synced_unix, sync_error. */
    static final class WalletHeight {
        public long height = -1;
        public long finalizedHeight = -1;
        public long syncedUnix = -1;
        /** Null when the last sync succeeded; the short error text otherwise. */
        public String syncError;

        public boolean ok() {
            return height >= 0;
        }
    }

    static WalletHeight parseWalletHeight(String body) {
        Map<String, Object> r = result(body);
        if (r == null) return null;
        WalletHeight w = new WalletHeight();
        w.height = u64(r.get("height"));
        if (w.height < 0) return null;
        w.finalizedHeight = u64(r.get("finalized_height"));
        w.syncedUnix = u64(r.get("synced_unix"));
        Object se = r.get("sync_error");
        if (se instanceof String && !((String) se).isEmpty()) w.syncError = ((String) se);
        return w;
    }

    // ---------------------------------------------------------------- wallet-rpc: get_balance

    /** {@code get_balance} result (watch-only). */
    static final class Balance {
        public long balance = -1;
        public long unlocked = -1;
        public long immature = -1;
        public long confirming = -1;
        public long confirmingAt = -1;
        public long pendingOut = -1;
        public long payableNow = -1;
        public long merging = -1;
        public long height = -1;
        public long finalizedHeight = -1;
        public boolean watchOnly;
        /** by_role totals (miner, development, staking, founder, launch_reserve, received); null when absent. */
        public LinkedHashMap<String, Long> byRole;

        /** True when the reply is a watch-only balance with a valid cursor height. */
        public boolean ok() {
            return watchOnly && balance >= 0 && unlocked >= 0 && immature >= 0 && confirming >= 0 && pendingOut >= 0 && height >= 0;
        }
    }

    static Balance parseBalance(String body) {
        Map<String, Object> r = result(body);
        if (r == null) return null;
        Balance b = new Balance();
        b.balance = u64(r.get("balance"));
        b.unlocked = u64(r.get("unlocked"));
        b.immature = u64(r.get("immature"));
        b.confirming = u64(r.get("confirming"));
        b.pendingOut = u64(r.get("pending_out"));
        b.height = u64(r.get("height"));
        if (b.balance < 0 || b.unlocked < 0 || b.immature < 0 || b.confirming < 0 || b.pendingOut < 0 || b.height < 0) return null;
        b.confirmingAt = optU64(r.get("confirming_at"));
        b.payableNow = optU64(r.get("payable_now"));
        b.merging = optU64(r.get("merging"));
        b.finalizedHeight = optU64(r.get("finalized_height"));
        if (b.confirmingAt == -2 || b.payableNow == -2 || b.merging == -2 || b.finalizedHeight == -2) return null;
        Object wo = r.get("watch_only");
        if (!(wo instanceof Boolean)) return null;
        b.watchOnly = ((Boolean) wo).booleanValue();
        Object br = r.get("by_role");
        if (br instanceof Map) {
            LinkedHashMap<String, Long> m = new LinkedHashMap<String, Long>();
            for (Map.Entry<?, ?> e : ((Map<?, ?>) br).entrySet()) {
                if (!(e.getKey() instanceof String)) return null;
                long v = u64(e.getValue());
                if (v < 0) return null;
                m.put((String) e.getKey(), Long.valueOf(v));
            }
            b.byRole = m;
        } else if (br != null) {
            return null;
        }
        return b;
    }

    /** Optional non-negative whole number: -1 when absent/null, -2 when present but invalid. */
    private static long optU64(Object o) {
        if (o == null) return -1;
        long v = u64(o);
        return v < 0 ? -2 : v;
    }

    // ---------------------------------------------------------------- wallet-rpc: get_transfers

    /** One transfer row ({@code transfers::Transfer::to_json}). */
    static final class Transfer {
        /** "in" | "out". */
        public String type = "";
        public long amount = -1;
        public long fee = -1;
        public long subaddress = -1;
        /** Block height; -1 for unmined outgoing transfers. */
        public long height = -1;
        public long confirmations = -1;
        public boolean isFinal;
        public boolean safe;
        /** payment | miner | development | staking | founder | launch-reserve ("" when unknown). */
        public String kind = "";
        public boolean spent;

        public boolean incoming() {
            return "in".equals(type);
        }
    }

    /** {@code get_transfers} page. */
    static final class TransfersPage {
        public long height = -1;
        public long finalizedHeight = -1;
        public long creditDepth = -1;
        public final List<Transfer> transfers = new ArrayList<Transfer>();
    }

    static TransfersPage parseTransfers(String body) {
        Map<String, Object> r = result(body);
        if (r == null) return null;
        TransfersPage p = new TransfersPage();
        p.height = u64(r.get("height"));
        if (p.height < 0) return null;
        p.finalizedHeight = optU64(r.get("finalized_height"));
        p.creditDepth = optU64(r.get("credit_depth"));
        if (p.finalizedHeight == -2 || p.creditDepth == -2) return null;
        Object list = r.get("transfers");
        if (!(list instanceof List)) return null;
        for (Object o : (List<?>) list) {
            if (!(o instanceof Map)) return null;
            Map<?, ?> m = (Map<?, ?>) o;
            Transfer t = new Transfer();
            String ty = str(m, "type");
            if (!"in".equals(ty) && !"out".equals(ty)) return null;
            t.type = ty;
            t.amount = u64(m.get("amount"));
            t.fee = u64(m.get("fee"));
            t.subaddress = u64(m.get("subaddress"));
            t.confirmations = u64(m.get("confirmations"));
            if (t.amount < 0 || t.fee < 0 || t.confirmations < 0) return null;
            if (t.subaddress < 0) t.subaddress = 0;
            Object h = m.get("height");
            if (h == null) {
                if ("in".equals(ty)) return null; // an incoming note always has a height
                t.height = -1;
            } else {
                t.height = u64(h);
                if (t.height <= 0) return null;
            }
            Object fin = m.get("final");
            Object safe = m.get("safe");
            Object spent = m.get("spent");
            if (!(fin instanceof Boolean) || !(safe instanceof Boolean) || !(spent instanceof Boolean)) return null;
            t.isFinal = ((Boolean) fin).booleanValue();
            t.safe = ((Boolean) safe).booleanValue();
            t.spent = ((Boolean) spent).booleanValue();
            t.kind = str(m, "kind").trim();
            p.transfers.add(t);
        }
        return p;
    }

    // ---------------------------------------------------------------- wallet-rpc: get_reward_account

    /** {@code get_reward_account} unclaimed reward-account diagnostics (never part of the ledger). */
    static final class Rewards {
        public boolean supported;
        public boolean registered;
        public long maturityBlocks = -1;
        public long total = -1;
        public long claimable = -1;
    }

    static Rewards parseRewards(String body) {
        Map<String, Object> r = result(body);
        if (r == null) return null;
        Rewards w = new Rewards();
        Object sup = r.get("supported");
        Object reg = r.get("registered");
        if (!(sup instanceof Boolean) || !(reg instanceof Boolean)) return null;
        w.supported = ((Boolean) sup).booleanValue();
        w.registered = ((Boolean) reg).booleanValue();
        w.maturityBlocks = optU64(r.get("maturity_blocks"));
        w.total = optU64(r.get("total"));
        w.claimable = optU64(r.get("claimable"));
        if (w.total == -2 || w.claimable == -2 || w.maturityBlocks == -2) return null;
        if (w.total < 0) w.total = 0;
        if (w.claimable < 0) w.claimable = 0;
        if (w.maturityBlocks < 0) w.maturityBlocks = 0;
        if (w.claimable > w.total) return null;
        if (w.total >= WatchPolicy.MAX_ATOMS || w.claimable >= WatchPolicy.MAX_ATOMS) return null;
        return w;
    }
}
