package com.gabara.z0node;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;

/**
 * v3.2.0 Phase 1: minimal loopback HTTP JSON client for the isolated watch-only scanner.
 *
 * <ul>
 *   <li>z0d local RPC on 127.0.0.1:9930 (data/rpc-token) — getinfo, getheaders, getstakinginfo;</li>
 *   <li>z0-wallet-rpc watch-only on 127.0.0.1:9941 (run/watch-rpc-token) — refresh, get_height,
 *       get_balance, get_transfers, get_reward_account.</li>
 * </ul>
 *
 * java.io / java.net only (host-testable against a loopback java.net.HttpServer stub). Bodies and
 * bearer tokens are never logged, returned in errors or included in exception text. Reads are
 * bounded (16 MiB): a larger reply fails closed (null) instead of being truncated and summed.
 */
final class WatchRpcClient {
    private WatchRpcClient() {
    }

    static final int MAX_RESPONSE_BYTES = 16 * 1024 * 1024;
    static final int CONNECT_TIMEOUT_MS = 1500;
    static final int RPC_TIMEOUT_MS = 4500;
    static final int WALLET_READ_TIMEOUT_MS = 30000;
    /** First catch-up from the birthday can take minutes: refresh is never cut short. */
    static final int REFRESH_TIMEOUT_MS = 15 * 60 * 1000;
    static final int Z0D_PORT = 9930;
    static final int WATCH_RPC_PORT = 9941;

    /** Read a small token file bounded (up to 4 KiB), trimmed; "" on any failure. */
    static String readToken(File f) {
        if (f == null || !f.isFile()) return "";
        try (FileInputStream in = new FileInputStream(f)) {
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            byte[] buf = new byte[512];
            int r;
            while ((r = in.read(buf)) > 0) {
                bo.write(buf, 0, r);
                if (bo.size() > 4096) return "";
            }
            return new String(bo.toByteArray(), StandardCharsets.UTF_8).trim();
        } catch (Throwable t) {
            return "";
        }
    }

    /** A usable bearer token: at least 16 visible characters, no whitespace or control chars. */
    static boolean isUsableToken(String t) {
        if (t == null || t.length() < 16 || t.length() > 512) return false;
        for (int i = 0; i < t.length(); i++) {
            char c = t.charAt(i);
            if (c <= 0x20 || c >= 0x7f) return false;
        }
        return true;
    }

    /** Request body {"method":...,"params":...}; the method name is restricted to [a-z_]. */
    static String requestBody(String method, String paramsJson) {
        String m = method == null ? "" : method;
        StringBuilder sb = new StringBuilder("{\"method\":\"");
        for (int i = 0; i < m.length(); i++) {
            char c = m.charAt(i);
            if (c >= 'a' && c <= 'z') sb.append(c);
            else if (c == '_') sb.append(c);
            else throw new IllegalArgumentException("invalid RPC method name");
        }
        sb.append("\",\"params\":");
        sb.append(paramsJson == null || paramsJson.isEmpty() ? "{}" : paramsJson);
        sb.append('}');
        return sb.toString();
    }

    /**
     * POST one JSON-RPC request to http://127.0.0.1:&lt;port&gt;/ with the bearer token. Returns
     * the response body text for a 2xx reply within the bound, else null. Never logs the request,
     * the token or the reply.
     */
    static String post(int port, String bearer, String method, String paramsJson, int connectMs, int readMs) {
        HttpURLConnection c = null;
        try {
            if (!isUsableToken(bearer)) return null;
            byte[] body = requestBody(method, paramsJson).getBytes(StandardCharsets.UTF_8);
            c = (HttpURLConnection) new URL("http://127.0.0.1:" + port + "/").openConnection();
            c.setConnectTimeout(connectMs > 0 ? connectMs : CONNECT_TIMEOUT_MS);
            c.setReadTimeout(readMs > 0 ? readMs : RPC_TIMEOUT_MS);
            c.setRequestMethod("POST");
            c.setDoOutput(true);
            c.setUseCaches(false);
            c.setRequestProperty("Content-Type", "application/json");
            c.setRequestProperty("Accept", "application/json");
            c.setRequestProperty("Authorization", "Bearer " + bearer);
            c.setRequestProperty("Connection", "close");
            c.setFixedLengthStreamingMode(body.length);
            try (OutputStream os = c.getOutputStream()) {
                os.write(body);
                os.flush();
            }
            int code = c.getResponseCode();
            InputStream in = code / 100 == 2 ? c.getInputStream() : c.getErrorStream();
            ByteArrayOutputStream bo = new ByteArrayOutputStream();
            if (in != null) {
                try {
                    byte[] buf = new byte[8192];
                    int r;
                    while ((r = in.read(buf)) > 0) {
                        bo.write(buf, 0, r);
                        if (bo.size() > MAX_RESPONSE_BYTES) return null; // too large: fail closed
                    }
                } finally {
                    try {
                        in.close();
                    } catch (Throwable ignored) {
                    }
                }
            }
            if (code / 100 != 2) return null;
            return new String(bo.toByteArray(), StandardCharsets.UTF_8);
        } catch (Throwable t) {
            return null;
        } finally {
            if (c != null) {
                try {
                    c.disconnect();
                } catch (Throwable ignored) {
                }
            }
        }
    }

    /** True when a TCP connection to 127.0.0.1:port is accepted within timeoutMs. */
    static boolean portOpen(int port, int timeoutMs) {
        Socket s = new Socket();
        try {
            s.connect(new InetSocketAddress("127.0.0.1", port), timeoutMs);
            return true;
        } catch (Throwable t) {
            return false;
        } finally {
            try {
                s.close();
            } catch (Throwable ignored) {
            }
        }
    }

    /** Random lowercase hex (SecureRandom). */
    static String randomHex(int bytes) {
        byte[] b = new byte[bytes];
        new SecureRandom().nextBytes(b);
        return WatchPolicy.hexLower(b);
    }

    /**
     * Write a private file atomically: unique temp file in the same directory, owner-only
     * permissions (best effort on Android's app-private storage), fsync, rename over the target.
     * Returns false on any failure (the temp file is removed).
     */
    static boolean writePrivate(File target, byte[] content) {
        if (target == null || content == null) return false;
        File dir = target.getParentFile();
        if (dir != null && !dir.isDirectory() && !dir.mkdirs()) return false;
        File tmp = new File(dir, target.getName() + ".tmp-" + randomHex(4));
        try {
            try (FileOutputStream os = new FileOutputStream(tmp)) {
                os.write(content);
                os.flush();
                try {
                    os.getFD().sync();
                } catch (Throwable ignored) {
                }
            }
            try {
                tmp.setReadable(false, false);
                tmp.setReadable(true, true);
                tmp.setWritable(false, false);
                tmp.setWritable(true, true);
            } catch (Throwable ignored) {
            }
            if (target.exists() && !target.delete()) {
                // A reader holding the old file does not block the rename on Android/Linux.
            }
            if (!tmp.renameTo(target)) {
                tmp.delete();
                return false;
            }
            return true;
        } catch (Throwable t) {
            try {
                tmp.delete();
            } catch (Throwable ignored) {
            }
            return false;
        }
    }

    static boolean writePrivate(File target, String text) {
        return writePrivate(target, (text == null ? "" : text).getBytes(StandardCharsets.UTF_8));
    }

    /** Atomically write a text file with the given temp suffix (snapshot/checkpoint pattern). */
    static boolean writeAtomicTmp(File target, String text, String tmpName) {
        if (target == null || text == null) return false;
        File dir = target.getParentFile();
        if (dir != null && !dir.isDirectory() && !dir.mkdirs()) return false;
        File tmp = new File(dir, tmpName == null ? target.getName() + ".tmp" : tmpName);
        try {
            try (FileOutputStream os = new FileOutputStream(tmp)) {
                os.write(text.getBytes(StandardCharsets.UTF_8));
                os.flush();
                try {
                    os.getFD().sync();
                } catch (Throwable ignored) {
                }
            }
            try {
                tmp.setReadable(false, false);
                tmp.setReadable(true, true);
                tmp.setWritable(false, false);
                tmp.setWritable(true, true);
            } catch (Throwable ignored) {
            }
            if (target.exists()) target.delete();
            if (!tmp.renameTo(target)) {
                tmp.delete();
                return false;
            }
            return true;
        } catch (Throwable t) {
            try {
                tmp.delete();
            } catch (Throwable ignored) {
            }
            return false;
        }
    }
}
