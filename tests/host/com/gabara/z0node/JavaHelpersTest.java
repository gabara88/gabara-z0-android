package com.gabara.z0node;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;
import java.util.zip.ZipOutputStream;

/**
 * Host tests for the pure-Java helpers (AppUpdate, BackupCrypto, BackupPolicy, BackupZip).
 * These classes have no Android imports, so they run on a normal JDK — no emulator or tablet
 * involved. Run with tests/host/run_java_tests.sh.
 */
public class JavaHelpersTest {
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

    static byte[] bytes(String s) {
        return s.getBytes(StandardCharsets.UTF_8);
    }

    static void write(File f, String s) throws IOException {
        File d = f.getParentFile();
        if (d != null) d.mkdirs();
        try (FileOutputStream os = new FileOutputStream(f)) {
            os.write(bytes(s));
        }
    }

    static String read(File f) throws IOException {
        return new String(Files.readAllBytes(f.toPath()), StandardCharsets.UTF_8);
    }

    static File tmp(String tag) throws IOException {
        File d = File.createTempFile("z0-host-" + tag + "-", "");
        d.delete();
        d.mkdirs();
        return d;
    }

    static void rm(File f) {
        if (f == null) return;
        File[] k = f.listFiles();
        if (k != null) for (File c : k) rm(c);
        f.delete();
    }

    /** A zip built from (name, content) pairs. */
    static byte[] zipOf(String[]... entries) throws IOException {
        ByteArrayOutputStream bos = new ByteArrayOutputStream();
        try (ZipOutputStream zos = new ZipOutputStream(bos)) {
            for (String[] e : entries) {
                zos.putNextEntry(new ZipEntry(e[0]));
                zos.write(bytes(e[1]));
                zos.closeEntry();
            }
        }
        return bos.toByteArray();
    }

    static List<String> zipNames(byte[] zip) throws IOException {
        List<String> names = new ArrayList<>();
        try (ZipInputStream zis = new ZipInputStream(new ByteArrayInputStream(zip))) {
            ZipEntry e;
            while ((e = zis.getNextEntry()) != null) names.add(e.getName());
        }
        return names;
    }

    static void testAppUpdate() {
        eq("sha256(abc)", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", AppUpdate.sha256Hex(bytes("abc")));
        eq("sha256(empty)", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", AppUpdate.sha256Hex(new byte[0]));
        String h = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        String apk = "GabaraZ0Node-v2.2.0-rc6.apk";
        eq("checksum: bare hash", h, AppUpdate.parseChecksum(h + "\n", apk));
        eq("checksum: GNU sidecar with name", h, AppUpdate.parseChecksum(h + "  " + apk + "\n", apk));
        eq("checksum: binary marker", h, AppUpdate.parseChecksum(h + " *" + apk + "\n", apk));
        eq("checksum: path names stripped", h, AppUpdate.parseChecksum(h + "  dist/apk/" + apk + "\n", apk));
        String sums = "# release checksums\n" + "1111111111111111111111111111111111111111111111111111111111111111  other.zip\n" + h + "  " + apk + "\n";
        eq("checksum: SHA256SUMS picks the APK line", h, AppUpdate.parseChecksum(sums, apk));
        eq("checksum: SHA256SUMS without the APK is rejected", null, AppUpdate.parseChecksum("1111111111111111111111111111111111111111111111111111111111111111  other.zip\n", apk));
        eq("checksum: multi-line bare hashes are ambiguous", null, AppUpdate.parseChecksum(h + "\n" + h + "\n", apk));
        eq("checksum: invalid text", null, AppUpdate.parseChecksum("not a checksum\n", apk));
        eq("checksum: missing", null, AppUpdate.parseChecksum(null, apk));
        eq("safe apk name keeps a normal name", apk, AppUpdate.safeApkName(apk));
        eq("safe apk name strips directories", "update.apk", AppUpdate.safeApkName("../../evil/update.apk"));
        eq("safe apk name rejects non-apk", "update.apk", AppUpdate.safeApkName("evil.sh"));
        eq("safe apk name with trailing junk falls back to update.apk", "update.apk", AppUpdate.safeApkName("GabaraZ0Node-v2.2.0-rc6.apk;rm"));
        check("url: github release url accepted", AppUpdate.isAllowedUpdateUrl("https://github.com/gabara88/gabara-z0-android/releases/download/v2.2.0/GabaraZ0Node-v2.2.0-release.apk"));
        check("url: api.github.com accepted", AppUpdate.isAllowedUpdateUrl("https://api.github.com/repos/o/r/releases/latest"));
        check("url: objects.githubusercontent.com accepted", AppUpdate.isAllowedUpdateUrl("https://objects.githubusercontent.com/github-production-release-asset-2e65be/123/abc"));
        check("url: foo.githubusercontent.com accepted", AppUpdate.isAllowedUpdateUrl("https://release-assets.githubusercontent.com/abc"));
        check("url: http rejected", !AppUpdate.isAllowedUpdateUrl("http://github.com/o/r/releases/download/x.apk"));
        check("url: other host rejected", !AppUpdate.isAllowedUpdateUrl("https://evil.example/GabaraZ0Node.apk"));
        check("url: userinfo rejected", !AppUpdate.isAllowedUpdateUrl("https://github.com@evil.example/x.apk"));
        check("url: port rejected", !AppUpdate.isAllowedUpdateUrl("https://github.com:8443/x.apk"));
        check("url: lookalike suffix rejected", !AppUpdate.isAllowedUpdateUrl("https://notgithub.com/x.apk"));
        check("url: bare suffix rejected", !AppUpdate.isAllowedUpdateUrl("https://githubusercontent.com/x.apk"));
        check("url: null rejected", !AppUpdate.isAllowedUpdateUrl(null));
        // Version-code gate: strictly newer versionCode required (downgrades and equal codes refused).
        check("version: newer versionCode accepted", AppUpdate.isNewerVersionCode(29, 28));
        check("version: equal versionCode refused", !AppUpdate.isNewerVersionCode(29, 29));
        check("version: older versionCode refused", !AppUpdate.isNewerVersionCode(28, 29));
        check("version: next release versionCode accepted", AppUpdate.isNewerVersionCode(30, 29));
        // Signing identity gate: identical non-empty certificate sets only, order-independent.
        java.util.List<String> certs = java.util.Arrays.asList("aa", "bb");
        check("signer: identical certificate set accepted", AppUpdate.sameCertSet(certs, java.util.Arrays.asList("bb", "aa")));
        check("signer: different certificate refused", !AppUpdate.sameCertSet(certs, java.util.Arrays.asList("aa", "cc")));
        check("signer: missing certificate set refused", !AppUpdate.sameCertSet(certs, java.util.Collections.<String>emptyList()));
        check("signer: null certificate set refused", !AppUpdate.sameCertSet(null, certs));
        // Wallet-operation guard parsed from the dashboard status JSON (wallet.busy_job).
        check("busy job: active numeric job blocked", AppUpdate.statusHasBusyJob("{\"wallet\":{\"busy_job\":42,\"mode\":\"full\"}}"));
        check("busy job: null job allowed", !AppUpdate.statusHasBusyJob("{\"wallet\":{\"busy_job\":null,\"mode\":\"full\"}}"));
        check("busy job: missing field allowed", !AppUpdate.statusHasBusyJob("{\"wallet\":{\"mode\":\"full\"}}"));
        check("busy job: malformed or empty status allowed", !AppUpdate.statusHasBusyJob("not json") && !AppUpdate.statusHasBusyJob(null));
        check("busy job: whitespace and string job blocked", AppUpdate.statusHasBusyJob("{\"wallet\":{\"busy_job\" : \"job\"}}"));
    }

    /** Seal exactly as the pre-fix BackupCrypto did (8-char minimum, PBKDF2 210k, AES-256-GCM). */
    static byte[] legacySeal(byte[] plain, String pass) throws Exception {
        byte[] magic = "Z0BK1".getBytes(StandardCharsets.US_ASCII);
        byte[] salt = new byte[16], iv = new byte[12];
        java.security.SecureRandom rnd = new java.security.SecureRandom();
        rnd.nextBytes(salt);
        rnd.nextBytes(iv);
        javax.crypto.SecretKeyFactory f = javax.crypto.SecretKeyFactory.getInstance("PBKDF2WithHmacSHA256");
        byte[] k = f.generateSecret(new javax.crypto.spec.PBEKeySpec(pass.toCharArray(), salt, 210_000, 256)).getEncoded();
        javax.crypto.Cipher c = javax.crypto.Cipher.getInstance("AES/GCM/NoPadding");
        c.init(javax.crypto.Cipher.ENCRYPT_MODE, new javax.crypto.spec.SecretKeySpec(k, "AES"), new javax.crypto.spec.GCMParameterSpec(128, iv));
        c.updateAAD(magic);
        byte[] ct = c.doFinal(plain);
        byte[] out = new byte[magic.length + 16 + 12 + ct.length];
        System.arraycopy(magic, 0, out, 0, 5);
        System.arraycopy(salt, 0, out, 5, 16);
        System.arraycopy(iv, 0, out, 21, 12);
        System.arraycopy(ct, 0, out, 33, ct.length);
        return out;
    }

    static void testBackupCrypto() throws Exception {
        byte[] plain = bytes("hello gabara backup \u2713");
        byte[] sealed = BackupCrypto.seal(plain, "correct horse battery");
        check("seal: output has magic and differs from plaintext", sealed.length > plain.length + 28 && sealed[0] == 'Z' && sealed[1] == '0' && sealed[2] == 'B' && sealed[3] == 'K' && sealed[4] == '1');
        check("seal: two seals of the same data differ (random salt/iv)", !java.util.Arrays.equals(sealed, BackupCrypto.seal(plain, "correct horse battery")));
        byte[] opened = BackupCrypto.open(sealed, "correct horse battery");
        check("open: roundtrip restores the plaintext", java.util.Arrays.equals(plain, opened));
        boolean threw = false;
        try {
            BackupCrypto.open(sealed, "wrong passphrase!");
        } catch (IllegalArgumentException e) {
            threw = e.getMessage() != null && (e.getMessage().contains("wrong backup passphrase") || e.getMessage().contains("damaged"));
        }
        check("open: wrong passphrase is rejected clearly", threw);
        byte[] tampered = sealed.clone();
        tampered[tampered.length - 20] ^= 0x55;
        threw = false;
        try {
            BackupCrypto.open(tampered, "correct horse battery");
        } catch (IllegalArgumentException e) {
            threw = true;
        }
        check("open: tampered ciphertext is rejected (AEAD)", threw);
        threw = false;
        try {
            BackupCrypto.open(bytes("not a backup file at all, definitely not"), "correct horse battery");
        } catch (IllegalArgumentException e) {
            threw = e.getMessage() != null && e.getMessage().contains("not a Gabara backup file");
        }
        check("open: foreign file is rejected", threw);

        // TEST 8: new backups need at least 12 characters; 8-char legacy backups still open.
        check("TEST 8: passphraseProblem accepts 12+ characters", BackupCrypto.passphraseProblem("twelve chars") == null && BackupCrypto.passphraseProblem("correct horse battery") == null);
        eq("TEST 8: passphraseProblem message for 11 characters", "Use a backup passphrase of at least 12 characters.", BackupCrypto.passphraseProblem("eleven char"));
        eq("TEST 8: passphraseProblem message for 8 characters", "Use a backup passphrase of at least 12 characters.", BackupCrypto.passphraseProblem("12345678"));
        eq("TEST 8: passphraseProblem message for null", "Use a backup passphrase of at least 12 characters.", BackupCrypto.passphraseProblem(null));
        threw = false;
        try {
            BackupCrypto.seal(plain, "eleven char");
        } catch (IllegalArgumentException e) {
            threw = "Use a backup passphrase of at least 12 characters.".equals(e.getMessage());
        }
        check("TEST 8: seal refuses an 11-character passphrase with the clear message", threw);
        threw = false;
        try {
            BackupCrypto.seal(plain, "12345678");
        } catch (IllegalArgumentException e) {
            threw = "Use a backup passphrase of at least 12 characters.".equals(e.getMessage());
        }
        check("TEST 8: seal refuses an 8-character passphrase", threw);
        threw = false;
        try {
            BackupCrypto.seal(plain, "short");
        } catch (IllegalArgumentException e) {
            threw = true;
        }
        check("seal: passphrase shorter than 12 characters is refused", threw);
        byte[] sealed12 = BackupCrypto.seal(plain, "twelve chars");
        check("TEST 8: seal accepts a 12-character passphrase", java.util.Arrays.equals(plain, BackupCrypto.open(sealed12, "twelve chars")));
        // A blob sealed before the fix with the old 8-character minimum still opens.
        byte[] legacy = legacySeal(plain, "legacy88");
        check("TEST 8: legacy 8-character backup still opens (restore compatibility)", java.util.Arrays.equals(plain, BackupCrypto.open(legacy, "legacy88")));
        threw = false;
        try {
            BackupCrypto.open(legacy, "wronglegacy");
        } catch (IllegalArgumentException e) {
            threw = e.getMessage() != null && e.getMessage().contains("wrong backup passphrase");
        }
        check("TEST 8: legacy blob still rejects a wrong passphrase (IllegalArgumentException, wrong backup passphrase)", threw);
        check("TEST 8: open accepts an 8-character passphrase for legacy blobs", BackupCrypto.open(legacy, "legacy88") != null);
    }

    /** A loopback pairing file (the shape z0-voter writes: serde JSON with an address). */
    static final String LOOPBACK_PAIRING = "{\"address\":\"127.0.0.1:39771\",\"fingerprint\":\"fixture-pairing\"}";

    /** The existing allowlist fixture (writes everything the old backup carried plus the new exclusions). */
    static File backupFixture(String tag) throws IOException {
        File base = tmp(tag);
        write(new File(base, "data/wallet/z0-wallet.json"), "WALLET-CIPHERTEXT");
        write(new File(base, "data/wallet/z0-wallet.json.stakesign"), "STAKESIGN");
        write(new File(base, "data/wallet/z0-wallet.json.stakesign.owner"), "1234");
        write(new File(base, "data/wallet/z0-wallet.json.staking"), "STAKING-STATE");
        write(new File(base, "data/wallet/z0-wallet.voter"), LOOPBACK_PAIRING);
        write(new File(base, "data/wallet/z0-wallet.votes.lock"), "");
        write(new File(base, "data/wallet/z0-wallet.votes.lock.owner"), "9");
        write(new File(base, "data/voter/voter.key"), "VOTER-SECRET");
        write(new File(base, "data/voter/voter.json"), "{\"voter\":true}");
        write(new File(base, "data/voter/votes"), "JOURNAL");
        write(new File(base, "data/voter/votes.lock.owner"), "9");
        write(new File(base, "data/rpc-token"), "RPC");
        write(new File(base, "data/p2p-identity"), "P2P");
        write(new File(base, "data/z0d.json"), "{\"prune\":false}");
        write(new File(base, "data/blocks.z0"), "HUGE-CHAIN-NOT-INCLUDED");
        write(new File(base, "data/peers.txt"), "peers");
        write(new File(base, "run/dashboard-token"), "TOKEN");
        write(new File(base, "run/wallet.mode"), "full");
        write(new File(base, "run/miner.json"), "{\"address\":\"z01\"}");
        write(new File(base, "run/install.json"), "{\"fresh\":false}");
        write(new File(base, "run/saver.auto.json"), "{\"auto\":false,\"user\":\"off\"}");
        write(new File(base, "run/unknown-setting.txt"), "not allowed");
        write(new File(base, "run/wallet.sealed"), "sealed-by-android-keystore");
        write(new File(base, "run/voter.addr"), "192.168.1.5:39771");
        write(new File(base, "run/app-lock.json"), "{\"lock_on_screen_off\":false}");
        write(new File(base, "run/machine-id"), "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef");
        write(new File(base, "logs/z0d.log"), "log");
        return base;
    }

    static void testBackupZip() throws Exception {
        File base = backupFixture("base");
        check("allowedEntry: wallet files allowed, owner/lock excluded", BackupZip.allowedEntry("data/wallet/z0-wallet.json") && BackupZip.allowedEntry("data/wallet/z0-wallet.voter") && !BackupZip.allowedEntry("data/wallet/z0-wallet.votes.lock") && !BackupZip.allowedEntry("data/wallet/z0-wallet.json.stakesign.owner"));
        check("allowedEntry: traversal / unknown / sealed passphrase excluded", !BackupZip.allowedEntry("../data/wallet/z0-wallet.json") && !BackupZip.allowedEntry("data/wallet/../../x") && !BackupZip.allowedEntry("run/wallet.sealed") && !BackupZip.allowedEntry("run/unknown-setting.txt") && !BackupZip.allowedEntry("data/blocks.z0") && !BackupZip.allowedEntry("logs/z0d.log") && !BackupZip.allowedEntry("/data/voter/voter.key") && !BackupZip.allowedEntry("data\\voter\\voter.key"));

        // TEST 9: device credentials, run/voter.addr, app-lock and machine-id are never exported.
        String[] banned = {"run/voter.addr", "run/app-lock.json", "run/machine-id", "run/dashboard-token", "data/rpc-token", "data/p2p-identity"};
        boolean allBanned = true;
        for (String b : banned) allBanned &= !BackupZip.allowedEntry(b);
        check("TEST 9: allowedEntry refuses voter.addr, app-lock, machine-id, tokens and P2P identity", allBanned);
        check("TEST 9: BackupPolicy classifies the device credentials", BackupPolicy.isDeviceCredential("run/dashboard-token") && BackupPolicy.isDeviceCredential("data/rpc-token") && BackupPolicy.isDeviceCredential("data/p2p-identity") && !BackupPolicy.isDeviceCredential("run/wallet.mode") && !BackupPolicy.isDeviceCredential("data/z0d.json"));

        ByteArrayOutputStream bos = new ByteArrayOutputStream();
        int n = BackupZip.create(base, bos);
        byte[] zip = bos.toByteArray();
        List<String> names = zipNames(zip);
        eq("TEST 9: create writes 12 allowed files", 12, n);
        check("create: contains wallet, staking key, voter key/journal, settings, z0d.json and Storage Saver state", names.contains("data/wallet/z0-wallet.json") && names.contains("data/wallet/z0-wallet.json.stakesign") && names.contains("data/wallet/z0-wallet.json.staking") && names.contains("data/wallet/z0-wallet.voter") && names.contains("data/voter/voter.key") && names.contains("data/voter/voter.json") && names.contains("data/voter/votes") && names.contains("run/wallet.mode") && names.contains("run/miner.json") && names.contains("data/z0d.json") && names.contains("run/install.json") && names.contains("run/saver.auto.json"));
        boolean noneBanned = true;
        for (String b : banned) noneBanned &= !names.contains(b);
        check("TEST 9: create excludes voter.addr, app-lock, machine-id, tokens and P2P identity", noneBanned);
        check("create: excludes chain DB, logs, owner/lock files, sealed passphrase and unknowns", !names.contains("data/blocks.z0") && !names.contains("logs/z0d.log") && !names.contains("run/wallet.sealed") && !names.contains("run/unknown-setting.txt") && !names.contains("data/wallet/z0-wallet.json.stakesign.owner") && !names.contains("data/wallet/z0-wallet.votes.lock") && !names.contains("data/voter/votes.lock.owner") && !names.contains("data/peers.txt"));
        eq("create: deterministic count", 12, names.size());

        // Encrypt → decrypt → restore into a fresh base.
        byte[] sealed = BackupCrypto.seal(zip, "migration-pass-123");
        byte[] back = BackupCrypto.open(sealed, "migration-pass-123");
        File fresh = tmp("fresh");
        check("isFreshInstall: true on an empty installation", BackupZip.isFreshInstall(fresh));
        int restored = BackupZip.restore(fresh, new ByteArrayInputStream(back));
        eq("restore: all files restored", 12, restored);
        eq("restore: wallet file content matches", "WALLET-CIPHERTEXT", read(new File(fresh, "data/wallet/z0-wallet.json")));
        File prev = new File(fresh, "run/previous-device/restore-restore");
        eq("restore: staking keystore kept aside (not active)", "STAKING-STATE", read(new File(prev, "backup/data/wallet/z0-wallet.json.staking")));
        eq("restore: staking journal kept aside (not active)", "STAKESIGN", read(new File(prev, "backup/data/wallet/z0-wallet.json.stakesign")));
        eq("restore: voter key restored", "VOTER-SECRET", read(new File(fresh, "data/voter/voter.key")));
        eq("restore: voter.json restored", "{\"voter\":true}", read(new File(fresh, "data/voter/voter.json")));
        eq("restore: vote journal kept aside (not active)", "JOURNAL", read(new File(prev, "backup/data/voter/votes")));
        check("restore: signing journals and staking keystore are NOT live", !new File(fresh, "data/voter/votes").exists() && !new File(fresh, "data/wallet/z0-wallet.json.stakesign").exists() && !new File(fresh, "data/wallet/z0-wallet.json.staking").exists());
        check("restore: dashboard/RPC tokens and P2P identity are not restored", !new File(fresh, "run/dashboard-token").exists() && !new File(fresh, "data/rpc-token").exists() && !new File(fresh, "data/p2p-identity").exists());
        check("restore: run/voter.addr and run/machine-id are not restored", !new File(fresh, "run/voter.addr").exists() && !new File(fresh, "run/machine-id").exists());
        check("restore: loopback wallet pairing restored live (create->restore archive with a loopback pairing address)", LOOPBACK_PAIRING.equals(read(new File(fresh, "data/wallet/z0-wallet.voter"))));
        eq("restore: wallet mode restored", "full", read(new File(fresh, "run/wallet.mode")));
        eq("restore: install state restored (migrated install stays non-fresh)", "{\"fresh\":false}", read(new File(fresh, "run/install.json")));
        eq("restore: Storage Saver decision state restored", "{\"auto\":false,\"user\":\"off\"}", read(new File(fresh, "run/saver.auto.json")));
        check("restore: a pending activation marker is written for a signing archive", BackupZip.restorePending(fresh) && "run/previous-device/restore-restore".equals(BackupZip.restorePreviousDir(fresh)));
        check("restore: fresh install is no longer fresh after restore", !BackupZip.isFreshInstall(fresh));
        check("restore: chain DB and logs are not created by a restore", !new File(fresh, "data/blocks.z0").exists() && !new File(fresh, "logs/z0d.log").exists());
        check("restore: no temp files left behind", !new File(fresh, "data/wallet/z0-wallet.json.restoretmp").exists());

        // A hostile archive: traversal + unknown + device-credential names are ignored while
        // allowed entries restore.
        ByteArrayOutputStream hostile = new ByteArrayOutputStream();
        try (ZipOutputStream zos = new ZipOutputStream(hostile)) {
            zos.putNextEntry(new ZipEntry("../evil.txt"));
            zos.write(bytes("evil"));
            zos.closeEntry();
            zos.putNextEntry(new ZipEntry("data/blocks.z0"));
            zos.write(bytes("nope"));
            zos.closeEntry();
            zos.putNextEntry(new ZipEntry("run/dashboard-token"));
            zos.write(bytes("NOT-TRANSFERRED"));
            zos.closeEntry();
            zos.putNextEntry(new ZipEntry("run/wallet.mode"));
            zos.write(bytes("voting-only"));
            zos.closeEntry();
        }
        File target = tmp("hostile");
        int hn = BackupZip.restore(target, new ByteArrayInputStream(hostile.toByteArray()));
        eq("restore: hostile archive restores only the allowed entry", 1, hn);
        check("restore: traversal entry was not written", !new File(target.getParentFile(), "evil.txt").exists() && !new File(target, "data/blocks.z0").exists());
        eq("restore: allowed entry written", "voting-only", read(new File(target, "run/wallet.mode")));
        check("restore: dashboard token in an old archive is skipped", !new File(target, "run/dashboard-token").exists());
        check("restore: settings-only restore plants no pending marker", !BackupZip.restorePending(target) && !new File(target, "run/previous-device").exists());

        // Archive with nothing recognisable → clear error.
        ByteArrayOutputStream empty = new ByteArrayOutputStream();
        try (ZipOutputStream zos = new ZipOutputStream(empty)) {
            zos.putNextEntry(new ZipEntry("readme.txt"));
            zos.write(bytes("hi"));
            zos.closeEntry();
        }
        boolean threw = false;
        try {
            BackupZip.restore(tmp("empty"), new ByteArrayInputStream(empty.toByteArray()));
        } catch (IOException e) {
            threw = e.getMessage() != null && e.getMessage().contains("no recognised Gabara files");
        }
        check("restore: archive with no recognised files is rejected", threw);
        threw = false;
        try {
            BackupZip.create(tmp("nothing"), new ByteArrayOutputStream());
        } catch (IOException e) {
            threw = e.getMessage() != null && e.getMessage().contains("nothing to back up");
        }
        check("create: empty installation reports nothing to back up", threw);

        rm(base);
        rm(fresh);
        rm(target);
    }

    // ---------------------------------------------------------------- freshness fixtures

    static final String CHAIN = "7a302d6d61696e00000000000000000000000000000000000000000000000000";
    static final String INST = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
    static final String HOST = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";

    static String header(boolean host, Long floor) {
        return "{\"format\":\"z0-vote-journal\",\"version\":1,\"chain\":\"" + CHAIN + "\",\"installation\":\"" + INST + "\""
                + (host ? ",\"host\":\"" + HOST + "\"" : "")
                + (floor != null ? ",\"floor\":" + floor : "") + "}\n";
    }

    static String voterState(boolean withMarker, boolean ever) {
        return "{\n  \"chain_id\": \"" + CHAIN + "\",\n  \"issued\": [],\n" + (withMarker ? "  \"ever_issued\": " + ever + ",\n" : "") + "  \"counted\": []\n}";
    }

    /** Write voter.key + voter.json + votes (prefix data/voter/). */
    static File voterDir(String tag, String state, String journal) throws IOException {
        File b = tmp(tag);
        write(new File(b, "data/voter/voter.key"), "AUTO-VOTER-KEY");
        write(new File(b, "data/voter/voter.json"), state);
        write(new File(b, "data/voter/votes"), journal);
        return b;
    }

    /** A fresh installation with the pristine auto-created voter identity (marker false). */
    static File pristineFresh(String tag) throws IOException {
        return voterDir(tag, voterState(true, false), header(false, null));
    }

    static void testPristineVoterRestore() throws Exception {
        // TEST 3: auto-created, never-used voter identity on a fresh install (marker false, host
        // and floor in the header, install.json fresh:true) stays restorable.
        File fresh = voterDir("fresh-auto-voter", voterState(true, false), header(true, 123L));
        write(new File(fresh, "run/install.json"), "{\"fresh\":true,\"at\":1,\"version\":\"3.0.3\"}");
        check("TEST 3: isFreshInstall true with marker false, empty lists and host+floor header + install.json fresh:true", BackupZip.isFreshInstall(fresh));
        check("TEST 3: pristineVoter accepts the auto-created identity", BackupZip.pristineVoter(new File(fresh, "data/voter/voter.json"), new File(fresh, "data/voter/votes")));
        File plainFresh = voterDir("fresh-marker-false", voterState(true, false), header(false, null));
        check("TEST 3: marker false without install.json is fresh (floor-less header)", BackupZip.isFreshInstall(plainFresh));
        File floorNoInst = tmp("fresh-floor-no-install");
        write(new File(floorNoInst, "data/voter/voter.key"), "K");
        write(new File(floorNoInst, "data/voter/voter.json"), voterState(true, false));
        write(new File(floorNoInst, "data/voter/votes"), header(false, 50L));
        check("TEST 3: marker false allows a floor (fresh auto-created journal)", BackupZip.isFreshInstall(floorNoInst));

        // Marker contract rows: absent (legacy) + a record is not fresh; JSON null is treated as
        // absent (a floor is not allowed); marker false + host+floor is fresh; marker true is not.
        File legacyRecord = voterDir("legacy-record", voterState(false, false), header(false, null) + "{\"record\":1}\n");
        check("TEST 3: marker absent (legacy voter.json) with a journal record is NOT fresh", !BackupZip.isFreshInstall(legacyRecord));
        String nullMarker = "{\n  \"chain_id\": \"" + CHAIN + "\",\n  \"issued\": [],\n  \"ever_issued\": null,\n  \"counted\": []\n}";
        File nullFloor = voterDir("null-marker-floor", nullMarker, header(true, 77L));
        check("TEST 3: ever_issued null with a floor header is NOT fresh (fail closed)", !BackupZip.isFreshInstall(nullFloor));
        File nullNoFloor = voterDir("null-marker-nofloor", nullMarker, header(true, null));
        check("TEST 3: ever_issued null with a floor-less single header line is fresh", BackupZip.isFreshInstall(nullNoFloor));
        File markerFalseHostFloor = voterDir("marker-false-host-floor", voterState(true, false), header(true, 123L));
        check("TEST 3: marker false + host+floor header is fresh (identity created by this build)", BackupZip.isFreshInstall(markerFalseHostFloor));
        File markerTrue = voterDir("marker-true", voterState(true, true), header(false, null));
        check("TEST 3: marker true is NOT fresh", !BackupZip.isFreshInstall(markerTrue));

        // TEST 15: an upgraded installation (install.json fresh:true with an older app version +
        // legacy empty voter.json + host/floor header) is rewritten fresh:false on start and is
        // never restorable.
        File upgraded = voterDir("upgraded-install", voterState(false, false), header(true, 123L));
        write(new File(upgraded, "run/install.json"), "{\"fresh\":true,\"at\":1,\"version\":\"3.0.3 (33)\"}");
        String rewritten = BackupPolicy.installJsonForStart(read(new File(upgraded, "run/install.json")), false, "3.1.0 (34)", 1700000000L);
        write(new File(upgraded, "run/install.json"), rewritten + "\n");
        check("TEST 15: upgraded install (old version) is rewritten fresh:false and is NOT restorable", !BackupZip.isFreshInstall(upgraded) && Boolean.FALSE.equals(BackupZip.jsonBool(rewritten, "fresh")) && "3.1.0 (34)".equals(BackupZip.jsonString(rewritten, "version")));
        eq("TEST 15: rewritten install.json keeps the original at and the new version", "{\"fresh\":false,\"origin\":\"fresh\",\"at\":1,\"version\":\"3.1.0 (34)\"}", rewritten);

        // A real backup restores over it.
        File real = tmp("real-install");
        write(new File(real, "data/wallet/z0-wallet.json"), "WALLET");
        write(new File(real, "data/wallet/z0-wallet.json.stakesign"), "STAKESIGN");
        write(new File(real, "data/wallet/z0-wallet.json.staking-log"), "SLOG");
        write(new File(real, "data/voter/voter.key"), "REAL-VOTER-KEY");
        write(new File(real, "data/voter/voter.json"), "{\"chain_id\":\"x\",\"issued\":[[\"b\",1]],\"ever_issued\":true,\"counted\":[]}");
        write(new File(real, "data/voter/votes"), header(true, 99L) + "{\"record\":1}\n");
        write(new File(real, "run/wallet.mode"), "full");
        write(new File(real, "run/install.json"), "{\"fresh\":false}");
        write(new File(real, "run/saver.auto.json"), "{\"v\":1,\"auto\":false,\"user\":\"on\"}");
        check("isFreshInstall: false once the voter has issued keys and voted", !BackupZip.isFreshInstall(real));
        ByteArrayOutputStream bos = new ByteArrayOutputStream();
        int n = BackupZip.create(real, bos);
        byte[] sealed = BackupCrypto.seal(bos.toByteArray(), "restore-pass-123");
        List<String> names = BackupZip.restoreWithNames(fresh, new ByteArrayInputStream(BackupCrypto.open(sealed, "restore-pass-123")));
        eq("restoreWithNames: reports every restored entry", n, names.size());
        check("restoreWithNames: carries the wallet and install/Storage Saver state (no token)", names.contains("data/wallet/z0-wallet.json") && names.contains("run/install.json") && names.contains("run/saver.auto.json") && !names.contains("run/dashboard-token"));
        eq("restore over the auto-created voter: original voter key restored", "REAL-VOTER-KEY", read(new File(fresh, "data/voter/voter.key")));
        eq("restore over the auto-created voter: wallet restored", "WALLET", read(new File(fresh, "data/wallet/z0-wallet.json")));
        eq("restore over the auto-created voter: user Storage Saver decision kept", "{\"v\":1,\"auto\":false,\"user\":\"on\"}", read(new File(fresh, "run/saver.auto.json")));
        check("restore over the auto-created voter: installation is no longer fresh", !BackupZip.isFreshInstall(fresh));
        File pv = new File(fresh, "run/previous-device/restore-restore");
        eq("restore over the auto-created voter: the local pristine journal was moved aside", header(true, 123L), read(new File(pv, "local/data/voter/votes")));
        eq("restore over the auto-created voter: restored vote journal kept aside", header(true, 99L) + "{\"record\":1}\n", read(new File(pv, "backup/data/voter/votes")));
        eq("restore over the auto-created voter: restored staking journal kept aside", "STAKESIGN", read(new File(pv, "backup/data/wallet/z0-wallet.json.stakesign")));
        eq("restore over the auto-created voter: restored staking log kept aside", "SLOG", read(new File(pv, "backup/data/wallet/z0-wallet.json.staking-log")));
        check("restore over the auto-created voter: restored journals are not live", !new File(fresh, "data/voter/votes").exists() && !new File(fresh, "data/wallet/z0-wallet.json.stakesign").exists());

        // Used identities are never fresh.
        File issued = tmp("voter-issued");
        write(new File(issued, "data/voter/voter.key"), "K");
        write(new File(issued, "data/voter/voter.json"), "{\"chain_id\":\"x\",\"issued\":[[\"b\",1]],\"ever_issued\":true,\"counted\":[]}");
        write(new File(issued, "data/voter/votes"), header(false, null));
        check("isFreshInstall: false when a session key was issued (paired voter)", !BackupZip.isFreshInstall(issued));
        File counted = tmp("voter-counted");
        write(new File(counted, "data/voter/voter.key"), "K");
        write(new File(counted, "data/voter/voter.json"), "{\"chain_id\":\"x\",\"issued\":[],\"ever_issued\":true,\"counted\":[[\"p\",1,2]]}");
        check("isFreshInstall: false when keys were counted", !BackupZip.isFreshInstall(counted));
        File voted = tmp("voter-voted");
        write(new File(voted, "data/voter/voter.key"), "K");
        write(new File(voted, "data/voter/voter.json"), voterState(true, false));
        write(new File(voted, "data/voter/votes"), header(false, null) + "{\"record\":1}\n");
        check("isFreshInstall: false when the journal has a vote record", !BackupZip.isFreshInstall(voted));
        File walletOnly = tmp("wallet-only");
        write(new File(walletOnly, "data/wallet/z0-wallet.json"), "W");
        write(new File(walletOnly, "data/voter/voter.key"), "K");
        write(new File(walletOnly, "data/voter/voter.json"), voterState(true, false));
        write(new File(walletOnly, "data/voter/votes"), header(false, null));
        check("isFreshInstall: false with a wallet file even if the voter looks pristine", !BackupZip.isFreshInstall(walletOnly));

        // TEST 1 / TEST 2: aged-out identities.
        File aged = voterDir("aged-floor", voterState(false, false), header(false, 123L));
        check("TEST 1: legacy voter.json (no ever_issued) with a floor header is NOT fresh", !BackupZip.isFreshInstall(aged));
        File agedHost = voterDir("aged-floor-host", voterState(false, false), header(true, 123L));
        check("TEST 1: legacy voter.json with host+floor header is NOT fresh", !BackupZip.isFreshInstall(agedHost));
        File legacyOk = voterDir("legacy-no-floor", voterState(false, false), header(false, null));
        check("TEST 1: legacy voter.json with a floor-less header stays restorable", BackupZip.isFreshInstall(legacyOk) && BackupZip.pristineVoter(new File(legacyOk, "data/voter/voter.json"), new File(legacyOk, "data/voter/votes")));
        File legacyHostOk = voterDir("legacy-host-no-floor", voterState(false, false), header(true, null));
        check("TEST 1: legacy voter.json with a floor-less host header stays restorable", BackupZip.isFreshInstall(legacyHostOk));
        File used = voterDir("used-ever-issued", voterState(true, true), header(true, 500L));
        check("TEST 2: ever_issued=true is never fresh even with empty issued/counted and a floor+host header", !BackupZip.isFreshInstall(used) && !BackupZip.pristineVoter(new File(used, "data/voter/voter.json"), new File(used, "data/voter/votes")));
        File usedNoFloor = voterDir("used-ever-issued-nofloor", voterState(true, true), header(false, null));
        check("TEST 2: ever_issued=true survives ageing/pruning (no floor needed)", !BackupZip.isFreshInstall(usedNoFloor));
        File usedNoJournal = tmp("used-ever-issued-nojournal");
        write(new File(usedNoJournal, "data/voter/voter.key"), "K");
        write(new File(usedNoJournal, "data/voter/voter.json"), voterState(true, true));
        check("TEST 2: ever_issued=true is not fresh even without a journal file", !BackupZip.isFreshInstall(usedNoJournal));

        // TEST 4: 0-byte / whitespace / malformed journals are rejected.
        String good = header(false, null);
        String[] badJournals = {
                "",
                "   ",
                "\n",
                "   \n",
                "\t\t\n",
                good.trim(),
                good + "\n",
                good + "   \n",
                good + "{\"period\":5}\n",
                good + good,
                "{\"format\":\"z0.vote.journal\",\"version\":1,\"chain\":\"" + CHAIN + "\",\"installation\":\"" + INST + "\"}\n",
                "{\"format\":\"z0-vote-journal\",\"version\":2,\"chain\":\"" + CHAIN + "\",\"installation\":\"" + INST + "\"}\n",
                "{\"format\":\"z0-vote-journal\",\"version\":1,\"chain\":\"" + CHAIN.toUpperCase() + "\",\"installation\":\"" + INST + "\"}\n",
                "{\"format\":\"z0-vote-journal\",\"version\":1,\"chain\":\"" + CHAIN + "\",\"installation\":\"00ff\"}\n",
                "{\"format\":\"z0-vote-journal\",\"version\":1,\"chain\":\"" + CHAIN + "\",\"installation\":\"" + INST + "\",\"floor\":-1}\n",
                "{\"format\":\"z0-vote-journal\",\"version\":1,\"chain\":\"" + CHAIN + "\",\"installation\":\"" + INST + "\",\"host\":\"beef\"}\n",
                "{\"version\":1,\"format\":\"z0-vote-journal\",\"chain\":\"" + CHAIN + "\",\"installation\":\"" + INST + "\"}\n",
                "{\"format\":\"z0-vote-journal\",\"version\":1,\"chain\":\"" + CHAIN + "\",\"installation\":\"" + INST + "\",\"host\":\"" + HOST + "\",\"floor\":7,\"extra\":1}\n",
                "not json\n",
        };
        boolean allRejected = true;
        String firstAccepted = "";
        for (String bj : badJournals) {
            File b = voterDir("bad-journal", voterState(true, false), bj);
            if (BackupZip.isFreshInstall(b) || BackupZip.pristineJournal(new File(b, "data/voter/votes"), true)) {
                allRejected = false;
                firstAccepted = bj;
            }
            rm(b);
        }
        check("TEST 4: 0-byte, whitespace, missing-newline, multi-line and malformed headers are rejected " + firstAccepted, allRejected);
        File badNever = voterDir("bad-never", "not json at all", header(false, null));
        check("TEST 4: unreadable/garbage voter.json is rejected", !BackupZip.isFreshInstall(badNever));
        File bigJournal = voterDir("huge-journal", voterState(true, false), header(false, null));
        write(new File(bigJournal, "data/voter/votes"), header(false, null) + repeat("x", 1024 * 1024 + 10) + "\n");
        check("TEST 4: a journal over the 1 MB cap is rejected", !BackupZip.isFreshInstall(bigJournal));

        // TEST 5: key-only and votes-only are NOT fresh; only a fully empty installation is.
        File keyOnly = tmp("voter-key-only");
        write(new File(keyOnly, "data/voter/voter.key"), "K");
        check("TEST 5: key-only voter.key (voter.json missing) is NOT fresh", !BackupZip.isFreshInstall(keyOnly) && !BackupZip.pristineVoter(new File(keyOnly, "data/voter/voter.json"), new File(keyOnly, "data/voter/votes")));
        File votesOnly = tmp("voter-votes-only");
        write(new File(votesOnly, "data/voter/votes"), header(false, null));
        check("TEST 5: votes-only (no voter.json) is NOT fresh", !BackupZip.isFreshInstall(votesOnly));
        File stateNoKey = tmp("voter-state-no-key");
        write(new File(stateNoKey, "data/voter/voter.json"), voterState(true, false));
        write(new File(stateNoKey, "data/voter/votes"), header(false, null));
        check("TEST 5: voter.json + votes without voter.key is NOT fresh", !BackupZip.isFreshInstall(stateNoKey));
        File keyJournal = tmp("voter-key-journal");
        write(new File(keyJournal, "data/voter/voter.key"), "K");
        write(new File(keyJournal, "data/voter/votes"), header(false, null));
        check("TEST 5: key + journal without voter.json is NOT fresh", !BackupZip.isFreshInstall(keyJournal));
        File stateNoJournal = tmp("voter-state-no-journal");
        write(new File(stateNoJournal, "data/voter/voter.key"), "K");
        write(new File(stateNoJournal, "data/voter/voter.json"), voterState(true, false));
        check("TEST 5: key + voter.json without a journal is NOT fresh", !BackupZip.isFreshInstall(stateNoJournal));
        File emptyInst = tmp("empty-install");
        check("TEST 5: a fully empty installation is fresh", BackupZip.isFreshInstall(emptyInst) && !new File(emptyInst, "data").exists());

        // TEST 6: install.json fresh:false, wallet sidecars and a pending restore block freshness.
        File notFresh = pristineFresh("install-fresh-false");
        write(new File(notFresh, "run/install.json"), "{\"fresh\":false,\"at\":1,\"version\":\"3.0.2\"}");
        check("TEST 6: install.json fresh:false blocks freshness (upgraded/legacy install)", !BackupZip.isFreshInstall(notFresh));
        File badInst = pristineFresh("install-garbage");
        write(new File(badInst, "run/install.json"), "not json");
        check("TEST 6: unreadable install.json blocks freshness (fail closed)", !BackupZip.isFreshInstall(badInst));
        File noFreshKey = pristineFresh("install-no-fresh-key");
        write(new File(noFreshKey, "run/install.json"), "{\"at\":1}");
        check("TEST 6: install.json without fresh:true blocks freshness", !BackupZip.isFreshInstall(noFreshKey));
        File freshTrue = pristineFresh("install-fresh-true");
        write(new File(freshTrue, "run/install.json"), "{\"fresh\": true,\"at\":1}");
        check("TEST 6: install.json fresh:true (whitespace tolerated) keeps freshness", BackupZip.isFreshInstall(freshTrue));
        File voterSidecar = pristineFresh("wallet-voter-sidecar");
        write(new File(voterSidecar, "data/wallet/z0-wallet.voter"), "PAIRING");
        check("TEST 6: a wallet sidecar (z0-wallet.voter) alone blocks freshness", !BackupZip.isFreshInstall(voterSidecar));
        File stakingSidecar = pristineFresh("wallet-staking-sidecar");
        write(new File(stakingSidecar, "data/wallet/z0-wallet.json.staking"), "SKEY");
        check("TEST 6: the staking keystore sidecar (z0-wallet.json.staking) alone blocks freshness", !BackupZip.isFreshInstall(stakingSidecar));
        File votesSidecar = pristineFresh("wallet-votes-sidecar");
        write(new File(votesSidecar, "data/wallet/z0-wallet.votes"), header(false, null));
        check("TEST 6: a wallet vote journal sidecar (z0-wallet.votes) alone blocks freshness", !BackupZip.isFreshInstall(votesSidecar));
        File pending = pristineFresh("pending-marker");
        write(new File(pending, "run/restore.pending.json"), "{\"v\":1,\"activation_required\":true}");
        check("TEST 6: run/restore.pending.json blocks freshness", !BackupZip.isFreshInstall(pending) && BackupZip.restorePending(pending));
        check("TEST 6: restorePreviousDir reads the pending marker (empty here)", "".equals(BackupZip.restorePreviousDir(pending)));
        check("TEST 6: a pristine fresh install reports no pending restore", !BackupZip.restorePending(freshTrue) && "".equals(BackupZip.restorePreviousDir(freshTrue)));

        File[] all = {fresh, plainFresh, floorNoInst, real, issued, counted, voted, walletOnly, aged, agedHost, legacyOk, legacyHostOk, used, usedNoFloor, usedNoJournal, badNever, bigJournal, keyOnly, votesOnly, stateNoKey, keyJournal, stateNoJournal, emptyInst, notFresh, badInst, noFreshKey, freshTrue, voterSidecar, stakingSidecar, votesSidecar, pending, legacyRecord, nullFloor, nullNoFloor, markerFalseHostFloor, markerTrue, upgraded};
        for (File f : all) rm(f);
    }

    static String repeat(String s, int n) {
        StringBuilder sb = new StringBuilder(n);
        for (int i = 0; i < n; i++) sb.append(s);
        return sb.toString();
    }

    /** TEST 14: voterAddrIsLan classification. */
    static void testVoterAddrPolicy() {
        check("TEST 14: 127.0.0.1:39771 is loopback (non-LAN)", !BackupPolicy.voterAddrIsLan("127.0.0.1:39771"));
        check("TEST 14: localhost:39771 is loopback (non-LAN)", !BackupPolicy.voterAddrIsLan("localhost:39771"));
        check("TEST 14: [::1]:39771 is loopback (non-LAN)", !BackupPolicy.voterAddrIsLan("[::1]:39771"));
        check("TEST 14: empty and null are non-LAN (default loopback)", !BackupPolicy.voterAddrIsLan("") && !BackupPolicy.voterAddrIsLan("   ") && !BackupPolicy.voterAddrIsLan(null));
        check("TEST 14: 192.168.1.5:39771 is LAN", BackupPolicy.voterAddrIsLan("192.168.1.5:39771"));
        check("TEST 14: 0.0.0.0:39771 is LAN", BackupPolicy.voterAddrIsLan("0.0.0.0:39771"));
        check("TEST 14: malformed values are LAN (fail closed)", BackupPolicy.voterAddrIsLan("127.0.0.1") && BackupPolicy.voterAddrIsLan("127.0.0.1:") && BackupPolicy.voterAddrIsLan("127.0.0.1:abc") && BackupPolicy.voterAddrIsLan("localhost") && BackupPolicy.voterAddrIsLan("localhost:99999") && BackupPolicy.voterAddrIsLan("[::]:39771") && BackupPolicy.voterAddrIsLan("[::1]") && BackupPolicy.voterAddrIsLan("10.0.0.2:1") && BackupPolicy.voterAddrIsLan("example.com:39771") && BackupPolicy.voterAddrIsLan("192.168.1.5"));

        check("policy: isJournal classifies every journal and sidecar", BackupPolicy.isJournal("data/voter/votes") && BackupPolicy.isJournal("data/wallet/z0-wallet.votes") && BackupPolicy.isJournal("data/wallet/z0-wallet.registrations") && BackupPolicy.isJournal("data/wallet/z0-wallet.json.stakesign") && BackupPolicy.isJournal("data/wallet/z0-wallet.json.stakesign.owner") && BackupPolicy.isJournal("data/wallet/z0-wallet.json.stakesign.broken-123") && BackupPolicy.isJournal("data/wallet/z0-wallet.json.staking-log"));
        check("policy: isJournal excludes non-journals", !BackupPolicy.isJournal("data/wallet/z0-wallet.json") && !BackupPolicy.isJournal("data/wallet/z0-wallet.json.staking") && !BackupPolicy.isJournal("data/wallet/z0-wallet.voter") && !BackupPolicy.isJournal("data/z0d.json") && !BackupPolicy.isJournal(null));
        check("policy: isStakingKeystore only the staking keystore", BackupPolicy.isStakingKeystore("data/wallet/z0-wallet.json.staking") && !BackupPolicy.isStakingKeystore("data/wallet/z0-wallet.json.stakesign") && !BackupPolicy.isStakingKeystore("data/wallet/z0-wallet.json"));
        check("policy: isLocalSigningFile covers the voter identity, journals, keystore, lock/owner sidecars", BackupPolicy.isLocalSigningFile("data/voter/voter.key") && BackupPolicy.isLocalSigningFile("data/voter/voter.json") && BackupPolicy.isLocalSigningFile("data/voter/votes") && BackupPolicy.isLocalSigningFile("data/voter/votes.lock") && BackupPolicy.isLocalSigningFile("data/voter/votes.lock.owner") && BackupPolicy.isLocalSigningFile("data/wallet/z0-wallet.votes.lock.owner") && BackupPolicy.isLocalSigningFile("data/wallet/z0-wallet.json.stakesign.owner") && BackupPolicy.isLocalSigningFile("data/wallet/z0-wallet.json.staking") && BackupPolicy.isLocalSigningFile("data/wallet/z0-wallet.json.staking.lock") && BackupPolicy.isLocalSigningFile("data/wallet/z0-wallet.registrations") && BackupPolicy.isLocalSigningFile("data/wallet/z0-wallet.json.staking-log"));
        check("policy: isLocalSigningFile leaves other files alone", !BackupPolicy.isLocalSigningFile("data/wallet/z0-wallet.json") && !BackupPolicy.isLocalSigningFile("run/wallet.mode") && !BackupPolicy.isLocalSigningFile("data/wallet/z0-wallet.voter") && !BackupPolicy.isLocalSigningFile("data/voter/other.txt"));
    }

    /** TEST 7: export gate truth table. */
    static void testExportGate() {
        final String PIN = "Set a device PIN, pattern, password or biometric in Android Settings first — the backup contains your voter key and wallet file.";
        final String KEYGUARD = "Confirm your device screen lock before exporting the backup.";
        final String UNKNOWN = "Could not confirm the wallet state on the local dashboard — wait a moment and try again.";
        final String UNLOCK = "Unlock the wallet first, then confirm your wallet passphrase to export the full app backup.";
        final String FRESH = "Confirm your wallet passphrase again (within 2 minutes) to export the full app backup.";
        eq("TEST 7: no device lock is refused first", PIN, BackupPolicy.exportGateError(false, false, false, false, "voting-only", false, 0));
        eq("TEST 7: Keyguard not confirmed is refused", KEYGUARD, BackupPolicy.exportGateError(true, false, false, false, "voting-only", false, 0));
        eq("TEST 7: Keyguard not confirmed is refused even for a fresh signing wallet", KEYGUARD, BackupPolicy.exportGateError(true, false, true, true, "full", true, 100));
        eq("TEST 7: signing wallet with unknown dashboard state is refused (fail closed)", UNKNOWN, BackupPolicy.exportGateError(true, true, true, false, "full", true, 100));
        // F2: a voting-only wallet file is NOT a signing wallet (the dashboard cannot unlock it):
        // Keyguard-confirmed export passes with known or unknown dashboard state.
        eq("TEST 7: keyguard-confirmed voting-only with a wallet file passes (known state)", null, BackupPolicy.exportGateError(true, true, true, true, "voting-only", false, 0));
        eq("TEST 7: keyguard-confirmed voting-only with a wallet file passes (unknown state)", null, BackupPolicy.exportGateError(true, true, true, false, "voting-only", false, 0));
        eq("TEST 7: unknown mode (empty) with a wallet is treated as a signing wallet (fail closed)", UNKNOWN, BackupPolicy.exportGateError(true, true, true, false, "", false, 0));
        eq("TEST 7: unknown mode (null) with a wallet is treated as a signing wallet", UNKNOWN, BackupPolicy.exportGateError(true, true, true, false, null, false, 0));
        eq("TEST 7: unknown mode with a wallet and locked state needs unlock first", UNLOCK, BackupPolicy.exportGateError(true, true, true, true, "", false, 0));
        eq("TEST 7: locked signing wallet needs unlock first", UNLOCK, BackupPolicy.exportGateError(true, true, true, true, "full", false, 0));
        eq("TEST 7: locked signing wallet needs unlock first (even with a fresh window)", UNLOCK, BackupPolicy.exportGateError(true, true, true, true, "full", false, 100));
        eq("TEST 7: unlocked signing wallet without fresh passphrase confirmation", FRESH, BackupPolicy.exportGateError(true, true, true, true, "full", true, 0));
        eq("TEST 7: unlocked signing wallet with an expired window (negative) is refused", FRESH, BackupPolicy.exportGateError(true, true, true, true, "full", true, -5));
        eq("TEST 7: unlocked signing wallet with a fresh window passes", null, BackupPolicy.exportGateError(true, true, true, true, "full", true, 30));
        eq("TEST 7: voting-only (no wallet) needs Keyguard only", null, BackupPolicy.exportGateError(true, true, false, false, "voting-only", false, 0));
        eq("TEST 7: votes-only with unknown dashboard still passes (no wallet to protect)", null, BackupPolicy.exportGateError(true, true, false, false, "full", false, 0));
        eq("TEST 7: external unlocked with fresh=0 is asked for the passphrase", FRESH, BackupPolicy.exportGateError(true, true, true, true, "external", true, 0));
        eq("TEST 7: external unlocked with a fresh window passes", null, BackupPolicy.exportGateError(true, true, true, true, "external", true, 30));
        eq("TEST 7: external locked (unlocked=false) passes without a fresh window", null, BackupPolicy.exportGateError(true, true, true, true, "external", false, 0));
        eq("TEST 7: external locked without dashboard state still passes (no signing wallet)", null, BackupPolicy.exportGateError(true, true, true, false, "external", false, 0));

        // F8: the pre-Keyguard gate enforces device lock + wallet state only and never returns
        // the Keyguard message; the Keyguard confirmation is requested next and re-checked after.
        eq("TEST 7: pre-prompt gate: no device lock is refused", PIN, BackupPolicy.exportPrePromptError(false, false, false, "voting-only", false, 0));
        eq("TEST 7: pre-prompt gate: full wallet with unknown dashboard state is refused (wallet-state message, not Keyguard)", UNKNOWN, BackupPolicy.exportPrePromptError(true, true, false, "full", true, 100));
        eq("TEST 7: pre-prompt gate: unknown mode with a wallet is refused (fail closed)", UNKNOWN, BackupPolicy.exportPrePromptError(true, true, false, "", false, 0));
        eq("TEST 7: pre-prompt gate: locked signing wallet needs unlock first", UNLOCK, BackupPolicy.exportPrePromptError(true, true, true, "full", false, 0));
        eq("TEST 7: pre-prompt gate: unlocked signing wallet without fresh confirmation is refused", FRESH, BackupPolicy.exportPrePromptError(true, true, true, "full", true, 0));
        eq("TEST 7: pre-prompt gate: unlocked signing wallet with a fresh window passes", null, BackupPolicy.exportPrePromptError(true, true, true, "full", true, 30));
        eq("TEST 7: pre-prompt gate: voting-only with a wallet file passes without Keyguard", null, BackupPolicy.exportPrePromptError(true, true, false, "voting-only", false, 0));
        eq("TEST 7: pre-prompt gate: voting-only without a wallet passes", null, BackupPolicy.exportPrePromptError(true, false, false, "voting-only", false, 0));
        eq("TEST 7: pre-prompt gate: external wallet file passes", null, BackupPolicy.exportPrePromptError(true, true, false, "external", false, 0));
        check("TEST 7: pre-prompt gate never returns the Keyguard message", !KEYGUARD.equals(BackupPolicy.exportPrePromptError(true, true, false, "full", true, 100)) && !KEYGUARD.equals(BackupPolicy.exportPrePromptError(true, false, false, "voting-only", false, 0)));
    }

    /** TEST 16: BackupPolicy.installJsonForStart (run/install.json on first start and in-place updates). */
    static void testInstallJsonForStart() throws Exception {
        String first = BackupPolicy.installJsonForStart(null, false, "3.0.3 (33)", 100L);
        eq("TEST 16: first start (dir absent) -> fresh true, now, version", "{\"fresh\":true,\"origin\":\"fresh\",\"at\":100,\"version\":\"3.0.3 (33)\"}", first);
        eq("TEST 16: first start (dir already existed) -> fresh false", "{\"fresh\":false,\"origin\":\"upgrade\",\"at\":100,\"version\":\"3.0.3 (33)\"}", BackupPolicy.installJsonForStart(null, true, "3.0.3 (33)", 100L));
        String up = BackupPolicy.installJsonForStart("{\"fresh\":true,\"at\":1,\"version\":\"3.0.3 (33)\"}", false, "3.1.0 (34)", 999L);
        eq("TEST 16: upgrade (fresh true, older version) -> fresh false, old at kept, new version", "{\"fresh\":false,\"origin\":\"fresh\",\"at\":1,\"version\":\"3.1.0 (34)\"}", up);
        check("TEST 16: upgrade output parses back as fresh false with the new version", Boolean.FALSE.equals(BackupZip.jsonBool(up, "fresh")) && "3.1.0 (34)".equals(BackupZip.jsonString(up, "version")) && BackupZip.jsonString(up, "at") == null);
        eq("TEST 16: same version stays fresh:true and is left unchanged (null)", null, BackupPolicy.installJsonForStart("{\"fresh\":true,\"at\":1,\"version\":\"3.0.3 (33)\"}", false, "3.0.3 (33)", 999L));
        eq("TEST 16: existing fresh:false with another version is left unchanged (null)", null, BackupPolicy.installJsonForStart("{\"fresh\":false,\"at\":1,\"version\":\"3.0.2\"}", false, "3.1.0 (34)", 999L));
        eq("TEST 16: corrupt text is left unchanged (null)", null, BackupPolicy.installJsonForStart("not json", false, "3.1.0 (34)", 999L));
        eq("TEST 16: empty text is left unchanged (null)", null, BackupPolicy.installJsonForStart("", false, "3.1.0 (34)", 999L));
        eq("TEST 16: fresh:true without a version -> rewritten fresh:false, origin upgrade (never proven fresh)", "{\"fresh\":false,\"origin\":\"upgrade\",\"at\":5,\"version\":\"3.1.0 (34)\"}", BackupPolicy.installJsonForStart("{\"fresh\":true,\"at\":5}", false, "3.1.0 (34)", 999L));
        eq("TEST 16: fresh:true with a null version -> rewritten fresh:false, origin upgrade", "{\"fresh\":false,\"origin\":\"upgrade\",\"at\":999,\"version\":\"3.1.0 (34)\"}", BackupPolicy.installJsonForStart("{\"fresh\":true,\"version\":null}", false, "3.1.0 (34)", 999L));
        eq("TEST 16: upgrade without an at uses now", "{\"fresh\":false,\"origin\":\"fresh\",\"at\":999,\"version\":\"3.1.0 (34)\"}", BackupPolicy.installJsonForStart("{\"fresh\":true,\"version\":\"3.0.3 (33)\"}", false, "3.1.0 (34)", 999L));
        eq("TEST 16: fresh:false without a version is left unchanged (null)", null, BackupPolicy.installJsonForStart("{\"fresh\":false}", false, "3.1.0 (34)", 999L));
        // WP2 C3 (F024): install.json carries the persisted origin (first start and across an
        // in-place update); run/migration-v3.json is a backup entry, never a device credential.
        eq("TEST 16: first start dir absent -> origin fresh", "fresh", BackupZip.jsonString(first, "origin"));
        eq("TEST 16: first start dir existed -> origin upgrade", "upgrade", BackupZip.jsonString(BackupPolicy.installJsonForStart(null, true, "3.0.3 (33)", 100L), "origin"));
        check("TEST 16: in-place update carries origin fresh (a fresh v3 origin, F024)", "fresh".equals(BackupZip.jsonString(up, "origin")) && AssetSync.freshV3Origin(up, null));
        // WP2 C3 review (F024): a fresh 2.2.0/rc11 install recorded fresh:true with version
        // "2.2.0 (29)"; the update that ships v3 must keep it an UPGRADE (the 2.2.0 legacy stock
        // rule for a keyless z0d.json still applies) and freshV3Origin must reject it.
        String up22 = BackupPolicy.installJsonForStart("{\"fresh\":true,\"at\":2,\"version\":\"2.2.0 (29)\"}", false, "3.0.3 (33)", 999L);
        eq("TEST 16: fresh 2.2.0 install update -> fresh:false, origin upgrade", "{\"fresh\":false,\"origin\":\"upgrade\",\"at\":2,\"version\":\"3.0.3 (33)\"}", up22);
        check("TEST 16: the rewritten 2.2.0 origin is not a fresh v3 origin -> keyless z0d.json gets the 2.2.0 stock rule", !AssetSync.freshV3Origin(up22, null) && AssetSync.configAction(AssetSync.freshV3Origin(up22, null), false, false, false, false) == AssetSync.ConfigAction.LEGACY_STOCK);
        String upRc11 = BackupPolicy.installJsonForStart("{\"fresh\":true,\"at\":3,\"version\":\"2.2.0 (28)\"}", false, "3.0.3 (33)", 999L);
        eq("TEST 16: fresh rc11 (2.2.0 (28)) install update -> origin upgrade", "upgrade", BackupZip.jsonString(upRc11, "origin"));
        check("TEST 16: a fresh 2.2.0 record is never a fresh v3 origin (bare fresh:true + 2.x version)", !AssetSync.freshV3Origin("{\"fresh\":true,\"at\":2,\"version\":\"2.2.0 (29)\"}", null));
        check("TEST 16: a fresh 3.0.x record (bare fresh:true + 3.x version) is a fresh v3 origin", AssetSync.freshV3Origin("{\"fresh\":true,\"at\":2,\"version\":\"3.0.3 (33)\"}", null) && AssetSync.freshV3Origin("{\"fresh\":false,\"origin\":\"fresh\",\"at\":2,\"version\":\"3.0.3 (33)\"}", null));
        check("TEST 16: a versionless fresh:true record is not a fresh v3 origin (conservative legacy rule)", !AssetSync.freshV3Origin("{\"fresh\":true,\"at\":2}", null));
        check("TEST 16: an explicit origin upgrade wins over fresh:true/3.x", !AssetSync.freshV3Origin("{\"fresh\":true,\"origin\":\"upgrade\",\"version\":\"3.0.3 (33)\"}", "{\"complete\":true,\"fresh\":true}"));
        eq("TEST 16: fresh:true 3.x + explicit origin upgrade -> rewrite keeps origin upgrade", "upgrade", BackupZip.jsonString(BackupPolicy.installJsonForStart("{\"fresh\":true,\"origin\":\"upgrade\",\"version\":\"3.0.3 (33)\"}", false, "3.1.0 (34)", 999L), "origin"));
        eq("TEST 16: fresh:true without origin but 3.x version -> rewrite keeps origin fresh", "fresh", BackupZip.jsonString(BackupPolicy.installJsonForStart("{\"fresh\":true,\"version\":\"3.0.2 (32)\"}", false, "3.1.0 (34)", 999L), "origin"));
        eq("TEST 16: appMajor parses 3.0.3 (33) -> 3, 2.2.0 (29) -> 2, absent/garbage -> 0", "3/2/0/0/0", BackupPolicy.appMajor("3.0.3 (33)") + "/" + BackupPolicy.appMajor("2.2.0 (29)") + "/" + BackupPolicy.appMajor(null) + "/" + BackupPolicy.appMajor("") + "/" + BackupPolicy.appMajor("v3"));
        File migBase = tmp("backup-migration-marker");
        write(new File(migBase, "run/migration-v3.json"), "{\"version\":\"3.0.0\",\"complete\":true,\"fresh\":true,\"note\":\"x\"}");
        check("TEST 16: run/migration-v3.json is an allowed backup entry and is collected", BackupZip.allowedEntry("run/migration-v3.json") && BackupZip.collect(migBase).contains("run/migration-v3.json"));
        check("TEST 16: run/migration-v3.json is not a device credential", !BackupPolicy.isDeviceCredential("run/migration-v3.json"));
        check("TEST 16: jsonBool/jsonString on an install.json written by the old JSONObject shape", Boolean.TRUE.equals(BackupZip.jsonBool("{\"fresh\":true,\"at\":1,\"version\":\"3.0.3 (33)\"}", "fresh")) && "3.0.3 (33)".equals(BackupZip.jsonString("{\"fresh\":true,\"at\":1,\"version\":\"3.0.3 (33)\"}", "version")));

        // jsonString helper (F1/F3): plain JSON strings with escapes; null when absent or not a string.
        eq("jsonString: plain value", "192.168.1.5:39771", BackupZip.jsonString("{\"address\":\"192.168.1.5:39771\",\"fingerprint\":\"ab\"}", "address"));
        eq("jsonString: escaped quote and backslash", "a\"b\\c", BackupZip.jsonString("{\"address\":\"a\\\"b\\\\c\"}", "address"));
        eq("jsonString: unicode escape", "A", BackupZip.jsonString("{\"address\":\"\\u0041\"}", "address"));
        eq("jsonString: whitespace around the colon", "127.0.0.1:39771", BackupZip.jsonString("{ \"address\" : \"127.0.0.1:39771\" }", "address"));
        eq("jsonString: absent key is null", null, BackupZip.jsonString("{\"fingerprint\":\"ab\"}", "address"));
        eq("jsonString: number value is null", null, BackupZip.jsonString("{\"address\":123}", "address"));
        eq("jsonString: null value is null", null, BackupZip.jsonString("{\"address\":null}", "address"));
        eq("jsonString: unparseable text is null", null, BackupZip.jsonString("PAIRING", "address"));
        eq("jsonString: unterminated string is null", null, BackupZip.jsonString("{\"address\":\"127.0.0.1:39771}", "address"));
        eq("jsonString: null input is null", null, BackupZip.jsonString(null, "address"));
    }

    /** TEST 10: restore quarantines journals/keystore, preserves local journal, sets pending. */
    static void testRestoreQuarantineAndActivation() throws Exception {
        File b = pristineFresh("quarantine");
        write(new File(b, "data/voter/votes.lock.owner"), "9");
        write(new File(b, "data/voter/votes.lock"), "");
        String localHeader = header(false, null);
        byte[] zip = zipOf(
                new String[]{"data/wallet/z0-wallet.json", "WALLET"},
                new String[]{"data/wallet/z0-wallet.json.stakesign", "STAKESIGN"},
                new String[]{"data/wallet/z0-wallet.json.stakesign.broken-123", "BROKEN"},
                new String[]{"data/wallet/z0-wallet.votes", "WJ"},
                new String[]{"data/wallet/z0-wallet.registrations", "REG"},
                new String[]{"data/wallet/z0-wallet.json.staking-log", "SLOG"},
                new String[]{"data/wallet/z0-wallet.json.staking", "SKEY"},
                new String[]{"data/wallet/z0-wallet.voter", "PAIRING"},
                new String[]{"data/voter/voter.key", "VKEY"},
                new String[]{"data/voter/voter.json", "{\"chain_id\":\"x\",\"issued\":[[\"b\",1]],\"ever_issued\":true,\"counted\":[]}"},
                new String[]{"data/voter/votes", "VOTES\nrecord\n"},
                new String[]{"data/z0d.json", "CFG"},
                new String[]{"run/wallet.mode", "full"},
                new String[]{"run/voter.addr", "192.168.1.5:39771"},
                new String[]{"run/dashboard-token", "TOK"},
                new String[]{"data/rpc-token", "RPC"},
                new String[]{"data/p2p-identity", "P2P"},
                new String[]{"run/machine-id", "MACHINE"},
                new String[]{"run/app-lock.json", "{\"lock_on_screen_off\":false}"},
                new String[]{"data/blocks.z0", "CHAIN"});
        BackupZip.RestorePlan plan = BackupZip.readRestorePlan(new ByteArrayInputStream(zip));
        check("TEST 10: restore plan reads the LAN voter.addr without storing it", plan.voterAddrLan && "192.168.1.5:39771".equals(plan.voterAddr) && !plan.has("run/voter.addr") && !plan.has("run/dashboard-token") && !plan.has("data/rpc-token") && !plan.has("data/p2p-identity") && !plan.has("run/machine-id") && !plan.has("run/app-lock.json") && !plan.has("data/blocks.z0"));
        check("TEST 10: restore plan requires activation for wallet/journal state", plan.needsActivation && !plan.hasSaverAuto);
        BackupZip.RestoreResult rr = BackupZip.applyRestore(b, plan, "20260101-120000");
        String rel = "run/previous-device/restore-20260101-120000";
        File prev = new File(b, rel);
        check("TEST 10: previous-device archive directory created and reported", prev.isDirectory() && rel.equals(rr.previousDeviceDir) && rel.equals(BackupZip.restorePreviousDir(b)) && BackupZip.restorePending(b));
        String[] quarantined = {"data/wallet/z0-wallet.json.stakesign", "data/wallet/z0-wallet.json.stakesign.broken-123", "data/wallet/z0-wallet.votes", "data/wallet/z0-wallet.registrations", "data/wallet/z0-wallet.json.staking-log", "data/wallet/z0-wallet.json.staking", "data/wallet/z0-wallet.voter", "data/voter/votes"};
        String[] wantBackup = {"STAKESIGN", "BROKEN", "WJ", "REG", "SLOG", "SKEY", "PAIRING", "VOTES\nrecord\n"};
        boolean quarOk = true;
        for (int i = 0; i < quarantined.length; i++) {
            File q = new File(prev, "backup/" + quarantined[i]);
            if (!q.isFile() || !wantBackup[i].equals(read(q)) || new File(b, quarantined[i]).exists()) {
                quarOk = false;
                System.out.println("   quarantine mismatch: " + quarantined[i]);
            }
        }
        check("TEST 10: journals, staking keystore and LAN pairing exist only under previous-device/backup (byte-identical, not live)", quarOk);
        eq("TEST 10: existing local pristine journal moved to previous-device/local", localHeader, read(new File(prev, "local/data/voter/votes")));
        eq("TEST 10: existing local votes.lock.owner moved to previous-device/local", "9", read(new File(prev, "local/data/voter/votes.lock.owner")));
        check("TEST 10: local lock/owner files are no longer live after quiescence", !new File(b, "data/voter/votes.lock.owner").exists() && !new File(b, "data/voter/votes.lock").exists());
        String pendingTxt = read(new File(b, "run/restore.pending.json"));
        check("TEST 10: pending marker names the dir, activation, journals, keystore and pairing_kept_aside", pendingTxt.contains("\"previous_device_dir\":\"" + rel + "\"") && pendingTxt.contains("\"activation_required\":true") && pendingTxt.contains("\"pairing_kept_aside\":true") && pendingTxt.contains("\"journals_preserved\":[") && pendingTxt.contains("\"keystore_preserved\":[\"data/wallet/z0-wallet.json.staking\"]") && pendingTxt.contains("\"restored_at\":"));
        eq("TEST 10: wallet restored live", "WALLET", read(new File(b, "data/wallet/z0-wallet.json")));
        eq("TEST 10: voter key restored live", "VKEY", read(new File(b, "data/voter/voter.key")));
        eq("TEST 10: z0d.json restored live", "CFG", read(new File(b, "data/z0d.json")));
        eq("TEST 10: wallet mode restored live", "full", read(new File(b, "run/wallet.mode")));
        check("TEST 10: run/voter.addr, app-lock, machine-id, tokens and P2P identity are not written", !new File(b, "run/voter.addr").exists() && !new File(b, "run/app-lock.json").exists() && !new File(b, "run/machine-id").exists() && !new File(b, "run/dashboard-token").exists() && !new File(b, "data/rpc-token").exists() && !new File(b, "data/p2p-identity").exists() && !new File(b, "data/blocks.z0").exists());
        check("TEST 10: result lists the restored and preserved names", rr.has("data/wallet/z0-wallet.json") && rr.has("data/voter/votes") && rr.pairingKeptAside && rr.preservedJournals.size() == 6 && rr.preservedKeystore.size() == 1 && rr.total() == 13);
        check("TEST 10: restored installation is no longer fresh", !BackupZip.isFreshInstall(b));

        // TEST 12: activation.
        String msg = BackupZip.activateRestore(b, 1700000000L);
        File rec = new File(prev, "recovery.json");
        check("TEST 12: recovery.json written into the previous-device dir", rec.isFile());
        String recTxt = rec.isFile() ? read(rec) : "";
        check("TEST 12: recovery.json records v, activated_at, previous_device_dir and note", recTxt.contains("\"v\":1") && recTxt.contains("\"activated_at\":1700000000") && recTxt.contains("\"previous_device_dir\":\"" + rel + "\"") && recTxt.contains("Recover bonds") && recTxt.contains("note"));
        check("TEST 12: activation removes run/restore.pending.json", !BackupZip.restorePending(b) && !new File(b, "run/restore.pending.json").exists());
        check("TEST 12: activation message names the dir and Recover bonds + Start automatic attestations", msg.contains(rel) && msg.contains("Recover bonds") && msg.contains("Start automatic attestations"));
        check("TEST 12: activation never deletes the preserved journals or keystore", new File(prev, "backup/data/voter/votes").isFile() && new File(prev, "backup/data/wallet/z0-wallet.json.staking").isFile() && new File(prev, "local/data/voter/votes").isFile());
        boolean threw = false;
        try {
            BackupZip.activateRestore(b, 1700000001L);
        } catch (IllegalArgumentException e) {
            threw = true;
        }
        check("TEST 12: a second activation is refused", threw);
        // Pending marker whose previous-device dir is missing: refused, marker kept.
        File dangling = pristineFresh("dangling-pending");
        write(new File(dangling, "run/restore.pending.json"), "{\"v\":1,\"activation_required\":true,\"previous_device_dir\":\"run/previous-device/restore-missing\"}");
        threw = false;
        try {
            BackupZip.activateRestore(dangling, 1700000002L);
        } catch (IllegalArgumentException e) {
            threw = true;
        }
        check("TEST 12: pending marker with a missing previous-device dir is refused and kept", threw && BackupZip.restorePending(dangling));
        // Pending marker with a traversal path: refused (fail closed). Both the ".." path and
        // its target (run/evil) EXIST, so only the previous_device_dir guard itself stops the
        // write: without it activateRestore would write run/evil/recovery.json and remove the
        // pending marker.
        File evil = pristineFresh("traversal-pending");
        new File(evil, "run/previous-device").mkdirs();
        new File(evil, "run/evil").mkdirs();
        write(new File(evil, "run/restore.pending.json"), "{\"v\":1,\"previous_device_dir\":\"run/previous-device/../evil\"}");
        threw = false;
        try {
            BackupZip.activateRestore(evil, 1700000003L);
        } catch (IllegalArgumentException e) {
            threw = e.getMessage() != null && e.getMessage().contains("restore record is damaged");
        }
        check("TEST 12: pending marker with a traversal path is refused and writes nothing outside", threw && !new File(evil, "run/evil/recovery.json").exists() && BackupZip.restorePending(evil));
        // No pending marker at all: refused.
        threw = false;
        try {
            BackupZip.activateRestore(pristineFresh("no-pending"), 1700000004L);
        } catch (IllegalArgumentException e) {
            threw = true;
        }
        check("TEST 12: activation without a pending marker is refused", threw);
        // A damaged pending marker (no previous_device_dir): refused.
        File damaged = pristineFresh("damaged-pending");
        write(new File(damaged, "run/restore.pending.json"), "{\"v\":1}");
        threw = false;
        try {
            BackupZip.activateRestore(damaged, 1700000005L);
        } catch (IllegalArgumentException e) {
            threw = true;
        }
        check("TEST 12: damaged pending marker is refused", threw && BackupZip.restorePending(damaged));

        // Loopback pairing: with run/voter.addr loopback AND a loopback pairing address the
        // wallet pairing file restores live.
        File lb = pristineFresh("loopback-pairing");
        byte[] zip2 = zipOf(
                new String[]{"data/wallet/z0-wallet.json", "WALLET"},
                new String[]{"data/wallet/z0-wallet.voter", LOOPBACK_PAIRING},
                new String[]{"run/voter.addr", "127.0.0.1:39771"});
        List<String> names2 = BackupZip.restoreWithNames(lb, new ByteArrayInputStream(zip2));
        eq("TEST 10: restoreWithNames reports the stored entries (voter.addr is never stored)", 2, names2.size());
        check("TEST 10: restoreWithNames never reports run/voter.addr", names2.contains("data/wallet/z0-wallet.json") && names2.contains("data/wallet/z0-wallet.voter") && !names2.contains("run/voter.addr"));
        check("TEST 10: loopback voter.addr keeps the wallet pairing file live (no pairing_kept_aside)", names2.contains("data/wallet/z0-wallet.voter") && new File(lb, "data/wallet/z0-wallet.voter").isFile() && !new File(lb, "run/previous-device/restore-restore/backup/data/wallet/z0-wallet.voter").exists() && !new File(lb, "run/voter.addr").exists() && BackupZip.restorePending(lb));
        // The re-check also refuses a second apply on a now non-fresh installation.
        boolean recheck = false;
        try {
            BackupZip.applyRestore(lb, BackupZip.readRestorePlan(new ByteArrayInputStream(zip2)), "again");
        } catch (IOException e) {
            recheck = e.getMessage() != null && e.getMessage().contains("changed while the backup was being opened");
        }
        check("TEST 11: a second apply on the restored (non-fresh) installation is refused", recheck);
        String pend2 = read(new File(lb, "run/restore.pending.json"));
        check("TEST 10: loopback pairing pending marker has pairing_kept_aside:false", pend2.contains("\"pairing_kept_aside\":false"));

        // No voter.addr at all: a loopback pairing address (the pairing file's own field) restores live too.
        File noAddr = pristineFresh("no-voter-addr");
        byte[] zip3 = zipOf(new String[]{"data/wallet/z0-wallet.json", "WALLET"}, new String[]{"data/wallet/z0-wallet.voter", LOOPBACK_PAIRING});
        BackupZip.RestorePlan plan3 = BackupZip.readRestorePlan(new ByteArrayInputStream(zip3));
        BackupZip.RestoreResult rr3 = BackupZip.applyRestore(noAddr, plan3, "noaddr");
        check("TEST 10: archive without voter.addr restores a loopback-addressed pairing live", !plan3.voterAddrLan && rr3.has("data/wallet/z0-wallet.voter") && LOOPBACK_PAIRING.equals(read(new File(noAddr, "data/wallet/z0-wallet.voter"))) && !rr3.pairingKeptAside && !new File(noAddr, "run/previous-device/restore-noaddr/backup/data/wallet/z0-wallet.voter").exists());

        // TEST 11: applyRestore re-checks freshness immediately before writing.
        File rc = pristineFresh("recheck");
        byte[] zip4 = zipOf(new String[]{"data/wallet/z0-wallet.json", "NEW-WALLET"}, new String[]{"data/z0d.json", "NEW-CFG"}, new String[]{"data/voter/votes", "NEW-JOURNAL"});
        BackupZip.RestorePlan plan4 = BackupZip.readRestorePlan(new ByteArrayInputStream(zip4));
        write(new File(rc, "data/wallet/z0-wallet.json"), "CREATED-MEANWHILE");
        threw = false;
        try {
            BackupZip.applyRestore(rc, plan4, "20260101-130000");
        } catch (IOException e) {
            threw = "The installation changed while the backup was being opened — nothing was restored.".equals(e.getMessage());
        }
        check("TEST 11: applyRestore refuses when a wallet appeared after the plan was read", threw);
        check("TEST 11: nothing written on the refused re-check", !BackupZip.restorePending(rc) && !new File(rc, "run/previous-device").exists() && !new File(rc, "run/previous-device/restore-20260101-130000").exists() && "CREATED-MEANWHILE".equals(read(new File(rc, "data/wallet/z0-wallet.json"))) && !new File(rc, "data/z0d.json").exists() && new File(rc, "data/voter/votes").exists());
        // The local pristine journal was left untouched by the refused apply.
        eq("TEST 11: local journal untouched by the refused apply", localHeader, read(new File(rc, "data/voter/votes")));
        // A pending restore also fails the re-check.
        File rc2 = pristineFresh("recheck-pending");
        BackupZip.RestorePlan plan5 = BackupZip.readRestorePlan(new ByteArrayInputStream(zip4));
        write(new File(rc2, "run/restore.pending.json"), "{\"v\":1}");
        threw = false;
        try {
            BackupZip.applyRestore(rc2, plan5, "20260101-130001");
        } catch (IOException e) {
            threw = true;
        }
        check("TEST 11: applyRestore refuses when a pending restore appeared meanwhile", threw && !new File(rc2, "run/previous-device").exists() && !new File(rc2, "data/z0d.json").exists());

        // Second restore with the same stamp uses a unique suffix and never overwrites.
        File b2 = pristineFresh("stamp-suffix");
        File first = new File(b2, "run/previous-device/restore-same");
        write(new File(first, "keep.txt"), "KEEP");
        BackupZip.RestoreResult rr6 = BackupZip.applyRestore(b2, BackupZip.readRestorePlan(new ByteArrayInputStream(zip4)), "same");
        eq("TEST 10: an existing previous-device dir with the same stamp gets a numeric suffix", "run/previous-device/restore-same-2", rr6.previousDeviceDir);
        eq("TEST 10: the earlier previous-device archive is untouched", "KEEP", read(new File(first, "keep.txt")));

        File[] all = {b, dangling, evil, damaged, lb, noAddr, rc, rc2, b2};
        for (File f : all) rm(f);
    }

    /** TEST 13: settings-only backup restores without activation lock. */
    static void testRestorePlanSettingsOnly() throws Exception {
        File b = pristineFresh("settings-only");
        write(new File(b, "data/voter/votes.lock.owner"), "7");
        String localHeader = header(false, null);
        byte[] zip = zipOf(
                new String[]{"data/z0d.json", "{\"prune\":false}"},
                new String[]{"run/wallet.mode", "voting-only"},
                new String[]{"run/machine-id", "MACHINE"},
                new String[]{"run/dashboard-token", "TOK"},
                new String[]{"run/voter.addr", "192.168.1.5:39771"},
                new String[]{"data/rpc-token", "RPC"},
                new String[]{"data/p2p-identity", "P2P"});
        BackupZip.RestorePlan plan = BackupZip.readRestorePlan(new ByteArrayInputStream(zip));
        check("TEST 13: settings-only plan needs no activation", !plan.needsActivation && plan.names.size() == 2);
        BackupZip.RestoreResult rr = BackupZip.applyRestore(b, plan, "settings");
        eq("TEST 13: applyRestore reports the two live entries and no previous-device dir", 2, rr.restoredLive.size());
        check("TEST 13: restore result has no previous-device dir and lists the live entries", "".equals(rr.previousDeviceDir) && !rr.pairingKeptAside && rr.has("data/z0d.json") && rr.has("run/wallet.mode") && !rr.has("run/machine-id") && !rr.has("run/voter.addr"));
        eq("TEST 13: z0d.json restored live", "{\"prune\":false}", read(new File(b, "data/z0d.json")));
        eq("TEST 13: wallet mode restored live", "voting-only", read(new File(b, "run/wallet.mode")));
        check("TEST 13: no pending marker and no previous-device directory", !BackupZip.restorePending(b) && !new File(b, "run/previous-device").exists());
        eq("TEST 13: the existing local pristine journal is untouched", localHeader, read(new File(b, "data/voter/votes")));
        eq("TEST 13: the existing local journal lock owner is untouched", "7", read(new File(b, "data/voter/votes.lock.owner")));
        check("TEST 13: machine-id, token, voter.addr and P2P identity are not written", !new File(b, "run/machine-id").exists() && !new File(b, "run/dashboard-token").exists() && !new File(b, "run/voter.addr").exists() && !new File(b, "data/rpc-token").exists() && !new File(b, "data/p2p-identity").exists());
        check("TEST 13: installation is still fresh afterwards (only settings changed)", BackupZip.isFreshInstall(b));
        // restore() (the legacy entry point) returns the live count too.
        File b2 = pristineFresh("settings-only-2");
        int n = BackupZip.restore(b2, new ByteArrayInputStream(zip));
        eq("TEST 13: restore() of a settings-only archive returns the live file count", 2, n);
        check("TEST 13: restore() of a settings-only archive creates no pending marker", !BackupZip.restorePending(b2) && !new File(b2, "run/previous-device").exists());
        rm(b);
        rm(b2);
    }

    /** TEST 17 (F3): the pairing file's own address drives the LAN quarantine for new backups. */
    static void testPairingQuarantine() throws Exception {
        // (i) BackupZip.create() from a fixture whose pairing file carries a LAN address and no
        // run/voter.addr in the archive -> plan.voterAddrLan, pairing kept aside, pending, live pairing absent.
        File src = pristineFresh("lan-create-src");
        write(new File(src, "data/wallet/z0-wallet.json"), "WALLET");
        String lanPairing = "{\"address\":\"192.168.1.5:39771\",\"fingerprint\":\"ab12\"}";
        write(new File(src, "data/wallet/z0-wallet.voter"), lanPairing);
        write(new File(src, "run/voter.addr"), "192.168.1.5:39771");
        ByteArrayOutputStream bos = new ByteArrayOutputStream();
        int n = BackupZip.create(src, bos);
        byte[] zip = bos.toByteArray();
        List<String> names = zipNames(zip);
        check("TEST 17: create() exports the pairing file but never run/voter.addr", n >= 3 && names.contains("data/wallet/z0-wallet.voter") && !names.contains("run/voter.addr"));
        BackupZip.RestorePlan plan = BackupZip.readRestorePlan(new ByteArrayInputStream(zip));
        check("TEST 17: a LAN pairing file address without run/voter.addr marks the plan LAN", plan.voterAddrLan && !plan.has("run/voter.addr") && plan.needsActivation);
        File dst = pristineFresh("lan-create-dst");
        BackupZip.RestoreResult rr = BackupZip.applyRestore(dst, plan, "lanpair");
        String dir = "run/previous-device/restore-lanpair";
        check("TEST 17: created LAN pairing is quarantined under previous-device/backup (not live)", rr.pairingKeptAside && rr.keptAsideOther.contains("data/wallet/z0-wallet.voter") && lanPairing.equals(read(new File(dst, dir + "/backup/data/wallet/z0-wallet.voter"))) && !new File(dst, "data/wallet/z0-wallet.voter").exists() && BackupZip.restorePending(dst));
        check("TEST 17: pending marker records pairing_kept_aside:true", read(new File(dst, "run/restore.pending.json")).contains("\"pairing_kept_aside\":true"));
        rm(src);
        rm(dst);

        // (ii) pairing JSON with a loopback address -> live restore, pairingKeptAside false
        // (pending is still written because z0-wallet.* needs activation).
        File lb = pristineFresh("lb-pairing-json");
        String lbPairing = "{\"address\":\"127.0.0.1:39771\"}";
        byte[] zip2 = zipOf(new String[]{"data/wallet/z0-wallet.json", "WALLET"}, new String[]{"data/wallet/z0-wallet.voter", lbPairing});
        BackupZip.RestorePlan plan2 = BackupZip.readRestorePlan(new ByteArrayInputStream(zip2));
        BackupZip.RestoreResult rr2 = BackupZip.applyRestore(lb, plan2, "lbjson");
        check("TEST 17: loopback pairing JSON restores live with pairingKeptAside false and a pending marker", !plan2.voterAddrLan && !rr2.pairingKeptAside && lbPairing.equals(read(new File(lb, "data/wallet/z0-wallet.voter"))) && BackupZip.restorePending(lb) && read(new File(lb, "run/restore.pending.json")).contains("\"pairing_kept_aside\":false"));
        rm(lb);

        // (iii) legacy pairing name data/wallet/z0-wallet.json.voter with a LAN address -> quarantined.
        File leg = pristineFresh("legacy-pairing");
        String legacyPairing = "{\"address\":\"10.0.0.9:39771\"}";
        byte[] zip3 = zipOf(new String[]{"data/wallet/z0-wallet.json", "WALLET"}, new String[]{"data/wallet/z0-wallet.json.voter", legacyPairing});
        BackupZip.RestorePlan plan3 = BackupZip.readRestorePlan(new ByteArrayInputStream(zip3));
        BackupZip.RestoreResult rr3 = BackupZip.applyRestore(leg, plan3, "legpair");
        check("TEST 17: legacy pairing file name with a LAN address is quarantined too", plan3.voterAddrLan && rr3.pairingKeptAside && rr3.keptAsideOther.contains("data/wallet/z0-wallet.json.voter") && legacyPairing.equals(read(new File(leg, "run/previous-device/restore-legpair/backup/data/wallet/z0-wallet.json.voter"))) && !new File(leg, "data/wallet/z0-wallet.json.voter").exists() && BackupZip.restorePending(leg));
        rm(leg);

        // (iv) invalid/unparseable pairing text, missing address or empty address -> fail closed (quarantined).
        for (String[] bad : new String[][]{{"PAIRING", "plain text"}, {"{\"fingerprint\":\"ab\"}", "no address"}, {"{\"address\":\"\"}", "empty address"}}) {
            File b = pristineFresh("bad-pairing");
            byte[] zb = zipOf(new String[]{"data/wallet/z0-wallet.json", "WALLET"}, new String[]{"data/wallet/z0-wallet.voter", bad[0]});
            BackupZip.RestorePlan pb = BackupZip.readRestorePlan(new ByteArrayInputStream(zb));
            BackupZip.RestoreResult rb = BackupZip.applyRestore(b, pb, "badpair");
            check("TEST 17: unparseable pairing (" + bad[1] + ") fails closed as LAN and is quarantined", pb.voterAddrLan && rb.pairingKeptAside && !new File(b, "data/wallet/z0-wallet.voter").exists() && bad[0].equals(read(new File(b, "run/previous-device/restore-badpair/backup/data/wallet/z0-wallet.voter"))));
            rm(b);
        }

        // A pairing-address-only variant of the TEST 10 quarantine: pairing LAN, run/voter.addr absent.
        File b = pristineFresh("pairing-addr-only");
        byte[] zp = zipOf(new String[]{"data/wallet/z0-wallet.json", "WALLET"}, new String[]{"data/wallet/z0-wallet.voter", lanPairing}, new String[]{"data/voter/voter.key", "VKEY"});
        BackupZip.RestorePlan pp = BackupZip.readRestorePlan(new ByteArrayInputStream(zp));
        BackupZip.RestoreResult rp = BackupZip.applyRestore(b, pp, "addronly");
        check("TEST 17: LAN pairing address only (no run/voter.addr) quarantines the pairing", pp.voterAddrLan && rp.pairingKeptAside && new File(b, "run/previous-device/restore-addronly/backup/data/wallet/z0-wallet.voter").isFile() && !new File(b, "data/wallet/z0-wallet.voter").exists() && "VKEY".equals(read(new File(b, "data/voter/voter.key"))));
        rm(b);
    }

    /** TEST 18 (F4): data/voter/* is signing state: gated behind activation and preserved locally. */
    static void testVoterIdentitySigningState() throws Exception {
        // Crafted archive with data/voter/voter.json but no voter.key: pending path, the
        // target's own voter.key/voter.json are preserved under local/, the archive voter.json
        // is written live.
        File b = pristineFresh("voter-json-only");
        String localState = voterState(true, false);
        String archiveState = "{\"chain_id\":\"" + CHAIN + "\",\"issued\":[],\"counted\":[],\"note\":\"archive-voter\"}";
        byte[] zip = zipOf(new String[]{"data/voter/voter.json", archiveState});
        BackupZip.RestorePlan plan = BackupZip.readRestorePlan(new ByteArrayInputStream(zip));
        check("TEST 18: voter.json alone requires activation (signing state)", plan.needsActivation);
        BackupZip.RestoreResult rr = BackupZip.applyRestore(b, plan, "vjson");
        String dir = "run/previous-device/restore-vjson";
        check("TEST 18: archive voter.json written live, pending marker planted", rr.has("data/voter/voter.json") && archiveState.equals(read(new File(b, "data/voter/voter.json"))) && BackupZip.restorePending(b) && dir.equals(rr.previousDeviceDir));
        check("TEST 18: the device's own voter.key and voter.json are preserved under previous-device/local", "AUTO-VOTER-KEY".equals(read(new File(b, dir + "/local/data/voter/voter.key"))) && localState.equals(read(new File(b, dir + "/local/data/voter/voter.json"))) && !new File(b, "data/voter/voter.key").exists());
        check("TEST 18: the local pristine journal was preserved under local/ too", header(false, null).equals(read(new File(b, dir + "/local/data/voter/votes"))));
        rm(b);
        // Without voter state in the archive the identity is not touched (settings-only path).
        File s = pristineFresh("voter-json-settings");
        byte[] zs = zipOf(new String[]{"run/wallet.mode", "voting-only"});
        BackupZip.RestorePlan ps = BackupZip.readRestorePlan(new ByteArrayInputStream(zs));
        check("TEST 18: settings-only archive still needs no activation", !ps.needsActivation);
        BackupZip.applyRestore(s, ps, "voterjson-settings");
        check("TEST 18: settings-only restore leaves the local voter identity in place", "AUTO-VOTER-KEY".equals(read(new File(s, "data/voter/voter.key"))) && localState.equals(read(new File(s, "data/voter/voter.json"))) && !new File(s, "run/previous-device").exists());
        rm(s);
    }

    /** TEST 19 (F5): the decompressed-size cap covers skipped entries, directories and voter.addr. */
    static void testDecompressedCap() throws Exception {
        byte[] threeMb = new byte[3 * 1024 * 1024];
        // A zip with a 3 MiB skipped entry ("junk") and one allowed small entry.
        ByteArrayOutputStream bos = new ByteArrayOutputStream();
        try (ZipOutputStream zos = new ZipOutputStream(bos)) {
            zos.putNextEntry(new ZipEntry("junk"));
            zos.write(threeMb);
            zos.closeEntry();
            zos.putNextEntry(new ZipEntry("run/wallet.mode"));
            zos.write(bytes("full"));
            zos.closeEntry();
        }
        byte[] zip = bos.toByteArray();
        boolean bomb = false;
        try {
            BackupZip.readRestorePlan(new ByteArrayInputStream(zip), 1024 * 1024);
        } catch (IOException e) {
            bomb = e.getMessage() != null && e.getMessage().contains("backup expands to more than the allowed limit");
        }
        check("TEST 19: a 3 MiB skipped entry with a 1 MiB decompressed cap is refused (zip bomb guard)", bomb);
        BackupZip.RestorePlan plan = BackupZip.readRestorePlan(new ByteArrayInputStream(zip), BackupZip.MAX_DECOMPRESSED_BYTES);
        check("TEST 19: the same archive passes under the default cap; only the allowed entry is kept", plan.names.size() == 1 && plan.has("run/wallet.mode") && "full".equals(new String(plan.bytes("run/wallet.mode"), StandardCharsets.UTF_8)));
        // A small archive passes a small cap.
        byte[] small = zipOf(new String[]{"run/wallet.mode", "full"});
        BackupZip.RestorePlan p2 = BackupZip.readRestorePlan(new ByteArrayInputStream(small), 1024);
        check("TEST 19: a normal small archive passes a 1 KiB cap", p2.has("run/wallet.mode"));
        // An oversized run/voter.addr entry is drained through the same counter.
        ByteArrayOutputStream addr = new ByteArrayOutputStream();
        try (ZipOutputStream zos = new ZipOutputStream(addr)) {
            zos.putNextEntry(new ZipEntry("run/voter.addr"));
            zos.write(repeat("127.0.0.1:39771 ", 1000).getBytes(StandardCharsets.UTF_8)); // ~16 KB, far over 129 bytes
            zos.closeEntry();
            zos.putNextEntry(new ZipEntry("run/wallet.mode"));
            zos.write(bytes("full"));
            zos.closeEntry();
        }
        boolean addrBomb = false;
        try {
            BackupZip.readRestorePlan(new ByteArrayInputStream(addr.toByteArray()), 4096);
        } catch (IOException e) {
            addrBomb = e.getMessage() != null && e.getMessage().contains("backup expands to more than the allowed limit");
        }
        check("TEST 19: an oversized run/voter.addr entry is drained and refused by the cap", addrBomb);
        BackupZip.RestorePlan p3 = BackupZip.readRestorePlan(new ByteArrayInputStream(addr.toByteArray()));
        check("TEST 19: oversized run/voter.addr still fails closed as LAN under the default cap", p3.voterAddrLan && p3.voterAddr == null && p3.has("run/wallet.mode"));
        // A directory entry's bytes are counted too.
        ByteArrayOutputStream dir = new ByteArrayOutputStream();
        try (ZipOutputStream zos = new ZipOutputStream(dir)) {
            zos.putNextEntry(new ZipEntry("somedir/"));
            zos.write(threeMb);
            zos.closeEntry();
            zos.putNextEntry(new ZipEntry("run/wallet.mode"));
            zos.write(bytes("full"));
            zos.closeEntry();
        }
        boolean dirBomb = false;
        try {
            BackupZip.readRestorePlan(new ByteArrayInputStream(dir.toByteArray()), 1024 * 1024);
        } catch (IOException e) {
            dirBomb = e.getMessage() != null && e.getMessage().contains("backup expands to more than the allowed limit");
        }
        check("TEST 19: a directory entry that inflates past the cap is refused", dirBomb);
    }

    /** R1: RelockPolicy truth table (returning from a system prompt re-locks unless Keyguard just confirmed). */
    static void testRelockPolicy() {
        check("relock: external prompt + not confirmed + unlocked + enabled + secure -> lock", RelockPolicy.shouldLockAfterPrompt(true, false, false, true, true));
        check("relock: external prompt + credential just confirmed -> no lock", !RelockPolicy.shouldLockAfterPrompt(true, true, false, true, true));
        check("relock: no external prompt -> no lock", !RelockPolicy.shouldLockAfterPrompt(false, false, false, true, true));
        check("relock: already locked -> no second lock", !RelockPolicy.shouldLockAfterPrompt(true, false, true, true, true));
        check("relock: lock switch disabled -> no lock", !RelockPolicy.shouldLockAfterPrompt(true, false, false, false, true));
        check("relock: device not secure -> nothing can be required", !RelockPolicy.shouldLockAfterPrompt(true, false, false, true, false));
        boolean tableOk = true;
        int rows = 0;
        for (int m = 0; m < 32; m++) {
            boolean ext = (m & 1) != 0, conf = (m & 2) != 0, lck = (m & 4) != 0, en = (m & 8) != 0, sec = (m & 16) != 0;
            boolean want = ext && !conf && !lck && en && sec;
            if (RelockPolicy.shouldLockAfterPrompt(ext, conf, lck, en, sec) != want) tableOk = false;
            rows++;
        }
        check("relock: full 32-row truth table matches external && !confirmed && !locked && enabled && secure", tableOk && rows == 32);
    }

    /** R2: VaultPolicy format/alias rules (v2 auth-bound, v1 legacy). */
    static void testVaultPolicy() {
        eq("vault: format v1", "v1", VaultPolicy.formatOf("v1:AAAA:BBBB"));
        eq("vault: format v2", "v2", VaultPolicy.formatOf("v2:AAAA:BBBB"));
        eq("vault: format unknown prefix", "", VaultPolicy.formatOf("v3:AAAA:BBBB"));
        eq("vault: format null", "", VaultPolicy.formatOf(null));
        eq("vault: format empty", "", VaultPolicy.formatOf(""));
        eq("vault: alias v1 is the legacy alias", "z0-wallet-unlock-v1", VaultPolicy.aliasFor("v1"));
        eq("vault: alias v2 is the auth-bound alias", "z0-wallet-unlock-v2", VaultPolicy.aliasFor("v2"));
        eq("vault: alias unknown is empty", "", VaultPolicy.aliasFor("v3"));
        check("vault: v2 is auth-bound, v1 is not", VaultPolicy.isAuthBound("v2") && !VaultPolicy.isAuthBound("v1") && !VaultPolicy.isAuthBound("") && !VaultPolicy.isAuthBound(null));
        check("vault: complete v1/v2 lines recognised", VaultPolicy.looksComplete("v1:AAAA:BBBB") && VaultPolicy.looksComplete("v2:AAAA:BBBB") && VaultPolicy.looksComplete("v2:AAAA:BBBB\n"));
        check("vault: incomplete/damaged lines rejected", !VaultPolicy.looksComplete("v2:AAAA") && !VaultPolicy.looksComplete("v2::BBBB") && !VaultPolicy.looksComplete("v2:AAAA:") && !VaultPolicy.looksComplete("v2:AAAA:BBBB:CCCC") && !VaultPolicy.looksComplete("v3:AAAA:BBBB") && !VaultPolicy.looksComplete(null) && !VaultPolicy.looksComplete(""));
        eq("vault: prefixes and aliases are the documented constants", "v1:v2:z0-wallet-unlock-v1z0-wallet-unlock-v2", VaultPolicy.PREFIX_V1 + VaultPolicy.PREFIX_V2 + VaultPolicy.ALIAS_V1 + VaultPolicy.ALIAS_V2);
    }

    /** R3: activation copies the quarantined backup vote journals to <live>.old for the new journals. */
    static void testActivationVoteHistoryCarryOver() throws Exception {
        String voterHist = "VOTER-VOTES-HISTORY\nrecord\n";
        String walletHist = "WALLET-VOTES-HISTORY\nrecord\n";
        byte[] zip = zipOf(
                new String[]{"data/wallet/z0-wallet.json", "WALLET"},
                new String[]{"data/wallet/z0-wallet.votes", walletHist},
                new String[]{"data/wallet/z0-wallet.json.stakesign", "STAKESIGN"},
                new String[]{"data/wallet/z0-wallet.registrations", "REG"},
                new String[]{"data/wallet/z0-wallet.json.staking-log", "SLOG"},
                new String[]{"data/voter/voter.key", "VKEY"},
                new String[]{"data/voter/voter.json", "{\"chain_id\":\"x\",\"issued\":[[\"b\",1]],\"ever_issued\":true,\"counted\":[]}"},
                new String[]{"data/voter/votes", voterHist});
        // 1) Happy path: both vote journals are carried to .old, the new live journal paths stay free.
        File b = pristineFresh("carry-history");
        BackupZip.RestorePlan plan = BackupZip.readRestorePlan(new ByteArrayInputStream(zip));
        BackupZip.applyRestore(b, plan, "carry");
        String rel = "run/previous-device/restore-carry";
        check("TEST 20: before activation no live vote journal or .old exists", !new File(b, "data/voter/votes").exists() && !new File(b, "data/voter/votes.old").exists() && !new File(b, "data/wallet/z0-wallet.votes").exists() && !new File(b, "data/wallet/z0-wallet.votes.old").exists() && BackupZip.restorePending(b));
        BackupZip.activateRestore(b, 1700000100L);
        eq("TEST 20: activation copies the quarantined voter vote journal to data/voter/votes.old verbatim", voterHist, read(new File(b, "data/voter/votes.old")));
        eq("TEST 20: activation copies the quarantined wallet vote journal to data/wallet/z0-wallet.votes.old verbatim", walletHist, read(new File(b, "data/wallet/z0-wallet.votes.old")));
        String rec = read(new File(b, rel + "/recovery.json"));
        check("TEST 20: recovery.json records vote_history_imported true and the carried files", rec.contains("\"vote_history_imported\":true") && rec.contains("data/voter/votes.old") && rec.contains("data/wallet/z0-wallet.votes.old"));
        eq("TEST 20: the quarantined backup vote journal is still preserved under previous-device/backup", voterHist, read(new File(b, rel + "/backup/data/voter/votes")));
        check("TEST 20: only the vote journals are carried over (staking journals stay quarantined)", !new File(b, "data/wallet/z0-wallet.json.stakesign").exists() && !new File(b, "data/wallet/z0-wallet.json.stakesign.old").exists() && !new File(b, "data/wallet/z0-wallet.registrations").exists() && !new File(b, "data/wallet/z0-wallet.registrations.old").exists() && !new File(b, "data/wallet/z0-wallet.json.staking-log.old").exists() && new File(b, rel + "/backup/data/wallet/z0-wallet.json.stakesign").isFile());
        check("TEST 20: activation removed the pending marker (new journals will be created on next start)", !BackupZip.restorePending(b));
        boolean threw = false;
        try {
            BackupZip.activateRestore(b, 1700000101L);
        } catch (IllegalArgumentException e) {
            threw = true;
        }
        check("TEST 20: a second activation after carrying the vote history is refused", threw);

        // 2) An existing .old is never overwritten; the other journal is still carried.
        File b2 = pristineFresh("carry-existing-old");
        BackupZip.applyRestore(b2, BackupZip.readRestorePlan(new ByteArrayInputStream(zip)), "existing-old");
        write(new File(b2, "data/voter/votes.old"), "OLDER-HISTORY");
        BackupZip.activateRestore(b2, 1700000102L);
        eq("TEST 20: an existing data/voter/votes.old is never overwritten", "OLDER-HISTORY", read(new File(b2, "data/voter/votes.old")));
        eq("TEST 20: the wallet vote journal is still carried when only the voter .old existed", walletHist, read(new File(b2, "data/wallet/z0-wallet.votes.old")));
        String rec2 = read(new File(b2, "run/previous-device/restore-existing-old/recovery.json"));
        // R3 follow-up: recovery.json lists the .old files actually present at the destination —
        // the wallet journal carried now AND the voter .old that was already there.
        check("TEST 20: recovery.json lists the carried wallet file and the voter .old already present (imported true)", rec2.contains("\"vote_history_imported\":true") && rec2.contains("data/voter/votes.old") && rec2.contains("data/wallet/z0-wallet.votes.old"));

        // 3) An existing live journal is never overwritten and nothing is copied for it.
        File b3 = pristineFresh("carry-existing-live");
        BackupZip.applyRestore(b3, BackupZip.readRestorePlan(new ByteArrayInputStream(zip)), "existing-live");
        write(new File(b3, "data/voter/votes"), "LIVE-JOURNAL");
        write(new File(b3, "data/wallet/z0-wallet.votes"), "LIVE-WALLET-VOTES");
        BackupZip.activateRestore(b3, 1700000103L);
        check("TEST 20: an existing live vote journal is never overwritten and no .old is created for it", "LIVE-JOURNAL".equals(read(new File(b3, "data/voter/votes"))) && "LIVE-WALLET-VOTES".equals(read(new File(b3, "data/wallet/z0-wallet.votes"))) && !new File(b3, "data/voter/votes.old").exists() && !new File(b3, "data/wallet/z0-wallet.votes.old").exists());
        check("TEST 20: recovery.json records vote_history_imported false when nothing was carried", read(new File(b3, "run/previous-device/restore-existing-live/recovery.json")).contains("\"vote_history_imported\":false"));

        // 4) Empty backup journal: skipped; activation still completes.
        File b4 = pristineFresh("carry-empty");
        BackupZip.applyRestore(b4, BackupZip.readRestorePlan(new ByteArrayInputStream(zipOf(
                new String[]{"data/voter/voter.key", "VKEY"},
                new String[]{"data/voter/voter.json", "{\"chain_id\":\"x\",\"issued\":[[\"b\",1]],\"ever_issued\":true,\"counted\":[]}"},
                new String[]{"data/voter/votes", ""}))), "empty-journal");
        BackupZip.activateRestore(b4, 1700000104L);
        check("TEST 20: an empty backup vote journal is skipped (no empty .old) and activation still completes", !new File(b4, "data/voter/votes.old").exists() && !BackupZip.restorePending(b4) && read(new File(b4, "run/previous-device/restore-empty-journal/recovery.json")).contains("\"vote_history_imported\":false"));

        // 5) Oversized backup journal (> 8 MiB): skipped; activation completes.
        File b5 = pristineFresh("carry-oversize");
        BackupZip.applyRestore(b5, BackupZip.readRestorePlan(new ByteArrayInputStream(zipOf(
                new String[]{"data/voter/voter.key", "VKEY"},
                new String[]{"data/voter/voter.json", "{\"chain_id\":\"x\",\"issued\":[[\"b\",1]],\"ever_issued\":true,\"counted\":[]}"},
                new String[]{"data/voter/votes", "X"}))), "oversize");
        // Write an oversized quarantined journal directly (larger than the carry cap) to exercise the size guard.
        File big = new File(b5, "run/previous-device/restore-oversize/backup/data/voter/votes");
        byte[] bigBytes = new byte[(int) BackupZip.MAX_CARRIED_VOTE_JOURNAL + 1];
        java.util.Arrays.fill(bigBytes, (byte) 'A');
        try (FileOutputStream os = new FileOutputStream(big)) {
            os.write(bigBytes);
        }
        BackupZip.activateRestore(b5, 1700000105L);
        check("TEST 20: an oversized (> 8 MiB) backup vote journal is skipped (no .old) and activation completes", !new File(b5, "data/voter/votes.old").exists() && !BackupZip.restorePending(b5));
    }

    /**
     * R3 follow-up: data/voter/votes.old is a first-class journal — collected, allowlisted,
     * quarantined (never live) on restore, and activation carries a backup's own .old vote
     * journal when the live backup name is absent. recovery.json reports the .old files that
     * are ACTUALLY present at the destination (retry-safe) and the note mentions importing only
     * when they exist.
     */
    static void testVoteOldCollectAndCarry() throws Exception {
        String voterHist = "VOTER-VOTES-HISTORY\nrecord\n";
        String walletHist = "WALLET-VOTES-HISTORY\nrecord\n";
        check("R3 fix: allowedEntry accepts data/voter/votes.old", BackupZip.allowedEntry("data/voter/votes.old"));
        check("R3 fix: allowedEntry still refuses traversal / overlong / sibling names for votes.old", !BackupZip.allowedEntry("../data/voter/votes.old") && !BackupZip.allowedEntry("data/voter/../votes.old") && !BackupZip.allowedEntry("data/voter/votes.old.bak") && !BackupZip.allowedEntry("data/voter/votes.old/") && !BackupZip.allowedEntry("x" + new String(new char[130]).replace('\0', 'a')));
        check("R3 fix: isJournal treats data/voter/votes.old as a journal (and isLocalSigningFile covers it)", BackupPolicy.isJournal("data/voter/votes") && BackupPolicy.isJournal("data/voter/votes.old") && !BackupPolicy.isJournal("data/voter/votes.old2") && BackupPolicy.isLocalSigningFile("data/voter/votes.old") && BackupPolicy.isLocalSigningFile("data/wallet/z0-wallet.votes.old"));

        // collect()/create() include data/voter/votes.old when it is a regular file.
        File base = tmp("votes-old-collect");
        write(new File(base, "data/voter/voter.key"), "VK");
        write(new File(base, "data/voter/voter.json"), "{}");
        write(new File(base, "data/voter/votes.old"), voterHist);
        write(new File(base, "data/wallet/z0-wallet.json"), "WALLET");
        write(new File(base, "data/wallet/z0-wallet.votes.old"), walletHist);
        List<String> col = BackupZip.collect(base);
        check("R3 fix: collect includes data/voter/votes.old and data/wallet/z0-wallet.votes.old when present", col.contains("data/voter/votes.old") && col.contains("data/wallet/z0-wallet.votes.old"));
        ByteArrayOutputStream bos = new ByteArrayOutputStream();
        int n = BackupZip.create(base, bos);
        List<String> names = zipNames(bos.toByteArray());
        check("R3 fix: create writes votes.old as an allowed entry (5 files)", n == 5 && names.contains("data/voter/votes.old") && names.contains("data/wallet/z0-wallet.votes.old") && names.contains("data/voter/voter.key") && names.contains("data/wallet/z0-wallet.json"));

        // A backup containing only data/wallet/z0-wallet.votes.old -> quarantined, carried to the live .old.
        File b1 = pristineFresh("carry-wallet-old-only");
        byte[] zipWalletOld = zipOf(
                new String[]{"data/wallet/z0-wallet.json", "WALLET"},
                new String[]{"data/wallet/z0-wallet.votes.old", walletHist});
        BackupZip.RestorePlan p1 = BackupZip.readRestorePlan(new ByteArrayInputStream(zipWalletOld));
        check("R3 fix: a plan with data/wallet/z0-wallet.votes.old needs activation and keeps the entry", p1.needsActivation && p1.has("data/wallet/z0-wallet.votes.old"));
        BackupZip.RestoreResult rr1 = BackupZip.applyRestore(b1, p1, "wallet-old");
        String rel1 = rr1.previousDeviceDir;
        check("R3 fix: data/wallet/z0-wallet.votes.old is quarantined under previous-device/backup, not live", !new File(b1, "data/wallet/z0-wallet.votes.old").exists() && walletHist.equals(read(new File(b1, rel1 + "/backup/data/wallet/z0-wallet.votes.old"))) && rr1.preservedJournals.contains("data/wallet/z0-wallet.votes.old"));
        BackupZip.activateRestore(b1, 1700000200L);
        eq("R3 fix: activation carries backup/data/wallet/z0-wallet.votes.old to data/wallet/z0-wallet.votes.old", walletHist, read(new File(b1, "data/wallet/z0-wallet.votes.old")));
        String rec1 = read(new File(b1, rel1 + "/recovery.json"));
        check("R3 fix: recovery.json lists the carried wallet .old with imported=true and the import note", rec1.contains("\"vote_history_imported\":true") && rec1.contains("data/wallet/z0-wallet.votes.old") && rec1.contains("import the vote history from the carried .old journal"));

        // A backup containing data/voter/votes.old (no live votes entry) -> quarantined, carried to data/voter/votes.old.
        byte[] zipVoterOld = zipOf(
                new String[]{"data/wallet/z0-wallet.json", "WALLET"},
                new String[]{"data/voter/voter.key", "VKEY"},
                new String[]{"data/voter/voter.json", "{\"chain_id\":\"x\",\"issued\":[[\"b\",1]],\"ever_issued\":true,\"counted\":[]}"},
                new String[]{"data/voter/votes.old", voterHist});
        File b2 = pristineFresh("carry-voter-old-only");
        BackupZip.RestorePlan p2 = BackupZip.readRestorePlan(new ByteArrayInputStream(zipVoterOld));
        check("R3 fix: a restore plan with data/voter/votes.old needs activation and keeps the entry", p2.needsActivation && p2.has("data/voter/votes.old"));
        BackupZip.RestoreResult rr2 = BackupZip.applyRestore(b2, p2, "voter-old");
        String rel2 = rr2.previousDeviceDir;
        check("R3 fix: data/voter/votes.old is quarantined (kept aside, never written live)", !new File(b2, "data/voter/votes.old").exists() && !new File(b2, "data/voter/votes").exists() && voterHist.equals(read(new File(b2, rel2 + "/backup/data/voter/votes.old"))) && rr2.preservedJournals.contains("data/voter/votes.old"));
        BackupZip.activateRestore(b2, 1700000201L);
        eq("R3 fix: activation carries backup/data/voter/votes.old to data/voter/votes.old", voterHist, read(new File(b2, "data/voter/votes.old")));
        String rec2 = read(new File(b2, rel2 + "/recovery.json"));
        check("R3 fix: recovery.json lists the carried voter .old with imported=true and the import note", rec2.contains("\"vote_history_imported\":true") && rec2.contains("data/voter/votes.old") && rec2.contains("import the vote history from the carried .old journal"));

        // Retry scenario: the destination .old is already present (earlier partial attempt).
        File b3 = pristineFresh("carry-retry");
        BackupZip.applyRestore(b3, BackupZip.readRestorePlan(new ByteArrayInputStream(zipVoterOld)), "retry");
        write(new File(b3, "data/voter/votes.old"), "EARLIER-PARTIAL");
        BackupZip.activateRestore(b3, 1700000202L);
        eq("R3 fix: retry never overwrites an existing .old", "EARLIER-PARTIAL", read(new File(b3, "data/voter/votes.old")));
        String rec3 = read(new File(b3, "run/previous-device/restore-retry/recovery.json"));
        check("R3 fix: retried activation with .old present still records imported=true, lists it and keeps the import note", rec3.contains("\"vote_history_imported\":true") && rec3.contains("data/voter/votes.old") && rec3.contains("import the vote history from the carried .old journal"));

        // Nothing carried and no .old at the destination -> imported=false and the note does not mention importing.
        File b4 = pristineFresh("carry-none");
        BackupZip.applyRestore(b4, BackupZip.readRestorePlan(new ByteArrayInputStream(zipVoterOld)), "none");
        write(new File(b4, "data/voter/votes"), "LIVE-JOURNAL");
        BackupZip.activateRestore(b4, 1700000203L);
        String rec4 = read(new File(b4, "run/previous-device/restore-none/recovery.json"));
        check("R3 fix: nothing carried and no .old present -> imported=false, empty files list and the note does not mention importing", rec4.contains("\"vote_history_imported\":false") && rec4.contains("\"vote_history_files\":[]") && rec4.contains("fresh journals are created on the next start;") && !rec4.contains("import the vote history"));

        // Prefer the live backup name when both backup/<live> and backup/<live>.old exist.
        File b5 = pristineFresh("carry-prefer-live");
        byte[] zipBoth = zipOf(
                new String[]{"data/wallet/z0-wallet.json", "WALLET"},
                new String[]{"data/voter/voter.key", "VKEY"},
                new String[]{"data/voter/voter.json", "{\"chain_id\":\"x\",\"issued\":[[\"b\",1]],\"ever_issued\":true,\"counted\":[]}"},
                new String[]{"data/voter/votes", "LIVE-NAME-HISTORY"},
                new String[]{"data/voter/votes.old", "OLD-NAME-HISTORY"});
        BackupZip.applyRestore(b5, BackupZip.readRestorePlan(new ByteArrayInputStream(zipBoth)), "both");
        BackupZip.activateRestore(b5, 1700000204L);
        eq("R3 fix: backup/data/voter/votes is preferred over backup/data/voter/votes.old", "LIVE-NAME-HISTORY", read(new File(b5, "data/voter/votes.old")));
    }

    /** R4 follow-up: LogScrub masks "z0v1:..." pairing codes in existing z0d logs (finding 18). */
    static void testLogScrub() {
        String v4 = "2026-12-31 z0d: voter pairing code z0v1:192.168.1.5:39771 (fingerprint abcd)\n";
        eq("logscrub: IPv4 pairing code masked, rest of line kept", "2026-12-31 z0d: voter pairing code z0v1:[redacted] (fingerprint abcd)\n", LogScrub.maskPairingCodes(v4));
        eq("logscrub: bracketed IPv6 pairing code masked", "code z0v1:[redacted]\n", LogScrub.maskPairingCodes("code z0v1:[2001:db8::1]:39771\n"));
        eq("logscrub: code at end of a line keeps the newline", "line1\ncode z0v1:[redacted]\nline3\n", LogScrub.maskPairingCodes("line1\ncode z0v1:abc123\nline3\n"));
        eq("logscrub: code at end of text masked", "code z0v1:[redacted]", LogScrub.maskPairingCodes("code z0v1:abc123"));
        eq("logscrub: bare prefix at end of text becomes redacted", "z0v1:[redacted]", LogScrub.maskPairingCodes("z0v1:"));
        eq("logscrub: code followed by a double quote keeps the quote", "{\"code\":\"z0v1:[redacted]\"}", LogScrub.maskPairingCodes("{\"code\":\"z0v1:abc\"}"));
        eq("logscrub: code followed by a single quote keeps the quote", "'z0v1:[redacted]'", LogScrub.maskPairingCodes("'z0v1:abc'"));
        eq("logscrub: code followed by a space keeps the space", "z0v1:[redacted] next", LogScrub.maskPairingCodes("z0v1:abc next"));
        eq("logscrub: code stops at < and >", "<z0v1:[redacted]><z0v1:[redacted]>", LogScrub.maskPairingCodes("<z0v1:abc><z0v1:def>"));
        eq("logscrub: two codes on one line both masked", "a z0v1:[redacted] b z0v1:[redacted] c", LogScrub.maskPairingCodes("a z0v1:one b z0v1:two c"));
        eq("logscrub: CRLF line terminators unchanged", "x z0v1:[redacted]\r\ny\r\n", LogScrub.maskPairingCodes("x z0v1:abc\r\ny\r\n"));
        String masked = LogScrub.maskPairingCodes(v4);
        eq("logscrub: masking is idempotent", masked, LogScrub.maskPairingCodes(masked));
        eq("logscrub: an already-redacted code is unchanged", "z0v1:[redacted] done", LogScrub.maskPairingCodes("z0v1:[redacted] done"));
        eq("logscrub: text without codes is unchanged", "z0d started; z0v1 format note; v1:abc; z0v1\n", LogScrub.maskPairingCodes("z0d started; z0v1 format note; v1:abc; z0v1\n"));
        eq("logscrub: null stays null", null, LogScrub.maskPairingCodes(null));
        eq("logscrub: count 0 without codes", 0, LogScrub.countPairingCodes("no codes here, z0v1 without a colon"));
        eq("logscrub: count counts every token", 3, LogScrub.countPairingCodes("z0v1:a z0v1:b\nz0v1:c"));
        check("logscrub: count of null/empty is 0", LogScrub.countPairingCodes(null) == 0 && LogScrub.countPairingCodes("") == 0);
        check("logscrub: other z0v1 mentions (no colon) are untouched", "the z0v1 pairing format is z0v1".equals(LogScrub.maskPairingCodes("the z0v1 pairing format is z0v1")));
        eq("logscrub: a masked log keeps the same token count", 1, LogScrub.countPairingCodes(masked));
        eq("logscrub: redacted constant", "z0v1:[redacted]", LogScrub.REDACTED);
    }

    public static void main(String[] args) throws Exception {
        testAppUpdate();
        testBackupCrypto();
        testBackupZip();
        testPristineVoterRestore();
        testVoterAddrPolicy();
        testExportGate();
        testInstallJsonForStart();
        testPairingQuarantine();
        testVoterIdentitySigningState();
        testDecompressedCap();
        testRestoreQuarantineAndActivation();
        testRestorePlanSettingsOnly();
        testRelockPolicy();
        testVaultPolicy();
        testActivationVoteHistoryCarryOver();
        testVoteOldCollectAndCarry();
        testLogScrub();
        System.out.println();
        System.out.println("Java helper tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
