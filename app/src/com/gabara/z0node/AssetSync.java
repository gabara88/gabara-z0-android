package com.gabara.z0node;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * Pure-Java helpers for the v3.0.0 asset migration (no Android imports, host-testable).
 *
 * Version 3.0.0 replaces the whole core: the app-managed files under files/z0 are the binaries
 * in bin/ and the official mainnet network bundle in data/ (genesis.json, payment-suites/,
 * stake-suites/, epoch-roots/). The migration compares every file's SHA-256 against the
 * manifest bundled in the APK and against the manifest of the 2.2.0 bundle (network-legacy.txt):
 *
 *  - a missing bundle file is installed;
 *  - a file that already matches the bundle is kept;
 *  - a file that matches the 2.2.0 manifest (an unmodified app-managed file of the old
 *    release) is updated to the bundle's version;
 *  - anything else is an unknown modification: the file is left untouched and reported, never
 *    overwritten; a modified data/genesis.json blocks the migration before anything changes.
 *
 * The live data directory is never replaced or deleted recursively: only these listed,
 * app-managed files are staged next to their target, verified and renamed into place.
 */
final class AssetSync {
    private AssetSync() {
    }

    /** SHA-256 of the official z0-main genesis.json (identical in the 2.2.0 and 3.0.0 bundles). */
    static final String MAINNET_GENESIS_SHA256 = "95d115908a1cda0940fb70a28b786b5a6bf9014ecbb8621c3ce7471e02ee618c";
    /** Embedded core of this app release: z0 v3.0.1, upstream commit db20455. */
    static final String CORE_VERSION = "3.0.1";
    static final String CORE_BUILD = "db20455";
    /** Two-week stock depth of z0 2.2.0 (40,320 blocks at 30 s), kept for checkpoint-only configs. */
    static final long LEGACY_STOCK_DEPTH = 40_320;
    /** Proof retention of the storage profiles (blocks): Storage Saver 7 days and the one-day profile. */
    static final long SAVER_DEPTH = 20_160;
    static final long ONE_DAY_DEPTH = 2_880;
    static final long CACHE_MB = 256;
    /** The app-managed binary names bundled in the APK (assets bin/). */
    static final String[] BINARIES = {"z0d", "z0-voter", "z0-dashboard", "z0-updater", "z0-wallet", "z0-wallet-rpc", "z0-miner", "pa2-prover", "sa2-prover"};

    /**
     * Parse a "&lt;sha256&gt;  &lt;relative/path&gt;" manifest (the format of network-manifest.txt and
     * network-legacy.txt). Returns the entries in file order, or null when a line is malformed,
     * a path is unsafe or a path repeats.
     */
    static Map<String, String> parseManifest(String text) {
        if (text == null) return null;
        LinkedHashMap<String, String> out = new LinkedHashMap<>();
        for (String raw : text.split("\r?\n")) {
            String line = raw.trim();
            if (line.isEmpty() || line.startsWith("#")) continue;
            int sp = line.indexOf(' ');
            if (sp != 64) return null;
            String hash = line.substring(0, sp).toLowerCase(Locale.ROOT);
            if (!AppUpdate.isSha256Hex(hash)) return null;
            String rest = line.substring(sp + 1).trim();
            if (rest.startsWith("*")) rest = rest.substring(1);
            if (!isSafeRelPath(rest)) return null;
            if (out.containsKey(rest)) return null;
            out.put(rest, hash);
        }
        return out.isEmpty() ? null : out;
    }

    /** A manifest path must stay inside the directory it is resolved against. */
    static boolean isSafeRelPath(String p) {
        if (p == null || p.isEmpty() || p.length() > 200) return false;
        if (p.startsWith("/") || p.startsWith("\\") || p.indexOf('\\') >= 0 || p.indexOf(':') >= 0) return false;
        if (p.indexOf('\0') >= 0 || p.indexOf('\n') >= 0 || p.indexOf('\r') >= 0) return false;
        for (String seg : p.split("/", -1)) {
            if (seg.isEmpty() || seg.equals(".") || seg.equals("..")) return false;
        }
        return true;
    }

    /** The migration plan for the network directory (all decisions from file hashes only). */
    static final class Plan {
        /** Bundle files to install (missing, or an unmodified 2.2.0 file whose content changed). */
        public final List<String> install = new ArrayList<>();
        /** Bundle files already present with the bundle's exact SHA-256. */
        public final List<String> keep = new ArrayList<>();
        /** Existing bundle files matching neither manifest: unknown modifications (blocks the migration). */
        public final List<String> modified = new ArrayList<>();
        /** Unmodified 2.2.0 files no longer in the bundle: moved aside after verification. */
        public final List<String> retire = new ArrayList<>();
        /** Other old files that are not part of this release's bundle and differ from the old manifest: left untouched. */
        public final List<String> leftAlone = new ArrayList<>();
        /** True when the live (or to-be-installed) genesis.json is the bundled mainnet genesis. */
        public boolean genesisVerified;
        /** Non-null when the network directory must not be changed at all (reason). */
        public String blocked;

        public boolean networkComplete() {
            return blocked == null && modified.isEmpty();
        }
    }

    /**
     * Plan the network bundle migration. {@code bundle} is the manifest of this APK's bundle,
     * {@code legacy} the manifest the 2.2.0 bundle shipped (network-legacy.txt), {@code live}
     * the SHA-256 of the files that exist in the data directory now (missing files omitted).
     */
    static Plan planNetwork(Map<String, String> bundle, Map<String, String> legacy, Map<String, String> live) {
        Plan p = new Plan();
        if (bundle == null || legacy == null) {
            p.blocked = "network manifest unreadable";
            return p;
        }
        String wantGenesis = bundle.get("genesis.json");
        if (wantGenesis == null || !MAINNET_GENESIS_SHA256.equals(wantGenesis)) {
            p.blocked = "bundled genesis.json is not the z0-main genesis of this release";
            return p;
        }
        String liveGenesis = live == null ? null : live.get("genesis.json");
        if (liveGenesis != null && !liveGenesis.equals(wantGenesis) && !liveGenesis.equals(legacy.get("genesis.json"))) {
            p.blocked = "data/genesis.json does not match the bundled mainnet genesis or the 2.2.0 one (unknown modification)";
            return p;
        }
        p.genesisVerified = true;
        for (Map.Entry<String, String> e : bundle.entrySet()) {
            String path = e.getKey();
            String want = e.getValue();
            String have = live == null ? null : live.get(path);
            if (have == null) {
                p.install.add(path);
            } else if (have.equals(want)) {
                p.keep.add(path);
            } else if (have.equals(legacy.get(path))) {
                p.install.add(path);
            } else {
                p.modified.add(path);
            }
        }
        if (live != null) {
            for (Map.Entry<String, String> e : legacy.entrySet()) {
                String path = e.getKey();
                if (bundle.containsKey(path)) continue;
                String have = live.get(path);
                if (have == null) continue;
                if (have.equals(e.getValue())) p.retire.add(path);
                else p.leftAlone.add(path);
            }
        }
        return p;
    }

    /** What the one-time v3 config migration does with data/z0d.json. */
    enum ConfigAction {
        /** Leave the file exactly as it is (fresh install, archive mode, Storage Saver profile, already migrated). */
        KEEP,
        /** Custom prune_depth without prune_without_finality: add "prune_without_finality": false. */
        CHECKPOINT_ONLY,
        /** Stock / explicit Storage Saver opt-out: add the 2.2.0 stock profile (two weeks, checkpoint only). */
        LEGACY_STOCK
    }

    /**
     * Decide the config migration from the legacy z0d.json fields (z0 2.2.0 semantics):
     *  - archive mode is unchanged in v3 and stays as it is;
     *  - Storage Saver (prune_without_finality: true, needs prune_depth) means the same in v3;
     *  - prune_without_finality: false already is the checkpoint-only profile;
     *  - prune_depth without prune_without_finality was capped at the checkpoint in 2.2.0: keep
     *    that meaning with an explicit false;
     *  - no prune setting (stock, or the explicit Storage Saver opt-out) keeps the 2.2.0 stock
     *    rule: 40,320 blocks of proofs and only below the assume-valid checkpoint.
     * Fresh installs and already migrated files are left alone.
     */
    static ConfigAction configAction(boolean freshInstall, boolean archiveTrue, boolean withoutFinalityTrue, boolean withoutFinalityFalse, boolean hasPruneDepth) {
        if (freshInstall) return ConfigAction.KEEP;
        if (archiveTrue) return ConfigAction.KEEP;
        if (withoutFinalityTrue) return ConfigAction.KEEP;
        if (withoutFinalityFalse) return ConfigAction.KEEP;
        if (hasPruneDepth) return ConfigAction.CHECKPOINT_ONLY;
        return ConfigAction.LEGACY_STOCK;
    }

    /**
     * WP2 C3 (F024): true when persisted files prove a fresh v3 (3.0.x) install origin — never
     * an in-memory flag. The decision reads install.json first and then, when that proves
     * nothing, run/migration-v3.json:
     *  - install.json "origin":"fresh" -> true; "origin":"upgrade" -> false (authoritative);
     *  - otherwise a bare "fresh":true is a fresh v3 origin only when its recorded version is
     *    3.x (3.0.0-3.0.3 and v2.2.0 wrote fresh:true without an origin). A fresh 2.2.0/rc11
     *    install recorded fresh:true with version "2.2.0 (29)" / "2.2.0 (28)": that is a real
     *    2.2.0 origin (upgrade), so the 2.2.0 legacy stock rule applies. A versionless entry
     *    is treated the same way (conservative legacy rule);
     *  - run/migration-v3.json complete:true with "fresh":true (recorded by
     *    NodeService.finalizeMigration for a migration of a directory that did not exist before,
     *    or restored from a backup).
     * Installs already hit by F024 still prove their origin: 3.0.0-3.0.3 wrote install.json once
     * (fresh:true with the 3.x version) and never rewrote it on an in-place update, so a hit
     * fresh 3.0.x install classifies as fresh here (origin "fresh", configAction KEEP). The
     * legacy-stock data/z0d.json written by the 3.0.x migration is left untouched until the
     * owner picks a profile in Storage Saver (its contents cannot be told apart from an owner
     * hand-edit of the same keys).
     */
    static boolean freshV3Origin(String installJson, String migrationJson) {
        if (installJson != null) {
            String origin = BackupZip.jsonString(installJson, "origin");
            if ("fresh".equals(origin)) return true;
            if ("upgrade".equals(origin)) return false;
            if (Boolean.TRUE.equals(BackupZip.jsonBool(installJson, "fresh"))
                    && BackupPolicy.appMajor(BackupZip.jsonString(installJson, "version")) == 3) return true;
        }
        if (migrationJson != null && Boolean.TRUE.equals(BackupZip.jsonBool(migrationJson, "complete"))
                && Boolean.TRUE.equals(BackupZip.jsonBool(migrationJson, "fresh"))) return true;
        return false;
    }

    /**
     * WP2 C3 (F024 review): install origin of a restored backup. Only the files the backup itself
     * carried count: {@code installJson} / {@code migrationJson} must be null when the archive
     * did not contain run/install.json / run/migration-v3.json. A pre-release (rc11) backup
     * carries neither, so its restored installation is always an upgrade — the target device's
     * own live run/ files (written by NodeService.onCreate on the fresh device) are never read
     * as the backup's. A fresh 2.2.0 backup carries its own install.json (fresh:true, version
     * "2.2.0 (29)"), which freshV3Origin classifies as an upgrade too.
     */
    static boolean restoredBackupOrigin(boolean carriedInstall, String installJson, boolean carriedMarker, String migrationJson) {
        return freshV3Origin(carriedInstall ? installJson : null, carriedMarker ? migrationJson : null);
    }

    /**
     * WP2 C3 (F055): run/onboarding.json content to seed for an existing installation missing
     * it, or null. Absent onboarding.json &amp;&amp; an existing installation — install.json
     * fresh:false or "origin":"upgrade"; a bare fresh:true whose recorded version is not 3.x
     * (a fresh 2.2.0/rc11 install, "version":"2.2.0 (29)", is an existing pre-v3 installation
     * and is not asked again); or install.json absent with a wallet or voter identity present —
     * gives {"done":true,"profile":"existing","seeded":true}. A fresh v3 install (origin:"fresh",
     * or a bare fresh:true with a 3.x version) and an install.json with an absent/unknown
     * version or no fresh field still gets the first-run wizard.
     */
    static String onboardingSeed(String installJson, boolean onboardingExists, boolean identityPresent) {
        if (onboardingExists) return null;
        String seed = "{\"done\":true,\"profile\":\"existing\",\"seeded\":true}";
        if (installJson == null) return identityPresent ? seed : null;
        String origin = BackupZip.jsonString(installJson, "origin");
        if ("fresh".equals(origin)) return null;
        if ("upgrade".equals(origin)) return seed;
        Boolean fresh = BackupZip.jsonBool(installJson, "fresh");
        if (Boolean.FALSE.equals(fresh)) return seed;
        if (Boolean.TRUE.equals(fresh)) {
            int major = BackupPolicy.appMajor(BackupZip.jsonString(installJson, "version"));
            return (major != 0 && major != 3) ? seed : null;
        }
        return null;
    }

    /** The z0d.json legacy keys this migration manages; everything else is kept untouched. */
    static final String[] LEGACY_KEYS = {"prune_depth", "prune_without_finality", "statements_cache_mb"};

    /**
     * "z0d 3.0.1 (gdb20455)" (the output of {@code z0d version}) to "3.0.1 (gdb20455)"; null when
     * the text carries no z0d version.
     */
    static String parseCoreVersion(String z0dVersionOutput) {
        if (z0dVersionOutput == null) return null;
        for (String raw : z0dVersionOutput.split("\r?\n")) {
            String line = raw.trim();
            if (!line.startsWith("z0d ")) continue;
            String rest = line.substring(4).trim();
            if (rest.isEmpty() || rest.length() > 80) continue;
            boolean plausible = Character.isDigit(rest.charAt(0));
            for (int i = 0; i < rest.length() && plausible; i++) {
                char c = rest.charAt(i);
                if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '.' || c == '-' || c == '(' || c == ')' || c == ' ' || c == '+')) plausible = false;
            }
            if (plausible) return rest;
        }
        return null;
    }

    /** The core version line written to run/core-version, e.g. "3.0.1 (gdb20455)". */
    static String bundledCoreVersion() {
        return CORE_VERSION + " (g" + CORE_BUILD + ")";
    }

    /** Free space kept aside when staging the v3.0.0 update (one file is staged at a time). */
    static final long STAGING_MARGIN_BYTES = 256L * 1024 * 1024;

    /**
     * Whether there is room to stage the update: at least {@link #STAGING_MARGIN_BYTES} free.
     * An unknown reading (negative) never blocks; the staging copy still fails cleanly on a
     * full disk without replacing any file.
     */
    static boolean hasStagingSpace(long freeBytes) {
        return freeBytes < 0 || freeBytes >= STAGING_MARGIN_BYTES;
    }
}
