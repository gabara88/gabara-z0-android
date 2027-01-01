package com.gabara.z0node;

import android.content.Context;
import android.net.Uri;

import org.json.JSONObject;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;

/**
 * Android glue for the encrypted "full app backup" (export to / restore from a file chosen with
 * the system file picker). The archive builder and the encryption are pure Java
 * (BackupZip / BackupCrypto), the gate policy is BackupPolicy.
 *
 * Export: the passphrase must be at least 12 characters, the device must have a secure lock
 * (confirmed through the system Keyguard prompt by DashboardActivity), and when a full-mode
 * signing wallet exists the local dashboard status must confirm the wallet is unlocked with a
 * fresh passphrase confirmation (a voting-only or external wallet file needs the Keyguard
 * confirmation only); the gate is re-checked here after the file picker.
 *
 * Restore is offered only on a fresh installation (see BackupZip.isFreshInstall — no wallet,
 * no used voter identity, no pending restore, install.json fresh:true). The archive is
 * decrypted and validated BEFORE the running services are touched; the service is then
 * quiesced (z0d / z0-voter / z0-dashboard / miner / updater stopped under the watchdog lock),
 * freshness is re-checked immediately before any write, and BackupZip.applyRestore preserves
 * the previous device's signing journals/keystore (run/previous-device) and locks signing until
 * the owner confirms through the device credential (BackupZip.activateRestore).
 */
final class BackupManager {
    private BackupManager() {
    }

    private static final long MAX_BACKUP_FILE_BYTES = 96L * 1024L * 1024L;
    static final String RESTORE_UNAVAILABLE = "Restore is only available on a fresh installation (no existing wallet, used voter identity or pending restore was found on this device).";
    private static final String CHANGED = "The installation changed while the backup was being opened — nothing was restored.";

    static File base(Context c) {
        return new File(c.getFilesDir(), "z0");
    }

    static boolean isFresh(Context c) {
        return BackupZip.isFreshInstall(base(c));
    }

    /** Wallet state for the export gate (direct wallet detection + loopback dashboard status). */
    static final class ExportState {
        boolean walletExists;
        /** Unknown until the dashboard reports its mode (fail closed: treated as signing). */
        String mode = "";
        boolean unlocked;
        long freshSecsLeft;
        boolean known;
    }

    static ExportState exportState(Context ctx) {
        ExportState st = new ExportState();
        File b = base(ctx);
        // Fail closed: the concrete wallet path is checked first, and a data/wallet directory
        // that cannot be listed counts as wallet-present.
        if (new File(b, "data/wallet/z0-wallet.json").exists()) st.walletExists = true;
        File wdir = new File(b, "data/wallet");
        File[] wf = wdir.listFiles();
        if (wf == null && wdir.isDirectory()) st.walletExists = true;
        if (wf != null) {
            for (File f : wf) {
                if (f.getName().startsWith("z0-wallet.")) {
                    st.walletExists = true;
                    break;
                }
            }
        }
        HttpURLConnection c = null;
        try {
            File tokf = new File(b, "run/dashboard-token");
            if (!tokf.isFile()) return st;
            String tok = new String(Files.readAllBytes(tokf.toPath()), StandardCharsets.UTF_8).trim();
            if (tok.isEmpty()) return st;
            c = (HttpURLConnection) new URL("http://127.0.0.1:8080/api/status").openConnection();
            c.setConnectTimeout(1500);
            c.setReadTimeout(2000);
            c.setRequestProperty("Cookie", "z0dash=" + tok);
            c.setRequestProperty("Accept", "application/json");
            c.setRequestProperty("User-Agent", "gabara-z0-node");
            if (c.getResponseCode() / 100 != 2) return st;
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            try (InputStream in = c.getInputStream()) {
                byte[] buf = new byte[8192];
                int r;
                while ((r = in.read(buf)) > 0) {
                    bo.write(buf, 0, r);
                    if (bo.size() > 4 * 1024 * 1024) return st;
                }
            }
            JSONObject o = new JSONObject(new String(bo.toByteArray(), StandardCharsets.UTF_8));
            JSONObject w = o.optJSONObject("wallet");
            if (w == null) return st;
            st.mode = w.optString("mode", "voting-only");
            st.walletExists = st.walletExists || w.optBoolean("wallet_exists", false);
            st.unlocked = w.optBoolean("unlocked", false);
            st.freshSecsLeft = w.optLong("fresh_secs_left", 0);
            st.known = true;
        } catch (Throwable t) {
            st.known = false;
        } finally {
            if (c != null) c.disconnect();
        }
        return st;
    }

    static String exportTo(Context ctx, Uri uri, String passphrase) throws Exception {
        String problem = BackupCrypto.passphraseProblem(passphrase);
        if (problem != null) throw new IllegalArgumentException(problem);
        // R3 follow-up: fail closed while a restored installation is waiting for activation —
        // the restored vote journals are quarantined and must not be exported before signing is
        // activated (Settings → Backup & recovery) or the app data is reset.
        if (BackupZip.restorePending(base(ctx))) {
            throw new IllegalArgumentException("Signing is not activated yet — activate the restored signing (Settings → Backup & recovery) or reset before exporting a backup.");
        }
        // Re-check the gate after the file picker (the fresh window may have expired while the
        // system dialog was open; the Keyguard prompt was already confirmed by the activity).
        ExportState st = exportState(ctx);
        String err = BackupPolicy.exportGateError(WalletVault.deviceSecure(ctx), true, st.walletExists, st.known, st.mode, st.unlocked, st.freshSecsLeft);
        if (err != null) throw new IllegalArgumentException(err);
        ByteArrayOutputStream zip = new ByteArrayOutputStream();
        BackupZip.Created created = BackupZip.createWithManifest(base(ctx), zip);
        byte[] sealed = BackupCrypto.seal(zip.toByteArray(), passphrase);
        OutputStream raw = ctx.getContentResolver().openOutputStream(uri, "wt");
        if (raw == null) throw new IOException("The selected location cannot be written.");
        try (OutputStream os = raw) {
            os.write(sealed);
            os.flush();
        }
        // v3.2.0: the encrypted backup is written — record what it carried (run/backup.last.json,
        // 0600, atomic temp + rename, no secrets). The guided vote-journal recovery uses this
        // record's per-file SHA-256 manifest as its "verified current backup" gate, so it is
        // written only after the backup file itself was written successfully.
        try {
            writeBackupLast(base(ctx), created, System.currentTimeMillis() / 1000L);
        } catch (IOException e) {
            throw new IOException("The backup file was saved, but the backup record could not be written (" + e.getMessage() + ") — export the app backup again.", e);
        }
        int n = created.files;
        return "Backup saved: " + n + " files, " + Math.max(1, sealed.length / 1024) + " KB encrypted. Keep the passphrase safe — it cannot be recovered.";
    }

    /** The record of the last successful full-app export (read by the dashboard status). */
    static final String BACKUP_LAST = "run/backup.last.json";

    /**
     * v3.2.0: write run/backup.last.json (owner-only permissions, atomic temp + rename, fsynced)
     * describing the files the successful export carried. Only allowlisted relative names and
     * SHA-256 content hashes — no secrets, no absolute paths.
     */
    private static void writeBackupLast(File b, BackupZip.Created created, long atSecs) throws IOException {
        File runDir = new File(b, "run");
        if (!runDir.isDirectory() && !runDir.mkdirs()) throw new IOException("cannot create the run directory");
        File dst = new File(runDir, "backup.last.json");
        File tmp = new File(runDir, "backup.last.json.tmp");
        byte[] data = BackupZip.backupLastJson(created, atSecs).getBytes(StandardCharsets.UTF_8);
        try (FileOutputStream fo = new FileOutputStream(tmp)) {
            fo.write(data);
            fo.getFD().sync();
        }
        try {
            tmp.setReadable(false, false);
            tmp.setReadable(true, true);
            tmp.setWritable(false, false);
            tmp.setWritable(true, true);
        } catch (Throwable ignored) {
        }
        if (dst.exists() && !dst.delete()) {
            tmp.delete();
            throw new IOException("cannot replace " + BACKUP_LAST);
        }
        if (!tmp.renameTo(dst)) {
            tmp.delete();
            throw new IOException("cannot write " + BACKUP_LAST);
        }
    }

    static String importFrom(Context ctx, Uri uri, String passphrase) throws Exception {
        File b = base(ctx);
        if (!BackupZip.isFreshInstall(b)) {
            throw new IllegalArgumentException(RESTORE_UNAVAILABLE);
        }
        // Decrypt and validate BEFORE disturbing the running services: a wrong passphrase or a
        // bad archive changes nothing.
        InputStream raw = ctx.getContentResolver().openInputStream(uri);
        if (raw == null) throw new IOException("The selected backup file cannot be read.");
        ByteArrayOutputStream bo = new ByteArrayOutputStream();
        byte[] buf = new byte[1 << 16];
        long total = 0;
        int r;
        try (InputStream in = raw) {
            while ((r = in.read(buf)) > 0) {
                total += r;
                if (total > MAX_BACKUP_FILE_BYTES) throw new IOException("The selected file is too large to be a Gabara app backup.");
                bo.write(buf, 0, r);
            }
        }
        byte[] zip = BackupCrypto.open(bo.toByteArray(), passphrase);
        BackupZip.RestorePlan plan = BackupZip.readRestorePlan(new ByteArrayInputStream(zip));
        // Quiesce: stop z0d/z0-voter/z0-dashboard/miner/updater under the watchdog lock; refuse
        // when a wallet operation is running. On any error the finally block restarts services.
        String q = NodeService.quiesceForRestore();
        if (q != null) throw new IOException(q);
        try {
            if (!BackupZip.isFreshInstall(b)) throw new IOException(CHANGED);
            // WP2 C3 (F024 review): the install origin is proven only from files the backup
            // itself carried. A pre-release (rc11) backup has no run/install.json or
            // run/migration-v3.json; the target device's own live run/ files (written by
            // NodeService.onCreate on this fresh device) must never be read as the backup's.
            boolean carriedInstall = plan.has("run/install.json");
            boolean carriedMarker = plan.has("run/migration-v3.json");
            String stamp = new SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(new Date());
            BackupZip.RestoreResult rr = BackupZip.applyRestore(b, plan, stamp);
            int n = rr.total();
            // Restoring is never a fresh installation. Backups made before the official release
            // did not carry install/Storage Saver state: always mark the restored installation
            // as non-fresh and, when the backup had no Storage Saver decision, write the neutral
            // "restored" state so automatic Storage Saver never arms itself (the owner keeps
            // the OFF default until they switch it on). A backup that carries the decision keeps it.
            boolean v3Origin = false;
            try {
                File runDir = new File(b, "run");
                if (!runDir.isDirectory()) runDir.mkdirs();
                // WP2 C3 (F024): the restored backup's own install/migration records (run/
                // install.json in every v3 backup; run/migration-v3.json in 3.1.0+ backups) say whether
                // it came from a fresh v3 install; capture them BEFORE install.json is rewritten
                // and carry the origin across the restore. Records the backup did not carry are
                // never read from the target's own live directory: a backup without them is an
                // upgrade (a fresh 2.2.0 backup's own install.json, fresh:true with version
                // "2.2.0 (29)", is also classified as an upgrade by freshV3Origin).
                String oldInstall = carriedInstall ? readIfExists(new File(runDir, "install.json")) : null;
                String oldMigration = carriedMarker ? readIfExists(new File(runDir, "migration-v3.json")) : null;
                v3Origin = AssetSync.restoredBackupOrigin(carriedInstall, oldInstall, carriedMarker, oldMigration);
                writeAtomic(new File(runDir, "install.json"), "{\"fresh\":false,\"origin\":\"" + (v3Origin ? "fresh" : "upgrade") + "\"}\n");
                if (!rr.has("run/saver.auto.json")) {
                    writeAtomic(new File(runDir, "saver.auto.json"), "{\"v\":1,\"auto\":false,\"user\":\"auto\",\"restored\":true}\n");
                }
            } catch (Throwable ignored) {
            }
            // A restored z0d.json (2.2.0 keys, or another device's settings) goes through the
            // same upgrade rules as an in-place upgrade; a restored fresh v3 install keeps a
            // keyless z0d.json untouched (F024).
            try {
                applyLegacyConfigRules(b, v3Origin);
            } catch (Throwable ignored) {
            }
            try {
                // A passphrase sealed by the Android Keystore on the old installation cannot be
                // unsealed after a reinstall/migration — drop any stale vault file.
                WalletVault.forget(WalletVault.file(ctx));
            } catch (Throwable ignored) {
            }
            boolean walletRestored = rr.has("data/wallet/z0-wallet.json");
            if (rr.previousDeviceDir.isEmpty()) {
                return "Backup restored: " + n + " files. Settings only — the backup carried no wallet, voter identity or signing journal, so signing is not locked. The dashboard/RPC tokens and P2P identity were not transferred.";
            }
            return "Backup restored: " + n + " files. The previous device's signing journals and staking keystore are preserved under " + rr.previousDeviceDir
                    + "; signing stays locked until you confirm the previous device is retired (Settings → Backup & recovery). The dashboard/RPC tokens and P2P identity were not transferred, and the old device's run/voter.addr and device-lock settings were not restored (the voter endpoint stays loopback)."
                    + (walletRestored ? " After activation, run Recover bonds (Staking → My Bonds) to rebuild the staking keystore, then Start automatic attestations." : "");
        } finally {
            NodeService.resumeAfterRestore(true);
        }
    }

    /** WP2 C3 (F024): text of a small file, or null when absent/unreadable/empty. */
    private static String readIfExists(File f) {
        try {
            if (f != null && f.isFile() && f.length() > 0 && f.length() <= 64 * 1024) {
                return new String(java.nio.file.Files.readAllBytes(f.toPath()), StandardCharsets.UTF_8);
            }
        } catch (Throwable ignored) {
        }
        return null;
    }

    /**
     * Apply AssetSync.configAction to a restored data/z0d.json (other settings untouched).
     * WP2 C3 (F024): v3Origin comes from the restored backup's persisted files; a restored
     * fresh v3 install keeps a keyless z0d.json untouched (KEEP).
     */
    private static void applyLegacyConfigRules(File b, boolean v3Origin) throws Exception {
        File cfg = new File(b, "data/z0d.json");
        if (!cfg.isFile()) return;
        int max = 1024 * 1024;
        if (cfg.length() <= 0 || cfg.length() > max) return;
        String text = new String(java.nio.file.Files.readAllBytes(cfg.toPath()), StandardCharsets.UTF_8);
        JSONObject o;
        try {
            o = new JSONObject(text);
        } catch (Throwable t) {
            return; // unreadable config: leave it untouched for the migration gate to report
        }
        boolean archiveTrue = o.opt("archive") instanceof Boolean && o.optBoolean("archive", false);
        boolean wfTrue = o.has("prune_without_finality") && o.opt("prune_without_finality") instanceof Boolean && o.optBoolean("prune_without_finality", false);
        boolean wfFalse = o.has("prune_without_finality") && o.opt("prune_without_finality") instanceof Boolean && !o.optBoolean("prune_without_finality", true);
        boolean hasDepth = o.has("prune_depth") && o.opt("prune_depth") instanceof Number;
        AssetSync.ConfigAction action = AssetSync.configAction(v3Origin, archiveTrue, wfTrue, wfFalse, hasDepth);
        boolean applied = action == AssetSync.ConfigAction.KEEP
                || (action == AssetSync.ConfigAction.CHECKPOINT_ONLY && wfFalse)
                || (action == AssetSync.ConfigAction.LEGACY_STOCK && wfFalse && o.opt("prune_depth") instanceof Number && ((Number) o.opt("prune_depth")).longValue() == AssetSync.LEGACY_STOCK_DEPTH);
        if (applied) return;
        if (action == AssetSync.ConfigAction.CHECKPOINT_ONLY) {
            o.put("prune_without_finality", false);
        } else if (action == AssetSync.ConfigAction.LEGACY_STOCK) {
            o.put("prune_depth", AssetSync.LEGACY_STOCK_DEPTH);
            o.put("prune_without_finality", false);
        } else {
            return;
        }
        File runDir = new File(b, "run");
        if (!runDir.isDirectory()) runDir.mkdirs();
        File bak = new File(runDir, "z0d.json.before-v3");
        if (!bak.exists()) writeAtomic(bak, text);
        writeAtomic(cfg, o.toString());
    }

    private static void writeAtomic(File dst, String text) throws IOException {
        File dir = dst.getParentFile();
        if (dir != null && !dir.isDirectory() && !dir.mkdirs()) throw new IOException("cannot create " + dir);
        File tmp = new File(dir, dst.getName() + ".restoretmp");
        try (FileOutputStream fo = new FileOutputStream(tmp)) {
            fo.write(text.getBytes(StandardCharsets.UTF_8));
            fo.getFD().sync();
        }
        if (dst.exists() && !dst.delete()) {
            tmp.delete();
            throw new IOException("cannot replace " + dst.getName());
        }
        if (!tmp.renameTo(dst)) {
            tmp.delete();
            throw new IOException("cannot write " + dst.getName());
        }
    }
}
