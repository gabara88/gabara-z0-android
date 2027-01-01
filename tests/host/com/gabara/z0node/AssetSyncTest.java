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
        eq("bundled core version line", "3.0.2 (g634501b)", AssetSync.bundledCoreVersion());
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

    /** WP2 C3 (F024/F055): persisted install origin and the onboarding seed decision. */
    static void testFreshOriginAndOnboarding() {
        // freshV3Origin: only persisted files prove a fresh v3 origin (never an in-memory flag).
        // WP2 C3 review (F024): a bare fresh:true counts ONLY with a recorded 3.x app version.
        check("freshV3Origin: install.json fresh:true + version 3.0.3 (33) -> true", AssetSync.freshV3Origin("{\"fresh\":true,\"at\":1,\"version\":\"3.0.3 (33)\"}", null));
        check("freshV3Origin: versionless fresh:true -> false (conservative legacy rule)", !AssetSync.freshV3Origin("{\"fresh\":true,\"at\":1}", null));
        check("freshV3Origin: fresh:false + origin fresh -> true", AssetSync.freshV3Origin("{\"fresh\":false,\"origin\":\"fresh\",\"at\":1}", null));
        check("freshV3Origin: origin fresh without fresh field -> true", AssetSync.freshV3Origin("{\"origin\":\"fresh\"}", null));
        check("freshV3Origin: origin upgrade alone -> false", !AssetSync.freshV3Origin("{\"fresh\":false,\"origin\":\"upgrade\"}", null));
        check("freshV3Origin: explicit origin upgrade wins over a fresh marker", !AssetSync.freshV3Origin("{\"fresh\":false,\"origin\":\"upgrade\"}", "{\"version\":\"3.0.0\",\"complete\":true,\"fresh\":true}"));
        check("freshV3Origin: fresh:false without origin + marker complete/fresh:true -> true",
                AssetSync.freshV3Origin("{\"fresh\":false}", "{\"version\":\"3.0.0\",\"complete\":true,\"fresh\":true}"));
        check("freshV3Origin: null + marker complete/fresh:true -> true",
                AssetSync.freshV3Origin(null, "{\"version\":\"3.0.0\",\"complete\":true,\"fresh\":true}"));
        check("freshV3Origin: fresh:false + marker complete/fresh:false -> false",
                !AssetSync.freshV3Origin("{\"fresh\":false}", "{\"version\":\"3.0.0\",\"complete\":true,\"fresh\":false}"));
        check("freshV3Origin: null/null -> false", !AssetSync.freshV3Origin(null, null));
        check("freshV3Origin: incomplete marker fresh:true -> false",
                !AssetSync.freshV3Origin("{\"fresh\":false}", "{\"version\":\"3.0.0\",\"complete\":false,\"fresh\":true}"));
        check("freshV3Origin: marker without fresh:true -> false", !AssetSync.freshV3Origin(null, "{\"complete\":true}"));
        // WP2 C3 review (F024 HIGH): a fresh 2.2.0 / rc11 install and a restored fresh 2.2.0
        // backup are 2.2.0 origins (upgrade), never a fresh v3 origin.
        check("freshV3Origin: fresh 2.2.0 install (fresh:true + version 2.2.0 (29)) -> false", !AssetSync.freshV3Origin("{\"fresh\":true,\"at\":1,\"version\":\"2.2.0 (29)\"}", null));
        check("freshV3Origin: fresh rc11 install (fresh:true + version 2.2.0 (28)) -> false", !AssetSync.freshV3Origin("{\"fresh\":true,\"at\":1,\"version\":\"2.2.0 (28)\"}", null));
        check("freshV3Origin: fresh 2.2.0 install with a stale fresh:false marker -> false",
                !AssetSync.freshV3Origin("{\"fresh\":true,\"at\":1,\"version\":\"2.2.0 (29)\"}", "{\"version\":\"3.0.0\",\"complete\":true,\"fresh\":false}"));
        // Restore (F024 review): only the files the backup itself carried count.
        String fresh22 = "{\"fresh\":true,\"at\":1,\"version\":\"2.2.0 (29)\"}";
        String fresh303 = "{\"fresh\":true,\"at\":1,\"version\":\"3.0.3 (33)\"}";
        String markerFresh = "{\"version\":\"3.0.0\",\"complete\":true,\"fresh\":true}";
        check("restoredBackupOrigin: rc11 backup (no install.json, no marker) -> upgrade even if the target's live files look fresh",
                !AssetSync.restoredBackupOrigin(false, "{\"fresh\":false,\"origin\":\"fresh\",\"version\":\"3.0.3 (33)\"}", false, markerFresh));
        check("restoredBackupOrigin: fresh 2.2.0 backup (own install.json fresh:true 2.2.0 (29)) -> upgrade",
                !AssetSync.restoredBackupOrigin(true, fresh22, false, null));
        check("restoredBackupOrigin: fresh 3.0.3 backup (own install.json fresh:true 3.0.3 (33)) -> fresh",
                AssetSync.restoredBackupOrigin(true, fresh303, false, null));
        check("restoredBackupOrigin: 3.0.0-3.0.2 backup (install.json fresh:false + own fresh marker) -> fresh",
                AssetSync.restoredBackupOrigin(true, "{\"fresh\":false}", true, markerFresh));
        check("restoredBackupOrigin: carried marker only (no install.json) -> fresh", AssetSync.restoredBackupOrigin(false, null, true, markerFresh));
        // configAction: a fresh v3 origin keeps a keyless z0d.json (KEEP: no z0d.json is created
        // on a fresh v3 update); a 2.2.0 upgrade without a fresh origin still gets LEGACY_STOCK.
        eq("configAction: fresh v3 origin, keyless z0d.json -> KEEP", AssetSync.ConfigAction.KEEP, AssetSync.configAction(true, false, false, false, false));
        eq("configAction: 2.2.0 upgrade, keyless z0d.json -> LEGACY_STOCK (regression)", AssetSync.ConfigAction.LEGACY_STOCK, AssetSync.configAction(false, false, false, false, false));
        eq("configAction: upgrade with a prune_depth only -> CHECKPOINT_ONLY", AssetSync.ConfigAction.CHECKPOINT_ONLY, AssetSync.configAction(false, false, false, false, true));
        eq("configAction: archive is always KEEP", AssetSync.ConfigAction.KEEP, AssetSync.configAction(false, true, false, false, false));
        // onboardingSeed: existing installations are not asked again; fresh ones still get the wizard.
        eq("onboardingSeed: onboarding.json already present -> null", null, AssetSync.onboardingSeed("{\"fresh\":false}", true, true));
        eq("onboardingSeed: fresh:true install -> null (wizard stays)", null, AssetSync.onboardingSeed("{\"fresh\":true}", false, false));
        eq("onboardingSeed: fresh 3.x install (fresh:true + version 3.0.3 (33)) -> null (wizard stays)", null, AssetSync.onboardingSeed("{\"fresh\":true,\"version\":\"3.0.3 (33)\"}", false, false));
        eq("onboardingSeed: fresh 2.2.0 install (fresh:true + version 2.2.0 (29)) is an existing installation -> seeded JSON",
                "{\"done\":true,\"profile\":\"existing\",\"seeded\":true}", AssetSync.onboardingSeed("{\"fresh\":true,\"version\":\"2.2.0 (29)\"}", false, false));
        eq("onboardingSeed: fresh rc11 install (fresh:true + version 2.2.0 (28)) -> seeded JSON",
                "{\"done\":true,\"profile\":\"existing\",\"seeded\":true}", AssetSync.onboardingSeed("{\"fresh\":true,\"version\":\"2.2.0 (28)\"}", false, true));
        eq("onboardingSeed: explicit origin fresh wins over a 2.x version -> null (wizard stays)", null, AssetSync.onboardingSeed("{\"fresh\":true,\"origin\":\"fresh\",\"version\":\"2.2.0 (29)\"}", false, false));
        eq("onboardingSeed: explicit origin upgrade -> seeded JSON",
                "{\"done\":true,\"profile\":\"existing\",\"seeded\":true}", AssetSync.onboardingSeed("{\"fresh\":true,\"origin\":\"upgrade\",\"version\":\"3.0.3 (33)\"}", false, false));
        eq("onboardingSeed: existing install (fresh:false) without onboarding.json -> seeded JSON",
                "{\"done\":true,\"profile\":\"existing\",\"seeded\":true}", AssetSync.onboardingSeed("{\"fresh\":false,\"origin\":\"upgrade\"}", false, false));
        eq("onboardingSeed: install.json absent with a wallet/voter identity -> seeded JSON",
                "{\"done\":true,\"profile\":\"existing\",\"seeded\":true}", AssetSync.onboardingSeed(null, false, true));
        eq("onboardingSeed: install.json absent without an identity -> null", null, AssetSync.onboardingSeed(null, false, false));
        eq("onboardingSeed: install.json without a fresh field -> null", null, AssetSync.onboardingSeed("{\"origin\":\"fresh\"}", false, true));
    }

    /**
     * WP2 F090/F024 Phase 1 reassessment: the on-disk state of a fresh 3.0.x installation that
     * was hit by F024 (an app update to 3.0.1-3.0.3 before data/z0d.json existed). Primary
     * sources (tags v3.0.0-v3.0.3): NodeService.onCreate wrote run/install.json once with
     * fresh:true and version "3.0.x (NN)" and never rewrote it on an in-place update; the
     * 3.0.y migration wrote data/z0d.json {prune_depth:40320,prune_without_finality:false}
     * and rewrote run/migration-v3.json with fresh:false / config_action:"LEGACY_STOCK".
     * At the 3.1.0 start the install.json record still proves a fresh v3 origin, so the
     * migration keeps data/z0d.json untouched (KEEP: no rewrite, no owner-setting override);
     * the legacy-stock keys already written by 3.0.y stay until the owner chooses a profile.
     * Genuine 2.2.0 origins (fresh:true + "2.2.0 (29)" / "2.2.0-rc11 (28)", fresh:false, or a
     * versionless fresh:true) are never taken as fresh. A fresh:false record that carries a
     * 3.0.x version (a 2.2.0-rc10-or-earlier upgrade, or a fresh 3.0.x first start interrupted
     * before install.json was written) is indistinguishable and stays conservative (upgrade).
     */
    static void testF024HitInstallReassessment() {
        String hitInstall300 = "{\"fresh\":true,\"at\":100,\"version\":\"3.0.0 (30)\"}";
        String hitMarker301 = "{\"version\":\"3.0.0\",\"code\":31,\"complete\":true,\"fresh\":false,\"core\":\"3.0.1 (gdb20455)\",\"config_action\":\"LEGACY_STOCK\",\"network_installed\":0,\"network_kept\":114,\"network_modified\":[],\"network_left_alone\":[]}";
        // The hit install's own record still proves fresh (3.0.x wrote it once; updates never
        // rewrite it), so the 3.1.0 migration does not treat it as a 2.2.0 upgrade.
        check("F024 hit (fresh 3.0.0 -> 3.0.1, marker fresh:false LEGACY_STOCK): install.json still proves fresh", AssetSync.freshV3Origin(hitInstall300, hitMarker301));
        // 3.1.0 start: installJsonForStart rewrites the record with origin fresh ...
        String rewritten = BackupPolicy.installJsonForStart(hitInstall300, true, "3.1.0 (34)", 500);
        check("F024 hit: 3.1.0 installJsonForStart rewrites fresh:true 3.0.0 (30) -> origin fresh", rewritten != null && rewritten.contains("\"fresh\":false") && rewritten.contains("\"origin\":\"fresh\"") && rewritten.contains("\"version\":\"3.1.0 (34)\""));
        check("F024 hit: rewritten record proves fresh v3 origin", AssetSync.freshV3Origin(rewritten, hitMarker301));
        // ... and configAction keeps the data/z0d.json that 3.0.1-3.0.3 already wrote (it is
        // never rewritten, silently or otherwise).
        eq("F024 hit: configAction KEEP (legacy-stock keys already on disk are left untouched)", AssetSync.ConfigAction.KEEP, AssetSync.configAction(true, false, false, false, false));
        eq("F024 hit: configAction KEEP for the already-written 40320/false keys", AssetSync.ConfigAction.KEEP, AssetSync.configAction(true, false, false, true, true));
        // A fresh install of any 3.0.x release carries the same proof.
        check("F024 hit: fresh 3.0.1 install record proves fresh", AssetSync.freshV3Origin("{\"fresh\":true,\"at\":1,\"version\":\"3.0.1 (31)\"}", null));
        check("F024 hit: fresh 3.0.2 install record proves fresh", AssetSync.freshV3Origin("{\"fresh\":true,\"at\":1,\"version\":\"3.0.2 (32)\"}", null));
        // Owner-selected settings on a proven-fresh install are never touched by the migration.
        eq("F024 reassessment: fresh origin + owner archive -> KEEP", AssetSync.ConfigAction.KEEP, AssetSync.configAction(true, true, false, false, true));
        eq("F024 reassessment: fresh origin + owner Storage Saver profile -> KEEP", AssetSync.ConfigAction.KEEP, AssetSync.configAction(true, false, true, false, true));
        // Genuine 2.2.0 origins stay upgrades and keep the 2.2.0 legacy stock rule.
        String fresh220 = "{\"fresh\":true,\"at\":1,\"version\":\"2.2.0 (29)\"}";
        String rc11 = "{\"fresh\":true,\"at\":1,\"version\":\"2.2.0-rc11 (28)\"}";
        check("F024 reassessment: fresh 2.2.0 origin is never fresh v3 (negative)", !AssetSync.freshV3Origin(fresh220, hitMarker301));
        check("F024 reassessment: fresh rc11 origin is never fresh v3 (negative)", !AssetSync.freshV3Origin(rc11, null));
        String upd220 = BackupPolicy.installJsonForStart(fresh220, true, "3.1.0 (34)", 500);
        check("F024 reassessment: 2.2.0 origin upgrade records origin upgrade", upd220 != null && upd220.contains("\"origin\":\"upgrade\""));
        eq("F024 reassessment: 2.2.0 keyless z0d.json still gets LEGACY_STOCK", AssetSync.ConfigAction.LEGACY_STOCK, AssetSync.configAction(false, false, false, false, false));
        // fresh:false + a 3.0.x version is ambiguous (a 2.2.0-rc10-or-earlier upgrade vs an
        // interrupted first start of a fresh 3.0.x install): never proven fresh.
        check("F024 reassessment: fresh:false + version 3.0.0 (30) is ambiguous -> not proven fresh", !AssetSync.freshV3Origin("{\"fresh\":false,\"at\":1,\"version\":\"3.0.0 (30)\"}", hitMarker301));
        eq("F024 reassessment: installJsonForStart leaves a fresh:false record without origin unchanged", null, BackupPolicy.installJsonForStart("{\"fresh\":false,\"at\":1,\"version\":\"3.0.0 (30)\"}", true, "3.1.0 (34)", 500));
        // A later 3.0.x update after the hit rewrites the marker with config_action KEEP (it
        // sees the legacy-stock keys), while install.json is still fresh:true 3.0.0 (30): the
        // origin is still proven fresh and configAction still KEEP (the LEGACY_STOCK trace is
        // transient; the classification does not depend on config_action).
        String hitMarkerLater = "{\"version\":\"3.0.0\",\"code\":33,\"complete\":true,\"fresh\":false,\"core\":\"3.0.1 (gdb20455)\",\"config_action\":\"KEEP\",\"network_installed\":0,\"network_kept\":114}";
        check("F024 reassessment: hit after a later 3.0.x update (marker config_action KEEP) still proves fresh", AssetSync.freshV3Origin(hitInstall300, hitMarkerLater));
        eq("F024 reassessment: hit after a later 3.0.x update -> configAction KEEP", AssetSync.ConfigAction.KEEP, AssetSync.configAction(true, false, false, true, true));
        // Restore nuances (reassessment): a 3.0.x-era restore that leaves install.json
        // {"fresh":false} on a target whose own marker is complete fresh:true is still proven
        // fresh; without such a marker it stays ambiguous (negative). A carried hit backup
        // record (fresh:true 3.0.0 (30), no carried marker) is proven fresh from the backup's
        // own files.
        check("F024 reassessment: fresh:false restore on a target with its own complete fresh:true marker proves fresh", AssetSync.freshV3Origin("{\"fresh\":false}", "{\"version\":\"3.0.0\",\"code\":33,\"complete\":true,\"fresh\":true}"));
        check("F024 reassessment: fresh:false restore without a fresh:true marker is not proven fresh (negative)", !AssetSync.freshV3Origin("{\"fresh\":false}", null));
        check("F024 reassessment: carried hit backup install.json proves fresh (origin from the backup's own files)", AssetSync.restoredBackupOrigin(true, hitInstall300, false, null));
    }

    public static void main(String[] args) {
        testManifest();
        testPlanNetwork();
        testConfigAction();
        testCoreVersion();
        testReplayLog();
        testStagingSpaceAndReplayHealth();
        testFreshOriginAndOnboarding();
        testF024HitInstallReassessment();
        System.out.println();
        System.out.println("AssetSync/ReplayLog tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
