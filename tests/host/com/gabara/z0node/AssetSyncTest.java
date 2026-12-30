package com.gabara.z0node;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Host tests for the pure-Java v3.0.0 migration helpers (AssetSync, ReplayLog). No Android
 * imports, no emulator: they exercise the exact planning, config-policy and log-parsing code
 * the app runs. Run with tests/host/run_java_tests.sh.
 */
public class AssetSyncTest {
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

    static final String H1 = "1111111111111111111111111111111111111111111111111111111111111111";
    static final String H2 = "2222222222222222222222222222222222222222222222222222222222222222";
    static final String H3 = "3333333333333333333333333333333333333333333333333333333333333333";
    static final String HX = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    static Map<String, String> map(String... kv) {
        LinkedHashMap<String, String> m = new LinkedHashMap<>();
        for (int i = 0; i + 1 < kv.length; i += 2) m.put(kv[i], kv[i + 1]);
        return m;
    }

    static void testManifest() {
        Map<String, String> m = AssetSync.parseManifest(H1 + "  genesis.json\n" + H2 + " *payment-suites/pa2-main/vk_1x1.bin\n# comment\n\n");
        check("manifest: parses hash + path lines and the binary '*' marker", m != null && m.size() == 2 && H2.equals(m.get("payment-suites/pa2-main/vk_1x1.bin")));
        check("manifest: upper-case hash normalised", H1.toUpperCase().equals(H1) && (AssetSync.parseManifest("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA  a.txt") != null));
        check("manifest: malformed hash length rejected", AssetSync.parseManifest("abc  a.txt") == null);
        check("manifest: non-hex hash rejected", AssetSync.parseManifest("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz  a.txt") == null);
        check("manifest: '..' path rejected", AssetSync.parseManifest(H1 + "  ../escape.txt") == null);
        check("manifest: absolute path rejected", AssetSync.parseManifest(H1 + "  /etc/passwd") == null);
        check("manifest: backslash path rejected", AssetSync.parseManifest(H1 + "  a\\b.txt") == null);
        check("manifest: empty segment rejected", AssetSync.parseManifest(H1 + "  a//b.txt") == null);
        check("manifest: duplicate path rejected", AssetSync.parseManifest(H1 + "  a.txt\n" + H2 + "  a.txt") == null);
        check("manifest: empty text rejected", AssetSync.parseManifest("") == null && AssetSync.parseManifest(null) == null);
        check("safe path: nested relative accepted", AssetSync.isSafeRelPath("epoch-roots/er1-main/manifest.txt"));
        check("safe path: drive letter rejected", !AssetSync.isSafeRelPath("C:/x"));
    }

    static void testPlanNetwork() {
        Map<String, String> bundle = map("genesis.json", AssetSync.MAINNET_GENESIS_SHA256, "payment-suites/pa2-main/manifest.txt", H1, "payment-suites/pa2-main-d2w/manifest.txt", H2);
        Map<String, String> legacy = map("genesis.json", AssetSync.MAINNET_GENESIS_SHA256, "payment-suites/pa2-main/manifest.txt", H1);

        // fresh install: nothing live yet -> everything installed, nothing blocked
        AssetSync.Plan p = AssetSync.planNetwork(bundle, legacy, new LinkedHashMap<String, String>());
        check("fresh: all bundle files installed", p.blocked == null && p.genesisVerified && p.install.size() == 3 && p.keep.isEmpty() && p.modified.isEmpty());

        // upgrade from 2.2.0: the 90 old files match, the new suite is installed
        Map<String, String> liveOld = map("genesis.json", AssetSync.MAINNET_GENESIS_SHA256, "payment-suites/pa2-main/manifest.txt", H1);
        p = AssetSync.planNetwork(bundle, legacy, liveOld);
        eq("upgrade: only the new payment suite is installed", 1, p.install.size());
        check("upgrade: new file is the d2w manifest", p.install.contains("payment-suites/pa2-main-d2w/manifest.txt"));
        eq("upgrade: old matching files kept", 2, p.keep.size());
        check("upgrade: network complete, genesis verified", p.networkComplete() && p.genesisVerified);

        // interrupted migration: the new file exists with the bundle hash now -> nothing to do
        Map<String, String> liveHalf = map("genesis.json", AssetSync.MAINNET_GENESIS_SHA256, "payment-suites/pa2-main/manifest.txt", H1, "payment-suites/pa2-main-d2w/manifest.txt", H2);
        p = AssetSync.planNetwork(bundle, legacy, liveHalf);
        check("resume: fully applied bundle plans no changes", p.install.isEmpty() && p.keep.size() == 3 && p.networkComplete());

        // a bundle file whose content changed since 2.2.0 and is still the unmodified legacy file -> updated
        Map<String, String> bundle2 = map("genesis.json", AssetSync.MAINNET_GENESIS_SHA256, "payment-suites/pa2-main/manifest.txt", H3);
        p = AssetSync.planNetwork(bundle2, legacy, liveOld);
        check("changed legacy app-managed file is updated", p.install.size() == 1 && p.install.contains("payment-suites/pa2-main/manifest.txt") && p.modified.isEmpty());

        // unknown modification of a required bundle file: reported, never installed over, blocks the network migration
        Map<String, String> liveEdited = map("genesis.json", AssetSync.MAINNET_GENESIS_SHA256, "payment-suites/pa2-main/manifest.txt", HX);
        p = AssetSync.planNetwork(bundle, legacy, liveEdited);
        check("unknown modification detected", p.modified.size() == 1 && p.modified.contains("payment-suites/pa2-main/manifest.txt"));
        check("unknown modification is not overwritten", !p.install.contains("payment-suites/pa2-main/manifest.txt"));
        check("unknown modification leaves the network incomplete", !p.networkComplete());

        // modified genesis: blocked before anything changes
        Map<String, String> liveBadGenesis = map("genesis.json", HX, "payment-suites/pa2-main/manifest.txt", H1);
        p = AssetSync.planNetwork(bundle, legacy, liveBadGenesis);
        check("modified data/genesis.json blocks the migration", p.blocked != null && p.blocked.contains("genesis.json") && p.install.isEmpty());
        check("blocked plan not network-complete", !p.networkComplete());

        // a bundle whose genesis is not the z0-main genesis: refused
        Map<String, String> wrongBundle = map("genesis.json", H1, "payment-suites/pa2-main/manifest.txt", H1);
        p = AssetSync.planNetwork(wrongBundle, legacy, liveOld);
        check("bundle with a non-mainnet genesis refused", p.blocked != null && p.blocked.contains("genesis"));

        // legacy-only files: unmodified -> retired; modified -> left alone (never blocking)
        Map<String, String> legacy3 = map("genesis.json", AssetSync.MAINNET_GENESIS_SHA256, "payment-suites/old/manifest.txt", H1, "payment-suites/old2/manifest.txt", H2);
        Map<String, String> live3 = map("genesis.json", AssetSync.MAINNET_GENESIS_SHA256, "payment-suites/old/manifest.txt", H1, "payment-suites/old2/manifest.txt", HX);
        p = AssetSync.planNetwork(bundle, legacy3, live3);
        check("unmodified superseded legacy file is retired", p.retire.size() == 1 && p.retire.contains("payment-suites/old/manifest.txt"));
        check("modified superseded file is left alone", p.leftAlone.size() == 1 && p.leftAlone.contains("payment-suites/old2/manifest.txt"));
        check("left-alone files do not block the migration", p.blocked == null && p.modified.isEmpty());

        // unreadable manifests
        check("null manifest blocks", AssetSync.planNetwork(null, legacy, liveOld).blocked != null);
        check("null legacy manifest blocks", AssetSync.planNetwork(bundle, null, liveOld).blocked != null);

        // interrupted / partially updated assets: one new file already installed (verified hash),
        // the other new file still missing -> only the missing one is installed
        Map<String, String> bundle3 = map("genesis.json", AssetSync.MAINNET_GENESIS_SHA256, "payment-suites/pa2-main-d2w/manifest.txt", H2, "payment-suites/pa2-main-d2w/vk_1x1.bin", H3);
        Map<String, String> livePartial = map("genesis.json", AssetSync.MAINNET_GENESIS_SHA256, "payment-suites/pa2-main-d2w/manifest.txt", H2);
        p = AssetSync.planNetwork(bundle3, legacy, livePartial);
        check("interrupted update resumes: only the missing new file is installed", p.install.size() == 1 && p.install.contains("payment-suites/pa2-main-d2w/vk_1x1.bin") && p.keep.size() == 2 && p.blocked == null);
        check("interrupted update: nothing unknown, network complete after resume", p.modified.isEmpty() && p.networkComplete());
    }

    static void testStagingSpaceAndReplayHealth() {
        long m = AssetSync.STAGING_MARGIN_BYTES;
        check("low storage: below the staging margin defers", !AssetSync.hasStagingSpace(m - 1));
        check("low storage: exactly the staging margin is enough", AssetSync.hasStagingSpace(m));
        check("low storage: plenty of space proceeds", AssetSync.hasStagingSpace(m + 1));
        check("low storage: unknown reading (-1) never blocks", AssetSync.hasStagingSpace(-1));
        eq("staging margin is 256 MiB", 256L * 1024 * 1024, m);

        long t = ReplayLog.PROGRESS_TIMEOUT_MS;
        check("prolonged first replay: fresh log write is healthy", ReplayLog.isHealthy(true, Long.MAX_VALUE / 2, t));
        check("prolonged first replay: percent advanced within the timeout is healthy", ReplayLog.isHealthy(false, t - 1, t));
        check("prolonged first replay: no progress for the timeout is not healthy", !ReplayLog.isHealthy(false, t, t));
        check("prolonged first replay: no progress recorded yet and stale log is not healthy", !ReplayLog.isHealthy(false, -1, t));
        eq("replay progress timeout is 60 min", 60L * 60 * 1000, t);
    }

    static void testConfigAction() {
        eq("fresh install: config untouched (v3 default)", AssetSync.ConfigAction.KEEP, AssetSync.configAction(true, false, false, false, false));
        eq("fresh install with archive: untouched", AssetSync.ConfigAction.KEEP, AssetSync.configAction(true, true, false, false, true));
        eq("archive mode kept", AssetSync.ConfigAction.KEEP, AssetSync.configAction(false, true, false, false, true));
        eq("Storage Saver profile (without_finality true) kept", AssetSync.ConfigAction.KEEP, AssetSync.configAction(false, false, true, false, true));
        eq("checkpoint-only explicit kept (idempotent)", AssetSync.ConfigAction.KEEP, AssetSync.configAction(false, false, false, true, true));
        eq("custom depth without flag -> checkpoint-only", AssetSync.ConfigAction.CHECKPOINT_ONLY, AssetSync.configAction(false, false, false, false, true));
        eq("explicit Storage Saver opt-out -> legacy stock", AssetSync.ConfigAction.LEGACY_STOCK, AssetSync.configAction(false, false, false, false, false));
        eq("legacy stock depth is 40,320 (two weeks)", 40320L, AssetSync.LEGACY_STOCK_DEPTH);
        eq("one-day profile depth is 2,880", 2880L, AssetSync.ONE_DAY_DEPTH);
        eq("Storage Saver depth is 20,160", 20160L, AssetSync.SAVER_DEPTH);
    }

    static void testCoreVersion() {
        eq("core version from z0d version output", "3.0.1 (gdb20455)", AssetSync.parseCoreVersion("z0d 3.0.1 (gdb20455)\n"));
        eq("core version skips noise lines", "3.0.0", AssetSync.parseCoreVersion("warning: x\nz0d 3.0.0\n"));
        eq("core version null for other output", null, AssetSync.parseCoreVersion("not a version\n"));
        eq("core version null for null", null, AssetSync.parseCoreVersion(null));
        eq("bundled core version line", "3.0.1 (gdb20455)", AssetSync.bundledCoreVersion());
        check("nine bundled binaries listed", AssetSync.BINARIES.length == 9 && AssetSync.BINARIES[0].equals("z0d"));
    }

    static void testReplayLog() {
        ReplayLog.State s = ReplayLog.parse("");
        check("empty log: not replaying, not ready", !s.replaying && !s.ready && s.percent == -1);

        s = ReplayLog.parse("z0d: P2P identity aa (x)\nz0d: loading blocks 0%\nz0d: loading blocks 12%\nz0d: loading blocks 37%\n");
        check("loading lines: replaying at the last percent", s.replaying && s.percent == 37 && !s.opened && !s.ready && s.replayedBlocks == -1);

        s = ReplayLog.parse("z0d: loading blocks 99%\nz0d: height 59700 (replayed 59700 blocks)\nz0d: P2P identity aa (x)\n");
        check("height line ends the replay phase", !s.replaying && s.opened && s.height == 59700 && s.replayedBlocks == 59700 && !s.ready);

        s = ReplayLog.parse("z0d: loading blocks 50%\nz0d: height 59700 (replayed 59700 blocks)\nz0d: RPC on http://127.0.0.1:9930 (token in x)\n");
        check("RPC line: ready", s.ready && !s.replaying && s.opened);

        // a later restart appends: the old "ready" must not hide the new replay
        s = ReplayLog.parse("z0d: height 59700 (replayed 59700 blocks)\nz0d: RPC on http://127.0.0.1:9930\n"
                + "z0d: loading blocks 3%\n");
        check("restart with loading lines: replaying again, not ready", s.replaying && s.percent == 3 && !s.ready && !s.opened && s.height == -1);

        // restart without any loading line (small store): height resets ready, then RPC on sets it
        s = ReplayLog.parse("z0d: RPC on http://127.0.0.1:9930\nz0d: height 10 (replayed 9 blocks)\n");
        check("restart without loading lines: height clears ready", !s.ready && s.opened && s.height == 10 && s.replayedBlocks == 9);
        s = ReplayLog.parse("z0d: RPC on http://127.0.0.1:9930\nz0d: height 10 (replayed 9 blocks)\nz0d: RPC on http://127.0.0.1:9930\n");
        check("restart without loading lines: RPC on sets ready again", s.ready && s.opened);

        s = ReplayLog.parse("z0d: loading blocks abc%\nz0d: loading blocks 100%\nz0d: height unknown (replayed x blocks)\n");
        check("malformed progress lines ignored", !s.replaying && !s.opened);

        s = ReplayLog.parse("z0d: loading blocks 42%\nz0d: height 5 (replayed 4 blocks, truncated an interrupted final record)\n");
        check("truncated-tail height line parsed", s.opened && s.height == 5 && s.replayedBlocks == 4);

        eq("leading int parse", 123, ReplayLog.parseLeadingInt(" 123abc"));
        eq("leading int missing", -1, ReplayLog.parseLeadingInt("abc"));
        eq("parse after key", 77, ReplayLog.parseAfter("(replayed 77 blocks)", "(replayed "));
        check("summary mentions the percent while replaying", ReplayLog.parse("z0d: loading blocks 8%\n").summary().contains("8%"));
    }

    public static void main(String[] args) {
        testManifest();
        testPlanNetwork();
        testConfigAction();
        testCoreVersion();
        testReplayLog();
        testStagingSpaceAndReplayHealth();
        System.out.println();
        System.out.println("AssetSync/ReplayLog tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
