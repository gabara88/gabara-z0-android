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
 * Host tests for the pure-Java helpers (AppUpdate, BackupCrypto, BackupZip). These classes have
 * no Android imports, so they run on a normal JDK — no emulator or tablet involved.
 * Run with tests/host/run_java_tests.sh.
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
        threw = false;
        try {
            BackupCrypto.seal(plain, "short");
        } catch (IllegalArgumentException e) {
            threw = true;
        }
        check("seal: passphrase shorter than 8 characters is refused", threw);
    }

    static void testBackupZip() throws Exception {
        File base = tmp("base");
        write(new File(base, "data/wallet/z0-wallet.json"), "WALLET-CIPHERTEXT");
        write(new File(base, "data/wallet/z0-wallet.json.stakesign"), "STAKESIGN");
        write(new File(base, "data/wallet/z0-wallet.json.stakesign.owner"), "1234");
        write(new File(base, "data/wallet/z0-wallet.json.staking"), "STAKING-STATE");
        write(new File(base, "data/wallet/z0-wallet.voter"), "PAIRING");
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
        write(new File(base, "logs/z0d.log"), "log");
        check("isFreshInstall: false when wallet/voter data exists", !BackupZip.isFreshInstall(base));
        check("allowedEntry: wallet files allowed, owner/lock excluded", BackupZip.allowedEntry("data/wallet/z0-wallet.json") && BackupZip.allowedEntry("data/wallet/z0-wallet.voter") && !BackupZip.allowedEntry("data/wallet/z0-wallet.votes.lock") && !BackupZip.allowedEntry("data/wallet/z0-wallet.json.stakesign.owner"));
        check("allowedEntry: traversal / unknown / sealed passphrase excluded", !BackupZip.allowedEntry("../data/wallet/z0-wallet.json") && !BackupZip.allowedEntry("data/wallet/../../x") && !BackupZip.allowedEntry("run/wallet.sealed") && !BackupZip.allowedEntry("run/unknown-setting.txt") && !BackupZip.allowedEntry("data/blocks.z0") && !BackupZip.allowedEntry("logs/z0d.log") && !BackupZip.allowedEntry("/data/voter/voter.key") && !BackupZip.allowedEntry("data\\voter\\voter.key"));

        ByteArrayOutputStream bos = new ByteArrayOutputStream();
        int n = BackupZip.create(base, bos);
        byte[] zip = bos.toByteArray();
        List<String> names = new ArrayList<>();
        try (ZipInputStream zis = new ZipInputStream(new ByteArrayInputStream(zip))) {
            ZipEntry e;
            while ((e = zis.getNextEntry()) != null) names.add(e.getName());
        }
        eq("create: 15 allowed files written", 15, n);
        check("create: contains wallet, staking key, voter key/journal, token and settings", names.contains("data/wallet/z0-wallet.json") && names.contains("data/wallet/z0-wallet.json.stakesign") && names.contains("data/wallet/z0-wallet.json.staking") && names.contains("data/wallet/z0-wallet.voter") && names.contains("data/voter/voter.key") && names.contains("data/voter/votes") && names.contains("run/dashboard-token") && names.contains("run/wallet.mode") && names.contains("run/miner.json") && names.contains("data/rpc-token") && names.contains("data/p2p-identity") && names.contains("data/z0d.json") && names.contains("run/install.json") && names.contains("run/saver.auto.json"));
        check("create: excludes chain DB, logs, owner/lock files, sealed passphrase and unknowns", !names.contains("data/blocks.z0") && !names.contains("logs/z0d.log") && !names.contains("run/wallet.sealed") && !names.contains("run/unknown-setting.txt") && !names.contains("data/wallet/z0-wallet.json.stakesign.owner") && !names.contains("data/wallet/z0-wallet.votes.lock") && !names.contains("data/voter/votes.lock.owner") && !names.contains("data/peers.txt"));
        eq("create: deterministic count", 15, names.size());

        // Encrypt → decrypt → restore into a fresh base.
        byte[] sealed = BackupCrypto.seal(zip, "migration-pass-123");
        byte[] back = BackupCrypto.open(sealed, "migration-pass-123");
        File fresh = tmp("fresh");
        check("isFreshInstall: true on an empty installation", BackupZip.isFreshInstall(fresh));
        int restored = BackupZip.restore(fresh, new ByteArrayInputStream(back));
        eq("restore: all files restored", 15, restored);
        eq("restore: wallet file content matches", "WALLET-CIPHERTEXT", read(new File(fresh, "data/wallet/z0-wallet.json")));
        eq("restore: staking keystore restored", "STAKESIGN", read(new File(fresh, "data/wallet/z0-wallet.json.stakesign")));
        eq("restore: voter key restored", "VOTER-SECRET", read(new File(fresh, "data/voter/voter.key")));
        eq("restore: vote journal restored", "JOURNAL", read(new File(fresh, "data/voter/votes")));
        eq("restore: dashboard token restored (kept across migration)", "TOKEN", read(new File(fresh, "run/dashboard-token")));
        eq("restore: wallet mode restored", "full", read(new File(fresh, "run/wallet.mode")));
        eq("restore: install state restored (migrated install stays non-fresh)", "{\"fresh\":false}", read(new File(fresh, "run/install.json")));
        eq("restore: Storage Saver decision state restored", "{\"auto\":false,\"user\":\"off\"}", read(new File(fresh, "run/saver.auto.json")));
        check("restore: fresh install is no longer fresh after restore", !BackupZip.isFreshInstall(fresh));
        check("restore: chain DB and logs are not created by a restore", !new File(fresh, "data/blocks.z0").exists() && !new File(fresh, "logs/z0d.log").exists());
        check("restore: no temp files left behind", new File(fresh, "data/wallet/z0-wallet.json.restoretmp") == null || !new File(fresh, "data/wallet/z0-wallet.json.restoretmp").exists());

        // A hostile archive: traversal + unknown names are ignored while allowed entries restore.
        ByteArrayOutputStream hostile = new ByteArrayOutputStream();
        try (ZipOutputStream zos = new ZipOutputStream(hostile)) {
            zos.putNextEntry(new ZipEntry("../evil.txt"));
            zos.write(bytes("evil"));
            zos.closeEntry();
            zos.putNextEntry(new ZipEntry("data/blocks.z0"));
            zos.write(bytes("nope"));
            zos.closeEntry();
            zos.putNextEntry(new ZipEntry("run/dashboard-token"));
            zos.write(bytes("SAFE-TOKEN"));
            zos.closeEntry();
        }
        File target = tmp("hostile");
        int hn = BackupZip.restore(target, new ByteArrayInputStream(hostile.toByteArray()));
        eq("restore: hostile archive restores only the allowed entry", 1, hn);
        check("restore: traversal entry was not written", !new File(target.getParentFile(), "evil.txt").exists() && !new File(target, "data/blocks.z0").exists());
        eq("restore: allowed entry written", "SAFE-TOKEN", read(new File(target, "run/dashboard-token")));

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

    /**
     * On a fresh install z0d is started with --voter and creates a new voter identity by itself
     * (z0-voter init: voter.key, an empty voter.json and a header-only journal) before the
     * dashboard can offer the restore. That pristine auto-created identity must keep the
     * installation restorable; a used identity (keys issued/counted, vote records) must not.
     */
    static void testPristineVoterRestore() throws Exception {
        String header = "{\"format\":\"z0.vote.journal\",\"version\":1,\"chain\":\"7a302d6d61696e00000000000000000000000000000000000000000000000000\",\"installation\":\"00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff\"}\n";
        String emptyState = "{\n  \"chain_id\": \"7a302d6d61696e00000000000000000000000000000000000000000000000000\",\n  \"issued\": [],\n  \"counted\": []\n}";
        // Auto-created, never-used voter identity on a fresh install.
        File fresh = tmp("fresh-auto-voter");
        write(new File(fresh, "data/voter/voter.key"), "AUTO-VOTER-KEY");
        write(new File(fresh, "data/voter/voter.json"), emptyState);
        write(new File(fresh, "data/voter/votes"), header);
        check("isFreshInstall: true with an auto-created, never-used voter identity", BackupZip.isFreshInstall(fresh));
        check("pristineVoter: empty issued/counted and a header-only journal", BackupZip.pristineVoter(new File(fresh, "data/voter/voter.json"), new File(fresh, "data/voter/votes")));

        // A real backup restores over it (this was refused before the fix).
        File real = tmp("real-install");
        write(new File(real, "data/wallet/z0-wallet.json"), "WALLET");
        write(new File(real, "data/wallet/z0-wallet.json.stakesign"), "STAKESIGN");
        write(new File(real, "data/voter/voter.key"), "REAL-VOTER-KEY");
        write(new File(real, "data/voter/voter.json"), "{\"chain_id\":\"x\",\"issued\":[[\"b\",1]],\"counted\":[]}");
        write(new File(real, "data/voter/votes"), header + "{\"record\":1}\n");
        write(new File(real, "run/dashboard-token"), "TOK");
        write(new File(real, "run/install.json"), "{\"fresh\":false}");
        write(new File(real, "run/saver.auto.json"), "{\"v\":1,\"auto\":false,\"user\":\"on\"}");
        check("isFreshInstall: false once the voter has issued keys and voted", !BackupZip.isFreshInstall(real));
        ByteArrayOutputStream bos = new ByteArrayOutputStream();
        int n = BackupZip.create(real, bos);
        byte[] sealed = BackupCrypto.seal(bos.toByteArray(), "restore-pass-123");
        List<String> names = BackupZip.restoreWithNames(fresh, new ByteArrayInputStream(BackupCrypto.open(sealed, "restore-pass-123")));
        eq("restoreWithNames: reports every restored entry", n, names.size());
        check("restoreWithNames: carries token, install and Storage Saver state", names.contains("run/dashboard-token") && names.contains("run/install.json") && names.contains("run/saver.auto.json"));
        eq("restore over the auto-created voter: original voter key restored", "REAL-VOTER-KEY", read(new File(fresh, "data/voter/voter.key")));
        eq("restore over the auto-created voter: wallet restored", "WALLET", read(new File(fresh, "data/wallet/z0-wallet.json")));
        eq("restore over the auto-created voter: user Storage Saver decision kept", "{\"v\":1,\"auto\":false,\"user\":\"on\"}", read(new File(fresh, "run/saver.auto.json")));
        check("restore over the auto-created voter: installation is no longer fresh", !BackupZip.isFreshInstall(fresh));

        // Used identities are never fresh.
        File issued = tmp("voter-issued");
        write(new File(issued, "data/voter/voter.key"), "K");
        write(new File(issued, "data/voter/voter.json"), "{\"chain_id\":\"x\",\"issued\":[[\"b\",1]],\"counted\":[]}");
        write(new File(issued, "data/voter/votes"), header);
        check("isFreshInstall: false when a session key was issued (paired voter)", !BackupZip.isFreshInstall(issued));
        File counted = tmp("voter-counted");
        write(new File(counted, "data/voter/voter.key"), "K");
        write(new File(counted, "data/voter/voter.json"), "{\"chain_id\":\"x\",\"issued\":[],\"counted\":[[\"p\",1,2]]}");
        check("isFreshInstall: false when keys were counted", !BackupZip.isFreshInstall(counted));
        File voted = tmp("voter-voted");
        write(new File(voted, "data/voter/voter.key"), "K");
        write(new File(voted, "data/voter/voter.json"), emptyState);
        write(new File(voted, "data/voter/votes"), header + "{\"record\":1}\n");
        check("isFreshInstall: false when the journal has a vote record", !BackupZip.isFreshInstall(voted));
        File keyOnly = tmp("voter-key-only");
        write(new File(keyOnly, "data/voter/voter.key"), "K");
        check("isFreshInstall: true when z0-voter init has only made the key so far", BackupZip.isFreshInstall(keyOnly));
        File keyJournal = tmp("voter-key-journal");
        write(new File(keyJournal, "data/voter/voter.key"), "K");
        write(new File(keyJournal, "data/voter/votes"), header);
        check("isFreshInstall: false when voter state is missing but a journal exists", !BackupZip.isFreshInstall(keyJournal));
        File walletOnly = tmp("wallet-only");
        write(new File(walletOnly, "data/wallet/z0-wallet.json"), "W");
        write(new File(walletOnly, "data/voter/voter.key"), "K");
        write(new File(walletOnly, "data/voter/voter.json"), emptyState);
        check("isFreshInstall: false with a wallet file even if the voter looks pristine", !BackupZip.isFreshInstall(walletOnly));

        rm(fresh);
        rm(real);
        rm(issued);
        rm(counted);
        rm(voted);
        rm(keyOnly);
        rm(keyJournal);
        rm(walletOnly);
    }

    public static void main(String[] args) throws Exception {
        testAppUpdate();
        testBackupCrypto();
        testBackupZip();
        testPristineVoterRestore();
        System.out.println();
        System.out.println("Java helper tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
