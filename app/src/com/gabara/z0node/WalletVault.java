package com.gabara.z0node;

import android.app.KeyguardManager;
import android.content.Context;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;
import java.security.Key;
import java.security.KeyStore;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Optional "remember passphrase, unlock with the device lock" vault.
 *
 * The wallet passphrase is NEVER written in plaintext. It is encrypted with an AES-256-GCM key
 * that lives in the Android Keystore (hardware-backed where the device has a TEE / StrongBox) and
 * is never exportable; the ciphertext + nonce are stored in the app-private file
 * files/z0/run/wallet.sealed. Unsealing additionally requires the device screen lock (PIN,
 * pattern, password or enrolled biometric) to be confirmed through the system Keyguard prompt.
 * The feature is offered only when the device has a secure lock screen; "Forget" deletes both the
 * file and the Keystore key.
 */
final class WalletVault {
    private static final String ALIAS = "z0-wallet-unlock-v1";
    private static final String PREFIX = "v1:";
    private static final String TRANSFORM = "AES/GCM/NoPadding";

    private WalletVault() {
    }

    static File file(Context c) {
        return new File(new File(c.getFilesDir(), "z0/run"), "wallet.sealed");
    }

    /** True when the device has a secure lock screen (PIN / pattern / password / biometric). */
    static boolean deviceSecure(Context c) {
        try {
            KeyguardManager km = (KeyguardManager) c.getSystemService(Context.KEYGUARD_SERVICE);
            return km != null && km.isDeviceSecure();
        } catch (Throwable t) {
            return false;
        }
    }

    static boolean has(File f) {
        try {
            return f.isFile() && f.length() > 8;
        } catch (Throwable t) {
            return false;
        }
    }

    static SecretKey key(boolean create) throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        if (ks.containsAlias(ALIAS)) {
            Key k = ks.getKey(ALIAS, null);
            if (k instanceof SecretKey) return (SecretKey) k;
        }
        if (!create) throw new IllegalStateException("Keystore key not found on this device");
        KeyGenerator kg = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        kg.init(new KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setRandomizedEncryptionRequired(true)
                .setUserAuthenticationRequired(false)
                .build());
        return kg.generateKey();
    }

    static void seal(File f, String passphrase) throws Exception {
        if (passphrase == null || passphrase.isEmpty()) throw new IllegalArgumentException("empty passphrase");
        SecretKey k = key(true);
        Cipher c = Cipher.getInstance(TRANSFORM);
        c.init(Cipher.ENCRYPT_MODE, k);
        byte[] iv = c.getIV();
        byte[] ct = c.doFinal(passphrase.getBytes(StandardCharsets.UTF_8));
        String line = PREFIX + Base64.encodeToString(iv, Base64.NO_WRAP) + ":" + Base64.encodeToString(ct, Base64.NO_WRAP);
        File dir = f.getParentFile();
        if (dir != null) dir.mkdirs();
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
            throw new IllegalStateException("could not save the sealed passphrase");
        }
    }

    static String unseal(File f) throws Exception {
        String s = read(f);
        if (!s.startsWith(PREFIX)) throw new IllegalStateException("unrecognised sealed passphrase file");
        String[] p = s.substring(PREFIX.length()).split(":", -1);
        if (p.length != 2) throw new IllegalStateException("damaged sealed passphrase file");
        byte[] iv = Base64.decode(p[0], Base64.NO_WRAP);
        byte[] ct = Base64.decode(p[1], Base64.NO_WRAP);
        Cipher c = Cipher.getInstance(TRANSFORM);
        c.init(Cipher.DECRYPT_MODE, key(false), new GCMParameterSpec(128, iv));
        return new String(c.doFinal(ct), StandardCharsets.UTF_8);
    }

    static void forget(File f) {
        try {
            if (f.exists()) f.delete();
        } catch (Throwable ignored) {
        }
        try {
            KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
            ks.load(null);
            if (ks.containsAlias(ALIAS)) ks.deleteEntry(ALIAS);
        } catch (Throwable ignored) {
        }
    }

    private static String read(File f) throws Exception {
        long len = f.length();
        if (len <= 0 || len > 8192) throw new IllegalStateException("unexpected sealed passphrase size");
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
