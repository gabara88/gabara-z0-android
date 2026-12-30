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
     */
    static boolean statusHasBusyJob(String statusJson) {
        if (statusJson == null) return false;
        int i = statusJson.indexOf("\"busy_job\"");
        if (i < 0) return false;
        int c = statusJson.indexOf(':', i + 10);
        if (c < 0) return false;
        int p = c + 1;
        while (p < statusJson.length() && Character.isWhitespace(statusJson.charAt(p))) p++;
        if (p >= statusJson.length()) return false;
        return !statusJson.startsWith("null", p);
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
