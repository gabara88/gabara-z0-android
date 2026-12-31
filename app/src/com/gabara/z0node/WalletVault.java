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
 * files/z0/run/wallet.sealed.
 *
 * What the device lock does and does not do: the app requires a system device-credential
 * confirmation (Keyguard: PIN, pattern, password or enrolled biometric) before unsealing —
 * DashboardActivity.requestUnseal() opens the Keyguard prompt and, only on RESULT_OK, calls
 * armUnseal() right before unseal(). The Keystore key is not itself tied to user authentication
 * (setUserAuthenticationRequired(false)): Keystore provides encryption at rest only, and the
 * device-lock check is enforced by the app. A rooted/compromised device or the
 * debuggable test build (adb run-as) can therefore decrypt run/wallet.sealed without the prompt.
 * Strict Keystore-level user-auth binding (a time-bound key unlocked by the Keyguard confirm, or
 * a per-use BiometricPrompt/CryptoObject key) is a tracked, device-tested follow-up.
 *
 * unseal() is armed only by a verified Keyguard result and the authorization is single-use:
 * armUnseal() is consumed before any decryption, and disarmUnseal() is called on every exit path.
 * The feature is offered only when the device has a secure lock screen; "Forget" deletes both the
 * file and the Keystore key.
 */
final class WalletVault {
    private static final String ALIAS = "z0-wallet-unlock-v1";
    private static final String PREFIX = "v1:";
    private static final String TRANSFORM = "AES/GCM/NoPadding";
    /** Single-use unseal authorization (armed only after RESULT_OK of the Keyguard confirm). */
    private static boolean unsealArmed = false;

    private WalletVault() {
    }

    /** Authorize exactly one unseal(); called by DashboardActivity after a verified Keyguard result. */
    static synchronized void armUnseal() {
        unsealArmed = true;
    }

    /** Clear any unseal authorization (after the attempt, on cancellation and on destroy). */
    static synchronized void disarmUnseal() {
        unsealArmed = false;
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
                // Binding deferred (F067/F096): the Keystore key is NOT user-auth-bound; Keystore
                // provides encryption at rest and the device-lock confirmation is enforced by
                // DashboardActivity.requestUnseal/REQ_CRED before armUnseal(). Strict binding
                // (setUserAuthenticationParameters(0, ...) + BiometricPrompt CryptoObject, or a
                // time-bound validity key unlocked by the Keyguard confirm) is tracked as a
                // device-tested follow-up; see the class comment.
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
        // F067/F096: unseal only after the verified device-credential confirmation path armed
        // this single-use authorization; consume it before touching the ciphertext.
        synchronized (WalletVault.class) {
            if (!unsealArmed) throw new IllegalStateException("device lock confirmation required before unsealing");
            unsealArmed = false;
        }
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
