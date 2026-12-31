package com.gabara.z0node;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;

/**
 * Host tests for the pure-Java WP4 update helpers (AppUpdate):
 *   F141/F148 — statusHasBusyJob() on the status and /api/wallet/busy shapes, including a
 *               create/restore wallet job holding the busy slot, and busyJsonUpdatePending();
 *   F144      — PackageInstaller outcome classification (installStatusName / installStatusText /
 *               installOutcomeJson) written to run/app-update-install.json;
 *   F100      — update.apk.verified parsing (6-line v3.1.0 manifest and 3-line legacy),
 *               deleteUpdateFiles() and cleanupInstalledUpdateFiles().
 * No Android imports, no device. Run with tests/host/run_java_tests.sh.
 */
public class WP4HelpersTest {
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

    static final String SHA = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    static void testBusyShapes() {
        eq("F141: status with busy_job+busy_name create is busy", true,
                AppUpdate.statusHasBusyJob("{\"busy_job\":3,\"busy_name\":\"create\"}"));
        eq("F141: status with busy_job+restore is busy", true,
                AppUpdate.statusHasBusyJob("{\"busy_job\":9,\"busy_name\":\"restore\",\"busy_stage\":\"starting\"}"));
        eq("F148: status with busy_job null is free", false,
                AppUpdate.statusHasBusyJob("{\"wallet\":{\"busy_job\":null,\"busy_name\":null}}"));
        eq("F148: busy probe shape busy=false is free", false,
                AppUpdate.statusHasBusyJob("{\"busy\":false,\"busy_job\":null,\"busy_name\":null,\"update_pending\":false}"));
        eq("F148: busy probe shape busy=true is busy", true,
                AppUpdate.statusHasBusyJob("{\"busy\":true,\"busy_job\":4,\"busy_name\":\"send\",\"update_pending\":false}"));
        eq("F148: probe with busy=true and no busy_job key is busy", true,
                AppUpdate.statusHasBusyJob("{\"busy\":true}"));
        eq("F148: empty/garbage is not busy (caller fails closed on unreadable bodies)", false,
                AppUpdate.statusHasBusyJob("{}") || AppUpdate.statusHasBusyJob("") || AppUpdate.statusHasBusyJob(null));
        eq("F147: probe update_pending=true detected", true,
                AppUpdate.busyJsonUpdatePending("{\"busy\":false,\"update_pending\":true}"));
        eq("F147: probe update_pending=false not flagged", false,
                AppUpdate.busyJsonUpdatePending("{\"busy\":false,\"update_pending\":false}"));
        // F147 review: the probe echoes the pending marker's nonce as update_pending_id.
        eq("F147: probe update_pending_id string parsed", "abc123",
                AppUpdate.busyJsonUpdatePendingId("{\"busy\":false,\"update_pending\":true,\"update_pending_id\":\"abc123\"}"));
        eq("F147: probe update_pending_id null -> empty (not our marker)", "",
                AppUpdate.busyJsonUpdatePendingId("{\"busy\":false,\"update_pending\":true,\"update_pending_id\":null}"));
        eq("F147: probe without update_pending_id -> empty (not our marker)", "",
                AppUpdate.busyJsonUpdatePendingId("{\"busy\":false,\"update_pending\":true}"));
        eq("F147: probe update_pending_id tolerates whitespace", "n-1",
                AppUpdate.busyJsonUpdatePendingId("{\"update_pending_id\" : \"n-1\" }"));
        eq("F147: probe update_pending_id is not confused by the shorter update_pending key", "",
                AppUpdate.busyJsonUpdatePendingId("{\"update_pending\":\"yes\"}"));
        eq("F147: probe update_pending_id null input -> empty", "", AppUpdate.busyJsonUpdatePendingId(null));
    }

    static void testInstallOutcome() {
        eq("F144: pending status name", "pending", AppUpdate.installStatusName(AppUpdate.INSTALL_STATUS_PENDING_USER_ACTION));
        eq("F144: success status name", "installed", AppUpdate.installStatusName(AppUpdate.INSTALL_STATUS_SUCCESS));
        eq("F144: aborted status name is cancelled", "cancelled", AppUpdate.installStatusName(AppUpdate.INSTALL_STATUS_FAILURE_ABORTED));
        eq("F144: blocked status name", "blocked", AppUpdate.installStatusName(AppUpdate.INSTALL_STATUS_FAILURE_BLOCKED));
        eq("F144: failure status name", "failed", AppUpdate.installStatusName(AppUpdate.INSTALL_STATUS_FAILURE));
        String j = AppUpdate.installOutcomeJson(AppUpdate.INSTALL_STATUS_FAILURE_ABORTED, "Installation aborted by user \"cancel\"\nline", 1700000000L);
        check("F144: outcome JSON ok=false for a cancel", j.contains("\"ok\":false") && j.contains("\"status\":3"));
        check("F144: outcome JSON names the cancelled status and time", j.contains("\"status_name\":\"cancelled\"") && j.contains("\"at\":1700000000"));
        check("F144: outcome JSON escapes quotes and newlines in the message", j.contains("\\\"cancel\\\"") && j.contains("\\nline") && !j.contains("user \"cancel\""));
        check("F144: outcome JSON carries a human text explanation", j.contains("\"text\":\"The update was not installed") && j.contains("cancelled or aborted"));
        String ok = AppUpdate.installOutcomeJson(AppUpdate.INSTALL_STATUS_SUCCESS, "", 1700000001L);
        check("F144: success outcome JSON ok=true installed", ok.contains("\"ok\":true") && ok.contains("\"status\":0") && ok.contains("\"status_name\":\"installed\""));
        String pend = AppUpdate.installOutcomeJson(AppUpdate.INSTALL_STATUS_PENDING_USER_ACTION, "android.intent.action.INSTALL_PACKAGE", 1700000002L);
        check("F144: pending outcome JSON ok=false but status_name pending", pend.contains("\"ok\":false") && pend.contains("\"status\":-1") && pend.contains("\"status_name\":\"pending\""));
        String fail = AppUpdate.installOutcomeJson(AppUpdate.INSTALL_STATUS_FAILURE_BLOCKED, "blocked by policy", 1700000003L);
        check("F144: blocked outcome explains why and includes the message", fail.contains("blocked") && fail.contains("blocked by policy") && fail.contains("\"ok\":false"));
        String nul = AppUpdate.installOutcomeJson(AppUpdate.INSTALL_STATUS_FAILURE, null, 1L);
        check("F144: null message becomes an empty JSON string", nul.contains("\"message\":\"\"") && nul.contains("\"ok\":false"));
    }

    static void testVerifiedManifestAndCleanup() throws Exception {
        AppUpdate.Verified v = AppUpdate.parseVerified(SHA + "\n34\n3.1.0\nhttps://github.com/o/r/releases/download/v3.1.0/a.apk\nhttps://github.com/o/r/releases/download/v3.1.0/a.apk.sha256\na.apk\n");
        check("F100: 6-line verified manifest parses", v != null && SHA.equals(v.sha256) && v.versionCode == 34 && "3.1.0".equals(v.versionName)
                && v.apkUrl.endsWith("/a.apk") && v.shaUrl.endsWith(".sha256") && "a.apk".equals(v.apkName));
        AppUpdate.Verified legacy = AppUpdate.parseVerified(SHA + "\n33\n3.0.3\n");
        check("F100: 3-line legacy verified manifest parses with empty URL fields", legacy != null && legacy.versionCode == 33 && legacy.apkUrl.isEmpty() && legacy.shaUrl.isEmpty() && legacy.apkName.isEmpty());
        check("F100: invalid sha rejected", AppUpdate.parseVerified("zz\n33\n3.0.3\n") == null);
        check("F100: non-numeric versionCode rejected", AppUpdate.parseVerified(SHA + "\nxyz\n3.0.3\n") == null);
        check("F100: short manifest rejected", AppUpdate.parseVerified(SHA + "\n") == null && AppUpdate.parseVerified(null) == null);

        File dir = new File(System.getProperty("java.io.tmpdir"), "z0-wp4-updates-" + System.nanoTime());
        dir.mkdirs();
        File apk = new File(dir, "update.apk");
        File ver = new File(dir, "update.apk.verified");
        File tmp = new File(dir, "update.apk.tmp");
        write(apk, "apk");
        write(ver, SHA + "\n34\n3.1.0\n");
        write(tmp, "tmp");
        eq("F100: cleanup with installed 33 < verified 34 keeps the verified files", 0, AppUpdate.cleanupInstalledUpdateFiles(dir, 33));
        check("F100: files still present when the update is not installed yet", apk.isFile() && ver.isFile());
        eq("F100: cleanup with installed 34 >= verified 34 deletes update.apk, .verified and .tmp", 3, AppUpdate.cleanupInstalledUpdateFiles(dir, 34));
        check("F100: update directory is empty after cleanup", !apk.exists() && !ver.exists() && !tmp.exists());
        write(ver, "garbage");
        write(apk, "apk");
        eq("F100: an unreadable verified manifest is cleaned on service start", 2, AppUpdate.cleanupInstalledUpdateFiles(dir, 1));
        check("F100: invalid manifest files removed", !apk.exists() && !ver.exists());
        write(apk, "x");
        write(ver, "y");
        write(tmp, "z");
        eq("F100: deleteUpdateFiles removes all three update files", 3, AppUpdate.deleteUpdateFiles(dir));
        eq("F100: deleteUpdateFiles on an empty directory returns 0", 0, AppUpdate.deleteUpdateFiles(dir));
        deleteTree(dir);
    }

    static void write(File f, String s) throws Exception {
        try (FileOutputStream os = new FileOutputStream(f)) {
            os.write(s.getBytes(StandardCharsets.UTF_8));
        }
    }

    static void deleteTree(File f) {
        File[] kids = f.listFiles();
        if (kids != null) {
            for (File k : kids) {
                deleteTree(k);
            }
        }
        f.delete();
    }

    public static void main(String[] args) throws Exception {
        testBusyShapes();
        testInstallOutcome();
        testVerifiedManifestAndCleanup();
        System.out.println();
        System.out.println("WP4Helpers tests: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
