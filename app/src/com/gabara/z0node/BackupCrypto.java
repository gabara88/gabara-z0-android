package com.gabara.z0node;

import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;
import java.util.Arrays;

import javax.crypto.Cipher;
import javax.crypto.SecretKeyFactory;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.PBEKeySpec;
import javax.crypto.spec.SecretKeySpec;

/**
 * Pure-Java encryption for the app-data backup (device migration). No Android imports, so the
 * same class runs on the host tests.
 *
 * Format: "Z0BK1" (5 bytes magic) | salt (16) | IV (12) | AES-256-GCM ciphertext + 128-bit tag.
 * Key = PBKDF2-HMAC-SHA256(passphrase, salt, 210000 iterations, 256 bits). The magic is bound
 * as additional authenticated data. The passphrase is never stored or logged.
 *
 * New backups require a passphrase of at least 12 characters ({@link #MIN_PASSPHRASE}).
 * Restore compatibility is kept: {@link #open} only requires a non-empty passphrase so backups
 * sealed earlier with the old 8-character minimum still open.
 */
final class BackupCrypto {
    private static final byte[] MAGIC = "Z0BK1".getBytes(StandardCharsets.US_ASCII);
    private static final int SALT_LEN = 16;
    private static final int IV_LEN = 12;
    private static final int ITERATIONS = 210_000;
    private static final int KEY_BITS = 256;
    private static final int TAG_BITS = 128;
    /** Minimum passphrase length for NEW backups (restore keeps accepting older 8-char ones). */
    static final int MIN_PASSPHRASE = 12;

    private BackupCrypto() {
    }

    /** Null when {@code pass} may be used for a new backup, else the user-facing reason. */
    static String passphraseProblem(String pass) {
        if (pass == null || pass.length() < MIN_PASSPHRASE) return "Use a backup passphrase of at least 12 characters.";
        return null;
    }

    static byte[] seal(byte[] plain, String passphrase) throws Exception {
        if (plain == null) throw new IllegalArgumentException("nothing to encrypt");
        String problem = passphraseProblem(passphrase);
        if (problem != null) throw new IllegalArgumentException(problem);
        SecureRandom rnd = new SecureRandom();
        byte[] salt = new byte[SALT_LEN];
        byte[] iv = new byte[IV_LEN];
        rnd.nextBytes(salt);
        rnd.nextBytes(iv);
        Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
        c.init(Cipher.ENCRYPT_MODE, derive(passphrase, salt), new GCMParameterSpec(TAG_BITS, iv));
        c.updateAAD(MAGIC);
        byte[] ct = c.doFinal(plain);
        byte[] out = new byte[MAGIC.length + SALT_LEN + IV_LEN + ct.length];
        System.arraycopy(MAGIC, 0, out, 0, MAGIC.length);
        System.arraycopy(salt, 0, out, MAGIC.length, SALT_LEN);
        System.arraycopy(iv, 0, out, MAGIC.length + SALT_LEN, IV_LEN);
        System.arraycopy(ct, 0, out, MAGIC.length + SALT_LEN + IV_LEN, ct.length);
        return out;
    }

    static byte[] open(byte[] blob, String passphrase) throws Exception {
        if (passphrase == null || passphrase.isEmpty()) throw new IllegalArgumentException("enter the backup passphrase");
        int head = MAGIC.length + SALT_LEN + IV_LEN;
        if (blob == null || blob.length < head + 16 || !startsWith(blob, MAGIC)) throw new IllegalArgumentException("not a Gabara backup file");
        byte[] salt = Arrays.copyOfRange(blob, MAGIC.length, MAGIC.length + SALT_LEN);
        byte[] iv = Arrays.copyOfRange(blob, MAGIC.length + SALT_LEN, head);
        byte[] ct = Arrays.copyOfRange(blob, head, blob.length);
        Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
        c.init(Cipher.DECRYPT_MODE, derive(passphrase, salt), new GCMParameterSpec(TAG_BITS, iv));
        c.updateAAD(MAGIC);
        try {
            return c.doFinal(ct);
        } catch (javax.crypto.AEADBadTagException e) {
            throw new IllegalArgumentException("wrong backup passphrase or damaged backup file");
        }
    }

    private static SecretKeySpec derive(String passphrase, byte[] salt) throws Exception {
        PBEKeySpec spec = new PBEKeySpec(passphrase.toCharArray(), salt, ITERATIONS, KEY_BITS);
        try {
            byte[] k = SecretKeyFactory.getInstance("PBKDF2WithHmacSHA256").generateSecret(spec).getEncoded();
            return new SecretKeySpec(k, "AES");
        } finally {
            spec.clearPassword();
        }
    }

    private static boolean startsWith(byte[] a, byte[] prefix) {
        if (a.length < prefix.length) return false;
        for (int i = 0; i < prefix.length; i++) if (a[i] != prefix[i]) return false;
        return true;
    }
}
