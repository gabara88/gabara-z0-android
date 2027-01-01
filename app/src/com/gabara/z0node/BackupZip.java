package com.gabara.z0node;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.regex.Pattern;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;
import java.util.zip.ZipOutputStream;

/**
 * Pure-Java builder / restorer for the compact "full app backup" used for device migration and
 * for moving from the test-signed build to the release-signed build (no Android imports, so it
 * runs in the host tests too).
 *
 * Included (allowlist only): the wallet directory files (encrypted wallet, restricted staking
 * keystore, pairing/vote sidecars, including the vote journals' .old history siblings), the
 * voter key + vote journal (and data/voter/votes.old), optional z0d.json, install /
 * Storage Saver state and the small settings files under run/.
 * Excluded: the blockchain database (tens of GB — the node re-syncs), logs, binaries, the
 * dashboard session file, lock/owner pid files, the Android-Keystore-sealed passphrase (its key
 * cannot leave the device), the dashboard/RPC tokens and the P2P identity (per-installation
 * credentials are never transferred), run/voter.addr, run/app-lock.json and run/machine-id.
 *
 * Restore only ever writes names that pass the allowlist, never paths with ".." or absolute
 * names, and is capped in size. Restoring is a two-phase sequence: {@link #readRestorePlan}
 * decrypts and classifies the archive without touching the installation; {@link #applyRestore}
 * re-checks freshness immediately before writing, preserves the device's own signing state (its
 * voter identity, journals and staking keystore) under run/previous-device/restore-&lt;stamp&gt;/local/,
 * writes the archive's anti-double-sign journals, staking keystore and (for a LAN pairing: the
 * pairing file's own address, or run/voter.addr in older backups) the wallet pairing file under
 * run/previous-device/restore-&lt;stamp&gt;/backup/ instead of live paths, writes
 * run/restore.pending.json BEFORE any live file, and only then writes the non-signing files.
 * While run/restore.pending.json exists the node starts without --voter and the dashboard
 * refuses to start the staking daemon; {@link #activateRestore} ends that state after the owner
 * confirms (through the Android device credential) that the previous device is retired.
 */
final class BackupZip {
    private BackupZip() {
    }

    static final long MAX_TOTAL_BYTES = 64L * 1024L * 1024L;
    /** Cap on the total inflated size of every entry read from an archive (zip-bomb guard). */
    static final long MAX_DECOMPRESSED_BYTES = 128L * 1024L * 1024L;
    static final String PENDING_FILE = "run/restore.pending.json";
    static final String PREVIOUS_DEVICE_ROOT = "run/previous-device";
    private static final String WALLET_VOTER_PAIRING = "data/wallet/z0-wallet.voter";
    private static final String WALLET_VOTER_PAIRING_LEGACY = "data/wallet/z0-wallet.json.voter";
    private static final String VOTER_ADDR = "run/voter.addr";
    private static final int MAX_VOTER_ADDR_BYTES = 128;
    private static final String DECOMPRESSED_LIMIT_MSG = "backup expands to more than the allowed limit";

    private static final Set<String> VOTER_FILES = new HashSet<>(Arrays.asList("data/voter/voter.key", "data/voter/voter.json", "data/voter/votes", "data/voter/votes.old"));
    private static final Set<String> DATA_FILES = new HashSet<>(Arrays.asList("data/z0d.json"));
    // Never exported / restored: run/dashboard-token, data/rpc-token, data/p2p-identity (each
    // installation keeps its own credentials), run/app-lock.json (device-lock default ON),
    // run/voter.addr (voter endpoint stays loopback), run/machine-id (per-install host id).
    private static final Set<String> RUN_FILES = new HashSet<>(Arrays.asList(
            "run/wallet.mode", "run/wallet.lock_minutes", "run/miner.json", "run/addressbook.json",
            "run/onboarding.json", "run/perf.json", "run/app-update-auto",
            "run/app-update-source.txt", "run/install.json", "run/saver.auto.json", "run/migration-v3.json"));

    /** The exact serde_json serialization of the native vote journal header (z0-vote-journal v1). */
    private static final Pattern JOURNAL_HEADER = Pattern.compile(
            "\\{\"format\":\"z0-vote-journal\",\"version\":1,\"chain\":\"[0-9a-f]{64}\",\"installation\":\"[0-9a-f]{64}\"(,\"host\":\"[0-9a-f]{64}\")?(,\"floor\":[0-9]{1,20})?\\}");

    /**
     * True when this installation has no wallet, no used voter identity and no pending restore:
     * the only state in which restoring a backup (which replaces wallet, voter key, journals and
     * settings) is safe and offered.
     *
     * Fail-closed rules:
     * - a pending restore (run/restore.pending.json) or a restore in progress is never fresh;
     * - run/install.json, when present, must say fresh:true (legacy / upgraded / restored
     *   installations are never fresh: NodeService rewrites an existing fresh:true entry to
     *   fresh:false when the app version changes — an in-place update — BackupManager writes
     *   fresh:false after a restore, and a missing install.json is treated as fresh, the first
     *   start before the service wrote it);
     * - any file named z0-wallet.* under data/wallet (wallet, staking keystore, pairing, ...)
     *   means a wallet exists (an unlistable data/wallet directory counts as wallet-present);
     * - with no voter files at all the installation is fresh (first start before z0-voter init);
     * - otherwise voter.key and voter.json must both be regular files and the identity must be
     *   pristine (see {@link #pristineVoter}).
     */
    static boolean isFreshInstall(File z0Base) {
        if (new File(z0Base, PENDING_FILE).exists()) return false;
        File inst = new File(z0Base, "run/install.json");
        if (inst.exists()) {
            String txt = readSmallText(inst);
            if (txt == null || !Boolean.TRUE.equals(jsonBool(txt, "fresh"))) return false;
        }
        if (walletPresent(z0Base)) return false;
        File key = new File(z0Base, "data/voter/voter.key");
        File state = new File(z0Base, "data/voter/voter.json");
        File journal = new File(z0Base, "data/voter/votes");
        if (!key.exists() && !state.exists() && !journal.exists()) return true;
        if (!key.isFile() || !state.isFile()) return false;
        return pristineVoter(state, journal);
    }

    /**
     * True when any entry named z0-wallet.* exists under data/wallet. Fail closed: the concrete
     * wallet path is checked first and an existing data/wallet directory that cannot be listed
     * (listFiles() == null) counts as wallet-present.
     */
    private static boolean walletPresent(File z0Base) {
        if (new File(z0Base, "data/wallet/z0-wallet.json").exists()) return true;
        File wdir = new File(z0Base, "data/wallet");
        File[] wf = wdir.listFiles();
        if (wf == null) return wdir.isDirectory();
        for (File f : wf) {
            if (f.getName().startsWith("z0-wallet.")) return true;
        }
        return false;
    }

    /**
     * True for an auto-created voter identity that has never issued/counted a key, never voted
     * and is not marked as ever used. The ever_issued marker is three-state: absent = a legacy
     * v3.0.3 voter.json (field never written; unknown) so a floor is NOT allowed (it could
     * belong to an aged-out used voter); false = an identity created by this build, so a floor
     * may exist on a fresh auto-created journal; true = used, never pristine.
     */
    static boolean pristineVoter(File state, File journal) {
        if (state == null || !state.isFile()) return false;
        String js = readSmallText(state);
        if (js == null || !emptyJsonArray(js, "issued") || !emptyJsonArray(js, "counted")) return false;
        Boolean ever = jsonBool(js, "ever_issued");
        if (Boolean.TRUE.equals(ever)) return false;
        // Marker false (identity created by this build): a floor may exist on a fresh journal.
        // Marker absent (legacy v3.0.3 voter.json, unknown): a floor could belong to an
        // aged-out used voter, so only a floor-less single header line is pristine.
        return pristineJournal(journal, ever != null);
    }

    /**
     * True when the vote journal is exactly one serde-exact header line: non-empty, ending in
     * '\n', no other line, format z0-vote-journal version 1 (host allowed, floor only when
     * {@code allowFloor}). Anything else (0-byte, whitespace, malformed, extra records, a
     * future header shape) is not pristine.
     */
    static boolean pristineJournal(File journal, boolean allowFloor) {
        if (journal == null || !journal.isFile()) return false;
        String j = readSmallText(journal);
        if (j == null || j.isEmpty() || !j.endsWith("\n")) return false;
        if (j.indexOf('\n') != j.length() - 1) return false;
        String line = j.substring(0, j.length() - 1);
        if (!JOURNAL_HEADER.matcher(line).matches()) return false;
        if (!allowFloor && line.contains(",\"floor\":")) return false;
        return true;
    }

    private static String readSmallText(File f) {
        try {
            if (f.length() > 1024L * 1024L) return null;
            byte[] b = new byte[(int) f.length()];
            try (InputStream in = new FileInputStream(f)) {
                int off = 0, r;
                while (off < b.length && (r = in.read(b, off, b.length - off)) > 0) off += r;
                if (off != b.length) return null;
            }
            return new String(b, java.nio.charset.StandardCharsets.UTF_8);
        } catch (Throwable t) {
            return null;
        }
    }

    /** True when the JSON object text has "key": [] (empty array; whitespace allowed). */
    private static boolean emptyJsonArray(String json, String key) {
        int i = json.indexOf("\"" + key + "\"");
        if (i < 0) return false;
        int c = json.indexOf(':', i + key.length() + 2);
        if (c < 0) return false;
        int p = c + 1;
        while (p < json.length() && Character.isWhitespace(json.charAt(p))) p++;
        if (p >= json.length() || json.charAt(p) != '[') return false;
        p++;
        while (p < json.length() && Character.isWhitespace(json.charAt(p))) p++;
        return p < json.length() && json.charAt(p) == ']';
    }

    /**
     * Value of a boolean JSON field: TRUE/FALSE, or null when the key is absent or its value is
     * not the literal true/false.
     */
    static Boolean jsonBool(String json, String key) {
        if (json == null) return null;
        int from = 0;
        while (true) {
            int i = json.indexOf("\"" + key + "\"", from);
            if (i < 0) return null;
            from = i + key.length() + 2;
            int c = json.indexOf(':', from);
            if (c < 0) return null;
            int p = c + 1;
            while (p < json.length() && Character.isWhitespace(json.charAt(p))) p++;
            boolean t = json.startsWith("true", p);
            boolean f = json.startsWith("false", p);
            if (!t && !f) continue; // a different occurrence (e.g. inside a string): keep looking
            int end = p + (t ? 4 : 5);
            if (end < json.length()) {
                char n = json.charAt(end);
                if (!(Character.isWhitespace(n) || n == ',' || n == '}' || n == ']')) continue;
                if (Character.isLetterOrDigit(n) || n == '_') continue;
            }
            return t ? Boolean.TRUE : Boolean.FALSE;
        }
    }

    /**
     * Value of a string JSON field (a plain JSON string, with the common escapes decoded), or
     * null when the key is absent or its value is not a JSON string.
     */
    static String jsonString(String json, String key) {
        if (json == null) return null;
        int from = 0;
        while (true) {
            int i = json.indexOf("\"" + key + "\"", from);
            if (i < 0) return null;
            from = i + key.length() + 2;
            int c = json.indexOf(':', from);
            if (c < 0) return null;
            int p = c + 1;
            while (p < json.length() && Character.isWhitespace(json.charAt(p))) p++;
            if (p >= json.length() || json.charAt(p) != '"') continue;
            StringBuilder sb = new StringBuilder();
            int k = p + 1;
            boolean closed = false;
            while (k < json.length()) {
                char ch = json.charAt(k);
                if (ch == '"') {
                    closed = true;
                    break;
                }
                if (ch == '\\') {
                    if (k + 1 >= json.length()) break;
                    char e = json.charAt(k + 1);
                    k += 2;
                    if (e == 'n') sb.append('\n');
                    else if (e == 't') sb.append('\t');
                    else if (e == 'r') sb.append('\r');
                    else if (e == 'b') sb.append('\b');
                    else if (e == 'f') sb.append('\f');
                    else if (e == 'u' && k + 4 <= json.length()) {
                        try {
                            sb.append((char) Integer.parseInt(json.substring(k, k + 4), 16));
                        } catch (NumberFormatException ex) {
                            return null;
                        }
                        k += 4;
                    } else sb.append(e); // \" \\ \/ and any other escaped character
                    continue;
                }
                if (ch < 0x20) break; // raw control character: not a plain JSON string
                sb.append(ch);
                k++;
            }
            if (!closed) continue; // not a string value here: keep looking
            return sb.toString();
        }
    }

    /** True for the wallet's voter pairing file (current name or the legacy v3.0.3 name). */
    static boolean isPairingFile(String name) {
        return WALLET_VOTER_PAIRING.equals(name) || WALLET_VOTER_PAIRING_LEGACY.equals(name);
    }

    private static boolean validWalletName(String n) {
        if (!n.startsWith("z0-wallet.") || n.length() > 80 || n.contains("..")) return false;
        if (n.endsWith(".owner") || n.endsWith(".lock") || n.endsWith(".new") || n.endsWith(".tmp")) return false;
        for (int i = 0; i < n.length(); i++) {
            char c = n.charAt(i);
            boolean ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '.' || c == '_' || c == '-';
            if (!ok) return false;
        }
        return true;
    }

    /** True when {@code name} is one of the known, safe backup entries. */
    static boolean allowedEntry(String name) {
        if (name == null || name.isEmpty() || name.length() > 120) return false;
        if (name.startsWith("/") || name.contains("\\") || name.contains("..") || name.startsWith("run/..")) return false;
        if (VOTER_FILES.contains(name) || DATA_FILES.contains(name) || RUN_FILES.contains(name)) return true;
        if (name.startsWith("data/wallet/")) return validWalletName(name.substring("data/wallet/".length()));
        return false;
    }

    /** Relative paths of all allowed files currently present (in a stable order). */
    static List<String> collect(File z0Base) throws IOException {
        List<String> out = new ArrayList<>();
        for (String s : new String[]{"data/voter/voter.key", "data/voter/voter.json", "data/voter/votes", "data/voter/votes.old", "data/z0d.json"}) {
            if (new File(z0Base, s).isFile()) out.add(s);
        }
        File wallet = new File(z0Base, "data/wallet");
        File[] wf = wallet.listFiles();
        if (wf == null && wallet.isDirectory()) {
            // Fail closed: an unreadable wallet directory must not be silently left out.
            throw new IOException("cannot read data/wallet");
        }
        if (wf != null) {
            Arrays.sort(wf);
            for (File f : wf) {
                String n = f.getName();
                if (f.isFile() && f.length() <= MAX_TOTAL_BYTES && validWalletName(n)) out.add("data/wallet/" + n);
            }
        }
        String[] runList = {"wallet.mode", "wallet.lock_minutes", "miner.json", "addressbook.json", "onboarding.json", "perf.json", "app-update-auto", "app-update-source.txt", "install.json", "saver.auto.json", "migration-v3.json"};
        for (String r : runList) {
            if (new File(z0Base, "run/" + r).isFile()) out.add("run/" + r);
        }
        return out;
    }

    /** What {@link #createWithManifest} wrote: file count, plaintext byte total, per-entry SHA-256. */
    static final class Created {
        int files;
        long bytes;
        /** relative path under the z0 base ('/' separators) → lowercase SHA-256 hex of the bytes written. */
        final java.util.LinkedHashMap<String, String> sha256 = new java.util.LinkedHashMap<>();
    }

    /**
     * Write the allowed files under {@code z0Base} as a zip to {@code out} (the stream is
     * finished/closed). Returns the number of files written.
     */
    static int create(File z0Base, OutputStream out) throws IOException {
        return createWithManifest(z0Base, out).files;
    }

    /**
     * As {@link #create}, also returning the manifest of the files actually written: relative
     * path → SHA-256 of the exact bytes put into the zip, plus the plaintext byte total. The
     * caller (BackupManager.exportTo) records it as run/backup.last.json after the encrypted
     * backup has been written; the dashboard compares the journal entries with the live vote
     * journals ("verified current backup", v3.2.0). The manifest carries only allowlisted
     * relative names and content hashes — no secrets and no filesystem paths.
     */
    static Created createWithManifest(File z0Base, OutputStream out) throws IOException {
        List<String> files = collect(z0Base);
        Created created = new Created();
        long total = 0;
        int n = 0;
        try (ZipOutputStream zos = new ZipOutputStream(out)) {
            byte[] buf = new byte[1 << 16];
            for (String rel : files) {
                if (!allowedEntry(rel)) continue;
                File f = new File(z0Base, rel);
                if (!f.isFile()) continue;
                long len = f.length();
                if (len < 0 || total + len > MAX_TOTAL_BYTES) continue;
                zos.putNextEntry(new ZipEntry(rel));
                java.security.MessageDigest md;
                try {
                    md = java.security.MessageDigest.getInstance("SHA-256");
                } catch (java.security.NoSuchAlgorithmException e) {
                    throw new IOException("SHA-256 is not available");
                }
                long wrote = 0;
                try (InputStream in = new FileInputStream(f)) {
                    int r;
                    while ((r = in.read(buf)) > 0) {
                        zos.write(buf, 0, r);
                        md.update(buf, 0, r);
                        wrote += r;
                    }
                }
                zos.closeEntry();
                total += wrote;
                created.sha256.put(rel, hex(md.digest()));
                n++;
            }
        }
        if (n == 0) throw new IOException("nothing to back up — no wallet, voter or settings files were found");
        created.files = n;
        created.bytes = total;
        return created;
    }

    /**
     * The run/backup.last.json content of a finished export (v3.2.0):
     * {"v":1,"at":unix,"files":N,"bytes":total,"manifest":{"<relative path>":"<sha256 hex>",…}}
     * where the manifest lists every regular file written to the zip. No secrets, no paths.
     */
    static String backupLastJson(Created c, long atSecs) {
        StringBuilder sb = new StringBuilder();
        sb.append("{\"v\":1,\"at\":").append(atSecs);
        sb.append(",\"files\":").append(c == null ? 0 : c.files);
        sb.append(",\"bytes\":").append(c == null ? 0L : c.bytes);
        sb.append(",\"manifest\":{");
        boolean first = true;
        if (c != null) {
            for (java.util.Map.Entry<String, String> e : c.sha256.entrySet()) {
                if (!first) sb.append(',');
                first = false;
                sb.append(jsonStr(e.getKey())).append(':').append(jsonStr(e.getValue()));
            }
        }
        sb.append("}}\n");
        return sb.toString();
    }

    /** Lowercase hex of a digest. */
    private static String hex(byte[] b) {
        StringBuilder sb = new StringBuilder(b.length * 2);
        for (int i = 0; i < b.length; i++) {
            int v = b[i] & 0xff;
            sb.append(Character.forDigit((v >> 4) & 0xf, 16)).append(Character.forDigit(v & 0xf, 16));
        }
        return sb.toString();
    }

    // ---------------------------------------------------------------- two-phase restore

    /** The decrypted, allowlisted archive content classified before anything is touched. */
    static final class RestorePlan {
        final List<String> names = new ArrayList<>();
        final List<byte[]> data = new ArrayList<>();
        String voterAddr;
        boolean voterAddrLan;
        boolean needsActivation;
        boolean hasSaverAuto;

        boolean has(String name) {
            return names.contains(name);
        }

        byte[] bytes(String name) {
            int i = names.indexOf(name);
            return i < 0 ? null : data.get(i);
        }
    }

    /** What {@link #applyRestore} wrote where. */
    static final class RestoreResult {
        final List<String> restoredLive = new ArrayList<>();
        final List<String> preservedJournals = new ArrayList<>();
        final List<String> preservedKeystore = new ArrayList<>();
        final List<String> keptAsideOther = new ArrayList<>();
        boolean pairingKeptAside;
        String previousDeviceDir = "";
        private final List<String> all = new ArrayList<>();

        boolean has(String name) {
            return all.contains(name);
        }

        int total() {
            return all.size();
        }

        /** Live-restored names followed by the preserved archive names (archive order). */
        List<String> names() {
            return new ArrayList<>(all);
        }
    }

    /**
     * Read and classify the zip without side effects. Only allowlisted entries are kept. A
     * run/voter.addr entry is inspected (never stored) and the wallet pairing file's own JSON
     * "address" field is read to tell a LAN pairing from a loopback one (either source, or a
     * missing/unreadable address, means LAN: fail closed). Unknown, device-credential and
     * traversal entries are skipped. Every entry — kept, skipped, directory or run/voter.addr —
     * is read to EOF through one shared decompressed-byte counter capped at
     * {@link #MAX_DECOMPRESSED_BYTES}, so a zip bomb is refused instead of inflated.
     */
    static RestorePlan readRestorePlan(InputStream in) throws IOException {
        return readRestorePlan(in, MAX_DECOMPRESSED_BYTES);
    }

    /** As {@link #readRestorePlan(InputStream)} with an explicit decompressed-size cap (tests). */
    static RestorePlan readRestorePlan(InputStream in, long maxDecompressed) throws IOException {
        RestorePlan plan = new RestorePlan();
        ZipInputStream zis = new ZipInputStream(in);
        byte[] buf = new byte[1 << 16];
        byte[] discard = new byte[1 << 12];
        long total = 0;
        long inflated = 0;
        ZipEntry e;
        while ((e = zis.getNextEntry()) != null) {
            String name = e.getName();
            if (!e.isDirectory() && VOTER_ADDR.equals(name)) {
                ByteArrayOutputStream bo = new ByteArrayOutputStream();
                int r;
                long got = 0;
                while ((r = zis.read(buf)) > 0) {
                    inflated += r;
                    if (inflated > maxDecompressed) throw new IOException(DECOMPRESSED_LIMIT_MSG);
                    // Keep only the first MAX_VOTER_ADDR_BYTES+1 bytes, but still drain the rest.
                    if (got <= MAX_VOTER_ADDR_BYTES) {
                        int keep = (int) Math.min(r, MAX_VOTER_ADDR_BYTES + 1 - got);
                        if (keep > 0) bo.write(buf, 0, keep);
                    }
                    got += r;
                }
                if (got > MAX_VOTER_ADDR_BYTES) {
                    plan.voterAddr = null;
                    plan.voterAddrLan = true; // oversized value is malformed: fail closed as LAN
                } else {
                    plan.voterAddr = new String(bo.toByteArray(), java.nio.charset.StandardCharsets.UTF_8).trim();
                    plan.voterAddrLan = plan.voterAddrLan || BackupPolicy.voterAddrIsLan(plan.voterAddr);
                }
                continue;
            }
            if (e.isDirectory() || !allowedEntry(name)) {
                // Skipped entry: drain it through the same shared counter (never let
                // ZipInputStream closeEntry() inflate it unchecked).
                int r;
                while ((r = zis.read(discard)) > 0) {
                    inflated += r;
                    if (inflated > maxDecompressed) throw new IOException(DECOMPRESSED_LIMIT_MSG);
                }
                continue;
            }
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            int r;
            while ((r = zis.read(buf)) > 0) {
                inflated += r;
                if (inflated > maxDecompressed) throw new IOException(DECOMPRESSED_LIMIT_MSG);
                total += r;
                if (total > MAX_TOTAL_BYTES) throw new IOException("backup is larger than the allowed limit");
                bo.write(buf, 0, r);
            }
            byte[] bytes = bo.toByteArray();
            int idx = plan.names.indexOf(name);
            if (idx >= 0) {
                plan.data.set(idx, bytes);
            } else {
                plan.names.add(name);
                plan.data.add(bytes);
            }
        }
        if (plan.names.isEmpty()) throw new IOException("no recognised Gabara files were found in the backup");
        for (String n : plan.names) {
            if (n.startsWith("data/voter/") || n.startsWith("data/wallet/z0-wallet.") || BackupPolicy.isJournal(n)) {
                plan.needsActivation = true;
            }
            if (isPairingFile(n)) {
                // The pairing file carries the voter endpoint address ({"address":"...",...}).
                // A LAN/non-loopback address, or a missing/empty/unparseable one, is quarantined
                // like a LAN run/voter.addr (fail closed).
                byte[] pb = plan.bytes(n);
                String txt = pb == null ? null : new String(pb, java.nio.charset.StandardCharsets.UTF_8);
                String addr = jsonString(txt, "address");
                if (addr == null || addr.trim().isEmpty() || BackupPolicy.voterAddrIsLan(addr)) {
                    plan.voterAddrLan = true;
                }
            }
            if (n.equals("run/saver.auto.json")) plan.hasSaverAuto = true;
        }
        return plan;
    }

    /**
     * Apply a restore plan under quiescence. Freshness is re-checked immediately before any
     * write. Settings-only archives restore live with no activation lock. Archives carrying
     * signing state preserve this device's own voter identity (voter.key/voter.json), journals,
     * lock files and wallet journals under run/previous-device/restore-&lt;stamp&gt;/local/,
     * write the archive's journals, staking keystore and (for a LAN pairing) wallet pairing file
     * under .../backup/, plant run/restore.pending.json BEFORE any live file, and write the
     * remaining files live.
     */
    static RestoreResult applyRestore(File z0Base, RestorePlan plan, String stamp) throws IOException {
        if (plan == null || plan.names.isEmpty()) throw new IOException("no recognised Gabara files were found in the backup");
        if (!isFreshInstall(z0Base)) throw new IOException("The installation changed while the backup was being opened — nothing was restored.");
        RestoreResult rr = new RestoreResult();
        if (!plan.needsActivation) {
            for (int i = 0; i < plan.names.size(); i++) {
                String name = plan.names.get(i);
                writePrivate(new File(z0Base, name), plan.data.get(i));
                rr.restoredLive.add(name);
                rr.all.add(name);
            }
            return rr;
        }
        // Provision the previous-device archive directory (unique stamp suffix).
        File prevParent = new File(z0Base, PREVIOUS_DEVICE_ROOT);
        String base = stamp == null || stamp.isEmpty() ? "restore" : stamp;
        File prevDir = new File(prevParent, "restore-" + base);
        for (int n = 2; prevDir.exists(); n++) prevDir = new File(prevParent, "restore-" + base + "-" + n);
        if (!prevDir.isDirectory() && !prevDir.mkdirs()) throw new IOException("cannot create the previous-device archive directory");
        String relDir = PREVIOUS_DEVICE_ROOT + "/" + prevDir.getName();

        // (d) Move this device's own local signing state aside (never deleted).
        List<String> movedLocal = new ArrayList<>();
        for (String sub : new String[]{"data/voter", "data/wallet"}) {
            File dir = new File(z0Base, sub);
            File[] kids = dir.listFiles();
            if (kids == null) continue;
            Arrays.sort(kids);
            for (File k : kids) {
                String rel = sub + "/" + k.getName();
                if (!BackupPolicy.isLocalSigningFile(rel)) continue;
                File dst = new File(prevDir, "local/" + rel);
                if (dst.getParentFile() != null && !dst.getParentFile().isDirectory()) dst.getParentFile().mkdirs();
                if (!moveFile(k, dst)) throw new IOException("cannot preserve local signing file " + rel);
                movedLocal.add(rel);
            }
        }

        // (e) Classify the archive entries before writing the pending marker.
        boolean hasPairing = false;
        for (String name : plan.names) {
            if (isPairingFile(name) && plan.voterAddrLan) hasPairing = true;
            if (BackupPolicy.isJournal(name)) rr.preservedJournals.add(name);
            else if (BackupPolicy.isStakingKeystore(name)) rr.preservedKeystore.add(name);
        }
        rr.pairingKeptAside = hasPairing;
        rr.previousDeviceDir = relDir;

        // Write run/restore.pending.json atomically BEFORE any live file.
        StringBuilder pj = new StringBuilder();
        pj.append("{\"v\":1,\"restored_at\":").append(System.currentTimeMillis() / 1000L);
        pj.append(",\"previous_device_dir\":").append(jsonStr(relDir));
        pj.append(",\"activation_required\":true");
        pj.append(",\"journals_preserved\":").append(jsonList(rr.preservedJournals));
        pj.append(",\"keystore_preserved\":").append(jsonList(rr.preservedKeystore));
        pj.append(",\"pairing_kept_aside\":").append(hasPairing);
        pj.append("}\n");
        writePrivate(new File(z0Base, PENDING_FILE), pj.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8));

        // (f) Journals, the staking keystore and a LAN pairing file go to the archive, live
        // paths stay untouched; every other allowed entry is restored live.
        for (int i = 0; i < plan.names.size(); i++) {
            String name = plan.names.get(i);
            byte[] data = plan.data.get(i);
            boolean keepAside = BackupPolicy.isJournal(name) || BackupPolicy.isStakingKeystore(name)
                    || (isPairingFile(name) && plan.voterAddrLan);
            if (keepAside) {
                writePrivate(new File(prevDir, "backup/" + name), data);
                if (!BackupPolicy.isJournal(name) && !BackupPolicy.isStakingKeystore(name)) rr.keptAsideOther.add(name);
            } else {
                writePrivate(new File(z0Base, name), data);
                rr.restoredLive.add(name);
            }
            rr.all.add(name);
        }
        return rr;
    }

    /**
     * Restore allowed entries from {@code in} under {@code z0Base}. Unknown / unsafe entries
     * are skipped; files are written atomically (temp + rename) with owner-only permissions.
     * Returns the number of files restored; throws when the archive contains no recognised
     * files or the installation is not fresh.
     */
    static int restore(File z0Base, InputStream in) throws IOException {
        return restoreWithNames(z0Base, in).size();
    }

    /**
     * As {@link #restore}; returns the archive names that were restored (live and preserved, in
     * archive order) so the caller can tell what the backup carried.
     */
    static List<String> restoreWithNames(File z0Base, InputStream in) throws IOException {
        RestorePlan plan = readRestorePlan(in);
        RestoreResult rr = applyRestore(z0Base, plan, "restore");
        return rr.names();
    }

    /** True while a restored installation is waiting for the owner's activation confirmation. */
    static boolean restorePending(File z0Base) {
        return new File(z0Base, PENDING_FILE).isFile();
    }

    /** The previous-device archive directory named by run/restore.pending.json ("" when none). */
    static String restorePreviousDir(File z0Base) {
        File p = new File(z0Base, PENDING_FILE);
        if (!p.isFile()) return "";
        String txt = readSmallText(p);
        if (txt == null) return "";
        String key = "\"previous_device_dir\"";
        int i = txt.indexOf(key);
        if (i < 0) return "";
        int c = txt.indexOf(':', i + key.length());
        if (c < 0) return "";
        int q = txt.indexOf('"', c + 1);
        if (q < 0) return "";
        StringBuilder sb = new StringBuilder();
        for (int k = q + 1; k < txt.length(); k++) {
            char ch = txt.charAt(k);
            if (ch == '"') return sb.toString();
            if (ch == '\\' && k + 1 < txt.length()) {
                char e = txt.charAt(++k);
                if (e == 'n') sb.append('\n');
                else if (e == 't') sb.append('\t');
                else if (e == 'r') sb.append('\r');
                else if (e == 'u' && k + 4 < txt.length()) {
                    try {
                        sb.append((char) Integer.parseInt(txt.substring(k + 1, k + 5), 16));
                        k += 4;
                    } catch (NumberFormatException ignored) {
                    }
                } else sb.append(e);
            } else {
                sb.append(ch);
            }
        }
        return "";
    }

    /**
     * Owner-confirmed activation of a restored installation: requires the pending marker and an
     * existing previous-device directory (fail closed otherwise), carries the preserved vote
     * journals forward as the {@code <journal>.old} siblings of the new live journals (so the new
     * journals import their vote history — records and floor — and a moved-aside journal still
     * protects against double votes across installations; R3; the source is the quarantine's
     * backup/&lt;live&gt; copy, else backup/&lt;live&gt;.old when the backup carried it that way),
     * writes recovery.json into the previous-device directory (vote_history_imported/files list
     * the .old journals actually present at the destination, so a retried activation is
     * accurate), removes the pending marker and returns the user-facing message. Never deletes
     * a journal.
     */
    static String activateRestore(File z0Base, long nowSecs) throws IOException {
        File pending = new File(z0Base, PENDING_FILE);
        if (!pending.isFile()) throw new IllegalArgumentException("No restored installation is waiting for activation.");
        String rel = restorePreviousDir(z0Base);
        if (rel.isEmpty() || !rel.startsWith(PREVIOUS_DEVICE_ROOT + "/") || rel.contains("..") || rel.contains("\\")) {
            throw new IllegalArgumentException("The restore record is damaged — signing stays locked. Reset the app data or restore again.");
        }
        File prevDir = new File(z0Base, rel);
        if (!prevDir.isDirectory()) {
            throw new IllegalArgumentException("The preserved previous-device archive is missing — signing stays locked. Reset the app data or restore again.");
        }
        // R3: the vote journals import the records/floor of a sibling "<journal>.old" when they
        // create a NEW journal. Copy the quarantined backup vote journals there (voter votes and
        // the wallet vote journal) so the fresh journals inherit the previous vote history.
        // Done BEFORE the pending marker is removed: a write failure keeps the installation
        // locked. Existing live journals / .old files are never overwritten; an absent, empty or
        // oversized backup journal is skipped. Only the vote journals are carried over — the
        // staking journals, registrations and staking log stay quarantined. The source is
        // backup/<live> when present, else backup/<live>.old (R3 follow-up).
        List<String> carried = new ArrayList<>();
        if (carryVoteHistory(backupJournalSource(prevDir, BackupPolicy.VOTE_JOURNAL), new File(z0Base, BackupPolicy.VOTE_JOURNAL))) {
            carried.add(BackupPolicy.VOTE_JOURNAL + ".old");
        }
        if (carryVoteHistory(backupJournalSource(prevDir, BackupPolicy.WALLET_VOTE_JOURNAL), new File(z0Base, BackupPolicy.WALLET_VOTE_JOURNAL))) {
            carried.add(BackupPolicy.WALLET_VOTE_JOURNAL + ".old");
        }
        // R3 follow-up: report the <live>.old files ACTUALLY present at the destination — the
        // ones carried now and any already present from an earlier partial attempt — so a
        // retried activation never claims vote_history_imported=false while the .old files exist.
        List<String> present = new ArrayList<>();
        if (new File(z0Base, BackupPolicy.VOTE_JOURNAL + ".old").isFile()) present.add(BackupPolicy.VOTE_JOURNAL + ".old");
        if (new File(z0Base, BackupPolicy.WALLET_VOTE_JOURNAL + ".old").isFile()) present.add(BackupPolicy.WALLET_VOTE_JOURNAL + ".old");
        StringBuilder rj = new StringBuilder();
        rj.append("{\"v\":1,\"activated_at\":").append(nowSecs);
        rj.append(",\"previous_device_dir\":").append(jsonStr(rel));
        rj.append(",\"vote_history_imported\":").append(!present.isEmpty());
        rj.append(",\"vote_history_files\":").append(jsonList(present));
        rj.append(",\"note\":\"owner confirmed the previous device/installation is retired; ");
        if (present.isEmpty()) {
            rj.append("fresh journals are created on the next start");
        } else {
            rj.append("fresh journals are created on the next start and import the vote history from the carried .old journal");
        }
        rj.append("; run Recover bonds to rebuild the staking keystore\"}\n");
        writePrivate(new File(prevDir, "recovery.json"), rj.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8));
        if (!pending.delete()) throw new IOException("Could not remove " + PENDING_FILE + " — signing stays locked.");
        return "Previous device confirmed retired. The preserved journals and staking keystore stay under " + rel
                + ". Fresh journals are created on the next node start; if a wallet was restored, run Recover bonds (Staking → My Bonds) to rebuild the staking keystore, then Start automatic attestations.";
    }

    /** Cap on a quarantined vote journal carried forward to "<live>.old" during activation. */
    static final long MAX_CARRIED_VOTE_JOURNAL = 8L * 1024L * 1024L;

    /**
     * R3 follow-up: the quarantined backup vote journal to carry during activation. The backup
     * copy "backup/&lt;live&gt;" is preferred; an older backup may instead carry the journal as
     * "backup/&lt;live&gt;.old" (the .old name is also a collected, quarantined journal entry),
     * which is used when the live name is absent.
     */
    private static File backupJournalSource(File prevDir, String live) {
        File liveCopy = new File(prevDir, "backup/" + live);
        if (liveCopy.isFile()) return liveCopy;
        return new File(prevDir, "backup/" + live + ".old");
    }

    /**
     * Copy a quarantined backup vote journal verbatim to {@code <liveJournal>.old} (atomic,
     * 0600) when the backup file is a regular file of 1 byte .. 8 MiB and neither the live
     * journal nor the .old target exists yet. Returns true when the history was carried; false
     * (leaving everything untouched) in every other case. An I/O failure propagates so the
     * pending marker stays and the installation stays locked.
     */
    private static boolean carryVoteHistory(File src, File liveJournal) throws IOException {
        if (!src.isFile()) return false;
        long len = src.length();
        if (len <= 0 || len > MAX_CARRIED_VOTE_JOURNAL) return false;
        File old = new File(liveJournal.getParentFile(), liveJournal.getName() + ".old");
        // Never overwrite: a live journal on this installation (unexpected after quiescence) or
        // an existing .old journal means the history is already protected / ambiguous.
        if (liveJournal.exists() || old.exists()) return false;
        byte[] buf = new byte[(int) len];
        try (FileInputStream in = new FileInputStream(src)) {
            int off = 0;
            while (off < buf.length) {
                int r = in.read(buf, off, buf.length - off);
                if (r < 0) break;
                off += r;
            }
            if (off != buf.length) throw new IOException("short read of the preserved vote journal");
            if (in.read() != -1) throw new IOException("the preserved vote journal changed while reading");
        }
        writePrivate(old, buf);
        return true;
    }

    // ---------------------------------------------------------------- helpers

    private static boolean moveFile(File src, File dst) {
        if (src.renameTo(dst)) return true;
        try (InputStream in = new FileInputStream(src); FileOutputStream out = new FileOutputStream(dst)) {
            byte[] buf = new byte[1 << 16];
            int r;
            while ((r = in.read(buf)) > 0) out.write(buf, 0, r);
            out.getFD().sync();
        } catch (IOException e) {
            return false;
        }
        privatePerms(dst);
        return src.delete();
    }

    private static void privatePerms(File f) {
        try {
            f.setReadable(false, false);
            f.setReadable(true, true);
            f.setWritable(false, false);
            f.setWritable(true, true);
        } catch (Throwable ignored) {
        }
    }

    /** Atomic temp + rename write with owner-only permissions (fsynced). */
    private static void writePrivate(File dst, byte[] data) throws IOException {
        File dir = dst.getParentFile();
        if (dir == null || !dir.isDirectory() && !dir.mkdirs()) throw new IOException("cannot create " + dst.getName());
        File tmp = new File(dir, dst.getName() + ".restoretmp");
        if (tmp.exists()) tmp.delete();
        try (FileOutputStream os = new FileOutputStream(tmp)) {
            os.write(data);
            os.getFD().sync();
        }
        privatePerms(tmp);
        if (dst.exists()) dst.delete();
        if (!tmp.renameTo(dst)) {
            tmp.delete();
            throw new IOException("could not write " + dst.getName());
        }
    }

    private static String jsonStr(String s) {
        StringBuilder sb = new StringBuilder("\"");
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '"' || c == '\\') sb.append('\\').append(c);
            else if (c == '\n') sb.append("\\n");
            else if (c == '\r') sb.append("\\r");
            else if (c == '\t') sb.append("\\t");
            else if (c < 0x20) sb.append(String.format("\\u%04x", (int) c));
            else sb.append(c);
        }
        return sb.append('"').toString();
    }

    private static String jsonList(List<String> items) {
        StringBuilder sb = new StringBuilder("[");
        for (int i = 0; i < items.size(); i++) {
            if (i > 0) sb.append(',');
            sb.append(jsonStr(items.get(i)));
        }
        return sb.append(']').toString();
    }
}
