package com.gabara.z0node;

import java.math.BigDecimal;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Pure-Java policy for the optional, private-by-default Z0 wallet alerts (v3.2.0).
 *
 * The Android layer ({@link WalletAlerts}) only owns the NotificationChannel and the
 * NotificationManager call; every text and dedupe decision lives here so the host tests
 * (tests/host/com/gabara/z0node/WalletAlertsPolicyTest.java) can prove it on a plain JDK.
 *
 * Privacy rules:
 * - A locked screen (or an alert marked {@link Alert#locked}, whichever says locked first)
 *   NEVER carries an amount, an address, a txid, a height or an event id: the title is the
 *   fixed "Z0 wallet activity" and the body is a kind-only sentence ending in
 *   "Unlock Gabara Z0 to view details.".
 * - The unlocked detail names the kind and the (synthetic) amount only; nothing else.
 * - Events are deduplicated by event id: replaying the same event never re-alerts and never
 *   grows the in-app history.
 * - When notification permission is denied nothing is shown by the system (systemAlerts stays
 *   unchanged, delivered=false) but the event is still kept in the in-app history.
 * - "restart" and "replay_same_events" are lifecycle markers, not alert events: they are never
 *   counted, never posted and never enter the history.
 * - Unknown kinds are ignored everywhere (null alert / null kind / unknown kind).
 *
 * No Android imports: this file compiles and runs on a plain JDK.
 */
final class WalletAlertsPolicy {
    private WalletAlertsPolicy() {
    }

    static final String CHANNEL_ID = "z0-wallet-alerts";
    static final String CHANNEL_NAME = "Wallet alerts";
    static final int NOTIF_ID_BASE = 23000;

    static final String KIND_DEPOSIT = "deposit";
    static final String KIND_MINING_MATURE = "mining_mature";
    static final String KIND_STAKING_MATURE = "staking_mature";
    static final String KIND_BOND_CONFIRMED = "bond_confirmed";
    static final String KIND_BOND_FAILED = "bond_failed";
    static final String KIND_MONITOR_FAILED = "monitor_failed";

    /** The six alert kinds, in notification-id order (NOTIF_ID_BASE + index). */
    static final String[] KINDS = {
            KIND_DEPOSIT, KIND_MINING_MATURE, KIND_STAKING_MATURE,
            KIND_BOND_CONFIRMED, KIND_BOND_FAILED, KIND_MONITOR_FAILED
    };

    static final String TITLE_LOCKED = "Z0 wallet activity";
    static final String TITLE_UNLOCKED = "Gabara Z0";
    /** Generic locked body reserved for an unknown kind (build() ignores unknown kinds). */
    static final String LOCKED_GENERIC_BODY = "New activity recorded. Unlock Gabara Z0 to view details.";

    /** Lifecycle markers that are not alerts and never count as one. */
    static final String LIFECYCLE_RESTART = "restart";
    static final String LIFECYCLE_REPLAY = "replay_same_events";

    private static final Pattern NUM = Pattern.compile("[0-9][0-9,]*(?:\\.[0-9]+)?");
    /** 16+ hex characters standing alone: a txid or hash-like identifier. */
    private static final Pattern TXID_LIKE = Pattern.compile("(?<![0-9A-Za-z])[0-9a-fA-F]{16,}(?![0-9A-Za-z])");
    /** z0 address shape: z01... (mainnet), z0t1... (test), z0dev1... (dev). */
    private static final Pattern ADDRESS_LIKE = Pattern.compile("(?i)(?<![0-9a-z])z0[0-9a-z]{3,}(?![0-9a-z])");
    /** Generic id-like token: 5+ chars from [A-Za-z0-9_-] (classified in looksLikeIdToken). */
    private static final Pattern ID_TOKEN = Pattern.compile("[A-Za-z0-9][A-Za-z0-9_-]{4,}");

    /**
     * One wallet event. amountZ0 is the synthetic display amount supplied by the caller
     * (never a real balance at this scope) and is only ever used in unlocked detail text.
     * locked=true marks the event as observed while the device was locked; build() then hides
     * the detail even if the screen-state argument says unlocked (fail closed).
     */
    static final class Alert {
        String id;
        String kind;
        long at;
        String amountZ0;
        boolean locked;

        Alert(String id, String kind, long at, String amountZ0) {
            this(id, kind, at, amountZ0, false);
        }

        Alert(String id, String kind, long at, String amountZ0, boolean locked) {
            this.id = id == null ? "" : id;
            this.kind = kind == null ? "" : kind;
            this.at = at;
            this.amountZ0 = amountZ0 == null ? "" : amountZ0;
            this.locked = locked;
        }

        Alert copy() {
            return new Alert(id, kind, at, amountZ0, locked);
        }
    }

    /** The outcome of build()/dispatch(): the text and metadata for one alert event. */
    static final class Content {
        String eventId;
        String title;
        String body;
        String channelId;
        boolean sensitiveHidden;
        boolean delivered;
        boolean duplicate;
        int notificationId;

        Content() {
        }

        Content copy() {
            Content c = new Content();
            c.eventId = eventId;
            c.title = title;
            c.body = body;
            c.channelId = channelId;
            c.sensitiveHidden = sensitiveHidden;
            c.delivered = delivered;
            c.duplicate = duplicate;
            c.notificationId = notificationId;
            return c;
        }
    }

    /**
     * In-app alert log: deduplicates by event id, keeps every unique event in history even
     * when the system notification could not be shown, and counts what was really delivered.
     */
    static final class Log {
        final LinkedHashMap<String, Content> seen = new LinkedHashMap<String, Content>();
        final ArrayList<Alert> history = new ArrayList<Alert>();
        int systemAlerts;
        int duplicates;

        /**
         * Dispatch one alert event. First time an event id is seen: builds the content, records
         * it in the in-app history and (only when permissionGranted) counts one system alert.
         * A replayed event id returns a duplicate Content with delivered=false and duplicate=true
         * and changes neither systemAlerts nor the history. Unknown kinds and null return null.
         */
        Content dispatch(Alert a, boolean screenLocked, boolean permissionGranted) {
            if (a == null || !isKnownKind(a.kind)) return null;
            String key = dedupeKey(a);
            Content prior = seen.get(key);
            if (prior != null) {
                duplicates++;
                Content dup = build(a, screenLocked, false);
                if (dup == null) return null;
                dup.duplicate = true;
                dup.delivered = false;
                return dup;
            }
            Content c = build(a, screenLocked, permissionGranted);
            if (c == null) return null;
            seen.put(key, c);
            history.add(a.copy());
            if (permissionGranted) {
                systemAlerts++;
                c.delivered = true;
            } else {
                c.delivered = false;
            }
            return c;
        }

        /**
         * Lifecycle markers ("restart", "replay_same_events") are not alert events: they are
         * ignored and never counted. Replays are driven by re-dispatching the same event ids,
         * which dispatch() deduplicates.
         */
        void recordLifecycle(String event) {
            // Intentionally empty: lifecycle markers never create, count or re-alert an event.
        }

        /** Number of distinct alert event ids recorded (system alerts + in-app-only history). */
        int uniqueEventCount() {
            return seen.size();
        }

        /** Number of replayed (deduplicated) dispatches. */
        int duplicateCount() {
            return duplicates;
        }

        /** True when every unique event is present in the in-app history (also when denied). */
        boolean historyPreserved() {
            return history.size() == seen.size();
        }

        /**
         * Record an event while the notification permission is denied: it is kept in the
         * in-app history only, delivered=false, and systemAlerts is left unchanged.
         */
        void permissionDenied(String eventId, String kind, long at) {
            if (!isKnownKind(kind)) return;
            dispatch(new Alert(eventId, kind, at, "", false), false, false);
        }

        private static String dedupeKey(Alert a) {
            String id = a.id == null ? "" : a.id.trim();
            if (!id.isEmpty()) return "id:" + id;
            // No event id supplied: fall back to a stable fingerprint so an identical replay is
            // still deduplicated instead of alerting twice.
            return "fp:" + a.kind + "|" + a.at + "|" + (a.amountZ0 == null ? "" : a.amountZ0.trim());
        }
    }

    static Log newLog() {
        return new Log();
    }

    /** Index in {@link #KINDS} for a known kind, -1 for null/unknown. */
    static int kindIndex(String kind) {
        if (kind == null) return -1;
        for (int i = 0; i < KINDS.length; i++) {
            if (KINDS[i].equals(kind)) return i;
        }
        return -1;
    }

    static boolean isKnownKind(String kind) {
        return kindIndex(kind) >= 0;
    }

    /** Stable notification id for a kind (NOTIF_ID_BASE + index), -1 for null/unknown. */
    static int notificationId(String kind) {
        int i = kindIndex(kind);
        return i < 0 ? -1 : NOTIF_ID_BASE + i;
    }

    /** Short owner-facing label for a kind; "" for null/unknown. */
    static String kindLabel(String kind) {
        if (KIND_DEPOSIT.equals(kind)) return "New deposit";
        if (KIND_MINING_MATURE.equals(kind)) return "Mining reward matured";
        if (KIND_STAKING_MATURE.equals(kind)) return "Staking reward matured";
        if (KIND_BOND_CONFIRMED.equals(kind)) return "Bond created";
        if (KIND_BOND_FAILED.equals(kind)) return "Automatic bond failed";
        if (KIND_MONITOR_FAILED.equals(kind)) return "Balance monitoring interrupted";
        return "";
    }

    /** Locked -> "Z0 wallet activity" (generic); unlocked -> "Gabara Z0". */
    static String publicTitle(boolean locked) {
        return locked ? TITLE_LOCKED : TITLE_UNLOCKED;
    }

    /**
     * Locked -> generic kind-only sentence with no amount, address, txid, height or id.
     * Unlocked -> kind label only (build() adds the synthetic amount in the detail body).
     */
    static String publicBody(String kind, boolean locked) {
        if (locked) {
            if (KIND_DEPOSIT.equals(kind)) return "New deposit recorded. Unlock Gabara Z0 to view details.";
            if (KIND_MINING_MATURE.equals(kind)) return "Mining reward matured. Unlock Gabara Z0 to view details.";
            if (KIND_STAKING_MATURE.equals(kind)) return "Staking reward matured. Unlock Gabara Z0 to view details.";
            if (KIND_BOND_CONFIRMED.equals(kind)) return "Bond created. Unlock Gabara Z0 to view details.";
            if (KIND_BOND_FAILED.equals(kind)) return "Automatic bond failed. Unlock Gabara Z0 to view details.";
            if (KIND_MONITOR_FAILED.equals(kind)) return "Balance monitoring interrupted. Unlock Gabara Z0 to view details.";
            return LOCKED_GENERIC_BODY;
        }
        String label = kindLabel(kind);
        if (label.isEmpty()) return "New activity recorded. Tap to view details.";
        return label + ". Tap to view details.";
    }

    /**
     * True when text leaks something private: the non-zero amount of the alert, an '@', a
     * z0-address or generic id-like token, or a 16+ character hex txid-like token. Used by the
     * tests (and callers) to prove that locked text hides every one of them.
     */
    static boolean containsSensitive(String text, Alert a) {
        if (text == null || text.isEmpty()) return false;
        if (text.indexOf('@') >= 0) return true;
        if (a != null && leaksAmount(text, a.amountZ0)) return true;
        if (TXID_LIKE.matcher(text).find()) return true;
        if (ADDRESS_LIKE.matcher(text).find()) return true;
        return looksLikeIdToken(text);
    }

    /**
     * Build the alert content for the current screen state and permission state.
     * - screenLocked (or a.locked) -> generic public title/body, sensitiveHidden=true.
     * - unlocked -> kind label + synthetic amount, sensitiveHidden=false.
     * - delivered mirrors permissionGranted; duplicate is always false here (Log marks replays).
     * Returns null for a null alert or an unknown kind.
     */
    static Content build(Alert a, boolean screenLocked, boolean permissionGranted) {
        if (a == null || !isKnownKind(a.kind)) return null;
        boolean hide = screenLocked || a.locked;
        Content c = new Content();
        c.eventId = a.id == null ? "" : a.id;
        c.channelId = CHANNEL_ID;
        c.notificationId = notificationId(a.kind);
        c.duplicate = false;
        c.delivered = permissionGranted;
        if (hide) {
            c.title = publicTitle(true);
            c.body = publicBody(a.kind, true);
            c.sensitiveHidden = true;
        } else {
            c.title = publicTitle(false);
            c.body = detail(a);
            c.sensitiveHidden = false;
        }
        return c;
    }

    /** Unlocked detail: kind label plus the synthetic amount when present; never "null". */
    private static String detail(Alert a) {
        String label = kindLabel(a.kind);
        String amt = a.amountZ0 == null ? "" : a.amountZ0.trim();
        StringBuilder sb = new StringBuilder(label.isEmpty() ? "Wallet activity" : label);
        if (!amt.isEmpty()) {
            sb.append(": ").append(amt);
            if (!amt.endsWith("Z0")) sb.append(" Z0");
        }
        sb.append(". Tap to view details.");
        return sb.toString();
    }

    /** True when the non-zero amount of the alert appears as a number in text. */
    private static boolean leaksAmount(String text, String amountZ0) {
        if (text == null || amountZ0 == null) return false;
        String amt = amountZ0.trim();
        if (amt.isEmpty()) return false;
        Matcher am = NUM.matcher(amt);
        if (!am.find()) return false;
        BigDecimal amount;
        try {
            amount = new BigDecimal(am.group().replace(",", ""));
        } catch (NumberFormatException e) {
            return false;
        }
        if (amount.signum() == 0) return false;
        BigDecimal intPart = new BigDecimal(amount.toBigInteger());
        boolean fractional = amount.stripTrailingZeros().scale() > 0;
        Matcher tm = NUM.matcher(text);
        while (tm.find()) {
            BigDecimal v;
            try {
                v = new BigDecimal(tm.group().replace(",", ""));
            } catch (NumberFormatException e) {
                continue;
            }
            if (v.signum() == 0) continue;
            if (v.compareTo(amount) == 0) return true;
            // A fractional amount leaks as soon as its non-zero integer part is shown.
            if (fractional && intPart.signum() != 0 && v.compareTo(intPart) == 0) return true;
        }
        return false;
    }

    /**
     * Id-like token: a 16+ character token (hashes, long ids), a non-hex token mixing letters
     * and digits (evt_dep_0001, 0x..., dep-0001), or a 4+ digit number (height/id). A bare hex
     * token shorter than 16 characters is not txid-like and is not flagged here.
     * Ordinary English words in the generic locked text never match.
     */
    private static boolean looksLikeIdToken(String text) {
        Matcher m = ID_TOKEN.matcher(text);
        while (m.find()) {
            String tok = m.group();
            if (tok.length() >= 16) return true;
            boolean allDigits = true;
            boolean allHex = true;
            boolean hasDigit = false;
            boolean hasLetter = false;
            for (int i = 0; i < tok.length(); i++) {
                char ch = tok.charAt(i);
                if (ch >= '0' && ch <= '9') {
                    hasDigit = true;
                } else {
                    allDigits = false;
                    boolean isLetter = (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z');
                    if (isLetter) hasLetter = true;
                    boolean isHexLetter = (ch >= 'a' && ch <= 'f') || (ch >= 'A' && ch <= 'F');
                    if (!isHexLetter) allHex = false;
                }
            }
            if (allDigits) {
                if (tok.length() >= 4) return true;
                continue;
            }
            if (!allHex && hasDigit && hasLetter) return true;
        }
        return false;
    }
}
