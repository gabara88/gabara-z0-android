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
import java.nio.charset.StandardCharsets;
import java.util.List;

/**
 * Android glue for the encrypted "full app backup" (export to / restore from a file chosen with
 * the system file picker). The archive builder and the encryption are pure Java
 * (BackupZip / BackupCrypto). Restore is offered only on a fresh installation (or one whose
 * voter identity was auto-created and never used — see BackupZip.isFreshInstall); it restores
 * the files, applies the normal upgrade rules to a restored z0d.json, marks the installation
 * non-fresh, restarts the node so the restored RPC token, p2p identity, voter identity and
 * configuration take effect, and restarts the dashboard so it picks up the restored access token.
 */
final class BackupManager {
    private BackupManager() {
    }

    private static final long MAX_BACKUP_FILE_BYTES = 96L * 1024L * 1024L;

    static File base(Context c) {
        return new File(c.getFilesDir(), "z0");
    }

    static boolean isFresh(Context c) {
        return BackupZip.isFreshInstall(base(c));
    }

    static String exportTo(Context ctx, Uri uri, String passphrase) throws Exception {
        ByteArrayOutputStream zip = new ByteArrayOutputStream();
        int n = BackupZip.create(base(ctx), zip);
        byte[] sealed = BackupCrypto.seal(zip.toByteArray(), passphrase);
        OutputStream raw = ctx.getContentResolver().openOutputStream(uri, "wt");
        if (raw == null) throw new IOException("The selected location cannot be written.");
        try (OutputStream os = raw) {
            os.write(sealed);
            os.flush();
        }
        return "Backup saved: " + n + " files, " + Math.max(1, sealed.length / 1024) + " KB encrypted. Keep the passphrase safe — it cannot be recovered.";
    }

    static String importFrom(Context ctx, Uri uri, String passphrase) throws Exception {
        File b = base(ctx);
        if (!BackupZip.isFreshInstall(b)) {
            throw new IllegalArgumentException("Restore is only available on a fresh installation (a wallet or voter key already exists on this device).");
        }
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
        List<String> restored = BackupZip.restoreWithNames(b, new ByteArrayInputStream(zip));
        int n = restored.size();
        // Restoring is never a fresh installation. Backups made before the official release did
        // not carry install/Storage Saver state: always mark the restored installation as
        // non-fresh and, when the backup had no Storage Saver decision, write the neutral
        // "restored" state so automatic Storage Saver never arms itself (the owner keeps the
        // OFF default until they switch it on). A backup that carries the decision keeps it.
        try {
            File runDir = new File(b, "run");
            if (!runDir.isDirectory()) runDir.mkdirs();
            writeAtomic(new File(runDir, "install.json"), "{\"fresh\":false}\n");
            if (!restored.contains("run/saver.auto.json")) {
                writeAtomic(new File(runDir, "saver.auto.json"), "{\"v\":1,\"auto\":false,\"user\":\"auto\",\"restored\":true}\n");
            }
        } catch (Throwable ignored) {
        }
        // A restored z0d.json (2.2.0 keys, or another device's settings) goes through the same
        // upgrade rules as an in-place upgrade: an archive or explicit profile is kept, a custom
        // depth without the legacy flag becomes checkpoint-only, and a 2.2.0 stock config with
        // no prune keys keeps the 2.2.0 retention (40,320 blocks, proofs only below the
        // checkpoint) instead of silently falling to the z0 3.0.0 one-day default.
        try {
            applyLegacyConfigRules(b);
        } catch (Throwable ignored) {
        }
        try {
            // A passphrase sealed by the Android Keystore on the old installation cannot be
            // unsealed after a reinstall/migration — drop any stale vault file.
            WalletVault.forget(WalletVault.file(ctx));
        } catch (Throwable ignored) {
        }
        // The node and the dashboard still hold the old token, p2p identity and settings in
        // memory: ask the service for a graceful node restart (the new z0d reads the restored
        // rpc-token, p2p identity, voter identity and z0d.json) and stop the dashboard so it
        // starts again with the restored token file.
        try {
            File runDir = new File(b, "run");
            if (!runDir.isDirectory()) runDir.mkdirs();
            writeAtomic(new File(runDir, "ctl"), "restart");
        } catch (Throwable ignored) {
        }
        for (int pid : NodeService.pidsOf("z0-dashboard")) NodeService.kill(pid);
        return "Backup restored: " + n + " files. Restarting the node and dashboard with the restored data…";
    }

    /** Apply AssetSync.configAction to a restored data/z0d.json (other settings untouched). */
    private static void applyLegacyConfigRules(File b) throws Exception {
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
        AssetSync.ConfigAction action = AssetSync.configAction(false, archiveTrue, wfTrue, wfFalse, hasDepth);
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
