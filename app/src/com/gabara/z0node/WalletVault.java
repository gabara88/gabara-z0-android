package com.gabara.z0node;

import android.app.KeyguardManager;
import android.content.Context;
import android.os.Build;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyPermanentlyInvalidatedException;
import android.security.keystore.KeyProperties;
import android.security.keystore.UserNotAuthenticatedException;
import android.util.Base64;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;
import java.security.Key;
import java.security.KeyStore;
import java.security.UnrecoverableKeyException;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Optional "remember passphrase, unlock with the device lock" vault.
 *
 * The wallet passphrase is NEVER written in plaintext. It is encrypted with an AES-256-GCM key
 * that lives in the Android Keystore (hardware-backed where the device has a TEE / StrongBox) and
 * is never exportable; the nonce + ciphertext are stored in the app-private file
 * files/z0/run/wallet.sealed.
 *
 * R2 follow-up — auth-bound (time-bound) v2 key:
 * - New seals use the "v2" format ("v2:&lt;iv&gt;:&lt;ct&gt;") encrypted with the Keystore key
 *   {@link VaultPolicy#ALIAS_V2}, generated with setUserAuthenticationRequired(true) and a
 *   30-second validity window after a device-credential confirmation (API 30+:
 *   setUserAuthenticationParameters(30, AUTH_DEVICE_CREDENTIAL | AUTH_BIOMETRIC_STRONG); API
 *   28–29: setUserAuthenticationValidityDurationSeconds(30)). Saving therefore asks for the
 *   device lock first (DashboardActivity REQ_SEAL), and Android itself refuses to use the key
 *   unless the user authenticated within the last 30 seconds.
 * - Legacy "v1:" files (encrypted with the non-auth-bound key {@link VaultPolicy#ALIAS_V1})
 *   still open exactly as before and are migrated opportunistically to v2 on unseal (and on the
 *   next seal); a failed migration leaves the v1 file untouched and the v1 result is returned.
 * - A screen-lock change invalidates the v2 key only (the vault, never the wallet file): the
 *   unusable sealed file and the v2 alias are deleted and the caller is told to enter the
 *   passphrase and save it again. The wallet passphrase is always enterable, so the vault can
 *   never lock the owner out of the wallet — it is only a convenience.
 * - R2 follow-up: a seal recovers from a permanently invalidated / unloadable v2 key by
 *   replacing the alias once and retrying; a decrypt keeps the saved passphrase on a generic
 *   (possibly transient) Keystore failure and only removes it on a clear permanent invalidation.
 * - Residual risk (honest): within the 30-second validity window after a confirmation any code
 *   running in the app UID could use the key without a new prompt; hardware binding of the key
 *   depends on the device (TEE / StrongBox); device acceptance is a WP5 item.
 *
 * unseal() is armed only by a verified Keyguard result and the authorization is single-use:
 * armUnseal() is consumed before any decryption, and disarmUnseal() is called on every exit path.
 * The feature is offered only when the device has a secure lock screen; "Forget" deletes the
 * file and both Keystore keys (v1 and v2).
 */
final class WalletVault {
    private static final String ALIAS_V1 = VaultPolicy.ALIAS_V1;
    private static final String ALIAS_V2 = VaultPolicy.ALIAS_V2;
    private static final String PREFIX_V1 = VaultPolicy.PREFIX_V1;
    private static final String PREFIX_V2 = VaultPolicy.PREFIX_V2;
    private static final String TRANSFORM = "AES/GCM/NoPadding";
    /** Validity of the v2 auth-bound key after a device-credential confirmation, in seconds. */
    private static final int AUTH_VALIDITY_SECONDS = 30;
    /** R2 follow-up: short guidance so DashboardActivity.shortErr's prefix does not truncate it. */
    private static final String INVALIDATED_MSG = "the screen lock changed since the passphrase was saved — enter the passphrase and save it again";
    private static final String NOT_ACCEPTED_MSG = "the device lock was not accepted for the saved passphrase — try again or enter the passphrase";
    private static final String RETRY_MSG = "the saved passphrase could not be opened by the device lock right now — try again, or enter the passphrase";
    private static final String KEY_UNUSABLE_MSG = "the device-lock key is unusable — clear the saved passphrase and save it again";
    /** Single-use unseal authorization (armed only after RESULT_OK of the Keyguard confirm). */
    private static boolean unsealArmed = false;

    private WalletVault() {
    }

    /**
     * The Keystore refused to use the v2 key because the device-credential confirmation was not
     * accepted (or already expired): the seal must be retried after confirming the device lock.
     */
    static final class AuthRequiredException extends Exception {
        AuthRequiredException(String message, Throwable cause) {
            super(message, cause);
        }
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

    /** Legacy v1 key (not auth-bound): unchanged generation parameters so existing seals open. */
    static SecretKey keyV1(boolean create) throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        if (ks.containsAlias(ALIAS_V1)) {
            Key k = ks.getKey(ALIAS_V1, null);
            if (k instanceof SecretKey) return (SecretKey) k;
        }
        if (!create) throw new IllegalStateException("Keystore key not found on this device");
        KeyGenerator kg = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        kg.init(new KeyGenParameterSpec.Builder(ALIAS_V1, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setRandomizedEncryptionRequired(true)
                // Legacy v1 key: not user-auth-bound (only kept so existing v1 seals still open
                // and migrate); new seals always use the auth-bound v2 key below.
                .setUserAuthenticationRequired(false)
                .build());
        return kg.generateKey();
    }

    /**
     * Auth-bound v2 key: usable only for {@link #AUTH_VALIDITY_SECONDS} seconds after a
     * device-credential confirmation. Created on the first v2 seal (after REQ_SEAL on the
     * dashboard); returns null when create is false and the key does not exist.
     *
     * R2 follow-up: an existing alias that cannot be loaded (e.g. its key was permanently
     * invalidated by a screen-lock change) is dropped and replaced by a fresh key when
     * create is true; when create is false the Keystore error is passed to the caller, which
     * decides whether the saved passphrase must be removed (only on a clear permanent
     * invalidation — see decryptV2).
     */
    static SecretKey keyV2(boolean create) throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        if (ks.containsAlias(ALIAS_V2)) {
            try {
                Key k = ks.getKey(ALIAS_V2, null);
                if (k instanceof SecretKey) return (SecretKey) k;
                // Alias exists but holds no usable SecretKey: recreate it when asked to create.
            } catch (Exception e) {
                if (!create) throw e;
                // create=true: the existing v2 key is unusable — drop the alias and fall through
                // to generate a fresh key.
            }
            if (!create) return null;
            deleteAlias(ALIAS_V2);
        }
        if (!create) return null;
        KeyGenParameterSpec.Builder b = new KeyGenParameterSpec.Builder(ALIAS_V2, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setRandomizedEncryptionRequired(true)
                .setUserAuthenticationRequired(true);
        if (Build.VERSION.SDK_INT >= 30) {
            b.setUserAuthenticationParameters(AUTH_VALIDITY_SECONDS, KeyProperties.AUTH_DEVICE_CREDENTIAL | KeyProperties.AUTH_BIOMETRIC_STRONG);
        } else {
            b.setUserAuthenticationValidityDurationSeconds(AUTH_VALIDITY_SECONDS);
        }
        KeyGenerator kg = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        kg.init(b.build());
        return (SecretKey) kg.generateKey();
    }

    /**
     * Seal the passphrase with the auth-bound v2 key and write "v2:&lt;iv&gt;:&lt;ct&gt;"
     * atomically (0600). Must run right after the device-lock confirmation; throws
     * {@link AuthRequiredException} when the Keystore says the user must authenticate first.
     * R2 follow-up: a permanently invalidated / unloadable v2 key is replaced once and the init
     * is retried once; any other failure throws IllegalStateException with short guidance.
     * On success the legacy v1 key (and any v1 alias) is removed — only AFTER the write.
     */
    static void seal(File f, String passphrase) throws Exception {
        if (passphrase == null || passphrase.isEmpty()) throw new IllegalArgumentException("empty passphrase");
        SecretKey k = keyV2(true);
        Cipher c = Cipher.getInstance(TRANSFORM);
        try {
            c.init(Cipher.ENCRYPT_MODE, k);
        } catch (UserNotAuthenticatedException e) {
            throw new AuthRequiredException("device lock confirmation required before saving the passphrase", e);
        } catch (KeyPermanentlyInvalidatedException e) {
            // R2 follow-up: the existing v2 key is permanently unusable — replace it once, retry once.
            c = reinitEncryptAfterKeyReset();
        } catch (Exception e) {
            if (!isInvalidatedKeyError(e) && !isPermanentInvalidation(e)) throw new IllegalStateException(KEY_UNUSABLE_MSG, e);
            c = reinitEncryptAfterKeyReset();
        }
        byte[] iv = c.getIV();
        byte[] ct = c.doFinal(passphrase.getBytes(StandardCharsets.UTF_8));
        writeAtomic(f, PREFIX_V2 + Base64.encodeToString(iv, Base64.NO_WRAP) + ":" + Base64.encodeToString(ct, Base64.NO_WRAP));
        // Migration cleanup: the legacy non-auth-bound key is no longer needed once a v2 seal
        // exists. Ordered AFTER the atomic write: a failed seal never removes the v1 key.
        deleteAlias(ALIAS_V1);
    }

    /**
     * R2 follow-up: delete the unusable v2 alias, generate a fresh v2 key and init a new
     * encrypt cipher once. UserNotAuthenticatedException maps to AuthRequiredException; any
     * other failure maps to IllegalStateException(KEY_UNUSABLE_MSG).
     */
    private static Cipher reinitEncryptAfterKeyReset() throws Exception {
        deleteAlias(ALIAS_V2);
        try {
            SecretKey k = keyV2(true);
            Cipher retry = Cipher.getInstance(TRANSFORM);
            retry.init(Cipher.ENCRYPT_MODE, k);
            return retry;
        } catch (UserNotAuthenticatedException e) {
            throw new AuthRequiredException("device lock confirmation required before saving the passphrase", e);
        } catch (Exception e) {
            throw new IllegalStateException(KEY_UNUSABLE_MSG, e);
        }
    }

    /**
     * True when the Keystore failure clearly means a permanent key invalidation: the cause
     * chain contains a KeyPermanentlyInvalidatedException / UnrecoverableKeyException used for
     * the seal retry, or any message says "invalidated". A generic UnrecoverableKeyException
     * without that signal may be transient and must NOT destroy the saved passphrase.
     */
    private static boolean isPermanentInvalidation(Throwable t) {
        for (Throwable c = t; c != null; c = c.getCause()) {
            if (c instanceof KeyPermanentlyInvalidatedException) return true;
            String m = c.getMessage();
            if (m != null && m.toLowerCase(java.util.Locale.ROOT).contains("invalidated")) return true;
            if (c.getCause() == c) break;
        }
        return false;
    }

    /** True when the failure is an invalidated/unloadable key (seal: replace the key and retry). */
    private static boolean isInvalidatedKeyError(Throwable t) {
        for (Throwable c = t; c != null; c = c.getCause()) {
            if (c instanceof KeyPermanentlyInvalidatedException || c instanceof UnrecoverableKeyException) return true;
            if (c.getCause() == c) break;
        }
        return false;
    }

    /** Atomic temp + rename write with owner-only permissions. */
    private static void writeAtomic(File f, String line) throws Exception {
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
        // R2 follow-up: the format/completeness rules live in VaultPolicy (shared with the host
        // tests); the exact messages are unchanged.
        String format = VaultPolicy.formatOf(s);
        if (format.isEmpty()) throw new IllegalStateException("unrecognised sealed passphrase file");
        if (!VaultPolicy.looksComplete(s)) throw new IllegalStateException("damaged sealed passphrase file");
        String prefix = "v2".equals(format) ? PREFIX_V2 : PREFIX_V1;
        String[] p = s.substring(prefix.length()).split(":", -1);
        if (p.length != 2) throw new IllegalStateException("damaged sealed passphrase file");
        byte[] iv = Base64.decode(p[0], Base64.NO_WRAP);
        byte[] ct = Base64.decode(p[1], Base64.NO_WRAP);
        if (VaultPolicy.isAuthBound(format)) return decryptV2(f, iv, ct);
        // Legacy v1 file: decrypt with the legacy key exactly as before, then try to migrate to
        // the auth-bound v2 key; any migration failure is ignored and the v1 result is returned.
        Cipher c = Cipher.getInstance(TRANSFORM);
        c.init(Cipher.DECRYPT_MODE, keyV1(false), new GCMParameterSpec(128, iv));
        String pass = new String(c.doFinal(ct), StandardCharsets.UTF_8);
        try {
            seal(f, pass);
        } catch (Throwable ignored) {
        }
        return pass;
    }

    /** Decrypt a v2 line with the auth-bound key; map Keystore failures to clear guidance. */
    private static String decryptV2(File f, byte[] iv, byte[] ct) throws Exception {
        SecretKey k = null;
        try {
            k = keyV2(false);
        } catch (Exception e) {
            // R2 follow-up: a generic UnrecoverableKeyException (or other Keystore error) can be
            // transient — keep the saved passphrase and tell the owner to retry or type the
            // passphrase. Only a clear permanent invalidation removes the unusable save.
            if (isPermanentInvalidation(e)) {
                dropUnusableV2(f);
                throw new IllegalStateException(INVALIDATED_MSG, e);
            }
            throw new IllegalStateException(RETRY_MSG, e);
        }
        if (k == null) {
            // Key removed from the Keystore (keystore reset / alias deleted): the sealed file can
            // never be opened again — remove it (and any stale alias) so the owner can re-save.
            dropUnusableV2(f);
            throw new IllegalStateException(INVALIDATED_MSG);
        }
        try {
            Cipher c = Cipher.getInstance(TRANSFORM);
            c.init(Cipher.DECRYPT_MODE, k, new GCMParameterSpec(128, iv));
            return new String(c.doFinal(ct), StandardCharsets.UTF_8);
        } catch (UserNotAuthenticatedException e) {
            // Keyguard confirm did not authorize the key in time / was not accepted: keep the file.
            throw new IllegalStateException(NOT_ACCEPTED_MSG, e);
        } catch (KeyPermanentlyInvalidatedException e) {
            // Screen lock changed (or removed): the v2 key is permanently unusable.
            dropUnusableV2(f);
            throw new IllegalStateException(INVALIDATED_MSG, e);
        } catch (Exception e) {
            // init/doFinal: only a permanent invalidation drops the unusable save; any other
            // failure keeps the file so a transient Keystore error never loses the passphrase.
            if (isPermanentInvalidation(e)) {
                dropUnusableV2(f);
                throw new IllegalStateException(INVALIDATED_MSG, e);
            }
            throw new IllegalStateException(RETRY_MSG, e);
        }
    }

    /** Delete the unusable sealed file and the v2 alias only (the wallet file is untouched). */
    private static void dropUnusableV2(File f) {
        try {
            if (f.exists()) f.delete();
        } catch (Throwable ignored) {
        }
        deleteAlias(VaultPolicy.aliasFor("v2"));
    }

    static void forget(File f) {
        try {
            if (f.exists()) f.delete();
        } catch (Throwable ignored) {
        }
        deleteAlias(VaultPolicy.aliasFor("v1"));
        deleteAlias(VaultPolicy.aliasFor("v2"));
    }

    private static void deleteAlias(String alias) {
        if (alias == null || alias.isEmpty()) return;
        try {
            KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
            ks.load(null);
            if (ks.containsAlias(alias)) ks.deleteEntry(alias);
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
