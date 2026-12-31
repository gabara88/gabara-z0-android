package com.gabara.z0node;

import android.content.Context;
import android.content.IntentSender;
import android.content.pm.PackageInfo;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.content.pm.SigningInfo;

import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpHandler;
import com.sun.net.httpserver.HttpServer;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * WP4 F147 review — drives the REAL AppUpdateManager.install() (app/src, compiled against the
 * minimal Android stubs in tests/host/android-stubs) against a loopback mock dashboard whose
 * GET /api/wallet/busy flips update_pending to true as soon as run/update.pending exists and
 * echoes the marker's nonce as update_pending_id — exactly like dashboard/src/wallet.rs
 * WalletMon::busy_json.
 *
 * Proves: the install guard's OWN marker is not a wallet-busy condition (commit is reached);
 * a second/concurrent install while the marker is pending is refused; a pre-existing foreign
 * marker is refused up front and left untouched; a job that starts after the marker write still
 * refuses and releases only the guard's own marker; a foreign nonce / missing id / foreign
 * pending report all stay refusals and never delete a foreign marker.
 *
 * No Android device, no real network (127.0.0.1 mock on an ephemeral port). Run with
 * tests/host/run_java_tests.sh.
 */
public class WP4InstallGuardTest {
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

    static final String PKG = "com.gabara.z0node";
    static final byte[] SIG = {0x11, 0x22, 0x33, 0x44};
    static final String APK_BYTES = "verified-update-apk-bytes-v1";

    // ---------------------------------------------------------------- Android stubs
    static class MockInstaller extends PackageInstaller {
        final AtomicInteger sessions = new AtomicInteger();
        final AtomicInteger commits = new AtomicInteger();
        final AtomicInteger abandons = new AtomicInteger();
        final ByteArrayOutputStream copied = new ByteArrayOutputStream();
        String sessionPackage = null;

        @Override
        public int createSession(SessionParams params) {
            sessionPackage = params.appPackageName;
            return 1000 + sessions.incrementAndGet();
        }

        @Override
        public Session openSession(int sessionId) {
            return new Session() {
                @Override
                public OutputStream openWrite(String name, long offset, long length) {
                    return new OutputStream() {
                        @Override
                        public void write(int b) {
                            copied.write(b);
                        }

                        @Override
                        public void write(byte[] b, int off, int len) {
                            copied.write(b, off, len);
                        }
                    };
                }

                @Override
                public void fsync(OutputStream out) {
                }

                @Override
                public void commit(IntentSender statusReceiver) {
                    commits.incrementAndGet();
                }
            };
        }

        @Override
        public void abandonSession(int sessionId) {
            abandons.incrementAndGet();
        }
    }

    static class MockPm extends PackageManager {
        final MockInstaller installer = new MockInstaller();

        @Override
        public PackageInfo getPackageArchiveInfo(String archiveFilePath, int flags) {
            PackageInfo pi = new PackageInfo();
            pi.packageName = PKG;
            pi.longVersionCode = 34;
            pi.versionName = "3.1.0";
            pi.signingInfo = new SigningInfo(new Signature(SIG));
            return pi;
        }

        @Override
        public PackageInfo getPackageInfo(String packageName, int flags) {
            PackageInfo pi = new PackageInfo();
            pi.packageName = PKG;
            pi.longVersionCode = 33;
            pi.versionName = "3.0.3";
            pi.signingInfo = new SigningInfo(new Signature(SIG));
            return pi;
        }

        @Override
        public boolean canRequestPackageInstalls() {
            return true;
        }

        @Override
        public PackageInstaller getPackageInstaller() {
            return installer;
        }
    }

    static class MockContext extends Context {
        final File files;
        final MockPm pm = new MockPm();

        MockContext(File files) {
            this.files = files;
        }

        @Override
        public File getFilesDir() {
            return files;
        }

        @Override
        public String getPackageName() {
            return PKG;
        }

        @Override
        public PackageManager getPackageManager() {
            return pm;
        }
    }

    /**
     * Loopback mock of the dashboard's wallet-busy probe. Like the real dashboard it reports
     * update_pending=true (and the marker's nonce as update_pending_id) the moment
     * run/update.pending exists; extra knobs simulate a wallet job starting after the marker
     * write, a foreign install replacing the marker, a missing echoed id and a foreign pending
     * report with no local marker.
     */
    static class Dashboard implements HttpHandler {
        final File marker;
        volatile boolean busy = false;
        volatile boolean busyWhenPending = false; // a wallet job starts once the marker exists
        volatile boolean replaceMarkerOnPending = false; // a foreign install overwrites the marker
        volatile boolean pendingIdNull = false; // dashboard does not echo update_pending_id
        volatile boolean forcePending = false; // reports a pending update with no local marker
        final AtomicInteger busyHits = new AtomicInteger();
        final AtomicInteger pendingHits = new AtomicInteger();
        final AtomicInteger statusHits = new AtomicInteger();
        volatile String lastPendingId = null;

        Dashboard(File marker) {
            this.marker = marker;
        }

        boolean pending() {
            return marker.isFile() || forcePending;
        }

        String pendingId(boolean pending) {
            if (!pending) return null;
            if (forcePending && !marker.isFile()) return "foreigninstall";
            if (replaceMarkerOnPending) {
                replaceMarkerOnPending = false;
                try {
                    Files.write(marker.toPath(), "foreignnonce999\n".getBytes(StandardCharsets.UTF_8));
                } catch (Throwable ignored) {
                }
                return "foreignnonce999";
            }
            if (pendingIdNull) return null;
            try {
                return new String(Files.readAllBytes(marker.toPath()), StandardCharsets.UTF_8).trim();
            } catch (Throwable t) {
                return null;
            }
        }

        @Override
        public void handle(HttpExchange ex) throws IOException {
            String path = ex.getRequestURI().getPath();
            String cookie = ex.getRequestHeaders().getFirst("Cookie");
            String body;
            int code = 200;
            if (!"z0dash=tokfixture".equals(cookie)) {
                body = "{\"error\":\"auth\"}";
                code = 401;
            } else if ("/api/wallet/busy".equals(path)) {
                busyHits.incrementAndGet();
                boolean pending = pending();
                String id = pendingId(pending);
                if (pending) {
                    pendingHits.incrementAndGet();
                    lastPendingId = id;
                }
                boolean b = busy || (busyWhenPending && pending);
                body = "{\"busy\":" + b + ",\"busy_job\":" + (b ? "5" : "null") + ",\"busy_name\":" + (b ? "\"send\"" : "null")
                        + ",\"update_pending\":" + pending + ",\"update_pending_id\":" + (id == null ? "null" : "\"" + id + "\"") + "}";
            } else if ("/api/status".equals(path)) {
                statusHits.incrementAndGet();
                boolean b = busy || (busyWhenPending && pending());
                body = "{\"wallet\":{\"busy_job\":" + (b ? "5" : "null") + ",\"busy_name\":null}}";
            } else {
                body = "{}";
                code = 404;
            }
            byte[] out = body.getBytes(StandardCharsets.UTF_8);
            ex.getResponseHeaders().add("Content-Type", "application/json");
            ex.sendResponseHeaders(code, out.length);
            ex.getResponseBody().write(out);
            ex.close();
        }
    }

    // ---------------------------------------------------------------- scenario helpers
    static File freshDir() throws IOException {
        File dir = Files.createTempDirectory("z0-install-guard-").toFile();
        return dir;
    }

    static void deleteTree(File f) {
        File[] kids = f.listFiles();
        if (kids != null) {
            for (File k : kids) deleteTree(k);
        }
        f.delete();
    }

    static File z0Dir(File files) {
        return new File(files, "z0");
    }

    static File markerOf(File files) {
        return new File(new File(z0Dir(files), "run"), "update.pending");
    }

    static void write(File f, String s) throws IOException {
        f.getParentFile().mkdirs();
        try (FileOutputStream os = new FileOutputStream(f)) {
            os.write(s.getBytes(StandardCharsets.UTF_8));
        }
    }

    static void writeVerifiedUpdate(File files) throws IOException {
        File z0 = z0Dir(files);
        File updates = new File(z0, "updates");
        updates.mkdirs();
        File apk = new File(updates, "update.apk");
        try (FileOutputStream os = new FileOutputStream(apk)) {
            os.write(APK_BYTES.getBytes(StandardCharsets.UTF_8));
        }
        String sha = AppUpdate.sha256Hex(APK_BYTES.getBytes(StandardCharsets.UTF_8));
        String base = "https://github.com/gabara88/gabara-z0-android/releases/download/v9.9.9/";
        write(new File(updates, "update.apk.verified"),
                sha + "\n34\n3.1.0\n" + base + "GabaraZ0Node-v9.9.9-release.apk\n" + base + "GabaraZ0Node-v9.9.9-release.apk.sha256\nGabaraZ0Node-v9.9.9-release.apk\n");
        write(new File(new File(z0, "run"), "dashboard-token"), "tokfixture\n");
    }

    interface Scenario {
        void run(File files, Dashboard dash, MockContext ctx) throws Exception;
    }

    static void withMock(String name, Scenario s) {
        File files = null;
        HttpServer srv = null;
        String oldBase = AppUpdateManager.probeBase;
        try {
            files = freshDir();
            writeVerifiedUpdate(files);
            Dashboard dash = new Dashboard(markerOf(files));
            srv = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
            srv.createContext("/", dash);
            srv.start();
            AppUpdateManager.probeBase = "http://127.0.0.1:" + srv.getAddress().getPort();
            MockContext ctx = new MockContext(files);
            s.run(files, dash, ctx);
        } catch (Throwable t) {
            fail++;
            System.out.println("FAIL - " + name + " threw " + t);
            t.printStackTrace(System.out);
        } finally {
            AppUpdateManager.probeBase = oldBase;
            if (srv != null) srv.stop(0);
            if (files != null) deleteTree(files);
        }
    }

    static boolean isHex32(String s) {
        return s != null && s.matches("[0-9a-f]{32}");
    }

    // ---------------------------------------------------------------- scenarios
    static void testOwnMarkerDoesNotBlock() {
        withMock("own marker", (files, dash, ctx) -> {
            MockInstaller inst = ctx.pm.installer;
            java.util.concurrent.atomic.AtomicReference<String> markerAfter = new java.util.concurrent.atomic.AtomicReference<>();
            // Run install; the mock flips update_pending true as soon as the marker exists.
            org.json.JSONObject r = AppUpdateManager.install(ctx);
            check("F147 review: install() reaches commit while the dashboard echoes update_pending=true for the guard's own marker (ok=true)", r.optBoolean("ok", false));
            eq("F147 review: PackageInstaller session committed exactly once", 1, inst.commits.get());
            eq("F147 review: one session created, none abandoned", 0, inst.abandons.get());
            eq("F147 review: the session belongs to the app package", PKG, inst.sessionPackage);
            eq("F147 review: the verified APK bytes were copied into the session", APK_BYTES, inst.copied.toString("UTF-8"));
            check("F147 review: the busy probe ran before the marker, after the marker and before the commit (>= 3 probes)", dash.busyHits.get() >= 3);
            check("F147 review: the mock really reported update_pending=true with the guard's nonce during the re-checks (>= 2 times)", dash.pendingHits.get() >= 2);
            File marker = markerOf(files);
            check("F147 review: the install-pending marker stays after commit (cleared later by the receiver)", marker.isFile());
            if (marker.isFile()) {
                String m = new String(Files.readAllBytes(marker.toPath()), StandardCharsets.UTF_8).trim();
                markerAfter.set(m);
                check("F147 review: the marker holds a random 32-hex nonce", isHex32(m));
                eq("F147 review: the dashboard echoed that exact nonce as update_pending_id", m, dash.lastPendingId);
            }
            check("F100: the verified update files are deleted after the commit", !new File(new File(z0Dir(files), "updates"), "update.apk").exists() && !new File(new File(z0Dir(files), "updates"), "update.apk.verified").exists());
            check("F144: the old install outcome banner is cleared on a new install", !new File(new File(z0Dir(files), "run"), "app-update-install.json").exists());
            check("F147 review: success message tells Android is asking to confirm", r.optString("msg", "").contains("Android is asking you to confirm"));
            check("F147 review: success result carries ok=true and no busy flag", r.optBoolean("ok", false) && !r.has("busy"));

            // ---- second install while the marker is still pending (before the receiver clears it)
            int hitsAfterFirst = dash.busyHits.get();
            writeVerifiedUpdate(files); // files present again: the ONLY reason to refuse is the pending marker
            org.json.JSONObject r2 = AppUpdateManager.install(ctx);
            check("F147 review: a second install while the pending marker exists is refused (ok=false, busy=true)", !r2.optBoolean("ok", true) && r2.optBoolean("busy", false));
            check("F147 review: the second install names the already-pending install", r2.optString("msg", "").contains("already pending"));
            eq("F147 review: the second install did not commit another session", 1, inst.commits.get());
            eq("F147 review: the second install left the first install's marker untouched", markerAfter.get(), new String(Files.readAllBytes(marker.toPath()), StandardCharsets.UTF_8).trim());

            // ---- after the receiver clears the marker (final result) a new install is accepted again
            check("F147 review: clearing the pending marker (receiver final result) succeeds", marker.delete());
            org.json.JSONObject r3 = AppUpdateManager.install(ctx);
            check("F147 review: after the marker is cleared a fresh install commits again (ok=true)", r3.optBoolean("ok", false));
            eq("F147 review: the fresh install committed a second session", 2, inst.commits.get());
        });
    }

    static void testForeignKeyMarkerRefused() {
        withMock("foreign marker", (files, dash, ctx) -> {
            MockInstaller inst = ctx.pm.installer;
            File marker = markerOf(files);
            write(marker, "foreignnonce000\n");
            org.json.JSONObject r = AppUpdateManager.install(ctx);
            check("F147 review: a pre-existing pending marker (another install) is refused up front (ok=false, busy=true)", !r.optBoolean("ok", true) && r.optBoolean("busy", false));
            check("F147 review: the up-front pending refusal message says an install is already pending", r.optString("msg", "").contains("already pending"));
            eq("F147 review: the foreign marker is left untouched", "foreignnonce000", new String(Files.readAllBytes(marker.toPath()), StandardCharsets.UTF_8).trim());
            eq("F147 review: nothing was committed for the foreign pending marker", 0, inst.commits.get());
            eq("F147 review: the up-front refusal happens before any busy probe", 0, dash.busyHits.get());
            check("F147 review: the verified update files are kept for a later retry", new File(new File(z0Dir(files), "updates"), "update.apk").isFile());
        });
    }

    static void testWalletJobAfterMarkerWriteRefuses() {
        withMock("job after marker", (files, dash, ctx) -> {
            MockInstaller inst = ctx.pm.installer;
            dash.busyWhenPending = true; // idle before the marker, busy as soon as it exists
            org.json.JSONObject r = AppUpdateManager.install(ctx);
            check("F147 review: a wallet job that starts after the marker write refuses the install (ok=false, busy=true)", !r.optBoolean("ok", true) && r.optBoolean("busy", false));
            check("F147 review: the refusal names the wallet operation in progress", r.optString("msg", "").contains("wallet operation is in progress"));
            eq("F147 review: no PackageInstaller session is created when the post-marker re-check is busy", 0, inst.sessions.get());
            eq("F147 review: nothing is committed", 0, inst.commits.get());
            File marker = markerOf(files);
            check("F147 review: the guard's own marker is removed on the refusal", !marker.exists());
            check("F147 review: the verified update files are kept so the owner can retry without re-downloading", new File(new File(z0Dir(files), "updates"), "update.apk").isFile());
            check("F147 review: the post-marker re-check really asked the dashboard (>= 2 probes)", dash.busyHits.get() >= 2);
        });
    }

    static void testForeignNonceReplacingMarkerRefuses() {
        withMock("foreign nonce", (files, dash, ctx) -> {
            MockInstaller inst = ctx.pm.installer;
            dash.replaceMarkerOnPending = true; // the first re-check overwrites our marker with a foreign one
            org.json.JSONObject r = AppUpdateManager.install(ctx);
            check("F147 review: a foreign nonce echoed by /api/wallet/busy is not ignored as our own marker (ok=false, busy=true)", !r.optBoolean("ok", true) && r.optBoolean("busy", false));
            eq("F147 review: nothing is committed when our marker was replaced by a foreign install", 0, inst.commits.get());
            File marker = markerOf(files);
            check("F147 review: the foreign replacement marker is NOT deleted by the guard", marker.isFile());
            if (marker.isFile()) eq("F147 review: the foreign marker keeps its own nonce", "foreignnonce999", new String(Files.readAllBytes(marker.toPath()), StandardCharsets.UTF_8).trim());
        });
    }

    static void testMissingEchoedIdFailsClosed() {
        withMock("null pending id", (files, dash, ctx) -> {
            MockInstaller inst = ctx.pm.installer;
            dash.pendingIdNull = true; // a dashboard that reports update_pending without our nonce
            org.json.JSONObject r = AppUpdateManager.install(ctx);
            check("F147 review: update_pending=true without a matching echoed nonce is refused (fail closed)", !r.optBoolean("ok", true) && r.optBoolean("busy", false));
            eq("F147 review: nothing is committed on an unproven pending marker", 0, inst.commits.get());
            check("F147 review: the guard's own marker is released on the refusal", !markerOf(files).exists());
        });
    }

    static void testForeignPendingWithoutLocalMarkerRefused() {
        withMock("foreign pending", (files, dash, ctx) -> {
            MockInstaller inst = ctx.pm.installer;
            dash.forcePending = true; // the dashboard sees a pending marker that is not in our files dir
            org.json.JSONObject r = AppUpdateManager.install(ctx);
            check("F147 review: a dashboard-reported pending update before the marker write is refused (ok=false, busy=true)", !r.optBoolean("ok", true) && r.optBoolean("busy", false));
            eq("F147 review: the pre-marker refusal does not create a local marker", false, markerOf(files).exists());
            eq("F147 review: nothing is committed for the foreign pending report", 0, inst.commits.get());
            check("F147 review: the refusal happens on the very first busy probe", dash.busyHits.get() == 1);
        });
    }

    public static void main(String[] args) throws Exception {
        testOwnMarkerDoesNotBlock();
        testForeignKeyMarkerRefused();
        testWalletJobAfterMarkerWriteRefuses();
        testForeignNonceReplacingMarkerRefuses();
        testMissingEchoedIdFailsClosed();
        testForeignPendingWithoutLocalMarkerRefused();
        System.out.println();
        System.out.println("WP4InstallGuard tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
