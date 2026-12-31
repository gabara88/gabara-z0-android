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
            // WP4 F100: lines 4-6 record the release URLs/asset name so a verified file can be
            // matched against the offered release again after a page reload (and discarded when
            // the update source or release changed).
            try (FileOutputStream fo = new FileOutputStream(ver)) {
                fo.write((actual + "\n" + arc.getLongVersionCode() + "\n" + (arc.versionName == null ? "" : arc.versionName) + "\n"
                        + oneLine(apkUrl) + "\n" + oneLine(shaUrl) + "\n" + oneLine(safeName) + "\n").getBytes(StandardCharsets.UTF_8));
            }
            res.put("stage", "done");
            res.put("done", true);
            res.put("busy", false);
            res.put("pct", 100);
            res.put("msg", "Update downloaded and verified — SHA-256 matches, package " + arc.packageName + ", same signing identity, version " + (arc.versionName == null ? "?" : arc.versionName) + " (" + arc.getLongVersionCode() + ").");
            res.put("version_code", arc.getLongVersionCode());
            res.put("version_name", arc.versionName == null ? "" : arc.versionName);
        } catch (Throwable t) {
            tmp.delete();
            try {
                res.put("stage", "error");
                res.put("done", false);
                res.put("busy", false);
                res.put("msg", shortErr(t));
            } catch (Throwable ignored) {
            }
        }
        return res;
    }

    private static String oneLine(String s) {
        return s == null ? "" : s.replace("\r", " ").replace("\n", " ").trim();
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
    private static final int PROBE_MISSING = 3; // route not present (an older dashboard)

    /** Loopback dashboard origin. Package-private and only reassigned by the host install-guard
     *  test (WP4InstallGuardTest) so install() can be driven against a loopback mock. */
    static String probeBase = "http://127.0.0.1:8080";

    /**
     * One authenticated loopback GET probe. Returns WALLET_FREE, WALLET_BUSY, WALLET_UNKNOWN or
     * PROBE_MISSING (HTTP 404). Connection refused means the dashboard is not running, so no
     * wallet operation can be active (WALLET_FREE).
     *
     * WP4 F147 review: ownPendingId is the nonce this install() call wrote into
     * run/update.pending ("before the marker" checks pass null/empty). On /api/wallet/busy an
     * update_pending=true answer is ignored ONLY when the dashboard echoes update_pending_id
     * equal to that nonce — i.e. it is this guard's own marker. busy / busy_job always count,
     * and a pending marker with another (or a missing) id is a foreign/concurrent install and
     * stays WALLET_BUSY. Before this, the guard's own marker made every in-app install refuse.
     */
    private static int walletProbeOnce(Context ctx, String path, int readTimeoutMs, String ownPendingId) {
        HttpURLConnection c = null;
        try {
            File tokf = new File(new File(new File(ctx.getFilesDir(), "z0"), "run"), "dashboard-token");
            if (!tokf.isFile()) return WALLET_UNKNOWN;
            String tok = new String(java.nio.file.Files.readAllBytes(tokf.toPath()), StandardCharsets.UTF_8).trim();
            if (tok.isEmpty()) return WALLET_UNKNOWN;
            c = (HttpURLConnection) new URL(probeBase + path).openConnection();
            c.setConnectTimeout(2000);
            c.setReadTimeout(readTimeoutMs);
            c.setRequestProperty("Cookie", "z0dash=" + tok);
            c.setRequestProperty("Accept", "application/json");
            c.setRequestProperty("User-Agent", "gabara-z0-node");
            int code;
            try {
                code = c.getResponseCode();
            } catch (java.net.ConnectException e) {
                return WALLET_FREE; // dashboard not running: no wallet operation can be active
            }
            if (code == 404) return PROBE_MISSING;
            if (code / 100 != 2) return WALLET_UNKNOWN;
            String body = readLimited(c.getInputStream(), 4L * 1024L * 1024L);
            if (body == null) return WALLET_UNKNOWN;
            if ("/api/wallet/busy".equals(path)) {
                if (!body.contains("\"busy\"") && !body.contains("\"busy_job\"")) return WALLET_UNKNOWN;
                if (AppUpdate.statusHasBusyJob(body)) return WALLET_BUSY;
                if (AppUpdate.busyJsonUpdatePending(body)) {
                    String id = AppUpdate.busyJsonUpdatePendingId(body);
                    boolean own = ownPendingId != null && !ownPendingId.isEmpty() && ownPendingId.equals(id);
                    if (!own) return WALLET_BUSY; // a foreign/concurrent pending install marker
                }
                return WALLET_FREE;
            }
            if (!body.contains("\"wallet\"")) return WALLET_UNKNOWN;
            return AppUpdate.statusHasBusyJob(body) ? WALLET_BUSY : WALLET_FREE;
        } catch (Throwable t) {
            return WALLET_UNKNOWN;
        } finally {
            if (c != null) c.disconnect();
        }
    }

    /**
     * Ask the local dashboard whether a wallet operation is active. WP4 F148: uses the tiny
     * GET /api/wallet/busy probe (in-memory summary state only, no node RPC) with a short read
     * timeout and one retry; a dashboard without that route (404) falls back to /api/status with
     * a long timeout (status may wait on slow node RPCs). Fails closed: only a dashboard that is
     * not listening (connection refused — no wallet operation can be running) or a valid answer
     * with no busy job counts as free; timeouts, HTTP errors and unreadable answers are "could
     * not verify" and refuse the install.
     */
    private static int walletOperationState(Context ctx, String ownPendingId) {
        for (int attempt = 0; attempt < 2; attempt++) {
            int r = walletProbeOnce(ctx, "/api/wallet/busy", 4000, ownPendingId);
            if (r == WALLET_FREE || r == WALLET_BUSY) return r;
            if (r == PROBE_MISSING) {
                for (int a2 = 0; a2 < 2; a2++) {
                    int s = walletProbeOnce(ctx, "/api/status", 30000, ownPendingId);
                    if (s == WALLET_FREE || s == WALLET_BUSY) return s;
                    if (s == PROBE_MISSING) return WALLET_UNKNOWN;
                }
                return WALLET_UNKNOWN;
            }
        }
        return WALLET_UNKNOWN;
    }

    private static String walletRefusalMessage(int wstate) {
        return wstate == WALLET_BUSY
                ? "A wallet operation is in progress (or an update is already pending) — wait for it to finish before installing the update. The app restarts during an update."
                : "Could not verify that no wallet operation is running (the dashboard did not answer the busy check in time) — wait a moment and try again. Nothing was installed.";
    }

    /** Refusal when another install (or a changed install-pending marker) is already pending. */
    private static String pendingRefusalMessage() {
        return "Another update install is already pending on this device (or the install-pending marker changed) — wait for Android's install prompt to finish or cancel it, then try again. Nothing was installed.";
    }

    private static final java.security.SecureRandom NONCE_RNG = new java.security.SecureRandom();

    /** Random 128-bit hex nonce identifying this install call's own run/update.pending marker. */
    private static String newPendingNonce() {
        byte[] b = new byte[16];
        try {
            NONCE_RNG.nextBytes(b);
        } catch (Throwable t) {
            long x = System.nanoTime() ^ (System.currentTimeMillis() << 20);
            for (int i = 0; i < b.length; i++) {
                x ^= x << 13; x ^= x >>> 7; x ^= x << 17;
                b[i] = (byte) (x >>> ((i % 8) * 8));
            }
        }
        return btn(b);
    }

    /** True when run/update.pending exists and still holds exactly this install's nonce. */
    private static boolean markerOwned(Context ctx, String nonce) {
        try {
            File marker = new File(new File(new File(ctx.getFilesDir(), "z0"), "run"), "update.pending");
            if (!marker.isFile() || nonce == null || nonce.isEmpty()) return false;
            String cur = new String(java.nio.file.Files.readAllBytes(marker.toPath()), StandardCharsets.UTF_8).trim();
            return nonce.equals(cur);
        } catch (Throwable t) {
            return false;
        }
    }

    /**
     * WP4 F147: the install-pending marker run/update.pending. While it exists the dashboard
     * refuses new wallet jobs, staking-daemon starts and signing RPC calls (wallet.rs
     * update_pending), so no job can start once the APK is handed to Android's confirmation
     * dialog. Cleared by UpdateInstallReceiver on a final result, on any failure here, or by the
     * new app process when the service starts.
     *
     * WP4 F147 review: the marker now carries this call's random nonce (echoed by
     * GET /api/wallet/busy as update_pending_id) and is created with an atomic exclusive
     * createNewFile(): pending=true returns false when a marker already exists (a concurrent
     * install is pending — never overwritten); pending=false deletes the marker only when its
     * content is this call's nonce (a foreign marker is never removed).
     */
    private static boolean setUpdatePending(Context ctx, boolean pending, String nonce) {
        try {
            File run = new File(new File(ctx.getFilesDir(), "z0"), "run");
            File marker = new File(run, "update.pending");
            if (pending) {
                if (nonce == null || nonce.isEmpty()) return false;
                run.mkdirs();
                if (!marker.createNewFile()) return false;
                try {
                    try (FileOutputStream fo = new FileOutputStream(marker)) {
                        fo.write((nonce + "\n").getBytes(StandardCharsets.UTF_8));
                    }
                    String back = new String(java.nio.file.Files.readAllBytes(marker.toPath()), StandardCharsets.UTF_8).trim();
                    if (!nonce.equals(back)) {
                        marker.delete();
                        return false;
                    }
                    return true;
                } catch (Throwable t) {
                    marker.delete();
                    return false;
                }
            }
            if (!marker.exists()) return true;
            if (nonce == null || nonce.isEmpty()) return false;
            String cur = new String(java.nio.file.Files.readAllBytes(marker.toPath()), StandardCharsets.UTF_8).trim();
            if (nonce.equals(cur)) marker.delete();
            return true;
        } catch (Throwable ignored) {
            return false;
        }
    }

    /** Hand the verified APK to Android's PackageInstaller (the system asks the user to confirm). */
    static JSONObject install(Context ctx) {
        JSONObject r = new JSONObject();
        int sessionId = -1;
        PackageInstaller pi = null;
        boolean markerWritten = false;
        String nonce = null;
        try {
            File z0 = new File(ctx.getFilesDir(), "z0");
            File run = new File(z0, "run");
            File dir = new File(z0, "updates");
            File fin = new File(dir, "update.apk");
            File ver = new File(dir, "update.apk.verified");
            // WP4 F147 review: a marker that already exists belongs to a concurrent or previous
            // install that is still pending with Android's installer — refuse up front and leave
            // that marker untouched (the exclusive create below also refuses a racing second call).
            if (new File(run, "update.pending").exists()) {
                r.put("ok", false);
                r.put("busy", true);
                r.put("msg", pendingRefusalMessage());
                return r;
            }
            if (!fin.isFile() || fin.length() == 0 || !ver.isFile()) throw new IllegalArgumentException("No verified update is downloaded — tap Download & verify update first.");
            AppUpdate.Verified vf = AppUpdate.parseVerified(new String(java.nio.file.Files.readAllBytes(ver.toPath()), StandardCharsets.UTF_8));
            if (vf == null) throw new IllegalArgumentException("The downloaded update is not verified — download it again.");
            if (!AppUpdate.sha256Hex(fin).equalsIgnoreCase(vf.sha256)) throw new IllegalArgumentException("The downloaded update changed on disk after verification — download it again.");
            PackageManager pm = ctx.getPackageManager();
            PackageInfo arc = pm.getPackageArchiveInfo(fin.getAbsolutePath(), PackageManager.GET_SIGNING_CERTIFICATES);
            if (arc == null || !ctx.getPackageName().equals(arc.packageName)) throw new IllegalArgumentException("The update package is not Gabara Z0 Node — refused.");
            PackageInfo installed = pm.getPackageInfo(ctx.getPackageName(), PackageManager.GET_SIGNING_CERTIFICATES);
            if (!AppUpdate.isNewerVersionCode(arc.getLongVersionCode(), installed.getLongVersionCode())) throw new IllegalArgumentException("The update is not newer than the installed version — refused.");
            if (!sameSigners(installed, arc)) throw new IllegalArgumentException("The update is signed with a different signing identity — refused.");
            // Before the marker exists no pending marker is ours (null): a dashboard that reports
            // one anyway (a foreign pending install) is a busy refusal (fail closed).
            int wstate = walletOperationState(ctx, null);
            if (wstate != WALLET_FREE) {
                r.put("ok", false);
                r.put("busy", wstate == WALLET_BUSY);
                r.put("msg", walletRefusalMessage(wstate));
                return r;
            }
            if (!pm.canRequestPackageInstalls()) {
                r.put("ok", false);
                r.put("needs_permission", true);
                r.put("msg", "Allow “Install unknown apps” for Gabara Z0 Node in the Android settings that open next, then tap Install update again.");
                return r;
            }
            // WP4 F147: write the install-pending marker BEFORE creating/copying the session and
            // re-check the busy state (closes the window between the first check and the marker
            // write for a job that started in it). The marker carries this call's random nonce;
            // the re-checks below ignore update_pending only when /api/wallet/busy echoes that
            // same nonce (F147 review: the guard's own marker is not a wallet-busy condition,
            // a foreign pending marker still refuses). The exclusive create refuses a racing
            // second install() without touching its marker.
            nonce = newPendingNonce();
            if (!setUpdatePending(ctx, true, nonce)) {
                boolean exists = new File(run, "update.pending").exists();
                r.put("ok", false);
                r.put("busy", exists);
                r.put("msg", exists ? pendingRefusalMessage() : "Could not create the install-pending marker — nothing was installed. Try again.");
                return r;
            }
            markerWritten = true;
            wstate = walletOperationState(ctx, nonce);
            boolean owned = markerOwned(ctx, nonce);
            if (wstate != WALLET_FREE || !owned) {
                setUpdatePending(ctx, false, nonce); // deletes only this call's marker
                markerWritten = false;
                r.put("ok", false);
                r.put("busy", wstate == WALLET_BUSY || !owned);
                r.put("msg", wstate != WALLET_FREE ? walletRefusalMessage(wstate) : pendingRefusalMessage());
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
                // WP4 F147: final busy re-check immediately before the commit (the APK copy can
                // take a while; the marker already blocks new jobs). Only this call's own marker
                // nonce is ignored; a foreign pending marker or a replaced marker refuses.
                int wstate2 = walletOperationState(ctx, nonce);
                boolean owned2 = markerOwned(ctx, nonce);
                if (wstate2 != WALLET_FREE || !owned2) {
                    try {
                        pi.abandonSession(sessionId);
                    } catch (Throwable ignored) {
                    }
                    sessionId = -1;
                    setUpdatePending(ctx, false, nonce); // deletes only this call's marker
                    markerWritten = false;
                    r.put("ok", false);
                    r.put("busy", wstate2 == WALLET_BUSY || !owned2);
                    r.put("msg", wstate2 != WALLET_FREE ? walletRefusalMessage(wstate2) : pendingRefusalMessage());
                    return r;
                }
                // WP4 F144: a new install clears the previous install outcome banner.
                new File(new File(z0, "run"), "app-update-install.json").delete();
                Intent intent = new Intent(ctx, UpdateInstallReceiver.class);
                intent.setPackage(ctx.getPackageName());
                int flags = PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
                PendingIntent cb = PendingIntent.getBroadcast(ctx, 1, intent, flags);
                s.commit(cb.getIntentSender());
            }
            // WP4 F100: after a successful commit the PackageInstaller session owns its copy of
            // the APK, so the 48 MB verified file(s) in app storage are deleted now (and again by
            // UpdateInstallReceiver on cancel/failure, and on service start if a version already
            // reached the verified versionCode).
            AppUpdate.deleteUpdateFiles(dir);
            r.put("ok", true);
            r.put("msg", "Android is asking you to confirm the update. Your wallet, voter key and journal, chain data, settings and access token stay in place. The app restarts and the wallet locks until you unlock it again. If automatic attestations (the staking daemon) are running, they stop with the app and must be started again after unlocking.");
        } catch (Throwable t) {
            if (sessionId >= 0 && pi != null) {
                try {
                    pi.abandonSession(sessionId);
                } catch (Throwable ignored) {
                }
            }
            if (markerWritten) setUpdatePending(ctx, false, nonce);
            try {
                r.put("ok", false);
                r.put("msg", shortErr(t));
            } catch (Throwable ignored) {
            }
        }
        return r;
    }

    /**
     * WP4 F100: re-validate the verified update stored on disk after a page reload (or app
     * restart). Returns {"pending":false} when nothing usable is stored (stale/invalid files are
     * deleted), or {"pending":true, version_code, version_name, apk_url, sha_url, apk_name} when
     * update.apk still matches update.apk.verified, is newer than the installed build and carries
     * the same signing identity. Never installs anything: the user still taps Install update.
     */
    static JSONObject pendingUpdate(Context ctx) {
        JSONObject r = new JSONObject();
        File dir = new File(new File(ctx.getFilesDir(), "z0"), "updates");
        File fin = new File(dir, "update.apk");
        File ver = new File(dir, "update.apk.verified");
        try {
            if (!fin.isFile() || fin.length() == 0 || !ver.isFile()) {
                r.put("pending", false);
                return r;
            }
            AppUpdate.Verified v = AppUpdate.parseVerified(new String(java.nio.file.Files.readAllBytes(ver.toPath()), StandardCharsets.UTF_8));
            if (v == null) {
                AppUpdate.deleteUpdateFiles(dir);
                r.put("pending", false);
                r.put("discarded", true);
                return r;
            }
            PackageManager pm = ctx.getPackageManager();
            PackageInfo installed = pm.getPackageInfo(ctx.getPackageName(), PackageManager.GET_SIGNING_CERTIFICATES);
            if (!AppUpdate.isNewerVersionCode(v.versionCode, installed.getLongVersionCode())) {
                AppUpdate.deleteUpdateFiles(dir);
                r.put("pending", false);
                r.put("cleaned", true);
                return r;
            }
            if (!AppUpdate.sha256Hex(fin).equalsIgnoreCase(v.sha256)) {
                AppUpdate.deleteUpdateFiles(dir);
                r.put("pending", false);
                r.put("discarded", true);
                return r;
            }
            PackageInfo arc = pm.getPackageArchiveInfo(fin.getAbsolutePath(), PackageManager.GET_SIGNING_CERTIFICATES);
            if (arc == null || !ctx.getPackageName().equals(arc.packageName) || arc.getLongVersionCode() != v.versionCode || !sameSigners(installed, arc)) {
                AppUpdate.deleteUpdateFiles(dir);
                r.put("pending", false);
                r.put("discarded", true);
                return r;
            }
            r.put("pending", true);
            r.put("version_code", v.versionCode);
            r.put("version_name", v.versionName == null ? "" : v.versionName);
            r.put("apk_url", v.apkUrl == null ? "" : v.apkUrl);
            r.put("sha_url", v.shaUrl == null ? "" : v.shaUrl);
            r.put("apk_name", v.apkName == null ? "" : v.apkName);
        } catch (Throwable t) {
            try {
                r.put("pending", false);
            } catch (Throwable ignored) {
            }
        }
        return r;
    }

    /** WP4 F100: delete the stored verified update files (source or release changed, or the
     *  owner chooses to discard it). Returns true when the call completed. */
    static boolean discardVerified(Context ctx) {
        try {
            AppUpdate.deleteUpdateFiles(new File(new File(ctx.getFilesDir(), "z0"), "updates"));
            return true;
        } catch (Throwable t) {
            return false;
        }
    }
}
