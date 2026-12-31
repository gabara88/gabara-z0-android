package com.gabara.z0node;

/**
 * Pure-Java policy for the encrypted app backup (export gate predicate and file classification
 * rules). No Android imports, so the same logic runs in the Android app and in the host tests.
 *
 * The export gate lives here so the native bridge (DashboardActivity), the export path
 * (BackupManager) and the host tests all apply the identical rules: a secure device lock, a
 * confirmed Keyguard prompt, and — when a signing wallet exists (full mode) — the wallet
 * unlocked with a fresh passphrase confirmation (2-minute window). Unknown dashboard state
 * never passes the signing-wallet gate (fail closed). A "voting-only" or "external" wallet file
 * is not a signing wallet: it needs the Keyguard confirmation only (the dashboard cannot unlock
 * a voting-only or watch-only wallet).
 */
final class BackupPolicy {
    private BackupPolicy() {
    }

    static final String VOTE_JOURNAL = "data/voter/votes";
    static final String WALLET_VOTE_JOURNAL = "data/wallet/z0-wallet.votes";
    static final String WALLET_REGISTRATIONS = "data/wallet/z0-wallet.registrations";
    static final String WALLET_STAKESIGN = "data/wallet/z0-wallet.json.stakesign";
    static final String WALLET_STAKING_LOG = "data/wallet/z0-wallet.json.staking-log";
    static final String WALLET_STAKING_KEYSTORE = "data/wallet/z0-wallet.json.staking";

    /**
     * Returns the reason the export must be refused, or null when it may proceed.
     *
     * @param deviceSecure      the device has a PIN, pattern, password or biometric lock
     * @param keyguardConfirmed the owner confirmed the system Keyguard prompt for this export
     * @param walletExists      a wallet file exists under data/wallet (z0-wallet.*)
     * @param statusKnown       the local dashboard status was read and reported a wallet object
     * @param mode              wallet mode ("full", "voting-only", "external", ...)
     * @param unlocked          the full wallet's spending session is unlocked
     * @param freshSecsLeft     seconds left in the fresh passphrase window (0 = not confirmed)
     */
    static String exportGateError(boolean deviceSecure, boolean keyguardConfirmed, boolean walletExists, boolean statusKnown, String mode, boolean unlocked, long freshSecsLeft) {
        if (!deviceSecure) return "Set a device PIN, pattern, password or biometric in Android Settings first — the backup contains your voter key and wallet file.";
        if (!keyguardConfirmed) return "Confirm your device screen lock before exporting the backup.";
        // A full-mode signing wallet needs the unlocked fresh passphrase window. "voting-only"
        // and "external" wallet files are not signing wallets (the dashboard cannot unlock
        // them: voting-only unlock is refused, watch-only keeps no key); an unknown mode ("")
        // or null with a wallet file is treated as signing (fail closed).
        boolean signingWallet = walletExists && !"external".equals(mode) && !"voting-only".equals(mode);
        String freshMsg = "Confirm your wallet passphrase again (within 2 minutes) to export the full app backup.";
        if (signingWallet) {
            if (!statusKnown) return "Could not confirm the wallet state on the local dashboard — wait a moment and try again.";
            if (!unlocked) return "Unlock the wallet first, then confirm your wallet passphrase to export the full app backup.";
            if (freshSecsLeft <= 0) return freshMsg;
        } else if (walletExists && unlocked && freshSecsLeft <= 0) {
            return freshMsg;
        }
        return null;
    }

    /**
     * The gate checked BEFORE the system Keyguard prompt: device lock and wallet state only
     * (the Keyguard confirmation is requested next and {@link #exportGateError} with
     * {@code keyguardConfirmed=true} is re-checked after RESULT_OK). Never returns the Keyguard
     * message.
     */
    static String exportPrePromptError(boolean deviceSecure, boolean walletExists, boolean statusKnown, String mode, boolean unlocked, long freshSecsLeft) {
        return exportGateError(deviceSecure, true, walletExists, statusKnown, mode, unlocked, freshSecsLeft);
    }

    /**
     * The run/install.json content NodeService writes at start, or null when the existing file
     * must be left unchanged.
     *
     * First start (existing == null):
     * {"fresh":<!dirExistedBefore>,"origin":"<fresh|upgrade>","at":nowSecs,"version":appVersion}.
     * WP2 C3 (F024): "origin" records the persisted install origin (AssetSync.freshV3Origin)
     * so a fresh 3.0.x install that receives an update is not treated as a 2.2.0 upgrade.
     * Later starts: an existing entry that says fresh:true for a DIFFERENT app version is an
     * in-place update — it is rewritten as
     * {"fresh":false,"origin":"<fresh|upgrade>","at":<old at or nowSecs>,"version":appVersion}.
     * The origin is "fresh" only when the existing record proves a fresh v3 (3.0.x) origin: an
     * explicit "origin":"fresh", or a bare fresh:true whose recorded version is 3.x (3.0.0-3.0.3
     * and v2.2.0 wrote fresh:true without an origin). A fresh 2.2.0/rc11 install recorded
     * fresh:true with version "2.2.0 (29)" / "2.2.0 (28)": updating it to v3 is an upgrade of an
     * existing 2.2.0 installation, so the origin is "upgrade" (the 2.2.0 legacy stock rule for a
     * keyless z0d.json still applies). A versionless entry is never proven fresh. Everything
     * else (fresh:false, absent/corrupt fresh, or fresh:true with the same version) returns
     * null (leave unchanged).
     */
    static String installJsonForStart(String existing, boolean dirExistedBefore, String appVersion, long nowSecs) {
        String ver = appVersion == null ? "" : appVersion;
        if (existing == null) {
            return "{\"fresh\":" + (!dirExistedBefore) + ",\"origin\":\"" + (dirExistedBefore ? "upgrade" : "fresh") + "\",\"at\":" + nowSecs + ",\"version\":" + jsonQuote(ver) + "}";
        }
        if (!Boolean.TRUE.equals(BackupZip.jsonBool(existing, "fresh"))) return null;
        String oldVer = BackupZip.jsonString(existing, "version");
        if (ver.equals(oldVer)) return null;
        long at = jsonNumber(existing, "at", nowSecs);
        String origin = "upgrade";
        String oldOrigin = BackupZip.jsonString(existing, "origin");
        if ("fresh".equals(oldOrigin)) origin = "fresh";
        else if (oldOrigin == null && appMajor(oldVer) == 3) origin = "fresh";
        return "{\"fresh\":false,\"origin\":\"" + origin + "\",\"at\":" + at + ",\"version\":" + jsonQuote(ver) + "}";
    }

    /**
     * Major app version of a recorded version string ("3.0.3 (33)" -> 3, "2.2.0 (29)" -> 2), or
     * 0 when it is absent or does not start with a dotted major number.
     */
    static int appMajor(String version) {
        if (version == null) return 0;
        String v = version.trim();
        int i = 0;
        while (i < v.length() && i < 4 && v.charAt(i) >= '0' && v.charAt(i) <= '9') i++;
        if (i == 0 || i >= v.length() || v.charAt(i) != '.') return 0;
        try {
            return Integer.parseInt(v.substring(0, i));
        } catch (NumberFormatException e) {
            return 0;
        }
    }

    private static String jsonQuote(String s) {
        StringBuilder sb = new StringBuilder("\"");
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '"' || c == '\\') sb.append('\\').append(c);
            else if (c == '\n') sb.append("\\n");
            else if (c == '\r') sb.append("\\r");
            else if (c == '\t') sb.append("\\t");
            else if (c < 0x20) sb.append(String.format("\\u%04x", (int) c));
            else sb.append(c);
        }
        return sb.append('"').toString();
    }

    /** Value of a numeric JSON field (long), or {@code dflt} when absent or not a plain number. */
    private static long jsonNumber(String json, String key, long dflt) {
        if (json == null) return dflt;
        String k = "\"" + key + "\"";
        int from = 0;
        while (true) {
            int i = json.indexOf(k, from);
            if (i < 0) return dflt;
            from = i + k.length();
            int c = json.indexOf(':', from);
            if (c < 0) return dflt;
            int p = c + 1;
            while (p < json.length() && Character.isWhitespace(json.charAt(p))) p++;
            int q = p;
            if (q < json.length() && json.charAt(q) == '-') q++;
            int digits = 0;
            while (q < json.length() && json.charAt(q) >= '0' && json.charAt(q) <= '9') {
                q++;
                digits++;
            }
            if (digits == 0) continue;
            if (q < json.length()) {
                char n = json.charAt(q);
                if (!(Character.isWhitespace(n) || n == ',' || n == '}' || n == ']')) continue;
            }
            try {
                return Long.parseLong(json.substring(p, q));
            } catch (NumberFormatException e) {
                return dflt;
            }
        }
    }

    /**
     * True when a run/voter.addr value points anywhere other than this device's loopback
     * interface (empty, null and malformed values fail closed as LAN/unknown).
     */
    static boolean voterAddrIsLan(String addr) {
        if (addr == null) return false;
        String a = addr.trim();
        if (a.isEmpty()) return false;
        String port;
        if (a.startsWith("127.0.0.1:")) port = a.substring("127.0.0.1:".length());
        else if (a.startsWith("localhost:")) port = a.substring("localhost:".length());
        else if (a.startsWith("[::1]:")) port = a.substring("[::1]:".length());
        else return true;
        if (port.isEmpty() || port.length() > 5) return true;
        int n = 0;
        for (int i = 0; i < port.length(); i++) {
            char c = port.charAt(i);
            if (c < '0' || c > '9') return true;
            n = n * 10 + (c - '0');
        }
        return n < 1 || n > 65535;
    }

    /** Anti-double-sign journals and their sidecars (lock/owner/broken copies). */
    static boolean isJournal(String name) {
        if (name == null) return false;
        // R3 follow-up: the voter journal's .old history sibling is a journal too (like the
        // wallet journal's .old), so a backup carrying it keeps it quarantined, never live.
        if (name.equals(VOTE_JOURNAL) || name.equals(VOTE_JOURNAL + ".old")) return true;
        if (name.equals(WALLET_VOTE_JOURNAL) || name.startsWith(WALLET_VOTE_JOURNAL + ".")) return true;
        if (name.equals(WALLET_REGISTRATIONS) || name.startsWith(WALLET_REGISTRATIONS + ".")) return true;
        if (name.equals(WALLET_STAKESIGN) || name.startsWith(WALLET_STAKESIGN + ".")) return true;
        if (name.equals(WALLET_STAKING_LOG) || name.startsWith(WALLET_STAKING_LOG + ".")) return true;
        return false;
    }

    /** The staking hot keystore (restored only by the Recover bonds flow after activation). */
    static boolean isStakingKeystore(String name) {
        return WALLET_STAKING_KEYSTORE.equals(name);
    }

    /** Per-installation credentials that are never exported and never restored. */
    static boolean isDeviceCredential(String name) {
        return "run/dashboard-token".equals(name) || "data/rpc-token".equals(name) || "data/p2p-identity".equals(name);
    }

    /**
     * True for local signing state that must be preserved (moved aside, never deleted) when a
     * restore writes restored signing state: this device's own voter identity
     * (data/voter/voter.key, data/voter/voter.json), journals, the staking keystore and their
     * lock/owner/temporary sidecars under data/voter and data/wallet.
     */
    static boolean isLocalSigningFile(String name) {
        if (name == null || name.isEmpty()) return false;
        if (isJournal(name) || isStakingKeystore(name)) return true;
        if (name.equals("data/voter/voter.key") || name.equals("data/voter/voter.json")) return true;
        if (name.startsWith("data/voter/votes")) return true;
        if (name.startsWith(WALLET_VOTE_JOURNAL)) return true;
        if (name.startsWith(WALLET_REGISTRATIONS)) return true;
        if (name.startsWith(WALLET_STAKESIGN)) return true;
        if (name.startsWith(WALLET_STAKING_LOG)) return true;
        if (name.startsWith(WALLET_STAKING_KEYSTORE + ".")) return true;
        return false;
    }
}
