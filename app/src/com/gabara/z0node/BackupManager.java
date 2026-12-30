package com.gabara.z0node;

import android.content.Context;
import android.net.Uri;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;

/**
 * Android glue for the encrypted "full app backup" (export to / restore from a file chosen with
 * the system file picker). The archive builder and the encryption are pure Java
 * (BackupZip / BackupCrypto). Restore is offered only on a fresh installation and restarts the
 * dashboard so it picks up the restored access token and settings.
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
        int n = BackupZip.restore(b, new ByteArrayInputStream(zip));
        // Backups made before the official release did not carry install/Storage Saver state.
        // Restoring one onto a new installation must never let automatic Storage Saver arm
        // itself: mark the restored installation as non-fresh and Storage Saver as not
        // auto-armed (user choice neutral) so the owner keeps the OFF default until they switch it on.
        try {
            File runDir = new File(b, "run");
            if (!runDir.isDirectory()) runDir.mkdirs();
            File inst = new File(runDir, "install.json");
            if (!inst.isFile()) {
                try (FileOutputStream fo = new FileOutputStream(inst)) {
                    fo.write("{\"fresh\":false}\n".getBytes(StandardCharsets.UTF_8));
                }
            }
            File saver = new File(runDir, "saver.auto.json");
            if (!saver.isFile()) {
                try (FileOutputStream fo = new FileOutputStream(saver)) {
                    fo.write("{\"v\":1,\"auto\":false,\"user\":\"auto\",\"restored\":true}\n".getBytes(StandardCharsets.UTF_8));
                }
            }
        } catch (Throwable ignored) {
        }
        try {
            // A passphrase sealed by the Android Keystore on the old installation cannot be
            // unsealed after a reinstall/migration — drop any stale vault file.
            WalletVault.forget(WalletVault.file(ctx));
        } catch (Throwable ignored) {
        }
        // The dashboard process still holds the old token/settings in memory: stop it and let
        // the node service start it again with the restored token file.
        for (int pid : NodeService.pidsOf("z0-dashboard")) NodeService.kill(pid);
        return "Backup restored: " + n + " files. Restarting the dashboard with the restored token…";
    }
}
