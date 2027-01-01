package com.gabara.z0node;

import java.io.File;
import java.io.FileOutputStream;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;

import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpHandler;
import com.sun.net.httpserver.HttpServer;

/**
 * Host tests for the pure-Java helpers of v3.2.0 Phase 1 (live balances while locked):
 * WatchPolicy (identity, settings, opt-out decision, watch-only argv, canonical/reorg ports,
 * backoff), WatchRpcJson (strict typed parsers for z0d getinfo/getheaders and watch-only
 * wallet-rpc refresh/get_height/get_balance/get_transfers/get_reward_account), WatchBonds
 * (run/wallet.bonds.json + claims), WatchLedgerBuilder (exact-atom mapping + cross-checks),
 * WatchSnapshotBuilder (golden snapshot accepted by the dashboard's acc_parse_watch_snapshot,
 * behind/disconnected variants, sanitized history) and WatchRpcClient (loopback HTTP against a
 * java.net.HttpServer stub). No Android imports. Run with tests/host/run_java_tests.sh.
 */
public class WatchHelpersTest {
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

    static String hash(long a, long b) {
        return String.format("%064x%064x", a, b);
    }

    // ------------------------------------------------------------------ WatchPolicy: identity

    static void testIdentity() {
        eq("identity vector z0-main/salt123 (SHA-256 basis, first 32 hex)",
                "z0w1:cf80273825b8f885ff33e362428812c8",
                WatchPolicy.identityFromWalletHeader("{\"format\":\"z0-wallet\",\"network\":\"z0-main\",\"salt\":\"salt123\",\"version\":2}"));
        eq("identity vector without network (empty network in the basis)",
                "z0w1:bf80a1819d61c53356514507ece4f362",
                WatchPolicy.identityFromWalletHeader("{\"format\":\"z0-wallet\",\"salt\":\"salt123\",\"version\":2}"));
        eq("identity trims salt and network like wallet.rs",
                "z0w1:cf80273825b8f885ff33e362428812c8",
                WatchPolicy.identityFromWalletHeader("{\"format\":\"z0-wallet\",\"network\":\" z0-main \",\"salt\":\" salt123 \",\"version\":2}"));
        eq("identity accepts an integral version written as 2.0",
                "z0w1:cf80273825b8f885ff33e362428812c8",
                WatchPolicy.identityFromWalletHeader("{\"format\":\"z0-wallet\",\"network\":\"z0-main\",\"salt\":\"salt123\",\"version\":2.0}"));
        eq("identity ignores unknown header fields",
                "z0w1:cf80273825b8f885ff33e362428812c8",
                WatchPolicy.identityFromWalletHeader("{\"extra\":{\"version\":9},\"format\":\"z0-wallet\",\"network\":\"z0-main\",\"salt\":\"salt123\",\"version\":2}"));
        eq("wrong format -> empty identity", "", WatchPolicy.identityFromWalletHeader("{\"format\":\"z0-watch\",\"network\":\"z0-main\",\"salt\":\"salt123\",\"version\":2}"));
        eq("version 1 -> empty identity", "", WatchPolicy.identityFromWalletHeader("{\"format\":\"z0-wallet\",\"network\":\"z0-main\",\"salt\":\"salt123\",\"version\":1}"));
        eq("version 3 -> empty identity", "", WatchPolicy.identityFromWalletHeader("{\"format\":\"z0-wallet\",\"network\":\"z0-main\",\"salt\":\"salt123\",\"version\":3}"));
        eq("version as string -> empty identity", "", WatchPolicy.identityFromWalletHeader("{\"format\":\"z0-wallet\",\"network\":\"z0-main\",\"salt\":\"salt123\",\"version\":\"2\"}"));
        eq("missing salt -> empty identity", "", WatchPolicy.identityFromWalletHeader("{\"format\":\"z0-wallet\",\"network\":\"z0-main\",\"version\":2}"));
        eq("empty salt -> empty identity", "", WatchPolicy.identityFromWalletHeader("{\"format\":\"z0-wallet\",\"network\":\"z0-main\",\"salt\":\"   \",\"version\":2}"));
        eq("salt longer than 128 chars -> empty identity", "", WatchPolicy.identityFromWalletHeader("{\"format\":\"z0-wallet\",\"network\":\"z0-main\",\"salt\":\"" + repeat('a', 129) + "\",\"version\":2}"));
        eq("null header -> empty identity", "", WatchPolicy.identityFromWalletHeader(null));
        eq("empty header -> empty identity", "", WatchPolicy.identityFromWalletHeader(""));
        eq("garbage header -> empty identity", "", WatchPolicy.identityFromWalletHeader("{not json"));
        eq("array header -> empty identity", "", WatchPolicy.identityFromWalletHeader("[]"));

        // Header-prefix reader used for the watch-only wallet file (its ciphertext can exceed any
        // fixed parse bound): same identity from the leading public header fields.
        String realPrefix = "{\"format\":\"z0-wallet\",\"version\":2,\"network\":\"z0-main\",\"kdf\":\"argon2id-v19\",\"m_cost_kib\":65536,\"t_cost\":3,\"p_cost\":1,\"salt\":\"salt123\",\"nonce\":\"000102030405060708090a0b\",\"ciphertext\":\"" + repeat('a', 2000) + "\"}";
        eq("identity prefix: real-shaped wallet header", "z0w1:cf80273825b8f885ff33e362428812c8", WatchPolicy.identityFromWalletHeaderPrefix(realPrefix));
        eq("identity prefix: version 2.0 accepted", "z0w1:cf80273825b8f885ff33e362428812c8",
                WatchPolicy.identityFromWalletHeaderPrefix("{\"format\":\"z0-wallet\",\"version\":2.0,\"network\":\"z0-main\",\"salt\":\"salt123\"}"));
        eq("identity prefix: truncated before salt -> empty", "", WatchPolicy.identityFromWalletHeaderPrefix("{\"format\":\"z0-wallet\",\"version\":2,\"network\":\"z0-main\",\"kdf\":\"arg"));
        eq("identity prefix: wrong format -> empty", "", WatchPolicy.identityFromWalletHeaderPrefix("{\"format\":\"other\",\"version\":2,\"network\":\"z0-main\",\"salt\":\"salt123\"}"));
        eq("identity prefix: version 1 -> empty", "", WatchPolicy.identityFromWalletHeaderPrefix("{\"format\":\"z0-wallet\",\"version\":1,\"network\":\"z0-main\",\"salt\":\"salt123\"}"));
        eq("identity prefix: non-numeric version -> empty", "", WatchPolicy.identityFromWalletHeaderPrefix("{\"format\":\"z0-wallet\",\"version\":\"two\",\"network\":\"z0-main\",\"salt\":\"salt123\"}"));
        eq("identity prefix: null/empty -> empty", "", WatchPolicy.identityFromWalletHeaderPrefix(null) + WatchPolicy.identityFromWalletHeaderPrefix(""));

        // Sealed ViewVault envelope (written by the watchEnrol bridge method).
        String sealed = "{\"v\":1,\"kind\":\"watch-wallet-passphrase\",\"pass\":\"" + repeat('a', 64) + "\",\"identity\":\"" + ID + "\",\"fingerprint\":\"abcd1234\"}";
        eq("sealed envelope: valid passphrase returned for the bound identity", repeat('a', 64), WatchPolicy.sealedWatchPass(sealed.getBytes(java.nio.charset.StandardCharsets.UTF_8), ID));
        eq("sealed envelope: foreign identity -> null", null, WatchPolicy.sealedWatchPass(sealed.getBytes(java.nio.charset.StandardCharsets.UTF_8), "z0w1:ffffffffffffffffffffffffffffffff"));
        eq("sealed envelope: wrong kind -> null", null, WatchPolicy.sealedWatchPass(sealed.replace("watch-wallet-passphrase", "wallet-passphrase").getBytes(java.nio.charset.StandardCharsets.UTF_8), ID));
        eq("sealed envelope: wrong version -> null", null, WatchPolicy.sealedWatchPass(sealed.replace("\"v\":1", "\"v\":2").getBytes(java.nio.charset.StandardCharsets.UTF_8), ID));
        eq("sealed envelope: uppercase passphrase -> null", null, WatchPolicy.sealedWatchPass(sealed.replace(repeat('a', 64), repeat('A', 64)).getBytes(java.nio.charset.StandardCharsets.UTF_8), ID));
        eq("sealed envelope: short passphrase -> null", null, WatchPolicy.sealedWatchPass(("{\"v\":1,\"kind\":\"watch-wallet-passphrase\",\"pass\":\"abc\",\"identity\":\"" + ID + "\"}").getBytes(java.nio.charset.StandardCharsets.UTF_8), ID));
        check("sealed envelope: garbage/null -> null", WatchPolicy.sealedWatchPass("not json".getBytes(java.nio.charset.StandardCharsets.UTF_8), ID) == null && WatchPolicy.sealedWatchPass(null, ID) == null);

        // NodeRpcJson.Info carries the top-level tip (128 hex) used by the NodeService sample.
        NodeRpcJson.Info niReal = NodeRpcJson.parseInfo("{\"result\":{\"anchors\":[{\"tip\":\"nested\"}],\"height\":5,\"tip\":\"" + hash(1, 2) + "\"}}");
        check("NodeRpcJson.Info: top-level 128-hex tip parsed", niReal != null && hash(1, 2).equals(niReal.tip));
        NodeRpcJson.Info niBad = NodeRpcJson.parseInfo("{\"result\":{\"height\":5,\"tip\":\"abc\"}}");
        check("NodeRpcJson.Info: invalid tip leaves tip empty", niBad != null && "".equals(niBad.tip));
        check("NodeRpcJson.Info: null tip leaves empty", NodeRpcJson.parseInfo("{\"result\":{\"height\":5,\"tip\":null}}") != null && "".equals(NodeRpcJson.parseInfo("{\"result\":{\"height\":5,\"tip\":null}}").tip));
        check("NodeRpcJson.Info: missing tip leaves empty", "".equals(NodeRpcJson.parseInfo("{\"result\":{\"height\":5}}").tip));

        check("validIdentity accepts z0w1: + 32 lowercase hex", WatchPolicy.validIdentity("z0w1:cf80273825b8f885ff33e362428812c8"));
        check("validIdentity rejects 31 hex", !WatchPolicy.validIdentity("z0w1:cf80273825b8f885ff33e362428812c"));
        check("validIdentity rejects 33 hex", !WatchPolicy.validIdentity("z0w1:cf80273825b8f885ff33e362428812c8a"));
        check("validIdentity rejects uppercase", !WatchPolicy.validIdentity("z0w1:CF80273825b8f885ff33e362428812c8"));
        check("validIdentity rejects a missing prefix", !WatchPolicy.validIdentity("cf80273825b8f885ff33e362428812c8"));
        check("validIdentity rejects null/empty", !WatchPolicy.validIdentity(null) && !WatchPolicy.validIdentity(""));

        check("isValidHash accepts 128 lowercase hex", WatchPolicy.isValidHash(hash(1, 2)));
        check("isValidHash rejects 127 chars", !WatchPolicy.isValidHash(hash(1, 2).substring(1)));
        check("isValidHash rejects uppercase", !WatchPolicy.isValidHash(hash(0xabc, 0xdef).toUpperCase()));
        check("isValidHash rejects non-hex", !WatchPolicy.isValidHash(repeat('g', 128)));
        check("isValidHash rejects null/empty", !WatchPolicy.isValidHash(null) && !WatchPolicy.isValidHash(""));
    }

    static String repeat(char c, int n) {
        StringBuilder sb = new StringBuilder(n);
        for (int i = 0; i < n; i++) sb.append(c);
        return sb.toString();
    }

    // ------------------------------------------------------------------ WatchPolicy: settings / decide

    static final String ID = "z0w1:0123456789abcdef0123456789abcdef";

    static String settingsJson(boolean watch, int fallback, String bound) {
        return "{\"version\":1,\"settings\":{\"watch\":" + watch + ",\"auto\":false,\"fallback_seconds\":" + fallback
                + ",\"alerts\":false,\"background_permission\":false},\"bound_identity\":\"" + bound
                + "\",\"enrolled_at\":1700000000,\"secret_accessible\":" + watch + ",\"unlock_until\":1700000060}";
    }

    static void testSettingsAndDecide() {
        WatchPolicy.Settings en = WatchPolicy.parseWatchSettings(settingsJson(true, 60, ID));
        check("watch settings: enabled parses valid", en.valid && en.watch);
        eq("watch settings: bound identity", ID, en.boundIdentity);
        eq("watch settings: fallback 60", 60, en.fallbackSeconds);
        check("watch settings: auto/alerts default off", !en.auto && !en.alerts);

        WatchPolicy.Settings dis = WatchPolicy.parseWatchSettings(settingsJson(false, 45, ID));
        check("watch settings: disabled is valid but not watching", dis.valid && !dis.watch);
        eq("watch settings: fallback 45 kept", 45, dis.fallbackSeconds);

        eq("watch settings: fallback 5 clamps to 30", 30, WatchPolicy.parseWatchSettings(settingsJson(true, 5, ID)).fallbackSeconds);
        eq("watch settings: fallback 9999 clamps to 600", 600, WatchPolicy.parseWatchSettings(settingsJson(true, 9999, ID)).fallbackSeconds);
        eq("watch settings: fallback 0 normalizes to 60", 60, WatchPolicy.parseWatchSettings(settingsJson(true, 0, ID)).fallbackSeconds);
        check("watch settings: fallback 60 -> effective 60", WatchPolicy.effectiveFallbackSecs(60) == 60);
        check("watch settings: fallback 200 -> effective 150", WatchPolicy.effectiveFallbackSecs(200) == 150);
        check("watch settings: fallback 600 -> effective 150", WatchPolicy.effectiveFallbackSecs(600) == 150);
        check("watch settings: fallback 30 -> effective 30", WatchPolicy.effectiveFallbackSecs(30) == 30);
        eq("normalizeFallback(0)", 60, WatchPolicy.normalizeFallback(0));
        eq("normalizeFallback(29)", 30, WatchPolicy.normalizeFallback(29));

        check("watch settings: missing bound identity disables watching", !WatchPolicy.parseWatchSettings(settingsJson(true, 60, "")).watch);
        check("watch settings: missing bound identity fails valid=false? no: valid but disabled", WatchPolicy.parseWatchSettings(settingsJson(true, 60, "")).valid);
        check("watch settings: corrupt JSON fails closed", !WatchPolicy.parseWatchSettings("{oops").valid && !WatchPolicy.parseWatchSettings("{oops").watch);
        check("watch settings: null/missing fails closed", !WatchPolicy.parseWatchSettings(null).valid);
        check("watch settings: array JSON fails closed", !WatchPolicy.parseWatchSettings("[]").valid);
        check("watch settings: version 2 is unsupported", !WatchPolicy.parseWatchSettings("{\"version\":2,\"settings\":{\"watch\":true},\"bound_identity\":\"" + ID + "\"}").valid);
        check("watch settings: wrong watch type fails closed", !WatchPolicy.parseWatchSettings("{\"version\":1,\"settings\":{\"watch\":\"yes\"},\"bound_identity\":\"" + ID + "\"}").valid);
        check("watch settings: wrong fallback type fails closed", !WatchPolicy.parseWatchSettings("{\"version\":1,\"settings\":{\"watch\":true,\"fallback_seconds\":\"60\"},\"bound_identity\":\"" + ID + "\"}").valid);
        check("watch settings: negative fallback fails closed", !WatchPolicy.parseWatchSettings("{\"version\":1,\"settings\":{\"watch\":true,\"fallback_seconds\":-1},\"bound_identity\":\"" + ID + "\"}").valid);
        check("watch settings: settings not an object fails closed", !WatchPolicy.parseWatchSettings("{\"version\":1,\"settings\":[],\"bound_identity\":\"" + ID + "\"}").valid);
        WatchPolicy.Settings auto = WatchPolicy.parseWatchSettings("{\"settings\":{\"watch\":true,\"auto\":true,\"alerts\":true},\"bound_identity\":\"" + ID + "\"}");
        check("watch settings: auto/alerts true parse when watching", auto.valid && auto.watch && auto.auto && auto.alerts);
        WatchPolicy.Settings offAlerts = WatchPolicy.parseWatchSettings("{\"settings\":{\"watch\":false,\"auto\":true,\"alerts\":true},\"bound_identity\":\"" + ID + "\"}");
        check("watch settings: disabled enrolment never keeps alerts", offAlerts.valid && !offAlerts.watch && !offAlerts.alerts && offAlerts.auto);

        // decide(): opt-out / identity / material states
        WatchPolicy.Decision d = WatchPolicy.decide(settingsJson(true, 60, ID), ID, true);
        check("decide: enabled + matching material -> scan, no wipe", d.watchOn && d.materialReady && !d.wipe && !d.identityMismatch);
        eq("decide: fallback carried", 60, d.fallbackSeconds);
        d = WatchPolicy.decide(settingsJson(true, 60, ID), "", true);
        check("decide: enabled + material absent (mid-enrolment) -> wait, never wipe sealed", d.watchOn && !d.materialReady && !d.wipe);
        d = WatchPolicy.decide(settingsJson(true, 60, ID), "z0w1:ffffffffffffffffffffffffffffffff", true);
        check("decide: identity mismatch -> wipe + disable signal", !d.watchOn && d.wipe && d.identityMismatch && "identity mismatch".equals(d.reason));
        d = WatchPolicy.decide(settingsJson(false, 60, ID), ID, true);
        check("decide: opt-out with sealed/material -> wipe, no identity mismatch", !d.watchOn && d.wipe && !d.identityMismatch);
        d = WatchPolicy.decide(settingsJson(false, 60, ID), "", false);
        check("decide: disabled and nothing to wipe -> no wipe", !d.watchOn && !d.wipe);
        d = WatchPolicy.decide(null, "", true);
        check("decide: missing settings with stale material -> wipe", !d.watchOn && d.wipe && !d.identityMismatch);
        d = WatchPolicy.decide(settingsJson(true, 60, "not-an-identity"), "not-an-identity", true);
        check("decide: invalid bound identity -> wipe, no scan", !d.watchOn && d.wipe);
        d = WatchPolicy.decide(settingsJson(true, 200, ID), ID, false);
        eq("decide: fallback 200 carried (effective cap applied by the scheduler)", 200, d.fallbackSeconds);
    }

    // ------------------------------------------------------------------ WatchPolicy: argv / backoff / canonical

    static void testArgvAndBackoff() {
        String[] watchRpc = {"z0-wallet-rpc", "--wallet", "/base/files/z0/data/watch/z0-wallet.json", "--listen", "127.0.0.1:9941", "--token-file", "/base/files/z0/run/watch-rpc-token"};
        String[] hotRpc = {"z0-wallet-rpc", "--wallet", "/base/files/z0/data/wallet/z0-wallet.json", "--token-file", "/base/files/z0/run/wallet-rpc-token"};
        String[] hotCli = {"z0-wallet", "--wallet", "/base/files/z0/data/wallet/z0-wallet.json", "stake", "--amount", "100"};
        String[] watchCli = {"z0-wallet", "--wallet", "/base/files/z0/data/watch/z0-wallet.json", "create-watch"};
        check("isWatchRpcCmdline: watch-only rpc is recognised", WatchPolicy.isWatchRpcCmdline(watchRpc));
        check("isWatchRpcCmdline: hot wallet rpc is NOT watch-only", !WatchPolicy.isWatchRpcCmdline(hotRpc));
        check("isWatchRpcCmdline: hot wallet CLI is NOT watch-only", !WatchPolicy.isWatchRpcCmdline(hotCli));
        check("isWatchRpcCmdline: watch wallet CLI is watch material", WatchPolicy.isWatchRpcCmdline(watchCli));
        String[] win = {"z0-wallet-rpc", "--wallet", "C:\\base\\data\\watch\\z0-wallet.json"};
        check("isWatchRpcCmdline: Windows path with data\\watch\\z0-wallet.json", WatchPolicy.isWatchRpcCmdline(win));
        String[] tokenOnly = {"z0-wallet-rpc", "--token-file", "/x/run/watch-rpc-token"};
        check("isWatchRpcCmdline: watch-rpc-token alone is recognised", WatchPolicy.isWatchRpcCmdline(tokenOnly));
        check("isWatchRpcCmdline: null/empty is false", !WatchPolicy.isWatchRpcCmdline((String[]) null) && !WatchPolicy.isWatchRpcCmdline(new String[0]));
        List<String> asList = new ArrayList<String>();
        asList.add("z0-wallet-rpc");
        asList.add("--wallet");
        asList.add("/b/data/watch/z0-wallet.json");
        check("isWatchRpcCmdline(List) overload", WatchPolicy.isWatchRpcCmdline(asList));

        int[] want = {2, 4, 8, 15, 30, 60, 60, 60};
        for (int i = 0; i < want.length; i++) eq("backoffSecs(" + (i + 1) + ")", want[i], WatchPolicy.backoffSecs(i + 1));
        eq("backoffSecs(0) floors at the first step", 2, WatchPolicy.backoffSecs(0));

        check("snapshotFresh: age 180 s is fresh", WatchPolicy.snapshotFresh(1000, 1180));
        check("snapshotFresh: age 181 s is stale", !WatchPolicy.snapshotFresh(1000, 1181));
        check("snapshotFresh: snapshot at now is fresh", WatchPolicy.snapshotFresh(1000, 1000));
        check("snapshotFresh: future snapshot is rejected", !WatchPolicy.snapshotFresh(1001, 1000));
        check("snapshotFresh: zero snapshot_at is never fresh", !WatchPolicy.snapshotFresh(0, 1000));
    }

    static WatchPolicy.View view(String level, boolean connected, boolean canonical, long nodeH, long scanH, String nodeTip, String scanTip, long lgH, String lgHash) {
        WatchPolicy.View v = new WatchPolicy.View();
        v.viewLevel = level;
        v.connected = connected;
        v.canonical = canonical;
        v.nodeHeight = nodeH;
        v.scanHeight = scanH;
        v.nodeTipHash = nodeTip;
        v.scanTipHash = scanTip;
        v.lastGoodHeight = lgH;
        v.lastGoodHash = lgHash;
        return v;
    }

    static void testVerifyCanonical() {
        String a = hash(1, 1), b = hash(2, 2);
        check("verifyCanonical: synced full scan at the node tip passes", WatchPolicy.verifyCanonical(view("full", true, true, 100, 100, a, a, 0, ""), null) == null);
        check("verifyCanonical: synced scan at the tip above last good passes", WatchPolicy.verifyCanonical(view("full", true, true, 120, 120, hash(9, 9), hash(9, 9), 100, a), null) == null);
        check("verifyCanonical: scan tip differing from the node tip fails", WatchPolicy.verifyCanonical(view("full", true, true, 120, 110, hash(9, 9), hash(8, 8), 100, a), null) != null);
        check("verifyCanonical: non-full view fails", WatchPolicy.verifyCanonical(view("incoming", true, true, 100, 100, a, a, 0, ""), null) != null);
        check("verifyCanonical: disconnected fails", WatchPolicy.verifyCanonical(view("full", false, true, 100, 100, a, a, 0, ""), null) != null);
        check("verifyCanonical: fork/orphaned fails", WatchPolicy.verifyCanonical(view("full", true, false, 100, 100, a, a, 0, ""), null) != null);
        check("verifyCanonical: scan ahead fails", WatchPolicy.verifyCanonical(view("full", true, true, 100, 101, a, a, 0, ""), null) != null);
        check("verifyCanonical: tip hash mismatch fails", WatchPolicy.verifyCanonical(view("full", true, true, 100, 100, a, b, 0, ""), null) != null);
        check("verifyCanonical: scan below last checkpoint fails", WatchPolicy.verifyCanonical(view("full", true, true, 200, 150, b, b, 0, ""), new WatchPolicy.Checkpoint(160, b)) != null);
        check("verifyCanonical: same height as last checkpoint with another hash fails", WatchPolicy.verifyCanonical(view("full", true, true, 200, 160, b, b, 0, ""), new WatchPolicy.Checkpoint(160, a)) != null);
        check("verifyCanonical: above last checkpoint passes", WatchPolicy.verifyCanonical(view("full", true, true, 200, 180, b, b, 0, ""), new WatchPolicy.Checkpoint(160, a)) == null);
        check("verifyCanonical: below last good height fails", WatchPolicy.verifyCanonical(view("full", true, true, 200, 150, b, b, 160, a), null) != null);
        check("verifyCanonical: at last good height with another hash fails", WatchPolicy.verifyCanonical(view("full", true, true, 200, 160, b, b, 160, a), null) != null);
        check("verifyCanonical: at last good height with the same hash passes", WatchPolicy.verifyCanonical(view("full", true, true, 200, 160, b, b, 160, b), null) == null);
        check("verifyCanonical: empty last good hash at that height is ignored", WatchPolicy.verifyCanonical(view("full", true, true, 200, 160, b, b, 160, ""), null) == null);
    }

    static void testSelectRollback() {
        final String h100 = hash(100, 1), h200 = hash(200, 2), h300 = hash(300, 3);
        List<WatchPolicy.Checkpoint> cps = new ArrayList<WatchPolicy.Checkpoint>();
        cps.add(new WatchPolicy.Checkpoint(100, h100));
        cps.add(new WatchPolicy.Checkpoint(200, h200));
        cps.add(new WatchPolicy.Checkpoint(300, h300));
        WatchPolicy.Rollback r = WatchPolicy.selectRollback(cps, 350, new WatchPolicy.HashLookup() {
            public String idAt(long h) { return h == 300 ? h300 : h == 200 ? h200 : h == 100 ? h100 : ""; }
        });
        check("rollback: top checkpoint still canonical -> no rollback", r.survivor != null && r.survivor.height == 300 && r.rolledBackBlocks == 0 && !r.fullRescan);
        check("rollback: reason names the survivor", r.reason.contains("checkpoint at height 300 is still canonical"));
        r = WatchPolicy.selectRollback(cps, 350, new WatchPolicy.HashLookup() {
            public String idAt(long h) { return h == 300 ? hash(999, 9) : h == 200 ? h200 : ""; }
        });
        check("rollback: 300 diverged, 200 matches -> survivor 200, 100 blocks rolled back", r.survivor != null && r.survivor.height == 200 && r.rolledBackBlocks == 100 && !r.fullRescan);
        check("rollback: reason names the rollback", r.reason.contains("reorg rolled back 100 block(s)"));
        r = WatchPolicy.selectRollback(cps, 350, new WatchPolicy.HashLookup() {
            public String idAt(long h) { return hash(999, h); }
        });
        check("rollback: no checkpoint matches -> full rescan", r.survivor == null && r.fullRescan && r.rolledBackBlocks == 300);
        check("rollback: full-rescan reason", r.reason.contains("full rescan required"));
        r = WatchPolicy.selectRollback(cps, 350, new WatchPolicy.HashLookup() {
            public String idAt(long h) { return h == 300 ? "" : h == 200 ? h200 : ""; }
        });
        check("rollback: unavailable lookup is not a match (selectRollback pure table)", r.survivor != null && r.survivor.height == 200);
        List<WatchPolicy.Checkpoint> higher = new ArrayList<WatchPolicy.Checkpoint>();
        higher.add(new WatchPolicy.Checkpoint(100, h100));
        higher.add(new WatchPolicy.Checkpoint(400, hash(400, 4)));
        r = WatchPolicy.selectRollback(higher, 200, new WatchPolicy.HashLookup() {
            public String idAt(long h) { return h == 100 ? h100 : ""; }
        });
        check("rollback: checkpoints above node height are skipped", r.survivor != null && r.survivor.height == 100 && r.rolledBackBlocks == 300);
        List<WatchPolicy.Checkpoint> emptyHash = new ArrayList<WatchPolicy.Checkpoint>();
        emptyHash.add(new WatchPolicy.Checkpoint(300, ""));
        emptyHash.add(new WatchPolicy.Checkpoint(100, h100));
        r = WatchPolicy.selectRollback(emptyHash, 350, new WatchPolicy.HashLookup() {
            public String idAt(long h) { return h == 100 ? h100 : ""; }
        });
        check("rollback: empty checkpoint hash never survives", r.survivor != null && r.survivor.height == 100 && r.rolledBackBlocks == 200);
        r = WatchPolicy.selectRollback(new ArrayList<WatchPolicy.Checkpoint>(), 350, null);
        check("rollback: empty ring -> no rollback", r.survivor == null && r.rolledBackBlocks == 0 && !r.fullRescan && r.reason.contains("no checkpoints"));
    }

    // ------------------------------------------------------------------ WatchRpcJson

    static final String TIP_A = hash(0xabc, 0xdef);
    static final String TIP_B = hash(0x123, 0x456);

    static final String GETINFO = "{\"id\":1,\"jsonrpc\":\"2.0\",\"result\":{\"anchors\":[{\"active\":true,\"height\":50400,\"id\":\"digibyte\",\"tip_age\":1234}],"
            + "\"chain_id\":\"aa11\",\"finality\":{\"params\":{\"version\":7}},\"finalized_height\":59650,\"genesis_time\":1797035400,\"height\":59700,"
            + "\"network\":\"z0-main\",\"peers\":{\"count\":4,\"inbound\":1,\"outbound\":3},\"tip\":\"" + TIP_A + "\",\"version\":\"3.0.1 (gdb20455)\"}}";

    static final String HEADERS_AT = "{\"result\":{\"headers\":[{\"anchors\":null,\"height\":500,\"id\":\"" + TIP_A + "\",\"payments\":[]}],\"more\":false,\"tip\":\"" + TIP_A + "\",\"tip_height\":500}}";

    static String balanceJson(long total, long unlocked, long immature, long confirming, long pendingOut, long height,
                              long miner, long dev, long staking, long founder, long launch, long received) {
        return "{\"result\":{\"balance\":" + total + ",\"by_role\":{\"development\":" + dev + ",\"founder\":" + founder
                + ",\"launch_reserve\":" + launch + ",\"miner\":" + miner + ",\"received\":" + received + ",\"staking\":" + staking + "},"
                + "\"confirming\":" + confirming + ",\"confirming_at\":" + height + ",\"finalized_height\":" + height + ",\"height\":" + height
                + ",\"immature\":" + immature + ",\"merging\":0,\"payable_now\":" + unlocked + ",\"pending_out\":" + pendingOut
                + ",\"per_subaddress\":[{\"balance\":" + total + ",\"index\":0,\"unlocked\":" + unlocked + "}],\"unlocked\":" + unlocked + ",\"watch_only\":true}}";
    }

    static String trIn(long amount, long height, boolean spent, String kind) {
        return "{\"address\":\"z01example\",\"amount\":" + amount + ",\"commitment\":\"" + hash(amount, height) + "\",\"confirmations\":10,"
                + "\"fee\":0,\"final\":true,\"height\":" + height + ",\"id\":null,\"kind\":\"" + kind + "\",\"label\":\"\",\"safe\":true,"
                + "\"spent\":" + spent + ",\"subaddress\":0,\"type\":\"in\"}";
    }

    static String transfersJson(long height, String... entries) {
        StringBuilder sb = new StringBuilder("{\"result\":{\"credit_depth\":40,\"finalized_height\":");
        sb.append(height).append(",\"height\":").append(height).append(",\"transfers\":[");
        for (int i = 0; i < entries.length; i++) {
            if (i > 0) sb.append(',');
            sb.append(entries[i]);
        }
        sb.append("]}}");
        return sb.toString();
    }

    static void testRpcJson() {
        WatchRpcJson.NodeInfo n = WatchRpcJson.parseNodeInfo(GETINFO);
        check("getinfo parses real-shaped reply", n != null && n.ok());
        eq("getinfo height", 59700L, n.height);
        eq("getinfo tip (128 hex top-level, not anchors)", TIP_A, n.tip);
        eq("getinfo finalized_height", 59650L, n.finalizedHeight);
        eq("getinfo network", "z0-main", n.network);
        eq("getinfo chain_id", "aa11", n.chainId);
        WatchRpcJson.NodeInfo bad = WatchRpcJson.parseNodeInfo("{\"result\":{\"height\":5,\"tip\":\"abcd\"}}");
        check("getinfo short tip -> not ok, empty tip", bad != null && !bad.ok() && "".equals(bad.tip));
        bad = WatchRpcJson.parseNodeInfo("{\"result\":{\"height\":5,\"tip\":\"" + TIP_A.toUpperCase() + "\"}}");
        check("getinfo uppercase tip -> not ok", bad != null && !bad.ok() && "".equals(bad.tip));
        check("getinfo error envelope -> null", WatchRpcJson.parseNodeInfo("{\"error\":\"node is syncing\"}") == null);
        check("getinfo malformed -> null", WatchRpcJson.parseNodeInfo("{") == null);
        eq("getstakinginfo reward_maturity parses", 20160L, WatchRpcJson.parseStakingRewardMaturity("{\"result\":{\"reward_maturity\":20160,\"height\":5}}"));
        // 0 ONLY for a well-formed reply that does not report the field (legacy node); every
        // error/invalid value is -1 so the scanner fails closed (security-review fix).
        eq("getstakinginfo missing reward_maturity -> legacy 0", 0L, WatchRpcJson.parseStakingRewardMaturity("{\"result\":{\"height\":5}}"));
        eq("getstakinginfo negative reward_maturity -> unavailable -1", -1L, WatchRpcJson.parseStakingRewardMaturity("{\"result\":{\"reward_maturity\":-1}}"));
        eq("getstakinginfo zero reward_maturity -> unavailable -1", -1L, WatchRpcJson.parseStakingRewardMaturity("{\"result\":{\"reward_maturity\":0}}"));
        eq("getstakinginfo fractional reward_maturity -> unavailable -1", -1L, WatchRpcJson.parseStakingRewardMaturity("{\"result\":{\"reward_maturity\":1.5}}"));
        eq("getstakinginfo null reward_maturity -> unavailable -1", -1L, WatchRpcJson.parseStakingRewardMaturity("{\"result\":{\"reward_maturity\":null}}"));
        eq("getstakinginfo error envelope -> unavailable -1", -1L, WatchRpcJson.parseStakingRewardMaturity("{\"error\":\"x\"}"));
        eq("getstakinginfo malformed -> unavailable -1", -1L, WatchRpcJson.parseStakingRewardMaturity("{"));
        eq("getstakinginfo null body -> unavailable -1", -1L, WatchRpcJson.parseStakingRewardMaturity(null));
        eq("getstakinginfo huge reward_maturity -> unavailable -1", -1L, WatchRpcJson.parseStakingRewardMaturity("{\"result\":{\"reward_maturity\":9007199254740992}}"));
        eq("errorOf returns the server error", "node is syncing", WatchRpcJson.errorOf("{\"error\":\"node is syncing\"}"));
        check("errorOf caps and cleans", WatchRpcJson.errorOf("{\"error\":\"" + repeat('x', 500) + "\"}").length() == 200);
        check("errorOf replaces control chars", "a b".equals(WatchRpcJson.errorOf("{\"error\":\"a\\u0007b\"}")));
        eq("errorOf non-error body", "", WatchRpcJson.errorOf("{\"result\":{}}"));

        WatchRpcJson.HeadersAt h = WatchRpcJson.parseHeadersAt(HEADERS_AT, 500);
        check("getheaders at 500 finds the header", h != null && h.ok() && h.found);
        eq("getheaders id", TIP_A, h.id);
        eq("getheaders tip_height", 500L, h.tipHeight);
        eq("getheaders tip", TIP_A, h.tip);
        h = WatchRpcJson.parseHeadersAt(HEADERS_AT, 501);
        check("getheaders for another height is not found", h != null && !h.found && !h.ok());
        h = WatchRpcJson.parseHeadersAt("{\"result\":{\"headers\":[],\"tip\":\"" + TIP_A + "\",\"tip_height\":500}}", 480);
        check("getheaders empty (pruned) -> not found", h != null && !h.found && !h.ok() && "".equals(h.id));
        check("getheaders error -> null", WatchRpcJson.parseHeadersAt("{\"error\":\"x\"}", 1) == null);
        h = WatchRpcJson.parseHeadersAt("{\"result\":{\"headers\":[{\"height\":500,\"id\":\"zz\"}]}}", 500);
        check("getheaders invalid id -> not found", h != null && !h.found);

        WatchRpcJson.RefreshResult rr = WatchRpcJson.parseRefresh("{\"result\":{\"height\":61234}}");
        check("refresh parses height", rr != null && rr.height == 61234);
        check("refresh missing height -> null", WatchRpcJson.parseRefresh("{\"result\":{}}") == null);
        check("refresh error -> null", WatchRpcJson.parseRefresh("{\"error\":\"refresh failed\"}") == null);

        WatchRpcJson.WalletHeight wh = WatchRpcJson.parseWalletHeight("{\"result\":{\"finalized_height\":61200,\"height\":61234,\"sync_error\":null,\"synced_unix\":1800000000}}");
        check("get_height parses", wh != null && wh.ok() && wh.height == 61234 && wh.finalizedHeight == 61200 && wh.syncedUnix == 1800000000L && wh.syncError == null);
        wh = WatchRpcJson.parseWalletHeight("{\"result\":{\"height\":61234,\"sync_error\":\"the node is syncing\"}}");
        check("get_height sync_error is surfaced", wh != null && "the node is syncing".equals(wh.syncError));
        check("get_height fractional height -> null", WatchRpcJson.parseWalletHeight("{\"result\":{\"height\":1.5}}") == null);
        check("get_height negative height -> null", WatchRpcJson.parseWalletHeight("{\"result\":{\"height\":-2}}") == null);

        WatchRpcJson.Balance b = WatchRpcJson.parseBalance(balanceJson(5500000000L, 5000000000L, 500000000L, 0, 0, 61234, 500000000L, 0, 0, 0, 0, 5000000000L));
        check("get_balance parses real-shaped watch-only reply", b != null && b.watchOnly && b.ok());
        eq("balance total", 5500000000L, b.balance);
        eq("balance unlocked", 5000000000L, b.unlocked);
        eq("balance immature", 500000000L, b.immature);
        eq("balance confirming", 0L, b.confirming);
        eq("balance pending_out", 0L, b.pendingOut);
        eq("balance height", 61234L, b.height);
        check("balance by_role present (6 roles)", b.byRole != null && b.byRole.size() == 6);
        eq("balance by_role.received", 5000000000L, b.byRole.get("received"));
        eq("balance by_role.miner", 500000000L, b.byRole.get("miner"));
        b = WatchRpcJson.parseBalance("{\"result\":{\"balance\":5,\"by_role\":{\"received\":5},\"confirming\":0,\"height\":1,\"immature\":0,\"pending_out\":0,\"unlocked\":5,\"watch_only\":false}}");
        check("get_balance watch_only=false parses but is not watch-only", b != null && !b.watchOnly);
        check("get_balance missing watch_only -> null", WatchRpcJson.parseBalance("{\"result\":{\"balance\":5,\"confirming\":0,\"height\":1,\"immature\":0,\"pending_out\":0,\"unlocked\":5}}") == null);
        check("get_balance fractional pending_out -> null", WatchRpcJson.parseBalance("{\"result\":{\"balance\":5,\"confirming\":0,\"height\":1,\"immature\":0,\"pending_out\":0.5,\"unlocked\":5,\"watch_only\":true}}") == null);
        check("get_balance negative unlocked -> null", WatchRpcJson.parseBalance("{\"result\":{\"balance\":5,\"confirming\":0,\"height\":1,\"immature\":0,\"pending_out\":0,\"unlocked\":-1,\"watch_only\":true}}") == null);
        check("get_balance value >= 2^53 -> null", WatchRpcJson.parseBalance("{\"result\":{\"balance\":9007199254740992,\"confirming\":0,\"height\":1,\"immature\":0,\"pending_out\":0,\"unlocked\":0,\"watch_only\":true}}") == null);
        check("get_balance fractional by_role -> null", WatchRpcJson.parseBalance("{\"result\":{\"balance\":5,\"by_role\":{\"miner\":1.5},\"confirming\":0,\"height\":1,\"immature\":0,\"pending_out\":0,\"unlocked\":5,\"watch_only\":true}}") == null);
        check("get_balance string watch_only -> null", WatchRpcJson.parseBalance("{\"result\":{\"balance\":5,\"confirming\":0,\"height\":1,\"immature\":0,\"pending_out\":0,\"unlocked\":5,\"watch_only\":\"true\"}}") == null);

        WatchRpcJson.TransfersPage tp = WatchRpcJson.parseTransfers(transfersJson(61234, trIn(5000000000L, 61200, false, "payment"), trIn(500000000L, 61100, true, "miner")));
        check("get_transfers parses", tp != null && tp.height == 61234 && tp.transfers.size() == 2);
        eq("transfer[0] type", "in", tp.transfers.get(0).type);
        eq("transfer[0] amount", 5000000000L, tp.transfers.get(0).amount);
        eq("transfer[0] kind", "payment", tp.transfers.get(0).kind);
        eq("transfer[0] height", 61200L, tp.transfers.get(0).height);
        check("transfer[0] spent=false", !tp.transfers.get(0).spent && tp.transfers.get(0).incoming());
        check("transfer[1] spent=true", tp.transfers.get(1).spent && tp.transfers.get(1).incoming());
        eq("transfer[1] kind", "miner", tp.transfers.get(1).kind);
        String outRow = "{\"amount\":100,\"confirmations\":0,\"fee\":5,\"final\":false,\"height\":null,\"kind\":\"payment\",\"safe\":false,\"spent\":false,\"type\":\"out\"}";
        tp = WatchRpcJson.parseTransfers(transfersJson(100, outRow));
        check("outgoing transfer with null height parses", tp != null && tp.transfers.size() == 1 && tp.transfers.get(0).height == -1 && !tp.transfers.get(0).incoming());
        String inNullHeight = "{\"amount\":100,\"confirmations\":1,\"fee\":0,\"final\":false,\"height\":null,\"kind\":\"payment\",\"safe\":false,\"spent\":false,\"type\":\"in\"}";
        check("incoming transfer without height -> null", WatchRpcJson.parseTransfers(transfersJson(100, inNullHeight)) == null);
        String badType = "{\"amount\":100,\"confirmations\":1,\"fee\":0,\"final\":false,\"height\":1,\"kind\":\"payment\",\"safe\":false,\"spent\":false,\"type\":\"sideways\"}";
        check("transfer with unknown type -> null", WatchRpcJson.parseTransfers(transfersJson(100, badType)) == null);
        String frac = "{\"amount\":100.5,\"confirmations\":1,\"fee\":0,\"final\":false,\"height\":1,\"kind\":\"payment\",\"safe\":false,\"spent\":false,\"type\":\"in\"}";
        check("transfer with fractional amount -> null", WatchRpcJson.parseTransfers(transfersJson(100, frac)) == null);
        String noSpent = "{\"amount\":100,\"confirmations\":1,\"fee\":0,\"final\":false,\"height\":1,\"kind\":\"payment\",\"safe\":false,\"type\":\"in\"}";
        check("transfer without spent -> null", WatchRpcJson.parseTransfers(transfersJson(100, noSpent)) == null);
        check("get_transfers without transfers array -> null", WatchRpcJson.parseTransfers("{\"result\":{\"height\":5}}") == null);

        WatchRpcJson.Rewards rw = WatchRpcJson.parseRewards("{\"result\":{\"claimable\":123,\"credits\":[{\"atoms\":123,\"claimable_from\":100,\"height\":60}],\"maturity_blocks\":40,\"registered\":true,\"supported\":true,\"total\":500}}");
        check("get_reward_account parses", rw != null && rw.supported && rw.registered && rw.claimable == 123 && rw.total == 500 && rw.maturityBlocks == 40);
        check("get_reward_account claimable > total -> null", WatchRpcJson.parseRewards("{\"result\":{\"claimable\":900,\"registered\":true,\"supported\":true,\"total\":100}}") == null);
        check("get_reward_account missing supported -> null", WatchRpcJson.parseRewards("{\"result\":{\"claimable\":1,\"registered\":true,\"total\":2}}") == null);
        check("get_reward_account negative -> null", WatchRpcJson.parseRewards("{\"result\":{\"claimable\":-1,\"registered\":true,\"supported\":true,\"total\":2}}") == null);
        rw = WatchRpcJson.parseRewards("{\"result\":{\"claimable\":0,\"credits\":[],\"maturity_blocks\":0,\"registered\":false,\"supported\":true,\"total\":0}}");
        check("get_reward_account unregistered with zeros parses", rw != null && rw.supported && !rw.registered && rw.total == 0 && rw.claimable == 0);

        // Dedicated larger bounds: a > 1 MiB transfers history parses here while NodeRpcJson keeps
        // its original 1 MiB fail-closed bound.
        StringBuilder big = new StringBuilder();
        big.append("{\"result\":{\"height\":70000,\"transfers\":[");
        int nRows = 4200;
        for (int i = 0; i < nRows; i++) {
            if (i > 0) big.append(',');
            big.append(trIn(100000000L, 100 + i, false, "miner"));
        }
        big.append("]}}");
        String bigBody = big.toString();
        check("large history fixture exceeds NodeRpcJson's 1 MiB bound", bigBody.length() > NodeRpcJson.MAX_CHARS);
        boolean defaultRejected = false;
        try {
            NodeRpcJson.parse(bigBody);
        } catch (IllegalArgumentException e) {
            defaultRejected = true;
        }
        check("NodeRpcJson.parse still rejects > 1 MiB (default bound unchanged)", defaultRejected);
        WatchRpcJson.TransfersPage bigPage = WatchRpcJson.parseTransfers(bigBody);
        check("WatchRpcJson parses the > 1 MiB history with the larger bound", bigPage != null && bigPage.transfers.size() == nRows && bigPage.height == 70000);
        eq("WatchRpcJson.MAX_CHARS is 16 MiB", 16 * 1024 * 1024, WatchRpcJson.MAX_CHARS);
        boolean tooBig = false;
        try {
            NodeRpcJson.parseWith(repeat(' ', 20) + "[]", 10, 32, 100);
        } catch (IllegalArgumentException e) {
            tooBig = e.getMessage().contains("too large");
        }
        check("parseWith enforces its explicit char bound", tooBig);
    }

    // ------------------------------------------------------------------ WatchBonds

    static final String BONDS_TEXT = "note: proofs are checked against the node's current epoch\n"
            + "height 500 epoch 16; window 16..29 (open); eligible weight 0.00000000 Z0\n"
            + "#0     100.00000000 Z0 open  from epoch 16  active                                        claims 0 (0.00000000 Z0)  missed 0  ~1.00000000 Z0/epoch\n"
            + "#1     100.00000000 Z0 open  from epoch 16  pending activation                            claims 2 (1.50000000 Z0)  missed 0  ~1.00000000 Z0/epoch\n"
            + "#2   1,000.00000000 Z0 term    4  epochs 16..19  exit from 20  active                      claims 1 (2.50000000 Z0)  missed 0  ~10.00000000 Z0/epoch\n";

    static void testBonds() {
        WatchBonds.Bonds b = WatchBonds.parse("{\"at\":1800000000,\"out\":" + WatchSnapshotBuilder.jstr(BONDS_TEXT) + "}");
        check("bonds cache parses", b.cacheValid && b.parsedAll && b.known());
        eq("bonds at", 1800000000L, b.at);
        check("bonds header found", b.hasHeader && b.headerHeight == 500 && b.headerEpoch == 16);
        eq("bonds count", 3, b.count);
        eq("bonds sum atoms (100 + 100 + 1000 Z0)", 1200L * 100000000L, b.sumAtoms);
        eq("bonds count100", 2L, b.count100);
        eq("bonds claimed atoms (1.5 + 2.5 Z0)", 400000000L, b.claimedAtoms);
        eq("bonds claimed count (2 + 1)", 3L, b.claimedCount);
        eq("bonds bad rows", 0, b.badRows);

        WatchBonds.Bonds none = WatchBonds.parse("{\"at\":1800000000,\"out\":\"note: x\\nheight 500 epoch 16; window 16..29 (open); eligible weight 0 Z0\\nno bonds\\n\"}");
        check("bonds cache 'no bonds' is a known zero", none.cacheValid && none.parsedAll && none.known() && none.count == 0 && none.sumAtoms == 0 && none.noBondsSeen);
        WatchBonds.Bonds hdrOnly = WatchBonds.parse("{\"at\":1800000000,\"out\":\"height 500 epoch 16; window 16..29 (open); eligible weight 0 Z0\\n\"}");
        check("bonds cache header-only (zero rows, no 'no bonds') is still a known zero", hdrOnly.known() && hdrOnly.count == 0);
        check("bonds cache absent -> unknown", !WatchBonds.parse(null).known() && !WatchBonds.parse("").known());
        check("bonds cache corrupt JSON -> unknown", !WatchBonds.parse("{x").known());
        check("bonds cache empty out -> unknown", !WatchBonds.parse("{\"at\":1,\"out\":\"  \"}").known());
        check("bonds cache without out -> unknown", !WatchBonds.parse("{\"at\":1}").known());
        check("bonds cache free text only -> unknown", !WatchBonds.parse("{\"at\":1,\"out\":\"something else\\n\"}").known());

        WatchBonds.Bonds bad = WatchBonds.parse("{\"at\":1,\"out\":\"height 500 epoch 16; window 16..29 (open); eligible weight 0 Z0\\n#0 notanamount Z0 open from epoch 1 active claims 0 (0 Z0) missed 0\\n#1 100.00000000 Z0 open from epoch 1 active claims 0 (0 Z0) missed 0\\n\"}");
        check("bonds cache with a malformed row is not trusted", bad.cacheValid && bad.badRows == 1 && !bad.parsedAll && !bad.known() && bad.count == 1);
        WatchBonds.Bonds over = WatchBonds.parse("{\"at\":1,\"out\":\"height 500 epoch 16; window 16..29 (open); eligible weight 0 Z0\\n#0 1.000000001 Z0 open from epoch 1 active claims 0 (0 Z0) missed 0\\n\"}");
        check("bonds row with > 8 decimals is malformed", over.badRows == 1 && !over.known());
        WatchBonds.Bonds noClaims = WatchBonds.parse("{\"at\":1,\"out\":\"height 500 epoch 16; window 16..29 (open); eligible weight 0 Z0\\n#0 100.00000000 Z0 open from epoch 1 active missed 0\\n\"}");
        check("bonds row without claims is malformed", noClaims.badRows == 1 && !noClaims.known());
        WatchBonds.Bonds badClaims = WatchBonds.parse("{\"at\":1,\"out\":\"height 500 epoch 16; window 16..29 (open); eligible weight 0 Z0\\n#0 100.00000000 Z0 open from epoch 1 active claims 1 (0.000000001 Z0) missed 0\\n\"}");
        check("bonds row with > 8 decimal claims is malformed", badClaims.badRows == 1 && !badClaims.known());
        WatchBonds.Bonds wrongKind = WatchBonds.parse("{\"at\":1,\"out\":\"height 500 epoch 16; window 16..29 (open); eligible weight 0 Z0\\n#0 100.00000000 Z0 weird from epoch 1 active claims 0 (0 Z0) missed 0\\n\"}");
        check("bonds row with unknown kind is malformed", wrongKind.badRows == 1);

        eq("parseAtoms 0", 0L, WatchBonds.parseAtoms("0"));
        eq("parseAtoms 1 Z0", 100000000L, WatchBonds.parseAtoms("1"));
        eq("parseAtoms 0.00000001", 1L, WatchBonds.parseAtoms("0.00000001"));
        eq("parseAtoms 100.00000000", 10000000000L, WatchBonds.parseAtoms("100.00000000"));
        eq("parseAtoms comma grouping 1,000.5", 100050000000L, WatchBonds.parseAtoms("1,000.5"));
        eq("parseAtoms 250.25", 25025000000L, WatchBonds.parseAtoms("250.25"));
        eq("parseAtoms rejects 9 decimals", -1L, WatchBonds.parseAtoms("1.123456789"));
        eq("parseAtoms rejects negative", -1L, WatchBonds.parseAtoms("-1"));
        eq("parseAtoms rejects exponent", -1L, WatchBonds.parseAtoms("1e8"));
        eq("parseAtoms rejects leading dot", -1L, WatchBonds.parseAtoms(".5"));
        eq("parseAtoms rejects trailing dot", -1L, WatchBonds.parseAtoms("5."));
        eq("parseAtoms rejects empty fraction", -1L, WatchBonds.parseAtoms("5.."));
        eq("parseAtoms rejects non-digits", -1L, WatchBonds.parseAtoms("1a"));
        eq("parseAtoms rejects overflow", -1L, WatchBonds.parseAtoms("99999999999999"));
        eq("parseAtoms null", -1L, WatchBonds.parseAtoms(null));

        check("staleReason: fresh cache is not stale", "".equals(WatchBonds.staleReason(b, 1800000060L, 510)));
        check("staleReason: 31 min old is stale", WatchBonds.staleReason(b, 1800000000L + 31 * 60, 510).contains("min old"));
        check("staleReason: header 257 blocks behind the node is stale", WatchBonds.staleReason(b, 1800000060L, 757).contains("differs from node height"));
        check("staleReason: header within 256 blocks is not stale", "".equals(WatchBonds.staleReason(b, 1800000060L, 756)));
        check("staleReason: at=0 is stale", WatchBonds.staleReason(WatchBonds.parse("{\"at\":0,\"out\":\"height 500 epoch 16; no bonds\"}"), 100, 500).contains("no timestamp"));

        // Public staking-claim metadata cache (z0-wallet bonds --staking-json).
        WatchBonds.Staking absent = WatchBonds.parseStaking(null);
        check("staking cache absent -> present=false, valid=false", absent != null && !absent.present && !absent.valid && absent.claims.isEmpty());
        WatchBonds.Staking st = WatchBonds.parseStaking("{\"version\":1,\"height\":61234,\"reward_maturity\":20160,"
                + "\"claims\":[{\"bond\":0,\"epoch\":10,\"height\":61150,\"amount_atoms\":50000000},"
                + "{\"bond\":1,\"epoch\":11,\"height\":61200,\"amount_atoms\":125000000}]}");
        check("staking cache parses a v1 document", st.present && st.valid && st.height == 61234 && st.rewardMaturity == 20160 && st.claims.size() == 2);
        eq("staking cache claim bond", 0L, st.claims.get(0).bond);
        eq("staking cache claim epoch", 10L, st.claims.get(0).epoch);
        eq("staking cache claim height", 61150L, st.claims.get(0).height);
        eq("staking cache claim amount", 50000000L, st.claims.get(0).amountAtoms);
        WatchBonds.Staking emptyClaims = WatchBonds.parseStaking("{\"version\":1,\"height\":61234,\"reward_maturity\":20160,\"claims\":[]}");
        check("staking cache with no claims is valid", emptyClaims.present && emptyClaims.valid && emptyClaims.claims.isEmpty());
        for (String badJson : new String[]{
                "{x",
                "[]",
                "{\"version\":2,\"height\":61234,\"reward_maturity\":20160,\"claims\":[]}",
                "{\"version\":1,\"height\":0,\"reward_maturity\":20160,\"claims\":[]}",
                "{\"version\":1,\"height\":61234,\"reward_maturity\":0,\"claims\":[]}",
                "{\"version\":1,\"height\":61234,\"reward_maturity\":20160,\"claims\":{}}",
                "{\"version\":1,\"height\":61234,\"reward_maturity\":20160,\"claims\":[{\"bond\":0,\"epoch\":1,\"height\":61235,\"amount_atoms\":1}]}",
                "{\"version\":1,\"height\":61234,\"reward_maturity\":20160,\"claims\":[{\"bond\":0,\"epoch\":1,\"height\":10,\"amount_atoms\":-1}]}",
                "{\"version\":1,\"height\":61234,\"reward_maturity\":20160,\"claims\":[{\"bond\":-1,\"epoch\":1,\"height\":10,\"amount_atoms\":1}]}",
                "{\"version\":1,\"height\":61234,\"reward_maturity\":20160,\"claims\":[{\"bond\":0,\"epoch\":1,\"height\":10,\"amount_atoms\":1.5}]}",
        }) {
            WatchBonds.Staking sb = WatchBonds.parseStaking(badJson);
            check("staking cache malformed is not trusted: " + badJson, sb.present && !sb.valid && sb.claims.isEmpty());
        }
    }

    // ------------------------------------------------------------------ WatchLedgerBuilder

    static WatchLedgerBuilder.Ledger ledgerFixture(boolean bondsKnown) {
        WatchRpcJson.Balance b = WatchRpcJson.parseBalance(balanceJson(5500000000L, 5000000000L, 500000000L, 0, 0, 61234, 500000000L, 0, 0, 0, 0, 5000000000L));
        WatchRpcJson.TransfersPage t = WatchRpcJson.parseTransfers(transfersJson(61234,
                trIn(5000000000L, 61200, false, "payment"),
                trIn(500000000L, 61100, false, "miner"),
                trIn(300000000L, 61000, true, "miner"),
                trIn(1000000000L, 60900, true, "payment"),
                trIn(1000000L, 60800, true, "development")));
        WatchBonds.Bonds bonds = WatchBonds.parse("{\"at\":1800000000,\"out\":" + WatchSnapshotBuilder.jstr(BONDS_TEXT) + "}");
        return WatchLedgerBuilder.build(b, t, bonds, bondsKnown);
    }

    static void testLedgerBuilder() {
        WatchLedgerBuilder.Ledger l = ledgerFixture(true);
        check("ledger: valid fixture builds", l.ok());
        eq("ledger: spendable = unlocked", 5000000000L, l.spendableAtoms);
        eq("ledger: immature = immature + confirming", 500000000L, l.immatureAtoms);
        eq("ledger: bonded from the bond cache", 120000000000L, l.bondedAtoms);
        eq("ledger: bond_count", 3L, l.bondCount);
        eq("ledger: pending_change is always 0 (watch-only never fabricates change)", 0L, l.pendingChangeAtoms);
        eq("ledger: pending_out", 0L, l.pendingOutAtoms);
        eq("ledger: deposits = all incoming payment rows (spent or not)", 6000000000L, l.depositsAtoms);
        eq("ledger: mining_rewards = all incoming miner rows", 800000000L, l.miningRewardsAtoms);
        eq("ledger: staking_rewards = claims from the bond cache", 400000000L, l.stakingRewardsAtoms);
        eq("ledger: mining_rewards_immature 0", 0L, l.miningRewardsImmatureAtoms);
        eq("ledger: staking_rewards_immature 0", 0L, l.stakingRewardsImmatureAtoms);
        eq("ledger: note_count = unspent incoming notes", 2L, l.noteCount);
        check("ledger: within dashboard bounds", WatchLedgerBuilder.ledgerWithinBounds(l));

        WatchLedgerBuilder.Ledger unk = ledgerFixture(false);
        check("ledger (bonds unknown): still valid from the full-view data", unk.ok());
        eq("ledger (bonds unknown): bonded 0 (dashboard withholds)", 0L, unk.bondedAtoms);
        eq("ledger (bonds unknown): bond_count 0", 0L, unk.bondCount);
        eq("ledger (bonds unknown): staking_rewards 0", 0L, unk.stakingRewardsAtoms);
        eq("ledger (bonds unknown): spendable kept", 5000000000L, unk.spendableAtoms);

        // confirming is folded into immature; a mature reward note above the anchor is in total
        // but in none of the three buckets (<= is exact).
        WatchRpcJson.Balance b = WatchRpcJson.parseBalance(balanceJson(5500000000L, 5000000000L, 400000000L, 100000000L, 0, 61234, 500000000L, 0, 0, 0, 0, 5000000000L));
        WatchRpcJson.TransfersPage t = WatchRpcJson.parseTransfers(transfersJson(61234,
                trIn(5000000000L, 61200, false, "payment"), trIn(400000000L, 61100, false, "miner"), trIn(100000000L, 61000, false, "miner")));
        WatchLedgerBuilder.Ledger fold = WatchLedgerBuilder.build(b, t, null, false);
        check("ledger: confirming folds into immature", fold.ok() && fold.immatureAtoms == 500000000L && fold.noteCount == 3);

        // A spendable note above the anchor is neither unlocked nor immature: allowed by <=.
        b = WatchRpcJson.parseBalance(balanceJson(5500000000L, 5000000000L, 0, 0, 0, 61234, 0, 0, 0, 0, 0, 5500000000L));
        t = WatchRpcJson.parseTransfers(transfersJson(61234, trIn(5000000000L, 61200, false, "payment"), trIn(500000000L, 61100, false, "payment")));
        WatchLedgerBuilder.Ledger leftover = WatchLedgerBuilder.build(b, t, null, false);
        check("ledger: mature note above the anchor is in total but in no bucket (<=)", leftover.ok() && leftover.spendableAtoms == 5000000000L && leftover.immatureAtoms == 0);

        // Cross-check rejections.
        b = WatchRpcJson.parseBalance(balanceJson(5500000000L, 5000000000L, 500000000L, 0, 0, 61234, 500000000L, 0, 0, 0, 0, 4000000000L));
        t = WatchRpcJson.parseTransfers(transfersJson(61234, trIn(5000000000L, 61200, false, "payment"), trIn(500000000L, 61100, false, "miner")));
        check("ledger rejects by_role sum != balance", "by_role total does not equal the balance".equals(WatchLedgerBuilder.build(b, t, null, false).error));

        b = WatchRpcJson.parseBalance(balanceJson(5000000000L, 5000000000L, 500000000L, 0, 0, 61234, 500000000L, 0, 0, 0, 0, 4500000000L));
        t = WatchRpcJson.parseTransfers(transfersJson(61234, trIn(5000000000L, 61200, false, "payment")));
        check("ledger rejects spendable + immature + confirming > balance", "spendable + immature + confirming exceeds the balance".equals(WatchLedgerBuilder.build(b, t, null, false).error));

        b = WatchRpcJson.parseBalance(balanceJson(5500000000L, 5000000000L, 500000000L, 0, 0, 61234, 500000000L, 0, 0, 0, 0, 5000000000L));
        t = WatchRpcJson.parseTransfers(transfersJson(61234, trIn(4999999999L, 61200, false, "payment")));
        check("ledger rejects unspent incoming sum != balance", "unspent incoming notes do not equal the balance".equals(WatchLedgerBuilder.build(b, t, null, false).error));

        t = WatchRpcJson.parseTransfers(transfersJson(61234, trIn(5000000000L, 61200, false, "payment"), trIn(500000000L, 61100, false, "miner")));
        check("ledger rejects height mismatch between balance and transfers", WatchLedgerBuilder.build(b, WatchRpcJson.parseTransfers(transfersJson(61235, trIn(5000000000L, 61200, false, "payment"), trIn(500000000L, 61100, false, "miner"))), null, false).error != null);
        check("ledger rejects a non-watch-only balance", "balance is not a watch-only wallet".equals(WatchLedgerBuilder.build(
                WatchRpcJson.parseBalance("{\"result\":{\"balance\":5,\"by_role\":{\"received\":5},\"confirming\":0,\"height\":1,\"immature\":0,\"pending_out\":0,\"unlocked\":5,\"watch_only\":false}}"), t, null, false).error));
        b = WatchRpcJson.parseBalance(balanceJson(5500000000L, 5000000000L, 500000000L, 0, 6000000000L, 61234, 500000000L, 0, 0, 0, 0, 5000000000L));
        check("ledger rejects pending_out > balance", "pending_out exceeds the balance".equals(WatchLedgerBuilder.build(b, t, null, false).error));
        b = WatchRpcJson.parseBalance(balanceJson(5500000000L, 5000000000L, 500000000L, 0, 100000000L, 61234, 500000000L, 0, 0, 0, 0, 5000000000L));
        WatchLedgerBuilder.Ledger po = WatchLedgerBuilder.build(b, t, null, false);
        check("ledger: pending_out small is carried separately", po.ok() && po.pendingOutAtoms == 100000000L && po.spendableAtoms == 5000000000L);
        b = WatchRpcJson.parseBalance(balanceJson(5500000000L, 5000000000L, 500000000L, 0, 0, 61234, 500000000L, 0, 0, 0, 0, 5000000000L));
        String outRow = "{\"amount\":100,\"confirmations\":1,\"fee\":0,\"final\":true,\"height\":61200,\"kind\":\"payment\",\"safe\":true,\"spent\":false,\"type\":\"out\"}";
        String mixed = transfersJson(61234, trIn(5000000000L, 61200, false, "payment"), trIn(500000000L, 61100, false, "miner"), outRow);
        check("ledger rejects an outgoing transfer in a watch-only wallet", "unexpected outgoing transfer in a watch-only wallet".equals(WatchLedgerBuilder.build(b, WatchRpcJson.parseTransfers(mixed), null, false).error));
        check("ledger rejects bondsKnown=true with an absent cache", "bond cache marked known but not usable".equals(WatchLedgerBuilder.build(b, t, null, true).error));
        check("ledger rejects a null balance", WatchLedgerBuilder.build(null, t, null, false).error != null);
        check("ledger rejects a null transfers page", WatchLedgerBuilder.build(b, null, null, false).error != null);
        check("ledger rejects balance height 0", "invalid balance height".equals(WatchLedgerBuilder.build(
                WatchRpcJson.parseBalance(balanceJson(0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)), WatchRpcJson.parseTransfers(transfersJson(0)), null, false).error));
        check("ledger rejects missing by_role", "balance has no by_role totals".equals(WatchLedgerBuilder.build(
                WatchRpcJson.parseBalance("{\"result\":{\"balance\":5,\"confirming\":0,\"height\":1,\"immature\":0,\"pending_out\":0,\"unlocked\":5,\"watch_only\":true}}"),
                WatchRpcJson.parseTransfers(transfersJson(1, trIn(5, 1, false, "payment"))), null, false).error));
    }

    /** Exact per-kind immature reward buckets from the node maturity and the public claim cache. */
    static void testRewardMaturityBuckets() {
        String bondsText = "height 61200 epoch 1912; window 1912..1925 (open); eligible weight 0 Z0\n"
                + "#0 100.00000000 Z0 open from epoch 1900 active claims 1 (0.50000000 Z0) missed 0\n";
        WatchBonds.Bonds bonds = WatchBonds.parse("{\"at\":1800000000,\"out\":" + WatchSnapshotBuilder.jstr(bondsText) + "}");
        String validStaking = "{\"version\":1,\"height\":61200,\"reward_maturity\":20160,"
                + "\"claims\":[{\"bond\":0,\"epoch\":1912,\"height\":61150,\"amount_atoms\":50000000}]}";
        WatchRpcJson.Balance b = WatchRpcJson.parseBalance(balanceJson(5500000000L, 5000000000L, 500000000L, 0, 0, 61234, 500000000L, 0, 0, 0, 0, 5000000000L));
        WatchRpcJson.TransfersPage t = WatchRpcJson.parseTransfers(transfersJson(61234,
                trIn(5000000000L, 61200, false, "payment"),
                trIn(500000000L, 61100, false, "miner"),
                trIn(400000000L, 60000, true, "miner")));
        WatchBonds.Staking st = WatchBonds.parseStaking(validStaking);
        WatchLedgerBuilder.Ledger l = WatchLedgerBuilder.build(b, t, bonds, true, st, 20160);
        check("maturity ledger: valid", l.ok());
        eq("maturity ledger: mining immature exact (miner at 61100 + 20160 > 61234)", 500000000L, l.miningRewardsImmatureAtoms);
        eq("maturity ledger: staking immature from claim cache (61150 + 20160 > 61234)", 50000000L, l.stakingRewardsImmatureAtoms);
        eq("maturity ledger: staking cumulative claims kept", 50000000L, l.stakingRewardsAtoms);
        check("maturity ledger: within bounds", WatchLedgerBuilder.ledgerWithinBounds(l));

        // Past maturity: both buckets drop to 0 at the same scan height while the cumulative
        // counters stay (the alert detector emits mining_mature + staking_mature).
        WatchRpcJson.Balance b2 = WatchRpcJson.parseBalance(balanceJson(5500000000L, 5000000000L, 500000000L, 0, 0, 81310, 500000000L, 0, 0, 0, 0, 5000000000L));
        WatchRpcJson.TransfersPage t2 = WatchRpcJson.parseTransfers(transfersJson(81310,
                trIn(5000000000L, 61200, false, "payment"),
                trIn(500000000L, 61100, false, "miner")));
        WatchLedgerBuilder.Ledger mature = WatchLedgerBuilder.build(b2, t2, bonds, true, st, 20160);
        check("maturity ledger: mature valid", mature.ok());
        eq("maturity ledger: mining immature drops to 0 at 61100 + 20160 = 81260 <= 81310", 0L, mature.miningRewardsImmatureAtoms);
        eq("maturity ledger: staking immature drops to 0 at 61150 + 20160 = 81310 <= 81310", 0L, mature.stakingRewardsImmatureAtoms);
        eq("maturity ledger: cumulative counters unchanged", 50000000L, mature.stakingRewardsAtoms);

        // Reader bounds cover a real long-running claim history (security-review fix): 9000 rows
        // (> the old 8192 cap) parse valid, while an existing oversized file stays present but
        // invalid so the scanner fails closed instead of treating it as absent.
        StringBuilder nineK = new StringBuilder("{\"version\":1,\"height\":61200,\"reward_maturity\":20160,\"claims\":[");
        for (int i = 0; i < 9000; i++) {
            if (i > 0) nineK.append(',');
            nineK.append("{\"bond\":0,\"epoch\":").append(i).append(",\"height\":60000,\"amount_atoms\":1}");
        }
        nineK.append("]}");
        WatchBonds.Staking bigStaking = WatchBonds.parseStaking(nineK.toString());
        check("staking cache with 9000 claims is valid (reader bound covers the writer)",
                bigStaking.present && bigStaking.valid && bigStaking.claims.size() == 9000);
        String oversizedCache = "{\"version\":1,\"height\":61200,\"reward_maturity\":20160,\"pad\":\""
                + repeat('x', 16 * 1024 * 1024) + "\"}";
        WatchBonds.Staking oversizedStaking = WatchBonds.parseStaking(oversizedCache);
        check("staking cache over the 16 MiB reader bound is present but invalid (fails closed)",
                oversizedStaking.present && !oversizedStaking.valid);

        // Without a claim cache (old/absent sidecar) the staking immature bucket is 0, never guessed.
        WatchLedgerBuilder.Ledger noCache = WatchLedgerBuilder.build(b, t, bonds, true, WatchBonds.parseStaking(null), 20160);
        check("maturity ledger: absent claim cache keeps mining exact and staking 0", noCache.ok() && noCache.miningRewardsImmatureAtoms == 500000000L && noCache.stakingRewardsImmatureAtoms == 0);

        // Cross-checks fail closed on a malformed/mismatched claim cache.
        check("maturity ledger rejects malformed claim cache", "staking claim cache malformed".equals(
                WatchLedgerBuilder.build(b, t, bonds, true, WatchBonds.parseStaking("{x"), 20160).error));
        String wrongHeight = validStaking.replace("\"height\":61200", "\"height\":61201");
        check("maturity ledger rejects a claim cache from another height", "staking claim cache does not match the bond cache height".equals(
                WatchLedgerBuilder.build(b, t, bonds, true, WatchBonds.parseStaking(wrongHeight), 20160).error));
        check("maturity ledger rejects another chain's reward maturity", "staking claim cache reward maturity does not match the node".equals(
                WatchLedgerBuilder.build(b, t, bonds, true, st, 10080).error));
        String overClaimed = validStaking.replace("50000000", "50000001");
        check("maturity ledger rejects staking immature above claimed", "staking immature rewards exceed claimed rewards".equals(
                WatchLedgerBuilder.build(b, t, bonds, true, WatchBonds.parseStaking(overClaimed), 20160).error));

        // Legacy fallback when the node reports no maturity: single-kind heuristic only.
        WatchRpcJson.TransfersPage legacyT = WatchRpcJson.parseTransfers(transfersJson(61234, trIn(5000000000L, 61200, false, "payment"), trIn(500000000L, 61100, false, "miner")));
        String noClaimsBondsText = "height 61200 epoch 1912; window 1912..1925 (open); eligible weight 0 Z0\n"
                + "#0 100.00000000 Z0 open from epoch 1900 active claims 0 (0 Z0) missed 0\n";
        WatchBonds.Bonds noClaimsBonds = WatchBonds.parse("{\"at\":1800000000,\"out\":" + WatchSnapshotBuilder.jstr(noClaimsBondsText) + "}");
        WatchLedgerBuilder.Ledger legacy = WatchLedgerBuilder.build(b, legacyT, noClaimsBonds, true, null, 0);
        check("maturity ledger: unknown node maturity uses the single-kind heuristic", legacy.ok() && legacy.miningRewardsImmatureAtoms == 500000000L && legacy.stakingRewardsImmatureAtoms == 0);

        // Legacy node + valid claim cache: the cache's own validated reward_maturity computes
        // the staking bucket exactly (security-review fix).
        WatchLedgerBuilder.Ledger legacyCache = WatchLedgerBuilder.build(b, t, bonds, true, st, 0);
        check("maturity ledger: legacy node uses the claim cache reward_maturity for staking",
                legacyCache.ok() && legacyCache.stakingRewardsImmatureAtoms == 50000000L && legacyCache.stakingRewardsAtoms == 50000000L);

        // Legacy node without a cache: staking-only wallet falls back to the single-kind
        // heuristic; a malformed cache still fails closed even while the bond cache is unknown.
        String stakingBondsText = "height 61200 epoch 1912; window 1912..1925 (open); eligible weight 0 Z0\n"
                + "#0 100.00000000 Z0 open from epoch 1900 active claims 1 (5.00000000 Z0) missed 0\n";
        WatchBonds.Bonds stakingBonds = WatchBonds.parse("{\"at\":1800000000,\"out\":" + WatchSnapshotBuilder.jstr(stakingBondsText) + "}");
        WatchRpcJson.Balance stakeOnlyB = WatchRpcJson.parseBalance(balanceJson(5500000000L, 5000000000L, 500000000L, 0, 0, 61234, 0, 0, 500000000L, 0, 0, 5000000000L));
        WatchRpcJson.TransfersPage stakingT = WatchRpcJson.parseTransfers(transfersJson(61234,
                trIn(5000000000L, 61200, false, "payment"),
                trIn(500000000L, 61100, false, "staking")));
        WatchLedgerBuilder.Ledger legacyStaking = WatchLedgerBuilder.build(stakeOnlyB, stakingT, stakingBonds, true, null, 0);
        check("maturity ledger: legacy staking-only wallet attributes reward-only immature balance to staking",
                legacyStaking.ok() && legacyStaking.miningRewardsImmatureAtoms == 0L && legacyStaking.stakingRewardsImmatureAtoms == 500000000L);
        check("maturity ledger: malformed claim cache fails closed even when bondsKnown is false", "staking claim cache malformed".equals(
                WatchLedgerBuilder.build(b, t, bonds, false, WatchBonds.parseStaking("{x"), 20160).error));
        check("maturity ledger: unreadable/oversized claim cache sentinel fails closed when bondsKnown is false", "staking claim cache malformed".equals(
                WatchLedgerBuilder.build(b, t, bonds, false, WatchBonds.parseStaking("{"), 20160).error));
    }

    // ------------------------------------------------------------------ WatchSnapshotBuilder + golden fixture

    static final String GOLDEN_TIP = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    static final long GOLDEN_AT = 1800000000L;

    /** The golden snapshot's bond cache text (13 x 100 Z0 bonds = 1300 Z0 bonded, cumulative claims 2.5 Z0). */
    static final String GOLDEN_BONDS_CACHE = "{\"at\":1799999800,\"out\":\"height 61200 epoch 1912; window 1912..1925 (open); eligible weight 0 Z0\\n"
            + "#0 100.00000000 Z0 open from epoch 1900 active claims 1 (0.5 Z0) missed 0\\n"
            + "#1 100.00000000 Z0 open from epoch 1900 active claims 1 (0.5 Z0) missed 0\\n"
            + "#2 100.00000000 Z0 open from epoch 1900 active claims 1 (0.5 Z0) missed 0\\n"
            + "#3 100.00000000 Z0 open from epoch 1900 active claims 1 (0.5 Z0) missed 0\\n"
            + "#4 100.00000000 Z0 open from epoch 1900 active claims 1 (0.5 Z0) missed 0\\n"
            + "#5 100.00000000 Z0 open from epoch 1900 active claims 0 (0 Z0) missed 0\\n"
            + "#6 100.00000000 Z0 open from epoch 1900 active claims 0 (0 Z0) missed 0\\n"
            + "#7 100.00000000 Z0 open from epoch 1900 active claims 0 (0 Z0) missed 0\\n"
            + "#8 100.00000000 Z0 open from epoch 1900 active claims 0 (0 Z0) missed 0\\n"
            + "#9 100.00000000 Z0 open from epoch 1900 active claims 0 (0 Z0) missed 0\\n"
            + "#10 100.00000000 Z0 open from epoch 1900 active claims 0 (0 Z0) missed 0\\n"
            + "#11 100.00000000 Z0 open from epoch 1900 active claims 0 (0 Z0) missed 0\\n"
            + "#12 100.00000000 Z0 open from epoch 1900 active claims 0 (0 Z0) missed 0\\n\"}";

    static WatchRpcJson.Transfer goldenTr(long amount, long height, long confirmations, String kind) {
        WatchRpcJson.Transfer x = new WatchRpcJson.Transfer();
        x.type = "in";
        x.amount = amount;
        x.fee = 0;
        x.height = height;
        x.confirmations = confirmations;
        x.isFinal = true;
        x.spent = false;
        x.kind = kind;
        return x;
    }

    /**
     * The golden snapshot is produced end to end from a consistent watch-only balance, transfer
     * page and bond cache through WatchLedgerBuilder.build (review fix: the fixture must be a
     * snapshot the scanner can actually emit, not a hand-filled Ledger object).
     */
    static WatchSnapshotBuilder.Snapshot goldenSnapshot() {
        WatchRpcJson.Transfer[] trs = {
            goldenTr(5000000000L, 61200, 35, "payment"),
            goldenTr(500000000L, 61100, 135, "miner"),
            goldenTr(2000000000L, 61210, 25, "staking"),
            goldenTr(2000000000L, 61220, 15, "staking"),
            goldenTr(2000000000L, 61230, 5, "staking"),
        };
        StringBuilder t = new StringBuilder("{\"result\":{\"credit_depth\":40,\"finalized_height\":61234,\"height\":61234,\"transfers\":[");
        for (int i = 0; i < trs.length; i++) {
            if (i > 0) t.append(',');
            t.append("{\"type\":\"in\",\"amount\":").append(trs[i].amount).append(",\"fee\":0,\"height\":").append(trs[i].height)
                    .append(",\"confirmations\":").append(trs[i].confirmations).append(",\"final\":true,\"safe\":true,\"spent\":false,\"kind\":\"").append(trs[i].kind).append("\"}");
        }
        t.append("]}}");
        WatchRpcJson.Balance bal = WatchRpcJson.parseBalance(balanceJson(11500000000L, 11000000000L, 500000000L, 0, 0, 61234,
                500000000L, 0, 6000000000L, 0, 0, 5000000000L));
        WatchRpcJson.TransfersPage page = WatchRpcJson.parseTransfers(t.toString());
        WatchBonds.Bonds bonds = WatchBonds.parse(GOLDEN_BONDS_CACHE);
        WatchLedgerBuilder.Ledger l = WatchLedgerBuilder.build(bal, page, bonds, true);
        check("golden inputs pass WatchLedgerBuilder.build", l.ok());
        eq("golden ledger: spendable", 11000000000L, l.spendableAtoms);
        eq("golden ledger: immature", 500000000L, l.immatureAtoms);
        eq("golden ledger: bonded", 130000000000L, l.bondedAtoms);
        eq("golden ledger: bond count", 13L, l.bondCount);
        eq("golden ledger: deposits", 5000000000L, l.depositsAtoms);
        eq("golden ledger: mining rewards", 500000000L, l.miningRewardsAtoms);
        eq("golden ledger: staking rewards", 250000000L, l.stakingRewardsAtoms);
        eq("golden ledger: note count", 5L, l.noteCount);
        WatchRpcJson.Rewards rw = new WatchRpcJson.Rewards();
        rw.supported = true;
        rw.registered = true;
        rw.claimable = 1234;
        rw.total = 5678;
        List<WatchRpcJson.Transfer> tr = new ArrayList<WatchRpcJson.Transfer>(java.util.Arrays.asList(trs));
        return WatchSnapshotBuilder.live(61234, GOLDEN_TIP, GOLDEN_AT, l, true, 1799999800L, 61200, rw, tr);
    }

    static final String GOLDEN_JSON = "{\"version\":1,\"view_level\":\"full\",\"connected\":true,\"canonical\":true,"
            + "\"node_height\":61234,\"scan_height\":61234,\"node_tip_hash\":\"" + GOLDEN_TIP + "\",\"scan_tip_hash\":\"" + GOLDEN_TIP + "\","
            + "\"last_good_height\":61234,\"last_good_hash\":\"" + GOLDEN_TIP + "\",\"snapshot_at\":1800000000,\"snapshot_expired\":false,\"lag_reason\":\"\","
            + "\"ledger\":{\"spendable_atoms\":11000000000,\"immature_atoms\":500000000,\"bonded_atoms\":130000000000,\"bond_count\":13,"
            + "\"pending_change_atoms\":0,\"pending_out_atoms\":0,\"deposits_atoms\":5000000000,\"mining_rewards_atoms\":500000000,"
            + "\"staking_rewards_atoms\":250000000,\"mining_rewards_immature_atoms\":0,\"staking_rewards_immature_atoms\":0,\"note_count\":5},"
            + "\"bonds_known\":true,\"bond_cache_at\":1799999800,\"bond_cache_height\":61200,"
            + "\"rewards\":{\"supported\":true,\"registered\":true,\"claimable_atoms\":1234,\"total_atoms\":5678},"
            + "\"transfers\":[{\"type\":\"in\",\"direction\":\"in\",\"kind\":\"staking\",\"amount_atoms\":2000000000,\"fee_atoms\":0,\"height\":61230,\"confirmations\":5,\"final\":true,\"spent\":false},"
            + "{\"type\":\"in\",\"direction\":\"in\",\"kind\":\"staking\",\"amount_atoms\":2000000000,\"fee_atoms\":0,\"height\":61220,\"confirmations\":15,\"final\":true,\"spent\":false},"
            + "{\"type\":\"in\",\"direction\":\"in\",\"kind\":\"staking\",\"amount_atoms\":2000000000,\"fee_atoms\":0,\"height\":61210,\"confirmations\":25,\"final\":true,\"spent\":false},"
            + "{\"type\":\"in\",\"direction\":\"in\",\"kind\":\"payment\",\"amount_atoms\":5000000000,\"fee_atoms\":0,\"height\":61200,\"confirmations\":35,\"final\":true,\"spent\":false},"
            + "{\"type\":\"in\",\"direction\":\"in\",\"kind\":\"miner\",\"amount_atoms\":500000000,\"fee_atoms\":0,\"height\":61100,\"confirmations\":135,\"final\":true,\"spent\":false}]}";

    static void testSnapshotBuilder() throws Exception {
        WatchSnapshotBuilder.Snapshot g = goldenSnapshot();
        String out = WatchSnapshotBuilder.render(g, GOLDEN_AT + 10);
        eq("golden live snapshot renders byte-for-byte", GOLDEN_JSON, out);
        check("golden snapshot validates", WatchSnapshotBuilder.validate(g, GOLDEN_AT + 10) == null);
        // The same fixture file is read by a Rust test (acc_parse_watch_snapshot + evaluate -> Live/Green).
        File fx = new File(System.getenv("Z0_ROOT") == null ? "." : System.getenv("Z0_ROOT"), "tests/host/fixtures/watch-snapshot.golden.json");
        check("tests/host/fixtures/watch-snapshot.golden.json exists", fx.isFile());
        if (fx.isFile()) {
            String fileText = new String(Files.readAllBytes(fx.toPath()), StandardCharsets.UTF_8).trim();
            eq("golden fixture file equals the builder output", GOLDEN_JSON, fileText);
        }
        check("future-dated snapshot is rejected by render", WatchSnapshotBuilder.render(g, GOLDEN_AT - 1) == null);
        check("snapshot at exactly snapshot_at renders", WatchSnapshotBuilder.render(g, GOLDEN_AT) != null);
        // The rendered snapshot carries every required parser field.
        Object parsed = NodeRpcJson.parse(out);
        check("golden snapshot is valid JSON", parsed instanceof java.util.Map);
        java.util.Map<?, ?> m = (java.util.Map<?, ?>) parsed;
        check("golden has all 12 ledger fields", m.get("ledger") instanceof java.util.Map && ((java.util.Map<?, ?>) m.get("ledger")).size() == 12);
        check("golden carries exactly the 19 documented top-level keys", m.size() == 19);

        // Invalid inputs never emit a partial snapshot.
        WatchSnapshotBuilder.Snapshot bad = goldenSnapshot();
        bad.viewLevel = "weird";
        check("render rejects an invalid view_level", WatchSnapshotBuilder.render(bad, GOLDEN_AT + 10) == null);
        bad = goldenSnapshot();
        bad.nodeHeight = 0;
        check("render rejects node_height 0", WatchSnapshotBuilder.render(bad, GOLDEN_AT + 10) == null);
        bad = goldenSnapshot();
        bad.scanHeight = -1;
        check("render rejects negative scan_height", WatchSnapshotBuilder.render(bad, GOLDEN_AT + 10) == null);
        bad = goldenSnapshot();
        bad.snapshotAt = 0;
        check("render rejects snapshot_at 0", WatchSnapshotBuilder.render(bad, GOLDEN_AT + 10) == null);
        bad = goldenSnapshot();
        bad.nodeTipHash = "";
        check("render rejects an empty tip hash", WatchSnapshotBuilder.render(bad, GOLDEN_AT + 10) == null);
        bad = goldenSnapshot();
        bad.scanTipHash = "abcd";
        check("render rejects a non-128-hex tip hash", WatchSnapshotBuilder.render(bad, GOLDEN_AT + 10) == null);
        bad = goldenSnapshot();
        bad.ledger.error = "x";
        check("render rejects a ledger with an error", WatchSnapshotBuilder.render(bad, GOLDEN_AT + 10) == null);
        bad = goldenSnapshot();
        bad.ledger = null;
        check("render rejects a missing ledger", WatchSnapshotBuilder.render(bad, GOLDEN_AT + 10) == null);
        bad = goldenSnapshot();
        bad.ledger.spendableAtoms = WatchPolicy.MAX_ATOMS;
        check("render rejects an atom value >= 2^53", WatchSnapshotBuilder.render(bad, GOLDEN_AT + 10) == null);
        bad = goldenSnapshot();
        bad.ledger.noteCount = WatchPolicy.MAX_U32 + 1;
        check("render rejects a count > u32 max", WatchSnapshotBuilder.render(bad, GOLDEN_AT + 10) == null);
        bad = goldenSnapshot();
        bad.scanHeight = 61235;
        check("render rejects a connected view with scan ahead of node", WatchSnapshotBuilder.render(bad, GOLDEN_AT + 10) == null);
        bad = goldenSnapshot();
        bad.scanTipHash = hash(5, 5);
        check("render rejects a connected synced view whose scan tip differs from the node tip", WatchSnapshotBuilder.render(bad, GOLDEN_AT + 10) == null);
        bad = goldenSnapshot();
        bad.rewards = new WatchRpcJson.Rewards();
        bad.rewards.total = 10;
        bad.rewards.claimable = 11;
        check("render rejects rewards with claimable > total", WatchSnapshotBuilder.render(bad, GOLDEN_AT + 10) == null);
        bad = goldenSnapshot();
        bad.lastGoodHeight = 5;
        bad.lastGoodHash = "zz";
        check("render rejects a non-hex last_good_hash", WatchSnapshotBuilder.render(bad, GOLDEN_AT + 10) == null);
        check("render rejects null snapshot", WatchSnapshotBuilder.render(null, GOLDEN_AT) == null);

        // Behind variant: node ahead of scan; last good unchanged; no numbers shown by evaluate.
        WatchLedgerBuilder.Ledger l = goldenSnapshot().ledger;
        WatchSnapshotBuilder.Snapshot behind = WatchSnapshotBuilder.behind(62000, hash(62, 1), 61234, GOLDEN_TIP, 61000, hash(61, 1), GOLDEN_AT, l, false, 0, 0, null, null);
        String bj = WatchSnapshotBuilder.render(behind, GOLDEN_AT + 5);
        check("behind snapshot renders", bj != null);
        check("behind snapshot: connected and canonical true", bj.contains("\"connected\":true") && bj.contains("\"canonical\":true"));
        check("behind snapshot: node at 62000, scan at 61234, last good unchanged", bj.contains("\"node_height\":62000,\"scan_height\":61234,") && bj.contains("\"last_good_height\":61000"));
        check("behind snapshot: bonds_known false zeroes cache fields", bj.contains("\"bonds_known\":false,\"bond_cache_at\":0,\"bond_cache_height\":0,\"rewards\":null,\"transfers\":[]"));
        check("behind snapshot validates", WatchSnapshotBuilder.validate(behind, GOLDEN_AT + 5) == null);
        WatchSnapshotBuilder.Snapshot behindNoCp = WatchSnapshotBuilder.behind(120, hash(12, 1), 100, hash(10, 1), 0, "", GOLDEN_AT, l, false, 0, 0, null, null);
        check("behind snapshot without any checkpoint (last_good 0 / empty hash) is valid", WatchSnapshotBuilder.render(behindNoCp, GOLDEN_AT) != null);

        // Disconnected variant: last known fields + snapshot_at preserved + connected false.
        WatchSnapshotBuilder.Snapshot disc = WatchSnapshotBuilder.disconnected(61234, GOLDEN_TIP, 61234, GOLDEN_TIP, 61234, GOLDEN_TIP, GOLDEN_AT, l, true, 1799999800L, 61200, null);
        String dj = WatchSnapshotBuilder.render(disc, GOLDEN_AT + 500);
        check("disconnected snapshot renders with the old snapshot_at (ages to Stale/Red)", dj != null && dj.contains("\"connected\":false") && dj.contains("\"canonical\":true")
                && dj.contains("\"snapshot_at\":1800000000") && dj.contains("\"transfers\":[]") && dj.contains("\"bonds_known\":true"));
        check("disconnected snapshot keeps the last good ledger", dj.contains("\"spendable_atoms\":11000000000") && dj.contains("\"bonded_atoms\":130000000000"));
        check("disconnected snapshot rejects future snapshot_at", WatchSnapshotBuilder.render(disc, GOLDEN_AT - 1) == null);

        // History: newest first, sanitized tokens, capped at 100, malformed entries skipped.
        List<WatchRpcJson.Transfer> many = new ArrayList<WatchRpcJson.Transfer>();
        for (int i = 0; i < 150; i++) {
            WatchRpcJson.Transfer t = new WatchRpcJson.Transfer();
            t.type = "in";
            t.amount = i;
            t.fee = 0;
            t.height = 1000 + i;
            t.confirmations = i;
            t.isFinal = i % 2 == 0;
            t.spent = i % 3 == 0;
            t.kind = i == 149 ? "  Miner/EVM <script>\n" : "payment";
            many.add(t);
        }
        WatchRpcJson.Transfer badT = new WatchRpcJson.Transfer();
        badT.type = "in";
        badT.amount = -5;
        badT.height = 5;
        many.add(badT);
        many.add(null);
        List<WatchSnapshotBuilder.HistoryEntry> hist = WatchSnapshotBuilder.historyFrom(many);
        eq("history capped at 100 entries", 100, hist.size());
        eq("history newest first", 1149L, hist.get(0).height);
        eq("history entry 99 is height 1050", 1050L, hist.get(99).height);
        eq("history kind sanitized", "minerevmscript", hist.get(0).kind);
        WatchRpcJson.Transfer mk = new WatchRpcJson.Transfer();
        mk.type = "in";
        mk.amount = 7;
        mk.fee = 0;
        mk.confirmations = 0;
        mk.height = 10;
        mk.kind = "  ";
        List<WatchSnapshotBuilder.HistoryEntry> h2 = WatchSnapshotBuilder.historyFrom(java.util.Arrays.asList(mk));
        eq("empty kind falls back to unknown", "unknown", h2.get(0).kind);
        eq("sanitizeToken caps at 32 chars", 32, WatchSnapshotBuilder.sanitizeToken(repeat('K', 60), 32, "unknown").length());
        eq("sanitizeToken lowercases and drops bad chars", "abc9", WatchSnapshotBuilder.sanitizeToken("A b/C! <9>", 32, "unknown"));
        eq("sanitizeToken keeps underscore and hyphen", "a_b-c", WatchSnapshotBuilder.sanitizeToken("A_b-C", 32, "unknown"));
        eq("sanitizeToken empty fallback", "unknown", WatchSnapshotBuilder.sanitizeToken("***", 32, "unknown"));
        eq("jstr escapes quotes, backslash and control chars", "\"a\\\"b\\\\c\\n\\u0001\"", WatchSnapshotBuilder.jstr("a\"b\\c\n\u0001"));
        check("lag_reason is cleaned and capped in render", !WatchSnapshotBuilder.render(withLag(goldenSnapshot(), "behind\u0007 node"), GOLDEN_AT + 5).contains("\u0007")
                && WatchSnapshotBuilder.render(withLag(goldenSnapshot(), repeat('x', 400)), GOLDEN_AT + 5).contains("\"lag_reason\":\"" + repeat('x', 200) + "\""));
        WatchSnapshotBuilder.Snapshot tooMany = goldenSnapshot();
        tooMany.transfers = new ArrayList<WatchSnapshotBuilder.HistoryEntry>();
        for (int i = 0; i < 101; i++) tooMany.transfers.add(new WatchSnapshotBuilder.HistoryEntry());
        check("render rejects > 100 history entries", WatchSnapshotBuilder.render(tooMany, GOLDEN_AT + 5) == null);
    }

    static WatchSnapshotBuilder.Snapshot withLag(WatchSnapshotBuilder.Snapshot s, String lag) {
        s.lagReason = lag;
        return s;
    }

    // ------------------------------------------------------------------ WatchRpcClient

    static void testRpcClient() throws Exception {
        eq("requestBody getinfo", "{\"method\":\"getinfo\",\"params\":{}}", WatchRpcClient.requestBody("getinfo", "{}"));
        eq("requestBody getheaders", "{\"method\":\"getheaders\",\"params\":{\"from\":500,\"count\":1}}", WatchRpcClient.requestBody("getheaders", "{\"from\":500,\"count\":1}"));
        eq("requestBody empty params defaults to {}", "{\"method\":\"refresh\",\"params\":{}}", WatchRpcClient.requestBody("refresh", null));
        boolean threw = false;
        try {
            WatchRpcClient.requestBody("get info", "{}");
        } catch (IllegalArgumentException e) {
            threw = true;
        }
        check("requestBody rejects an unsafe method name", threw);
        threw = false;
        try {
            WatchRpcClient.requestBody("GetInfo", "{}");
        } catch (IllegalArgumentException e) {
            threw = true;
        }
        check("requestBody rejects uppercase method names", threw);

        check("isUsableToken accepts 16+ visible chars", WatchRpcClient.isUsableToken("0123456789abcdef"));
        check("isUsableToken rejects short tokens", !WatchRpcClient.isUsableToken("0123456789abcde"));
        check("isUsableToken rejects whitespace", !WatchRpcClient.isUsableToken("0123456789abcde f"));
        check("isUsableToken rejects null", !WatchRpcClient.isUsableToken(null));

        File dir = Files.createTempDirectory("z0-watch-client").toFile();
        try {
            File tok = new File(dir, "token");
            check("readToken missing file -> empty", "".equals(WatchRpcClient.readToken(tok)));
            check("readToken missing null -> empty", "".equals(WatchRpcClient.readToken(null)));
            Files.write(tok.toPath(), "  abcdef0123456789abcdef  \n".getBytes(StandardCharsets.UTF_8));
            eq("readToken trims the token file", "abcdef0123456789abcdef", WatchRpcClient.readToken(tok));
            File bigTok = new File(dir, "bigtoken");
            try (FileOutputStream os = new FileOutputStream(bigTok)) {
                os.write(repeat('a', 5000).getBytes(StandardCharsets.UTF_8));
            }
            eq("readToken rejects a > 4 KiB file", "", WatchRpcClient.readToken(bigTok));

            File priv = new File(dir, "run/secrets/watchrpc-1.txt");
            eq("randomHex length", 64, WatchRpcClient.randomHex(32).length());
            check("writePrivate creates a file", WatchRpcClient.writePrivate(priv, "secret-line\n"));
            eq("writePrivate content", "secret-line\n", new String(Files.readAllBytes(priv.toPath()), StandardCharsets.UTF_8));
            check("writePrivate overwrites atomically", WatchRpcClient.writePrivate(priv, "next\n") && "next\n".equals(new String(Files.readAllBytes(priv.toPath()), StandardCharsets.UTF_8)));
            File snap = new File(dir, "run/watch.snapshot.json");
            check("writeAtomicTmp writes the target via its temp name", WatchRpcClient.writeAtomicTmp(snap, "{\"a\":1}", "watch.snapshot.json.tmp") && "{\"a\":1}".equals(new String(Files.readAllBytes(snap.toPath()), StandardCharsets.UTF_8)));
            check("writeAtomicTmp leaves no temp behind", !new File(dir, "run/watch.snapshot.json.tmp").exists());

            // Loopback HTTP stub (JDK HttpServer) with bearer + method checks.
            final String token = "stubtoken0123456789";
            final List<String> seenAuth = new ArrayList<String>();
            final List<String> seenBodies = new ArrayList<String>();
            HttpServer srv = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
            srv.createContext("/", new HttpHandler() {
                public void handle(HttpExchange ex) throws java.io.IOException {
                    String auth = ex.getRequestHeaders().getFirst("Authorization");
                    seenAuth.add(auth == null ? "" : auth);
                    java.io.ByteArrayOutputStream rb = new java.io.ByteArrayOutputStream();
                    byte[] rbuf = new byte[4096];
                    int rn;
                    while ((rn = ex.getRequestBody().read(rbuf)) > 0) rb.write(rbuf, 0, rn);
                    byte[] req = rb.toByteArray();
                    String body = new String(req, StandardCharsets.UTF_8);
                    seenBodies.add(body);
                    byte[] resp;
                    int code = 200;
                    if (!("Bearer " + token).equals(auth)) {
                        code = 401;
                        resp = "{\"error\":\"unauthorized\"}".getBytes(StandardCharsets.UTF_8);
                    } else if (body.contains("\"getinfo\"")) {
                        resp = ("{\"result\":{\"height\":59700,\"tip\":\"" + TIP_A + "\"}}").getBytes(StandardCharsets.UTF_8);
                    } else if (body.contains("\"getheaders\"")) {
                        resp = HEADERS_AT.getBytes(StandardCharsets.UTF_8);
                    } else {
                        resp = "{\"result\":{\"height\":61234}}".getBytes(StandardCharsets.UTF_8);
                    }
                    ex.getResponseHeaders().set("Content-Type", "application/json");
                    ex.sendResponseHeaders(code, resp.length);
                    OutputStream os = ex.getResponseBody();
                    os.write(resp);
                    os.close();
                }
            });
            srv.start();
            try {
                int port = srv.getAddress().getPort();
                String gi = WatchRpcClient.post(port, token, "getinfo", "{}", 1500, 4000);
                WatchRpcJson.NodeInfo ni = WatchRpcJson.parseNodeInfo(gi);
                check("WatchRpcClient.post getinfo round-trips", ni != null && ni.height == 59700 && TIP_A.equals(ni.tip));
                eq("stub saw the bearer token", "Bearer " + token, seenAuth.get(seenAuth.size() - 1));
                eq("stub saw the JSON-RPC request body", "{\"method\":\"getinfo\",\"params\":{}}", seenBodies.get(seenBodies.size() - 1));
                String hdr = WatchRpcClient.post(port, token, "getheaders", "{\"from\":500,\"count\":1}", 1500, 4000);
                WatchRpcJson.HeadersAt ha = WatchRpcJson.parseHeadersAt(hdr, 500);
                check("WatchRpcClient.post getheaders round-trips", ha != null && ha.ok() && TIP_A.equals(ha.id));
                eq("unauthorized (401) reply -> null", null, WatchRpcClient.post(port, "wrongtoken0123456789", "getinfo", "{}", 1500, 4000));
                check("portOpen reports the stub port open", WatchRpcClient.portOpen(port, 500));
                check("short token is refused before any connection", WatchRpcClient.post(port, "short", "getinfo", "{}", 300, 300) == null);
            } finally {
                srv.stop(0);
            }
            check("portOpen reports a closed port", !WatchRpcClient.portOpen(1, 300));
            // A closed port (the stub was stopped) returns null quickly, never throws.
            eq("post to a dead port returns null", null, WatchRpcClient.post(1, token, "getinfo", "{}", 300, 300));
        } finally {
            deleteTree(dir);
        }
    }

    static void deleteTree(File f) {
        if (f == null) return;
        File[] kids = f.listFiles();
        if (kids != null) for (File k : kids) deleteTree(k);
        f.delete();
    }

    public static void main(String[] args) throws Exception {
        testIdentity();
        testSettingsAndDecide();
        testArgvAndBackoff();
        testVerifyCanonical();
        testSelectRollback();
        testRpcJson();
        testBonds();
        testLedgerBuilder();
        testRewardMaturityBuckets();
        testSnapshotBuilder();
        testRpcClient();
        System.out.println();
        System.out.println("WatchHelpers tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
