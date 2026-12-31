package com.gabara.z0node;

/**
 * Pure-Java format policy for the Android Keystore passphrase vault (run/wallet.sealed).
 *
 * Two sealed formats exist:
 * - "v1:&lt;iv&gt;:&lt;ct&gt;" — legacy, encrypted with the non-auth-bound Keystore key
 *   {@link #ALIAS_V1}. Existing v1 files keep opening and migrate to v2 on unseal or on the
 *   next seal.
 * - "v2:&lt;iv&gt;:&lt;ct&gt;" — encrypted with the auth-bound, time-bound Keystore key
 *   {@link #ALIAS_V2}: the key can be used only for 30 seconds after a device-credential
 *   confirmation (Keyguard).
 *
 * No Android imports, so the rules run in the app (WalletVault / DashboardActivity) and in the
 * host tests.
 */
final class VaultPolicy {
    private VaultPolicy() {
    }

    static final String PREFIX_V1 = "v1:";
    static final String PREFIX_V2 = "v2:";
    static final String ALIAS_V1 = "z0-wallet-unlock-v1";
    static final String ALIAS_V2 = "z0-wallet-unlock-v2";

    /** "v1" or "v2" for a recognised sealed-line prefix; "" for anything else (or null). */
    static String formatOf(String content) {
        if (content == null) return "";
        String s = content.trim();
        if (s.startsWith(PREFIX_V1)) return "v1";
        if (s.startsWith(PREFIX_V2)) return "v2";
        return "";
    }

    /** The Keystore alias that belongs to a format ("v1"/"v2"); "" for an unknown format. */
    static String aliasFor(String format) {
        if ("v1".equals(format)) return ALIAS_V1;
        if ("v2".equals(format)) return ALIAS_V2;
        return "";
    }

    /** True only for the auth-bound (time-bound) v2 format; the legacy v1 key is not bound. */
    static boolean isAuthBound(String format) {
        return "v2".equals(format);
    }

    /**
     * True when the content is a complete sealed line: a recognised prefix followed by exactly
     * two non-empty parts (base64 IV and ciphertext) separated by ':'.
     */
    static boolean looksComplete(String content) {
        if (content == null) return false;
        String format = formatOf(content);
        if (format.isEmpty()) return false;
        String prefix = "v2".equals(format) ? PREFIX_V2 : PREFIX_V1;
        String rest = content.trim().substring(prefix.length());
        String[] p = rest.split(":", -1);
        return p.length == 2 && !p[0].isEmpty() && !p[1].isEmpty();
    }
}
