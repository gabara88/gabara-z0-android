package com.gabara.z0node;

/**
 * Pure-Java redaction of voter pairing codes ("z0v1:...") from log text (R4 follow-up, finding 18).
 *
 * z0d from v3.0.3 and earlier wrote the pairing code to logs/z0d.log. NodeService now passes
 * Z0_NO_PAIRING_CODE_LOG=1 to its child processes (patches/android-log-privacy.patch) and scrubs
 * an existing z0d.log before z0d starts. A pairing token runs from "z0v1:" up to the next
 * whitespace, quote ('"' or '\''), '&lt;' or '&gt;' — or the end of the text; the whole token
 * (or just the prefix when nothing follows) is replaced with "z0v1:[redacted]". Everything else,
 * including line terminators, is left unchanged, and masking is idempotent.
 *
 * No Android imports, so the rules run in the app (NodeService) and in the host tests.
 */
final class LogScrub {
    private LogScrub() {
    }

    static final String PREFIX = "z0v1:";
    static final String REDACTED = PREFIX + "[redacted]";

    /** True for the characters that end a pairing token (kept in the output). */
    private static boolean isTokenStop(char c) {
        return Character.isWhitespace(c) || c == '"' || c == '\'' || c == '<' || c == '>';
    }

    /**
     * Replace every "z0v1:" token with "z0v1:[redacted]". Lines, terminators and all other text
     * are unchanged. Idempotent: masking an already-masked text returns it unchanged.
     */
    static String maskPairingCodes(String text) {
        if (text == null) return null;
        StringBuilder sb = new StringBuilder(text.length());
        int i = 0;
        while (i < text.length()) {
            int p = text.indexOf(PREFIX, i);
            if (p < 0) {
                sb.append(text, i, text.length());
                break;
            }
            sb.append(text, i, p);
            sb.append(REDACTED);
            int k = p + PREFIX.length();
            while (k < text.length() && !isTokenStop(text.charAt(k))) k++;
            i = k;
        }
        return sb.toString();
    }

    /** Number of "z0v1:" pairing tokens in the text (0 for null/absent). */
    static int countPairingCodes(String text) {
        if (text == null) return 0;
        int n = 0;
        int i = 0;
        while (true) {
            int p = text.indexOf(PREFIX, i);
            if (p < 0) return n;
            n++;
            int k = p + PREFIX.length();
            while (k < text.length() && !isTokenStop(text.charAt(k))) k++;
            i = k;
        }
    }
}
