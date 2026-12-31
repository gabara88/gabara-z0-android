package com.gabara.z0node;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Locale;

/**
 * Pure-Java helpers for Gabara application updates (no Android imports, host-testable).
 *
 * The dashboard only downloads an update from the configured GitHub Releases repository (the
 * project repository gabara88/gabara-z0-android by default, or a custom one); AppUpdateManager
 * additionally verifies the SHA-256 checksum, the package name (com.gabara.z0node) and the
 * signing identity before Android is asked to install it.
 */
final class AppUpdate {
    private AppUpdate() {
    }

    static final long MAX_APK_BYTES = 250L * 1024L * 1024L; // 250 MB safety cap
    static final long MAX_CHECKSUM_BYTES = 64L * 1024L;

    /** Lower-case hex SHA-256 of a byte array. */
    static String sha256Hex(byte[] data) {
        try {
            MessageDigest md = MessageDigest.getInstance("SHA-256");
            return hex(md.digest(data));
        } catch (Exception e) {
            throw new IllegalStateException("SHA-256 is not available", e);
        }
    }

    /** Lower-case hex SHA-256 of a file (streamed). */
    static String sha256Hex(File f) throws IOException {
        try {
            MessageDigest md = MessageDigest.getInstance("SHA-256");
            byte[] buf = new byte[1 << 16];
            try (FileInputStream in = new FileInputStream(f)) {
                int r;
                while ((r = in.read(buf)) > 0) md.update(buf, 0, r);
            }
            return hex(md.digest());
        } catch (IOException e) {
            throw e;
        } catch (Exception e) {
            throw new IllegalStateException("SHA-256 is not available", e);
        }
    }

    private static String hex(byte[] b) {
        char[] h = "0123456789abcdef".toCharArray();
        StringBuilder sb = new StringBuilder(b.length * 2);
        for (byte x : b) {
            sb.append(h[(x >> 4) & 0xf]).append(h[x & 0xf]);
        }
        return sb.toString();
    }

    static boolean isSha256Hex(String s) {
        if (s == null || s.length() != 64) return false;
        for (int i = 0; i < 64; i++) {
            char c = s.charAt(i);
            boolean ok = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
            if (!ok) return false;
        }
        return true;
    }

    /** A newer candidate versionCode is required: equal or lower codes are downgrades/rewrites. */
    static boolean isNewerVersionCode(long candidate, long installed) {
        return candidate > installed;
    }

    /** Same non-empty set of signing certificate SHA-256 hashes, independent of order. */
    static boolean sameCertSet(List<String> a, List<String> b) {
        if (a == null || b == null || a.isEmpty() || b.isEmpty() || a.size() != b.size()) return false;
        List<String> sa = new ArrayList<>(a);
        List<String> sb = new ArrayList<>(b);
        Collections.sort(sa);
        Collections.sort(sb);
        return sa.equals(sb);
    }

    /**
     * True when the dashboard status JSON reports an active wallet operation (wallet.busy_job
     * not null). Used by the native install path so an update is never installed while a wallet
     * operation is running, even if the UI state is stale.
     * WP4 F148: also understands the tiny /api/wallet/busy probe shape ({"busy":true|false,
     * "busy_job":N|null,...}): busy_job decides when present, otherwise "busy":true counts.
     */
    static boolean statusHasBusyJob(String statusJson) {
        if (statusJson == null) return false;
        int i = statusJson.indexOf("\"busy_job\"");
        if (i >= 0) {
            int c = statusJson.indexOf(':', i + 10);
            if (c < 0) return false;
            int p = c + 1;
            while (p < statusJson.length() && Character.isWhitespace(statusJson.charAt(p))) p++;
            if (p >= statusJson.length()) return false;
            return !statusJson.startsWith("null", p);
        }
        int b = statusJson.indexOf("\"busy\"");
        if (b < 0) return false;
        int c = statusJson.indexOf(':', b + 6);
        if (c < 0) return false;
        int p = c + 1;
        while (p < statusJson.length() && Character.isWhitespace(statusJson.charAt(p))) p++;
        return statusJson.startsWith("true", p);
    }

    /** WP4 F147: the tiny /api/wallet/busy probe also reports a pending app update. */
    static boolean busyJsonUpdatePending(String busyJson) {
        if (busyJson == null) return false;
        int i = busyJson.indexOf("\"update_pending\"");
        if (i < 0) return false;
        int c = busyJson.indexOf(':', i + 16);
        if (c < 0) return false;
        int p = c + 1;
        while (p < busyJson.length() && Character.isWhitespace(busyJson.charAt(p))) p++;
        return busyJson.startsWith("true", p);
    }

    /**
     * WP4 F147 review: the nonce the dashboard echoes as "update_pending_id" in
     * /api/wallet/busy (the content of run/update.pending written by the install guard), or ""
     * when the field is absent, null or not a string. The guard ignores update_pending only when
     * this equals the nonce it wrote itself; any other value (or "") is a foreign/concurrent
     * pending marker and stays a refusal.
     */
    static String busyJsonUpdatePendingId(String busyJson) {
        if (busyJson == null) return "";
        int i = busyJson.indexOf("\"update_pending_id\"");
        if (i < 0) return "";
        int c = busyJson.indexOf(':', i + 19);
        if (c < 0) return "";
        int p = c + 1;
        while (p < busyJson.length() && Character.isWhitespace(busyJson.charAt(p))) p++;
        if (p >= busyJson.length() || busyJson.charAt(p) != '"') return "";
        int e = busyJson.indexOf('"', p + 1);
        if (e < 0) return "";
        return busyJson.substring(p + 1, e);
    }

    // ---- WP4 F144: Android PackageInstaller result outcome (run/app-update-install.json) ----
    // Values mirror android.content.pm.PackageInstaller (kept here so this class stays free of
    // Android imports and host-testable).
    static final int INSTALL_STATUS_PENDING_USER_ACTION = -1;
    static final int INSTALL_STATUS_SUCCESS = 0;
    static final int INSTALL_STATUS_FAILURE = 1;
    static final int INSTALL_STATUS_FAILURE_BLOCKED = 2;
    static final int INSTALL_STATUS_FAILURE_ABORTED = 3;
    static final int INSTALL_STATUS_FAILURE_INVALID = 4;
    static final int INSTALL_STATUS_FAILURE_CONFLICT = 5;
    static final int INSTALL_STATUS_FAILURE_STORAGE = 6;
    static final int INSTALL_STATUS_FAILURE_INCOMPATIBLE = 7;
    static final int INSTALL_STATUS_FAILURE_TIMEOUT = 8;

    /** Short machine-readable name of a PackageInstaller status code. */
    static String installStatusName(int status) {
        switch (status) {
            case INSTALL_STATUS_SUCCESS: return "installed";
            case INSTALL_STATUS_PENDING_USER_ACTION: return "pending";
            case INSTALL_STATUS_FAILURE_BLOCKED: return "blocked";
            case INSTALL_STATUS_FAILURE_ABORTED: return "cancelled";
            case INSTALL_STATUS_FAILURE_INVALID: return "invalid";
            case INSTALL_STATUS_FAILURE_CONFLICT: return "conflict";
            case INSTALL_STATUS_FAILURE_STORAGE: return "storage";
            case INSTALL_STATUS_FAILURE_INCOMPATIBLE: return "incompatible";
            case INSTALL_STATUS_FAILURE_TIMEOUT: return "timeout";
            case INSTALL_STATUS_FAILURE: return "failed";
            default: return status < 0 ? "pending" : "failed";
        }
    }

    /** Owner-facing explanation of an install result (used by the dashboard banner). */
    static String installStatusText(int status, String message) {
        String m = message == null || message.equals("null") ? "" : message.trim();
        String base;
        switch (status) {
            case INSTALL_STATUS_SUCCESS: base = "The update was installed."; break;
            case INSTALL_STATUS_PENDING_USER_ACTION: base = "Android's install confirmation is open."; break;
            case INSTALL_STATUS_FAILURE_ABORTED: base = "The update was not installed — cancelled or aborted before completion."; break;
            case INSTALL_STATUS_FAILURE_BLOCKED: base = "The update was not installed — Android blocked it (check device policy / unknown-sources permission)."; break;
            case INSTALL_STATUS_FAILURE_INVALID: base = "The update was not installed — Android rejected the package as invalid."; break;
            case INSTALL_STATUS_FAILURE_CONFLICT: base = "The update was not installed — package conflict with the installed app."; break;
            case INSTALL_STATUS_FAILURE_STORAGE: base = "The update was not installed — storage problem while installing."; break;
            case INSTALL_STATUS_FAILURE_INCOMPATIBLE: base = "The update was not installed — incompatible with this device or Android version."; break;
            case INSTALL_STATUS_FAILURE_TIMEOUT: base = "The update was not installed — the install timed out."; break;
            default: base = "The update was not installed — Android reported an install failure."; break;
        }
        if (status == INSTALL_STATUS_SUCCESS) return base;
        return m.isEmpty() ? base : base + " (" + (m.length() > 180 ? m.substring(0, 180) + "…" : m) + ")";
    }

    /** JSON string literal (quoted, with control characters escaped). */
    static String jsonString(String s) {
        if (s == null) s = "";
        StringBuilder sb = new StringBuilder(s.length() + 2);
        sb.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '"') sb.append("\\\"");
            else if (c == '\\') sb.append("\\\\");
            else if (c == '\n') sb.append("\\n");
            else if (c == '\r') sb.append("\\r");
            else if (c == '\t') sb.append("\\t");
            else if (c < 0x20 || c == 0x2028 || c == 0x2029) sb.append(String.format(Locale.ROOT, "\\u%04x", (int) c));
            else sb.append(c);
        }
        sb.append('"');
        return sb.toString();
    }

    /** WP4 F144: the JSON written to run/app-update-install.json for one PackageInstaller result. */
    static String installOutcomeJson(int status, String message, long atSecs) {
        String msg = message == null || message.equals("null") ? "" : message.trim();
        return "{\"ok\":" + (status == INSTALL_STATUS_SUCCESS)
                + ",\"status\":" + status
                + ",\"status_name\":" + jsonString(installStatusName(status))
                + ",\"message\":" + jsonString(msg)
                + ",\"text\":" + jsonString(installStatusText(status, msg))
                + ",\"at\":" + atSecs + "}";
    }

    // ---- WP4 F100: verified update manifest (update.apk.verified) and cleanup ----

    /** Parsed update.apk.verified: line 1 sha256, line 2 versionCode, line 3 versionName,
     *  line 4 apkUrl, line 5 shaUrl, line 6 apkName (lines 4-6 were added in v3.1.0 and may be
     *  absent in files written by older versions). */
    static final class Verified {
        String sha256 = "";
        long versionCode = -1;
        String versionName = "";
        String apkUrl = "";
        String shaUrl = "";
        String apkName = "";
    }

    static Verified parseVerified(String text) {
        if (text == null) return null;
        String[] lines = text.split("\\r?\\n", -1);
        if (lines.length < 2) return null;
        Verified v = new Verified();
        v.sha256 = lines[0].trim();
        if (!isSha256Hex(v.sha256)) return null;
        try {
            v.versionCode = Long.parseLong(lines[1].trim());
        } catch (NumberFormatException e) {
            return null;
        }
        if (v.versionCode <= 0) return null;
        v.versionName = lines.length > 2 ? lines[2].trim() : "";
        v.apkUrl = lines.length > 3 ? lines[3].trim() : "";
        v.shaUrl = lines.length > 4 ? lines[4].trim() : "";
        v.apkName = lines.length > 5 ? lines[5].trim() : "";
        return v;
    }

    /**
     * WP4 F100: delete the verified update files (update.apk, update.apk.verified,
     * update.apk.tmp) from the updates directory. Returns how many files were removed.
     */
    static int deleteUpdateFiles(File updatesDir) {
        if (updatesDir == null) return 0;
        int n = 0;
        for (String name : new String[]{"update.apk", "update.apk.verified", "update.apk.tmp"}) {
            File f = new File(updatesDir, name);
            if (f.isFile() && f.delete()) n++;
        }
        return n;
    }

    /**
     * WP4 F100: called when the node service starts. Deletes leftover verified update files when
     * the installed versionCode already reached the versionCode recorded in update.apk.verified
     * (the update happened, or the recorded file is unusable). Returns files removed.
     */
    static int cleanupInstalledUpdateFiles(File updatesDir, long installedVersionCode) {
        if (updatesDir == null) return 0;
        File ver = new File(updatesDir, "update.apk.verified");
        if (!ver.isFile()) return 0;
        Verified v = null;
        try {
            v = parseVerified(new String(java.nio.file.Files.readAllBytes(ver.toPath()), java.nio.charset.StandardCharsets.UTF_8));
        } catch (Throwable ignored) {
        }
        if (v == null || installedVersionCode >= v.versionCode) return deleteUpdateFiles(updatesDir);
        return 0;
    }

    /**
     * Extract the SHA-256 for {@code fileName} from a GitHub release checksum asset. Accepted
     * formats: a bare hash ({@code <apk>.sha256} with one line), GNU sha256sum lines
     * ("&lt;hash&gt;  &lt;name&gt;" or "&lt;hash&gt; *&lt;name&gt;") and multi-line SHA256SUMS files. Returns
     * lower-case hex or null when no unambiguous hash for the file is present. When the asset is
     * a multi-entry list and the APK is not listed, null is returned (never a wrong hash).
     */
    static String parseChecksum(String text, String fileName) {
        if (text == null) return null;
        String want = fileName == null ? "" : baseName(fileName);
        String bare = null;
        int bareCount = 0;
        int namedCount = 0;
        for (String line : text.split("\\r?\\n")) {
            String s = line.trim();
            if (s.isEmpty() || s.startsWith("#")) continue;
            String[] parts = s.split("\\s+");
            if (parts.length == 0) continue;
            String h = parts[0].toLowerCase(Locale.ROOT);
            if (!isSha256Hex(h)) continue;
            if (parts.length == 1) {
                // bare hash line (a single-line "<apk>.sha256" sidecar)
                bare = h;
                bareCount++;
                continue;
            }
            namedCount++;
            String name = parts[1];
            if (name.startsWith("*")) name = name.substring(1);
            name = baseName(name);
            if (!want.isEmpty() && name.equals(want)) return h;
        }
        // A sidecar that is only a bare hash is accepted for the downloaded APK; a named list
        // that does not mention the APK is rejected (never verify against a different file's hash).
        if (bareCount == 1 && namedCount == 0) return bare;
        return null;
    }

    private static String baseName(String p) {
        String s = p == null ? "" : p.trim();
        int i = Math.max(s.lastIndexOf('/'), s.lastIndexOf('\\'));
        return i >= 0 ? s.substring(i + 1) : s;
    }

    /** Safe APK file name for the local update file (never a path). */
    static String safeApkName(String name) {
        String n = baseName(name);
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < n.length() && sb.length() < 80; i++) {
            char c = n.charAt(i);
            if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '.' || c == '_' || c == '-') sb.append(c);
        }
        String out = sb.toString();
        if (!out.toLowerCase(Locale.ROOT).endsWith(".apk")) return "update.apk";
        return out;
    }

    /**
     * Only GitHub release/download hosts are accepted for update downloads: https only, no
     * userinfo, no custom ports, and the host must be github.com or a GitHub content host.
     */
    static boolean isAllowedUpdateUrl(String url) {
        if (url == null) return false;
        String u = url.trim();
        if (!u.startsWith("https://")) return false;
        if (u.indexOf('@') >= 0 || u.indexOf(' ') >= 0 || u.indexOf('\n') >= 0 || u.indexOf('\r') >= 0) return false;
        String rest = u.substring("https://".length());
        int slash = rest.indexOf('/');
        String host = (slash < 0 ? rest : rest.substring(0, slash)).toLowerCase(Locale.ROOT);
        int colon = host.indexOf(':');
        if (colon >= 0) return false; // no custom ports
        if (host.equals("github.com") || host.equals("api.github.com") || host.equals("objects.githubusercontent.com") || host.equals("release-assets.githubusercontent.com") || host.equals("raw.githubusercontent.com")) return true;
        // GitHub asset downloads redirect to <something>.githubusercontent.com style hosts
        return host.endsWith(".githubusercontent.com") && host.length() > ".githubusercontent.com".length() + 1 && !host.startsWith(".") && host.indexOf("..") < 0;
    }
}
