package com.gabara.z0node;

import android.content.Context;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyPermanentlyInvalidatedException;
import android.security.keystore.KeyProperties;
import android.util.Base64;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;
import java.security.Key;
import java.security.KeyStore;
import java.security.SecureRandom;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Keystore-backed wrapping of the sealed live-balance view material (v3.2.0).
 *
 * v3.2.0 Phase 1 wiring: {@code Z0Native.watchEnrol} seals the watch-wallet passphrase envelope
 * {@code {"v":1,"kind":"watch-wallet-passphrase","pass":"<64 hex>","identity":"<z0w1:…>",
 * "fingerprint":"…"}} written by the bridge; {@code WatchMonitor} opens it to spawn the isolated
 * watch-only {@code z0-wallet-rpc} and wipes it on opt-out or identity mismatch. The envelope
 * decrypts only the read-only watch-only wallet (full view key, no spending keys), never the
 * signing wallet.
 *
 * The view material (the watch material imported for read-only locked-wallet monitoring) is
 * NEVER written in plaintext to disk, logs, SharedPreferences, notifications or backups. It is
 * encrypted with an AES-256-GCM key held in the Android Keystore (hardware-backed where the
 * device has a TEE / StrongBox) whose key material never leaves the Keystore, and only the
 * nonce + ciphertext are stored in the app-private file files/z0/run/watch.sealed:
 *
 *   "w1:&lt;base64 iv&gt;:&lt;base64 ciphertext&gt;"
 *
 * - Key alias: {@link #alias()} ("gabara_z0_watch_v1"), AES-256-GCM, not user-auth-bound
 *   ({@code setUserAuthenticationRequired(false)}): a reliable Keystore-backed wrapping key for
 *   continuous read-only monitoring, so it works without a fresh device-credential prompt.
 * - Every seal() uses a fresh random 12-byte IV from SecureRandom and a 128-bit GCM tag;
 *   random IVs are required, so the key is generated with setRandomizedEncryptionRequired(false)
 *   to allow that caller-supplied IV.
 * - Atomic write (temp file + rename, owner-only permissions), mirroring WalletVault.
 * - open() returns null for a missing, corrupt, tampered or invalidated file/key; it never
 *   throws for those cases. The caller owns and wipes the returned array.
 * - wipe() deletes the sealed file (and any temp file) and the Keystore alias; called on
 *   opt-out or identity change. It never throws.
 * - The sealed file is deliberately NOT part of BackupZip: the view material stays on this
 *   device and never enters an export.
 *
 * AndroidKeyStore material cannot be exercised on a host JDK: this class is compile-checked
 * against android.jar and the seal/open round trip and Keystore behaviour are device
 * verification items.
 */
final class ViewVault {
    private static final String KEYSTORE = "AndroidKeyStore";
    private static final String ALIAS = "gabara_z0_watch_v1";
    private static final String PREFIX = "w1:";
    private static final String TRANSFORM = "AES/GCM/NoPadding";
    private static final int KEY_BITS = 256;
    private static final int IV_BYTES = 12;
    private static final int TAG_BITS = 128;
    private static final int MAX_PLAINTEXT_BYTES = 64 * 1024;
    private static final int MAX_SEALED_BYTES = 128 * 1024;
    private static final SecureRandom RNG = new SecureRandom();

    private ViewVault() {
    }

    /** Keystore alias of the wrapping key: "gabara_z0_watch_v1". */
    static String alias() {
        return ALIAS;
    }

    /** The sealed view-material file: files/z0/run/watch.sealed (app-private). */
    static File file(Context c) {
        return new File(new File(c.getFilesDir(), "z0/run"), "watch.sealed");
    }

    /** True when a sealed view-material file with a plausible size exists. */
    static boolean has(Context c) {
        try {
            File f = file(c);
            return f.isFile() && f.length() > PREFIX.length() + 8;
        } catch (Throwable t) {
            return false;
        }
    }

    /**
     * Encrypt the view material with the Keystore wrapping key and write
     * "w1:&lt;iv&gt;:&lt;ct&gt;" atomically (owner-only). Never logs the plaintext.
     */
    static void seal(Context c, byte[] plaintext) throws Exception {
        if (c == null) throw new IllegalArgumentException("missing context");
        if (plaintext == null || plaintext.length == 0) throw new IllegalArgumentException("empty view material");
        if (plaintext.length > MAX_PLAINTEXT_BYTES) throw new IllegalArgumentException("view material too large");
        SecretKey k = key(true);
        byte[] iv = freshIv();
        Cipher cipher = Cipher.getInstance(TRANSFORM);
        try {
            cipher.init(Cipher.ENCRYPT_MODE, k, new GCMParameterSpec(TAG_BITS, iv));
        } catch (KeyPermanentlyInvalidatedException e) {
            // Stale alias from an earlier Keystore reset: replace the key once and retry with a
            // fresh IV. The plaintext is not touched until the new cipher is ready.
            deleteAlias();
            k = key(true);
            iv = freshIv();
            cipher = Cipher.getInstance(TRANSFORM);
            cipher.init(Cipher.ENCRYPT_MODE, k, new GCMParameterSpec(TAG_BITS, iv));
        }
        byte[] ct = cipher.doFinal(plaintext);
        String line = PREFIX + Base64.encodeToString(iv, Base64.NO_WRAP) + ":" + Base64.encodeToString(ct, Base64.NO_WRAP);
        writeAtomic(file(c), line);
    }

    /**
     * Decrypt the sealed view material. Returns null when the file is missing, malformed,
     * tampered (GCM tag mismatch), or the wrapping key is missing/invalidated. The caller owns
     * the returned array and should wipe it after use.
     */
    static byte[] open(Context c) throws Exception {
        if (c == null) return null;
        File f = file(c);
        if (!f.isFile()) return null;
        String s;
        try {
            s = read(f);
        } catch (Exception e) {
            return null;
        }
        if (!s.startsWith(PREFIX)) return null;
        String[] p = s.substring(PREFIX.length()).split(":", -1);
        if (p.length != 2) return null;
        byte[] iv;
        byte[] ct;
        try {
            iv = Base64.decode(p[0], Base64.NO_WRAP);
            ct = Base64.decode(p[1], Base64.NO_WRAP);
        } catch (Exception e) {
            return null;
        }
        if (iv.length != IV_BYTES || ct.length <= TAG_BITS / 8) return null;
        SecretKey k;
        try {
            k = key(false);
        } catch (Exception e) {
            // Unloadable/invalidated Keystore key: no usable seal.
            return null;
        }
        if (k == null) return null;
        try {
            Cipher cipher = Cipher.getInstance(TRANSFORM);
            cipher.init(Cipher.DECRYPT_MODE, k, new GCMParameterSpec(TAG_BITS, iv));
            return cipher.doFinal(ct);
        } catch (Throwable t) {
            // AEADBadTagException (corrupt/tampered), invalidated key or any Keystore failure:
            // there is no usable plaintext; never log the exception payload.
            return null;
        }
    }

    /**
     * Delete the sealed file (and any temp file) and the Keystore wrapping key. Called on
     * opt-out or identity change. Never throws.
     */
    static void wipe(Context c) {
        try {
            if (c != null) {
                File f = file(c);
                if (f.exists()) f.delete();
                File dir = f.getParentFile();
                if (dir != null) {
                    File tmp = new File(dir, f.getName() + ".new");
                    if (tmp.exists()) tmp.delete();
                }
            }
        } catch (Throwable ignored) {
        }
        deleteAlias();
    }

    private static byte[] freshIv() {
        byte[] iv = new byte[IV_BYTES];
        RNG.nextBytes(iv);
        return iv;
    }

    /** Get (or, when create is true, generate) the AES-256-GCM Keystore wrapping key. */
    private static SecretKey key(boolean create) throws Exception {
        KeyStore ks = KeyStore.getInstance(KEYSTORE);
        ks.load(null);
        if (ks.containsAlias(ALIAS)) {
            try {
                Key k = ks.getKey(ALIAS, null);
                if (k instanceof SecretKey) return (SecretKey) k;
            } catch (Exception e) {
                if (!create) throw e;
            }
            if (!create) return null;
            // Alias exists but holds no usable SecretKey: replace it only when creating.
            deleteAlias();
        }
        if (!create) return null;
        KeyGenParameterSpec.Builder b = new KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(KEY_BITS)
                // seal() supplies a fresh SecureRandom 12-byte IV for every encryption; the
                // Keystore default (randomized encryption required) would reject caller IVs.
                .setRandomizedEncryptionRequired(false)
                .setUserAuthenticationRequired(false);
        KeyGenerator kg = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE);
        kg.init(b.build());
        return kg.generateKey();
    }

    private static void deleteAlias() {
        try {
            KeyStore ks = KeyStore.getInstance(KEYSTORE);
            ks.load(null);
            if (ks.containsAlias(ALIAS)) ks.deleteEntry(ALIAS);
        } catch (Throwable ignored) {
        }
    }

    /** Atomic temp + rename write with owner-only permissions (never logs the contents). */
    private static void writeAtomic(File f, String line) throws Exception {
        File dir = f.getParentFile();
        if (dir != null && !dir.isDirectory() && !dir.mkdirs()) {
            throw new IllegalStateException("could not create the view material directory");
        }
        File tmp = new File(dir, f.getName() + ".new");
        try (FileOutputStream os = new FileOutputStream(tmp)) {
            os.write(line.getBytes(StandardCharsets.UTF_8));
        }
        try {
            tmp.setReadable(false, false);
            tmp.setReadable(true, true);
            tmp.setWritable(false, false);
            tmp.setWritable(true, true);
        } catch (Throwable ignored) {
        }
        if (f.exists()) f.delete();
        if (!tmp.renameTo(f)) {
            tmp.delete();
            throw new IllegalStateException("could not save the sealed view material");
        }
    }

    private static String read(File f) throws Exception {
        long len = f.length();
        if (len <= 0 || len > MAX_SEALED_BYTES) throw new IllegalStateException("unexpected sealed view material size");
        byte[] buf = new byte[(int) len];
        try (FileInputStream in = new FileInputStream(f)) {
            int off = 0;
            while (off < buf.length) {
                int r = in.read(buf, off, buf.length - off);
                if (r < 0) break;
                off += r;
            }
            if (off != buf.length) throw new IllegalStateException("short read");
        }
        return new String(buf, StandardCharsets.UTF_8).trim();
    }
}
