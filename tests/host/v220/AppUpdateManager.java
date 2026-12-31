package com.gabara.z0node;

import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.content.pm.SigningInfo;
import android.os.Build;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * Gabara application update download + verification + install request (Android side).
 *
 * Nothing is installed by this class on its own: Android's PackageInstaller shows its own
 * confirmation dialog (and the user must allow "Install unknown apps" for the app). Before the
 * APK is handed over it must match the release's SHA-256 checksum, carry the package name
 * com.gabara.z0node, a strictly higher versionCode and the SAME signing certificate as the
 * installed app — otherwise it is refused. Installation is also refused while a wallet
 * operation is active. Wallet, voter key/journal, chain data, settings, Storage Saver settings
 * and the access token live in the app's data directory and are preserved by an in-place update.
 */
final class AppUpdateManager {
    interface Progress {
        void onProgress(int pct, String msg);
    }

    private AppUpdateManager() {
    }

    private static String shortErr(Throwable t) {
        if (t == null) return "unknown error";
        String m = t.getMessage();
        String s = t.getClass().getSimpleName() + (m == null || m.isEmpty() ? "" : ": " + m);
        return s.length() > 220 ? s.substring(0, 220) + "…" : s;
    }

    private static String readLimited(InputStream in, long max) throws IOException {
        ByteArrayOutputStream bo = new ByteArrayOutputStream();
        byte[] buf = new byte[4096];
        long total = 0;
        int r;
        while ((r = in.read(buf)) > 0) {
            total += r;
            if (total > max) throw new IOException("response is larger than expected");
            bo.write(buf, 0, r);
        }
        return new String(bo.toByteArray(), StandardCharsets.UTF_8);
    }

    private static HttpURLConnection open(String url) throws IOException {
        if (!AppUpdate.isAllowedUpdateUrl(url)) throw new IllegalArgumentException("Update URL is not a GitHub release URL — refused.");
        HttpURLConnection c = (HttpURLConnection) new URL(url.trim()).openConnection();
        c.setInstanceFollowRedirects(true);
        c.setConnectTimeout(12000);
        c.setReadTimeout(30000);
        c.setRequestProperty("User-Agent", "gabara-z0-node");
        c.setRequestProperty("Accept", "*/*");
        return c;
    }

    static List<String> certHashes(PackageInfo pi) throws Exception {
        List<String> out = new ArrayList<>();
        SigningInfo si = pi.signingInfo;
        Signature[] sigs = si == null ? null : si.getApkContentsSigners();
        if (sigs != null) {
            for (Signature s : sigs) out.add(AppUpdate.sha256Hex(s.toByteArray()));
        }
        Collections.sort(out);
        return out;
    }

    private static boolean sameSigners(PackageInfo a, PackageInfo b) throws Exception {
        return AppUpdate.sameCertSet(certHashes(a), certHashes(b));
    }

    /** Download the APK + its SHA-256 sidecar, verify everything and keep the file if it passes. */
    static JSONObject downloadAndVerify(Context ctx, String apkUrl, String shaUrl, String apkName, Progress p) {
        JSONObject res = new JSONObject();
        File dir = new File(new File(ctx.getFilesDir(), "z0"), "updates");
        dir.mkdirs();
        File tmp = new File(dir, "update.apk.tmp");
        File fin = new File(dir, "update.apk");
        File ver = new File(dir, "update.apk.verified");
        String safeName = AppUpdate.safeApkName(apkName);
        try {
            if (!AppUpdate.isAllowedUpdateUrl(apkUrl)) throw new IllegalArgumentException("Update download URL is not a GitHub release URL — refused.");
            if (!AppUpdate.isAllowedUpdateUrl(shaUrl)) throw new IllegalArgumentException("Checksum URL is not a GitHub release URL — refused.");
            if (p != null) p.onProgress(1, "Checking the release checksum…");
            String expected;
            HttpURLConnection cs = open(shaUrl);
            try {
                int code = cs.getResponseCode();
                if (code / 100 != 2) throw new IOException("checksum download failed (HTTP " + code + ")");
                String text = readLimited(cs.getInputStream(), AppUpdate.MAX_CHECKSUM_BYTES);
                expected = AppUpdate.parseChecksum(text, safeName);
            } finally {
                cs.disconnect();
            }
            if (expected == null) throw new IllegalArgumentException("The release checksum asset has no SHA-256 hash for " + safeName + " — refusing to download.");
            if (p != null) p.onProgress(2, "Downloading " + safeName + "…");
            MessageDigest md = MessageDigest.getInstance("SHA-256");
            long total;
            long got = 0;
            int lastBucket = -1;
            HttpURLConnection c = open(apkUrl);
            try {
                int code = c.getResponseCode();
                if (code / 100 != 2) throw new IOException("download failed (HTTP " + code + ")");
                total = c.getContentLengthLong();
                if (total > AppUpdate.MAX_APK_BYTES) throw new IOException("update file is larger than the allowed limit");
                try (InputStream in = c.getInputStream(); OutputStream os = new FileOutputStream(tmp)) {
                    byte[] buf = new byte[1 << 16];
                    int r;
                    while ((r = in.read(buf)) > 0) {
                        got += r;
                        if (got > AppUpdate.MAX_APK_BYTES) throw new IOException("update file is larger than the allowed limit");
                        os.write(buf, 0, r);
                        md.update(buf, 0, r);
                        if (p != null && total > 0) {
                            int pct = (int) Math.min(99, got * 100 / total);
                            int bucket = pct / 2;
                            if (bucket != lastBucket) {
                                lastBucket = bucket;
                                p.onProgress(pct, "Downloading update… " + pct + "%");
                            }
                        }
                    }
                }
            } finally {
                c.disconnect();
            }
            if (got == 0) throw new IOException("the downloaded update is empty");
            String actual = btn(md.digest());
            if (!actual.equalsIgnoreCase(expected)) {
                throw new IllegalArgumentException("Checksum mismatch — the downloaded file does not match the published SHA-256. Update refused.");
            }
            if (p != null) p.onProgress(99, "Verifying package name and signing identity…");
            PackageManager pm = ctx.getPackageManager();
            PackageInfo arc = pm.getPackageArchiveInfo(tmp.getAbsolutePath(), PackageManager.GET_SIGNING_CERTIFICATES);
            if (arc == null) throw new IllegalArgumentException("The downloaded file is not a valid Android package — refused.");
            if (!ctx.getPackageName().equals(arc.packageName)) throw new IllegalArgumentException("The update is for a different app (" + arc.packageName + ") — refused.");
            PackageInfo installed = pm.getPackageInfo(ctx.getPackageName(), PackageManager.GET_SIGNING_CERTIFICATES);
            if (!AppUpdate.isNewerVersionCode(arc.getLongVersionCode(), installed.getLongVersionCode())) {
                throw new IllegalArgumentException("The update (version code " + arc.getLongVersionCode() + ") is not newer than the installed build (" + installed.getLongVersionCode() + ") — refused.");
            }
            if (!sameSigners(installed, arc)) throw new IllegalArgumentException("The update is signed with a different signing identity than the installed app — refused.");
            if (fin.exists()) fin.delete();
            if (!tmp.renameTo(fin)) throw new IOException("could not store the verified update");
            try (FileOutputStream fo = new FileOutputStream(ver)) {
                fo.write((actual + "\n" + arc.getLongVersionCode() + "\n" + (arc.versionName == null ? "" : arc.versionName) + "\n").getBytes(StandardCharsets.UTF_8));
            }
            res.put("stage", "done");
            res.put("done", true);
            res.put("pct", 100);
            res.put("msg", "Update downloaded and verified — SHA-256 matches, package " + arc.packageName + ", same signing identity, version " + (arc.versionName == null ? "?" : arc.versionName) + " (" + arc.getLongVersionCode() + ").");
            res.put("version_code", arc.getLongVersionCode());
            res.put("version_name", arc.versionName == null ? "" : arc.versionName);
        } catch (Throwable t) {
            tmp.delete();
            try {
                res.put("stage", "error");
                res.put("done", false);
                res.put("msg", shortErr(t));
            } catch (Throwable ignored) {
            }
        }
        return res;
    }

    private static String btn(byte[] b) {
        char[] h = "0123456789abcdef".toCharArray();
        StringBuilder sb = new StringBuilder(b.length * 2);
        for (byte x : b) sb.append(h[(x >> 4) & 0xf]).append(h[x & 0xf]);
        return sb.toString();
    }

    private static final int WALLET_FREE = 0;
    private static final int WALLET_BUSY = 1;
    private static final int WALLET_UNKNOWN = 2;

    /**
     * Ask the local dashboard whether a wallet operation is active (wallet.busy_job in
     * /api/status). Queried over loopback with the app's own device token. Fails closed: only a
     * dashboard that is not listening (connection refused — no wallet operation can be running)
     * or a valid status answer with busy_job null counts as free; timeouts, HTTP errors and
     * unreadable answers are reported as unknown so the install is refused, never raced.
     */
    private static int walletOperationState(Context ctx) {
        HttpURLConnection c = null;
        try {
            File tokf = new File(new File(new File(ctx.getFilesDir(), "z0"), "run"), "dashboard-token");
            if (!tokf.isFile()) return WALLET_UNKNOWN;
            String tok = new String(java.nio.file.Files.readAllBytes(tokf.toPath()), StandardCharsets.UTF_8).trim();
            if (tok.isEmpty()) return WALLET_UNKNOWN;
            c = (HttpURLConnection) new URL("http://127.0.0.1:8080/api/status").openConnection();
            c.setConnectTimeout(2000);
            c.setReadTimeout(15000);
            c.setRequestProperty("Cookie", "z0dash=" + tok);
            c.setRequestProperty("Accept", "application/json");
            c.setRequestProperty("User-Agent", "gabara-z0-node");
            int code;
            try {
                code = c.getResponseCode();
            } catch (java.net.ConnectException e) {
                return WALLET_FREE; // dashboard not running: no wallet operation can be active
            }
            if (code / 100 != 2) return WALLET_UNKNOWN;
            String body = readLimited(c.getInputStream(), 4L * 1024L * 1024L);
            if (body == null || !body.contains("\"wallet\"")) return WALLET_UNKNOWN;
            return AppUpdate.statusHasBusyJob(body) ? WALLET_BUSY : WALLET_FREE;
        } catch (Throwable t) {
            return WALLET_UNKNOWN;
        } finally {
            if (c != null) c.disconnect();
        }
    }

    /** Hand the verified APK to Android's PackageInstaller (the system asks the user to confirm). */
    static JSONObject install(Context ctx) {
        JSONObject r = new JSONObject();
        int sessionId = -1;
        PackageInstaller pi = null;
        try {
            File dir = new File(new File(ctx.getFilesDir(), "z0"), "updates");
            File fin = new File(dir, "update.apk");
            File ver = new File(dir, "update.apk.verified");
            if (!fin.isFile() || fin.length() == 0 || !ver.isFile()) throw new IllegalArgumentException("No verified update is downloaded — tap Download & verify update first.");
            String[] lines = new String(java.nio.file.Files.readAllBytes(ver.toPath()), StandardCharsets.UTF_8).split("\\r?\\n");
            String expected = lines.length > 0 ? lines[0].trim() : "";
            if (!AppUpdate.isSha256Hex(expected)) throw new IllegalArgumentException("The downloaded update is not verified — download it again.");
            if (!AppUpdate.sha256Hex(fin).equalsIgnoreCase(expected)) throw new IllegalArgumentException("The downloaded update changed on disk after verification — download it again.");
            PackageManager pm = ctx.getPackageManager();
            PackageInfo arc = pm.getPackageArchiveInfo(fin.getAbsolutePath(), PackageManager.GET_SIGNING_CERTIFICATES);
            if (arc == null || !ctx.getPackageName().equals(arc.packageName)) throw new IllegalArgumentException("The update package is not Gabara Z0 Node — refused.");
            PackageInfo installed = pm.getPackageInfo(ctx.getPackageName(), PackageManager.GET_SIGNING_CERTIFICATES);
            if (!AppUpdate.isNewerVersionCode(arc.getLongVersionCode(), installed.getLongVersionCode())) throw new IllegalArgumentException("The update is not newer than the installed version — refused.");
            if (!sameSigners(installed, arc)) throw new IllegalArgumentException("The update is signed with a different signing identity — refused.");
            int wstate = walletOperationState(ctx);
            if (wstate != WALLET_FREE) {
                r.put("ok", false);
                r.put("busy", wstate == WALLET_BUSY);
                r.put("msg", wstate == WALLET_BUSY
                        ? "A wallet operation is in progress — wait for it to finish before installing the update. The app restarts during an update."
                        : "Could not confirm that the wallet is idle (the dashboard did not answer in time) — wait a moment and try again. Nothing was installed.");
                return r;
            }
            if (!pm.canRequestPackageInstalls()) {
                r.put("ok", false);
                r.put("needs_permission", true);
                r.put("msg", "Allow “Install unknown apps” for Gabara Z0 Node in the Android settings that open next, then tap Install update again.");
                return r;
            }
            pi = pm.getPackageInstaller();
            PackageInstaller.SessionParams sp = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            sp.setAppPackageName(ctx.getPackageName());
            if (Build.VERSION.SDK_INT >= 31) {
                sp.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED);
            }
            sessionId = pi.createSession(sp);
            try (PackageInstaller.Session s = pi.openSession(sessionId)) {
                long size = fin.length();
                try (OutputStream os = s.openWrite("base.apk", 0, size); InputStream in = new FileInputStream(fin)) {
                    byte[] buf = new byte[1 << 16];
                    int n;
                    while ((n = in.read(buf)) > 0) os.write(buf, 0, n);
                    s.fsync(os);
                }
                Intent intent = new Intent(ctx, UpdateInstallReceiver.class);
                intent.setPackage(ctx.getPackageName());
                int flags = PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
                PendingIntent cb = PendingIntent.getBroadcast(ctx, 1, intent, flags);
                s.commit(cb.getIntentSender());
            }
            r.put("ok", true);
            r.put("msg", "Android is asking you to confirm the update. Your wallet, voter key and journal, chain data, settings and access token stay in place. The app restarts and the wallet locks until you unlock it again.");
        } catch (Throwable t) {
            if (sessionId >= 0 && pi != null) {
                try {
                    pi.abandonSession(sessionId);
                } catch (Throwable ignored) {
                }
            }
            try {
                r.put("ok", false);
                r.put("msg", shortErr(t));
            } catch (Throwable ignored) {
            }
        }
        return r;
    }
}
